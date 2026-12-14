/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod services;

use crate::store::{ProviderConnection, RouterStore};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ring::digest::{digest, SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use services::{get_provider_spec, list_oauth_providers, OAuthProviderSpec, OAUTH_PROVIDERS};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PkcePair {
    pub verifier: String,
    pub challenge: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthSession {
    pub session_id: String,
    pub provider: String,
    pub verifier: String,
    pub state: String,
    pub redirect_uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default = "default_token_type")]
    pub token_type: String,
    pub expires_in: Option<u64>,
    pub refresh_token: Option<String>,
    pub scope: Option<String>,
}

fn default_token_type() -> String {
    "Bearer".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalImportResult {
    pub provider: String,
    pub source_path: String,
    pub connection_id: String,
    pub imported: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCodeSession {
    pub session_id: String,
    pub provider: String,
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone)]
pub enum DeviceCodePollResult {
    Pending {
        interval: u64,
    },
    SlowDown {
        interval: u64,
    },
    Authorized {
        provider: String,
        tokens: TokenResponse,
    },
    Expired(String),
}

pub struct OAuthManager {
    sessions: Mutex<HashMap<String, OAuthSession>>,
    device_sessions: Mutex<HashMap<String, DeviceCodeSession>>,
    http_client: reqwest::Client,
}

impl Default for OAuthManager {
    fn default() -> Self {
        Self::new()
    }
}

impl OAuthManager {
    pub fn new() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
            device_sessions: Mutex::new(HashMap::new()),
            http_client: reqwest::Client::new(),
        }
    }

    pub fn generate_pkce() -> PkcePair {
        let rng = SystemRandom::new();
        let mut random_bytes = [0u8; 32];
        if rng.fill(&mut random_bytes).is_err() {
            let a = Uuid::new_v4();
            let b = Uuid::new_v4();
            random_bytes[..16].copy_from_slice(a.as_bytes());
            random_bytes[16..].copy_from_slice(b.as_bytes());
        }
        let verifier = URL_SAFE_NO_PAD.encode(random_bytes);
        let hash = digest(&SHA256, verifier.as_bytes());
        let challenge = URL_SAFE_NO_PAD.encode(hash.as_ref());
        PkcePair {
            verifier,
            challenge,
        }
    }

    pub fn start_flow(
        &self,
        provider: &str,
        redirect_uri: &str,
    ) -> Result<(String, OAuthSession), String> {
        let spec = get_provider_spec(provider)
            .ok_or_else(|| format!("Unsupported OAuth provider: {}", provider))?;
        let pkce = Self::generate_pkce();
        let state = Uuid::new_v4().to_string();
        let session_id = Uuid::new_v4().to_string();

        let mut auth_url = format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&state={}&code_challenge={}&code_challenge_method=S256&scope={}",
            spec.auth_url,
            urlencoding_simple(spec.client_id),
            urlencoding_simple(redirect_uri),
            urlencoding_simple(&state),
            urlencoding_simple(&pkce.challenge),
            urlencoding_simple(&spec.scopes.join(" "))
        );

        for (k, v) in spec.extra_params {
            auth_url.push('&');
            auth_url.push_str(&urlencoding_simple(k));
            auth_url.push('=');
            auth_url.push_str(&urlencoding_simple(v));
        }

        let session = OAuthSession {
            session_id: session_id.clone(),
            provider: spec.id.to_string(),
            verifier: pkce.verifier,
            state: state.clone(),
            redirect_uri: redirect_uri.to_string(),
        };

        {
            let mut lock = self.sessions.lock().unwrap();
            lock.insert(state, session.clone());
        }

        Ok((auth_url, session))
    }

    pub async fn exchange_code_with_session(
        &self,
        state: &str,
        code: &str,
    ) -> Result<(OAuthSession, TokenResponse), String> {
        let session = {
            let mut lock = self.sessions.lock().unwrap();
            lock.remove(state)
                .ok_or_else(|| "Invalid or expired OAuth state parameter".to_string())?
        };

        let spec = get_provider_spec(&session.provider)
            .ok_or_else(|| "Provider spec missing".to_string())?;

        let profile = build_exchange_profile(
            spec.id,
            code,
            &session.redirect_uri,
            &session.verifier,
            Some(spec.client_id),
            spec.client_secret,
            Some(spec.token_url),
        );

        let mut req = self
            .http_client
            .post(&profile.url)
            .header("Accept", "application/json");
        for (k, v) in &profile.headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let req = if profile.is_json {
            req.header("Content-Type", "application/json")
                .json(&profile.body_json.unwrap_or_else(|| serde_json::json!({})))
        } else {
            req.form(&profile.body_form)
        };

        let res = req
            .send()
            .await
            .map_err(|e| format!("HTTP exchange error: {}", e))?;

        if !res.status().is_success() {
            let err_body = res.text().await.unwrap_or_default();
            return Err(format!("Token exchange failed: {}", err_body));
        }

        let val: Value = res
            .json()
            .await
            .map_err(|e| format!("Failed to parse token response: {}", e))?;
        let token_data = parse_token_response_value(spec.id, &val)?;

        Ok((session, token_data))
    }

    pub async fn exchange_code(&self, state: &str, code: &str) -> Result<TokenResponse, String> {
        let (_, tokens) = self.exchange_code_with_session(state, code).await?;
        Ok(tokens)
    }

    pub async fn refresh_token(
        &self,
        provider: &str,
        refresh_token: &str,
    ) -> Result<TokenResponse, String> {
        let spec =
            get_provider_spec(provider).ok_or_else(|| format!("Unknown provider: {}", provider))?;

        let profile = build_refresh_profile(
            spec.id,
            refresh_token,
            Some(spec.client_id),
            spec.client_secret,
            Some(spec.token_url),
        );

        let mut req = self
            .http_client
            .post(&profile.url)
            .header("Accept", "application/json");
        for (k, v) in &profile.headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let req = if profile.is_json {
            req.header("Content-Type", "application/json")
                .json(&profile.body_json.unwrap_or_else(|| serde_json::json!({})))
        } else {
            req.form(&profile.body_form)
        };

        let res = req
            .send()
            .await
            .map_err(|e| format!("HTTP refresh error: {}", e))?;

        let status = res.status().as_u16();
        if !res.status().is_success() {
            let err_body = res.text().await.unwrap_or_default();
            if is_unrecoverable_refresh_error(status, &err_body) {
                return Err(format!(
                    "Unrecoverable token refresh error ({}): {}",
                    status, err_body
                ));
            }
            return Err(format!("Token refresh failed: {}", err_body));
        }

        let val: Value = res
            .json()
            .await
            .map_err(|e| format!("Failed to parse refreshed token: {}", e))?;
        parse_token_response_value(spec.id, &val)
    }

    pub async fn start_device_code_flow(
        &self,
        provider: &str,
    ) -> Result<DeviceCodeSession, String> {
        let spec = get_provider_spec(provider)
            .ok_or_else(|| format!("Unsupported OAuth provider: {}", provider))?;
        let device_url = spec
            .device_code_url
            .ok_or_else(|| format!("Provider '{}' does not support device code flow", provider))?;

        let mut params: HashMap<&str, String> = HashMap::new();
        params.insert("client_id", spec.client_id.to_string());
        if !spec.scopes.is_empty() {
            params.insert("scope", spec.scopes.join(" "));
        }

        let req_builder = if spec.id == "kiro" {
            self.http_client
                .post(device_url)
                .header("Accept", "application/json")
                .header("Content-Type", "application/json")
                .json(&serde_json::json!({
                    "clientId": spec.client_id,
                    "startUrl": "https://view.awsapps.com/start"
                }))
        } else {
            self.http_client
                .post(device_url)
                .header("Accept", "application/json")
                .form(&params)
        };

        let res = req_builder
            .send()
            .await
            .map_err(|e| format!("Device code request failed: {}", e))?;

        if !res.status().is_success() {
            let err_body = res.text().await.unwrap_or_default();
            return Err(format!("Device code request failed: {}", err_body));
        }

        let val: Value = res
            .json()
            .await
            .map_err(|e| format!("Failed to parse device code response: {}", e))?;

        let device_code = val
            .get("device_code")
            .or_else(|| val.get("deviceCode"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let user_code = val
            .get("user_code")
            .or_else(|| val.get("userCode"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let verification_uri = val
            .get("verification_uri")
            .or_else(|| val.get("verificationUri"))
            .or_else(|| val.get("verification_url"))
            .and_then(|v| v.as_str())
            .unwrap_or(spec.auth_url)
            .to_string();
        let verification_uri_complete = val
            .get("verification_uri_complete")
            .or_else(|| val.get("verificationUriComplete"))
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        let expires_in = val
            .get("expires_in")
            .or_else(|| val.get("expiresIn"))
            .and_then(|v| v.as_u64())
            .unwrap_or(900);
        let interval = val
            .get("interval")
            .and_then(|v| v.as_u64())
            .unwrap_or(5)
            .max(1);

        if device_code.is_empty() || user_code.is_empty() {
            return Err("Provider returned incomplete device code response".to_string());
        }

        let session = DeviceCodeSession {
            session_id: Uuid::new_v4().to_string(),
            provider: spec.id.to_string(),
            device_code,
            user_code,
            verification_uri,
            verification_uri_complete,
            expires_in,
            interval,
        };

        {
            let mut lock = self.device_sessions.lock().unwrap();
            lock.insert(session.session_id.clone(), session.clone());
        }

        Ok(session)
    }

    pub async fn poll_device_code_flow(
        &self,
        session_id: &str,
    ) -> Result<DeviceCodePollResult, String> {
        let session = {
            let lock = self.device_sessions.lock().unwrap();
            lock.get(session_id)
                .cloned()
                .ok_or_else(|| "Unknown or expired device code session".to_string())?
        };
        let spec = get_provider_spec(&session.provider)
            .ok_or_else(|| "Provider spec missing".to_string())?;

        let req_builder = if spec.id == "kiro" {
            self.http_client
                .post(spec.token_url)
                .header("Accept", "application/json")
                .header("Content-Type", "application/json")
                .json(&serde_json::json!({
                    "clientId": spec.client_id,
                    "deviceCode": session.device_code,
                    "grantType": "urn:ietf:params:oauth:grant-type:device_code"
                }))
        } else {
            let mut params: HashMap<&str, String> = HashMap::new();
            params.insert("client_id", spec.client_id.to_string());
            params.insert("device_code", session.device_code.clone());
            params.insert(
                "grant_type",
                "urn:ietf:params:oauth:grant-type:device_code".to_string(),
            );
            self.http_client
                .post(spec.token_url)
                .header("Accept", "application/json")
                .form(&params)
        };

        let res = req_builder
            .send()
            .await
            .map_err(|e| format!("Device poll network error: {}", e))?;

        let val: Value = res
            .json()
            .await
            .map_err(|e| format!("Failed to parse device poll response: {}", e))?;

        if let Some(err) = val.get("error").and_then(|v| v.as_str()) {
            return match err {
                "authorization_pending" | "AuthorizationPendingException" => {
                    Ok(DeviceCodePollResult::Pending {
                        interval: session.interval,
                    })
                }
                "slow_down" | "SlowDownException" => Ok(DeviceCodePollResult::SlowDown {
                    interval: session.interval + 5,
                }),
                other => {
                    let mut lock = self.device_sessions.lock().unwrap();
                    lock.remove(session_id);
                    Ok(DeviceCodePollResult::Expired(other.to_string()))
                }
            };
        }

        let access_token = val
            .get("access_token")
            .or_else(|| val.get("accessToken"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        if access_token.is_empty() {
            return Ok(DeviceCodePollResult::Pending {
                interval: session.interval,
            });
        }

        let tokens = TokenResponse {
            access_token,
            token_type: val
                .get("token_type")
                .or_else(|| val.get("tokenType"))
                .and_then(|v| v.as_str())
                .unwrap_or("Bearer")
                .to_string(),
            expires_in: val
                .get("expires_in")
                .or_else(|| val.get("expiresIn"))
                .and_then(|v| v.as_u64()),
            refresh_token: val
                .get("refresh_token")
                .or_else(|| val.get("refreshToken"))
                .and_then(|v| v.as_str())
                .map(str::to_owned),
            scope: val.get("scope").and_then(|v| v.as_str()).map(str::to_owned),
        };

        {
            let mut lock = self.device_sessions.lock().unwrap();
            lock.remove(session_id);
        }

        Ok(DeviceCodePollResult::Authorized {
            provider: session.provider,
            tokens,
        })
    }

    pub async fn complete_manual_callback_url(
        &self,
        callback_url: &str,
    ) -> Result<(OAuthSession, TokenResponse), String> {
        let trimmed = callback_url.trim();
        let parsed = url::Url::parse(trimmed)
            .or_else(|_| {
                url::Url::parse(&format!(
                    "http://127.0.0.1/cb?{}",
                    trimmed.trim_start_matches('?')
                ))
            })
            .map_err(|_| "Invalid callback URL format".to_string())?;
        let mut code = String::new();
        let mut state = String::new();
        for (k, v) in parsed.query_pairs() {
            if k == "code" {
                code = v.into_owned();
            } else if k == "state" {
                state = v.into_owned();
            }
        }
        if code.is_empty() || state.is_empty() {
            return Err(
                "Callback URL must contain both 'code' and 'state' query parameters".to_string(),
            );
        }
        self.exchange_code_with_session(&state, &code).await
    }
}

pub fn persist_oauth_connection(
    store: &RouterStore,
    provider: &str,
    tokens: &TokenResponse,
    label: Option<String>,
) -> ProviderConnection {
    let expires_at = tokens.expires_in.map(|secs| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        (now + secs).to_string()
    });
    let display = label.unwrap_or_else(|| {
        get_provider_spec(provider)
            .map(|s| s.display_name.to_string())
            .unwrap_or_else(|| format!("{} OAuth", provider))
    });
    let conn = ProviderConnection {
        id: Uuid::new_v4().to_string(),
        provider: provider.to_string(),
        auth_type: "oauth".to_string(),
        name: Some(display),
        email: None,
        api_key: None,
        access_token: Some(tokens.access_token.clone()),
        refresh_token: tokens.refresh_token.clone(),
        expires_at,
        priority: 10,
        is_active: true,
        provider_specific_data: None,
        test_status: Some("active".to_string()),
        last_error: None,
        rate_limited_until: None,
        created_at: None,
        updated_at: None,
        extra: HashMap::new(),
    };
    store.upsert_connection(conn)
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
}

fn upsert_imported_token(
    store: &RouterStore,
    provider: &str,
    name: &str,
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<String>,
    source_path: &Path,
) -> LocalImportResult {
    let existing_id = store
        .list_connections()
        .into_iter()
        .find(|c| {
            c.provider.eq_ignore_ascii_case(provider)
                && c.access_token.as_deref() == Some(access_token.as_str())
        })
        .map(|c| c.id);

    let id = existing_id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let saved = store.upsert_connection(ProviderConnection {
        id,
        provider: provider.to_string(),
        auth_type: "oauth".to_string(),
        name: Some(name.to_string()),
        email: None,
        api_key: None,
        access_token: Some(access_token),
        refresh_token,
        expires_at,
        priority: 10,
        is_active: true,
        provider_specific_data: Some(serde_json::json!({
            "importedFrom": source_path.to_string_lossy().to_string()
        })),
        test_status: Some("active".to_string()),
        last_error: None,
        rate_limited_until: None,
        created_at: None,
        updated_at: None,
        extra: HashMap::new(),
    });
    LocalImportResult {
        provider: provider.to_string(),
        source_path: source_path.to_string_lossy().to_string(),
        connection_id: saved.id,
        imported: true,
        message: format!("Imported {} credentials", provider),
    }
}

pub fn auto_import_local_credentials(store: &RouterStore) -> Vec<LocalImportResult> {
    let mut results = Vec::new();
    let Some(home) = user_home_dir() else {
        return results;
    };

    let codex_path = home.join(".codex").join("auth.json");
    if let Ok(raw) = std::fs::read_to_string(&codex_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            let access = val
                .get("tokens")
                .and_then(|t| t.get("access_token"))
                .and_then(|v| v.as_str())
                .or_else(|| val.get("OPENAI_API_KEY").and_then(|v| v.as_str()))
                .or_else(|| val.get("access_token").and_then(|v| v.as_str()))
                .filter(|s| !s.trim().is_empty());
            let refresh = val
                .get("tokens")
                .and_then(|t| t.get("refresh_token"))
                .and_then(|v| v.as_str())
                .or_else(|| val.get("refresh_token").and_then(|v| v.as_str()))
                .map(str::to_owned);
            if let Some(tok) = access {
                results.push(upsert_imported_token(
                    store,
                    "codex",
                    "Codex Local CLI",
                    tok.to_string(),
                    refresh,
                    None,
                    &codex_path,
                ));
            }
        }
    }

    let aws_sso_dir = home.join(".aws").join("sso").join("cache");
    if let Ok(entries) = std::fs::read_dir(&aws_sso_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                    if let Some(tok) = val
                        .get("accessToken")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.trim().is_empty())
                    {
                        let refresh = val
                            .get("refreshToken")
                            .and_then(|v| v.as_str())
                            .map(str::to_owned);
                        let exp = val
                            .get("expiresAt")
                            .and_then(|v| v.as_str())
                            .map(str::to_owned);
                        results.push(upsert_imported_token(
                            store,
                            "kiro",
                            "AWS SSO Cache (Kiro)",
                            tok.to_string(),
                            refresh,
                            exp,
                            &path,
                        ));
                        break;
                    }
                }
            }
        }
    }

    let mut gh_candidates = vec![home.join(".config").join("gh").join("hosts.yml")];
    if let Ok(appdata) = std::env::var("APPDATA") {
        gh_candidates.push(PathBuf::from(appdata).join("GitHub CLI").join("hosts.yml"));
    }
    for gh_path in gh_candidates {
        if let Ok(raw) = std::fs::read_to_string(&gh_path) {
            if let Some(tok) = extract_yaml_field(&raw, "oauth_token") {
                results.push(upsert_imported_token(
                    store,
                    "github",
                    "GitHub CLI (gh)",
                    tok,
                    None,
                    None,
                    &gh_path,
                ));
                break;
            }
        }
    }

    let claude_candidates = [
        home.join(".claude").join(".credentials.json"),
        home.join(".claude").join("credentials.json"),
    ];
    for claude_path in claude_candidates {
        if let Ok(raw) = std::fs::read_to_string(&claude_path) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                let oauth_obj = val.get("claudeAiOauth").unwrap_or(&val);
                if let Some(tok) = oauth_obj
                    .get("accessToken")
                    .or_else(|| oauth_obj.get("access_token"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    let refresh = oauth_obj
                        .get("refreshToken")
                        .or_else(|| oauth_obj.get("refresh_token"))
                        .and_then(|v| v.as_str())
                        .map(str::to_owned);
                    let exp = oauth_obj
                        .get("expiresAt")
                        .and_then(|v| v.as_u64())
                        .map(|n| n.to_string());
                    results.push(upsert_imported_token(
                        store,
                        "claude",
                        "Claude Code Local CLI",
                        tok.to_string(),
                        refresh,
                        exp,
                        &claude_path,
                    ));
                    break;
                }
            }
        }
    }

    let gemini_path = home.join(".gemini").join("oauth_creds.json");
    if let Ok(raw) = std::fs::read_to_string(&gemini_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(tok) = val
                .get("access_token")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                let refresh = val
                    .get("refresh_token")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                results.push(upsert_imported_token(
                    store,
                    "gemini-cli",
                    "Gemini CLI Local OAuth",
                    tok.to_string(),
                    refresh,
                    None,
                    &gemini_path,
                ));
            }
        }
    }

    let opencode_path = home.join(".config").join("opencode").join("auth.json");
    if let Ok(raw) = std::fs::read_to_string(&opencode_path) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(tok) = val
                .get("access_token")
                .or_else(|| val.get("token"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                results.push(upsert_imported_token(
                    store,
                    "opencode",
                    "OpenCode Local CLI",
                    tok.to_string(),
                    val.get("refresh_token")
                        .and_then(|v| v.as_str())
                        .map(str::to_owned),
                    None,
                    &opencode_path,
                ));
            }
        }
    }

    results
}

fn extract_yaml_field(content: &str, key: &str) -> Option<String> {
    let prefix = format!("{}:", key);
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&prefix) {
            let val = rest.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

pub struct OAuthRequestProfile {
    pub url: String,
    pub is_json: bool,
    pub headers: Vec<(String, String)>,
    pub body_json: Option<Value>,
    pub body_form: Vec<(String, String)>,
}

pub fn is_unrecoverable_refresh_error(status: u16, body: &str) -> bool {
    if !(status == 400 || status == 401 || status == 403) {
        return false;
    }
    let lower = body.to_lowercase();
    lower.contains("invalid_grant") || lower.contains("refresh_token_reused")
}

pub fn build_exchange_profile(
    provider: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
    client_id: Option<&str>,
    client_secret: Option<&str>,
    token_url: Option<&str>,
) -> OAuthRequestProfile {
    let lower = provider.trim().to_lowercase();
    let spec = get_provider_spec(&lower);
    let cid = client_id
        .or_else(|| spec.map(|s| s.client_id))
        .unwrap_or("");
    let csec = client_secret.or_else(|| spec.and_then(|s| s.client_secret));
    let url = token_url
        .or_else(|| spec.map(|s| s.token_url))
        .unwrap_or("")
        .to_string();

    match lower.as_str() {
        "claude" | "anthropic" => {
            let body_json = serde_json::json!({
                "grant_type": "authorization_code",
                "code": code,
                "redirect_uri": redirect_uri,
                "client_id": cid,
                "code_verifier": code_verifier
            });
            OAuthRequestProfile {
                url,
                is_json: true,
                headers: Vec::new(),
                body_json: Some(body_json),
                body_form: Vec::new(),
            }
        }
        "opencode" => {
            let body_json = serde_json::json!({
                "grant_type": "authorization_code",
                "code": code,
                "redirect_uri": redirect_uri,
                "client_id": cid,
                "code_verifier": code_verifier
            });
            OAuthRequestProfile {
                url: "https://opencode.ai/console/auth/device/token".to_string(),
                is_json: true,
                headers: vec![(
                    "User-Agent".to_string(),
                    "opencode/stable/2.0.29/cli".to_string(),
                )],
                body_json: Some(body_json),
                body_form: Vec::new(),
            }
        }
        "iflow" => {
            let mut headers = Vec::new();
            if let Some(sec) = csec {
                let encoded = STANDARD.encode(format!("{}:{}", cid, sec));
                headers.push(("Authorization".to_string(), format!("Basic {}", encoded)));
            }
            let mut form = vec![
                ("grant_type".to_string(), "authorization_code".to_string()),
                ("code".to_string(), code.to_string()),
                ("redirect_uri".to_string(), redirect_uri.to_string()),
                ("client_id".to_string(), cid.to_string()),
                ("code_verifier".to_string(), code_verifier.to_string()),
            ];
            if let Some(sec) = csec {
                form.push(("client_secret".to_string(), sec.to_string()));
            }
            OAuthRequestProfile {
                url,
                is_json: false,
                headers,
                body_json: None,
                body_form: form,
            }
        }
        "trae" => {
            let body_json = serde_json::json!({
                "ClientID": if cid.is_empty() { "ono9krqynydwx5" } else { cid },
                "Code": code,
                "ClientSecret": csec.unwrap_or("-"),
                "RedirectURI": redirect_uri
            });
            OAuthRequestProfile {
                url,
                is_json: true,
                headers: vec![(
                    "User-Agent".to_string(),
                    "Trae/1.0.0 antigravity-cockpit-tools".to_string(),
                )],
                body_json: Some(body_json),
                body_form: Vec::new(),
            }
        }
        "kimi" => {
            let form = vec![
                ("grant_type".to_string(), "authorization_code".to_string()),
                ("code".to_string(), code.to_string()),
                ("redirect_uri".to_string(), redirect_uri.to_string()),
                ("client_id".to_string(), cid.to_string()),
                ("code_verifier".to_string(), code_verifier.to_string()),
            ];
            OAuthRequestProfile {
                url,
                is_json: false,
                headers: vec![("X-Msh-Platform".to_string(), "kimi_cli".to_string())],
                body_json: None,
                body_form: form,
            }
        }
        "cline" | "clinepass" => {
            let body_json = serde_json::json!({
                "grant_type": "authorization_code",
                "code": code,
                "client_type": "extension",
                "redirect_uri": redirect_uri
            });
            OAuthRequestProfile {
                url,
                is_json: true,
                headers: Vec::new(),
                body_json: Some(body_json),
                body_form: Vec::new(),
            }
        }
        _ => {
            let mut form = vec![
                ("grant_type".to_string(), "authorization_code".to_string()),
                ("client_id".to_string(), cid.to_string()),
                ("code".to_string(), code.to_string()),
                ("redirect_uri".to_string(), redirect_uri.to_string()),
                ("code_verifier".to_string(), code_verifier.to_string()),
            ];
            if let Some(sec) = csec {
                form.push(("client_secret".to_string(), sec.to_string()));
            }
            OAuthRequestProfile {
                url,
                is_json: false,
                headers: Vec::new(),
                body_json: None,
                body_form: form,
            }
        }
    }
}

pub fn build_refresh_profile(
    provider: &str,
    refresh_token: &str,
    client_id: Option<&str>,
    client_secret: Option<&str>,
    token_url: Option<&str>,
) -> OAuthRequestProfile {
    let lower = provider.trim().to_lowercase();
    let spec = get_provider_spec(&lower);
    let cid = client_id
        .or_else(|| spec.map(|s| s.client_id))
        .unwrap_or("");
    let csec = client_secret.or_else(|| spec.and_then(|s| s.client_secret));
    let url = token_url
        .or_else(|| spec.map(|s| s.token_url))
        .unwrap_or("")
        .to_string();

    match lower.as_str() {
        "claude" | "anthropic" => {
            let body_json = serde_json::json!({
                "grant_type": "refresh_token",
                "refresh_token": refresh_token,
                "client_id": cid
            });
            OAuthRequestProfile {
                url: if url.is_empty() {
                    "https://api.anthropic.com/v1/oauth/token".to_string()
                } else {
                    url
                },
                is_json: true,
                headers: Vec::new(),
                body_json: Some(body_json),
                body_form: Vec::new(),
            }
        }
        "opencode" => {
            let body_json = serde_json::json!({
                "grant_type": "refresh_token",
                "refresh_token": refresh_token,
                "client_id": if cid.is_empty() { "opencode-cli" } else { cid }
            });
            OAuthRequestProfile {
                url: "https://opencode.ai/console/auth/device/token".to_string(),
                is_json: true,
                headers: vec![(
                    "User-Agent".to_string(),
                    "opencode/stable/2.0.29/cli".to_string(),
                )],
                body_json: Some(body_json),
                body_form: Vec::new(),
            }
        }
        "iflow" => {
            let mut headers = Vec::new();
            if let Some(sec) = csec {
                let encoded = STANDARD.encode(format!("{}:{}", cid, sec));
                headers.push(("Authorization".to_string(), format!("Basic {}", encoded)));
            }
            let mut form = vec![
                ("grant_type".to_string(), "refresh_token".to_string()),
                ("refresh_token".to_string(), refresh_token.to_string()),
                ("client_id".to_string(), cid.to_string()),
            ];
            if let Some(sec) = csec {
                form.push(("client_secret".to_string(), sec.to_string()));
            }
            OAuthRequestProfile {
                url,
                is_json: false,
                headers,
                body_json: None,
                body_form: form,
            }
        }
        "trae" => {
            let body_json = serde_json::json!({
                "ClientID": if cid.is_empty() { "ono9krqynydwx5" } else { cid },
                "RefreshToken": refresh_token,
                "ClientSecret": csec.unwrap_or("-"),
                "UserID": ""
            });
            OAuthRequestProfile {
                url: if url.is_empty() {
                    "https://api.marscode.com/cloudide/api/v3/trae/oauth/ExchangeToken".to_string()
                } else {
                    url
                },
                is_json: true,
                headers: vec![(
                    "User-Agent".to_string(),
                    "Trae/1.0.0 antigravity-cockpit-tools".to_string(),
                )],
                body_json: Some(body_json),
                body_form: Vec::new(),
            }
        }
        "kimi" => {
            let form = vec![
                ("grant_type".to_string(), "refresh_token".to_string()),
                ("refresh_token".to_string(), refresh_token.to_string()),
                ("client_id".to_string(), cid.to_string()),
            ];
            OAuthRequestProfile {
                url,
                is_json: false,
                headers: vec![("X-Msh-Platform".to_string(), "kimi_cli".to_string())],
                body_json: None,
                body_form: form,
            }
        }
        "codebuddy-cn" => OAuthRequestProfile {
            url: "https://copilot.tencent.com/v2/plugin/auth/token/refresh".to_string(),
            is_json: true,
            headers: vec![
                (
                    "User-Agent".to_string(),
                    "CLI/2.63.2 CodeBuddy/2.63.2".to_string(),
                ),
                ("X-Requested-With".to_string(), "XMLHttpRequest".to_string()),
                ("X-Domain".to_string(), "copilot.tencent.com".to_string()),
                ("X-Refresh-Token".to_string(), refresh_token.to_string()),
                ("X-Auth-Refresh-Source".to_string(), "plugin".to_string()),
                ("X-Product".to_string(), "SaaS".to_string()),
            ],
            body_json: Some(serde_json::json!({})),
            body_form: Vec::new(),
        },
        "codebuddy-intl" => OAuthRequestProfile {
            url: "https://www.codebuddy.ai/v2/plugin/auth/token/refresh".to_string(),
            is_json: true,
            headers: vec![
                (
                    "User-Agent".to_string(),
                    "IDE/2.63.2 CodeBuddy/2.63.2".to_string(),
                ),
                ("X-Requested-With".to_string(), "XMLHttpRequest".to_string()),
                ("X-Domain".to_string(), "www.codebuddy.ai".to_string()),
                ("X-Refresh-Token".to_string(), refresh_token.to_string()),
                ("X-Auth-Refresh-Source".to_string(), "plugin".to_string()),
                ("X-Product".to_string(), "SaaS".to_string()),
            ],
            body_json: Some(serde_json::json!({})),
            body_form: Vec::new(),
        },
        "minimax-code" | "minimax-code-global" => {
            let default_url = if lower == "minimax-code-global" {
                "https://account.minimax.io/oauth2/token"
            } else {
                "https://account.minimax.cn/oauth2/token"
            };
            let form = vec![
                ("grant_type".to_string(), "refresh_token".to_string()),
                ("refresh_token".to_string(), refresh_token.to_string()),
                ("client_id".to_string(), "mcode-public".to_string()),
                ("scope".to_string(), "agent.default".to_string()),
                ("audience".to_string(), "agent-backend".to_string()),
            ];
            OAuthRequestProfile {
                url: if url.is_empty() {
                    default_url.to_string()
                } else {
                    url
                },
                is_json: false,
                headers: Vec::new(),
                body_json: None,
                body_form: form,
            }
        }
        "cline" | "clinepass" => {
            let body_json = serde_json::json!({
                "refreshToken": refresh_token,
                "grantType": "refresh_token",
                "clientType": "extension"
            });
            OAuthRequestProfile {
                url: "https://api.cline.bot/api/v1/auth/refresh".to_string(),
                is_json: true,
                headers: Vec::new(),
                body_json: Some(body_json),
                body_form: Vec::new(),
            }
        }
        _ => {
            let mut form = vec![
                ("grant_type".to_string(), "refresh_token".to_string()),
                ("refresh_token".to_string(), refresh_token.to_string()),
            ];
            if !cid.is_empty() {
                form.push(("client_id".to_string(), cid.to_string()));
            }
            if let Some(sec) = csec {
                form.push(("client_secret".to_string(), sec.to_string()));
            }
            OAuthRequestProfile {
                url,
                is_json: false,
                headers: Vec::new(),
                body_json: None,
                body_form: form,
            }
        }
    }
}

pub fn parse_token_response_value(provider: &str, val: &Value) -> Result<TokenResponse, String> {
    let lower = provider.trim().to_lowercase();
    if lower == "trae" {
        let root = val.get("Result").unwrap_or(val);
        let access_token = root
            .get("AccessToken")
            .or_else(|| root.get("access_token"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Trae response missing Result.AccessToken".to_string())?
            .to_string();
        let refresh_token = root
            .get("RefreshToken")
            .or_else(|| root.get("refresh_token"))
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        let expires_in = root
            .get("ExpiresIn")
            .or_else(|| root.get("expires_in"))
            .and_then(|v| v.as_u64());
        return Ok(TokenResponse {
            access_token,
            token_type: "Bearer".to_string(),
            expires_in,
            refresh_token,
            scope: None,
        });
    }

    let root = val.get("data").filter(|d| d.is_object()).unwrap_or(val);
    let access_token = root
        .get("access_token")
        .or_else(|| root.get("accessToken"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Token response missing access_token".to_string())?
        .to_string();
    let token_type = root
        .get("token_type")
        .or_else(|| root.get("tokenType"))
        .and_then(|v| v.as_str())
        .unwrap_or("Bearer")
        .to_string();
    let expires_in = root
        .get("expires_in")
        .or_else(|| root.get("expiresIn"))
        .and_then(|v| v.as_u64());
    let refresh_token = root
        .get("refresh_token")
        .or_else(|| root.get("refreshToken"))
        .and_then(|v| v.as_str())
        .map(str::to_owned);
    let scope = root
        .get("scope")
        .and_then(|v| v.as_str())
        .map(str::to_owned);

    Ok(TokenResponse {
        access_token,
        token_type,
        expires_in,
        refresh_token,
        scope,
    })
}

fn urlencoding_simple(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_oauth_refresh_profiles_and_unrecoverable_errors() {
        let claude = build_refresh_profile("claude", "rt_123", Some("cid"), Some("sec"), None);
        assert!(claude.is_json);
        assert!(claude
            .body_json
            .as_ref()
            .unwrap()
            .get("client_secret")
            .is_none());

        let opencode = build_refresh_profile("opencode", "rt_oc", Some("opencode-cli"), None, None);
        assert!(opencode.is_json);
        assert_eq!(
            opencode.url,
            "https://opencode.ai/console/auth/device/token"
        );
        assert!(opencode.headers.iter().any(
            |(k, v)| k.eq_ignore_ascii_case("user-agent") && v == "opencode/stable/2.0.29/cli"
        ));

        let iflow = build_refresh_profile(
            "iflow",
            "rt_if",
            Some("10009311001"),
            Some("secret123"),
            None,
        );
        assert!(!iflow.is_json);
        assert!(iflow
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("authorization") && v.starts_with("Basic ")));

        let trae = build_refresh_profile("trae", "rt_tr", Some("ono9krqynydwx5"), Some("-"), None);
        assert!(trae.is_json);
        let tj = trae.body_json.as_ref().unwrap();
        assert_eq!(tj["RefreshToken"].as_str(), Some("rt_tr"));
        assert_eq!(tj["ClientID"].as_str(), Some("ono9krqynydwx5"));
        assert_eq!(tj["ClientSecret"].as_str(), Some("-"));
        assert_eq!(tj["UserID"].as_str(), Some(""));

        let parsed_trae = parse_token_response_value(
            "trae",
            &serde_json::json!({
                "Result": {
                    "AccessToken": "trae_at",
                    "RefreshToken": "trae_rt",
                    "ExpiresIn": 3600
                }
            }),
        )
        .unwrap();
        assert_eq!(parsed_trae.access_token, "trae_at");
        assert_eq!(parsed_trae.refresh_token.as_deref(), Some("trae_rt"));

        let cb_cn = build_refresh_profile("codebuddy-cn", "rt_cb", None, None, None);
        assert_eq!(
            cb_cn.url,
            "https://copilot.tencent.com/v2/plugin/auth/token/refresh"
        );
        assert!(cb_cn
            .headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("x-refresh-token") && v == "rt_cb"));

        assert!(is_unrecoverable_refresh_error(
            400,
            r#"{"error":"invalid_grant"}"#
        ));
        assert!(is_unrecoverable_refresh_error(
            401,
            r#"{"error":"refresh_token_reused"}"#
        ));
        assert!(!is_unrecoverable_refresh_error(
            500,
            "internal server error"
        ));
    }
}
