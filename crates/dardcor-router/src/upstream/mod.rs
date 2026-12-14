/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

pub mod executors;

use crate::aws_sigv4::{AwsCredentials, AwsSigv4Signer};
use crate::claude_compat::ClaudeCompat;
use crate::client_detector::{ClientDetector, ClientType};
use crate::cursor_checksum::CursorChecksumGenerator;
use crate::identity_sanitizer::DardcorIdentitySanitizer;
use crate::oauth::OAuthManager;
use crate::providers::{ModelCatalogEntry, ProviderInfo, ProviderRegistry};
use crate::resolver::{resolve_combo_plan, resolve_targets, ResolvedTarget};
use crate::rtk::{apply_headroom_compression, apply_token_saver_with_stats, RtkStats};
use crate::store::{
    ProviderConnection, ProviderNode, RequestDetailRecord, RouterSettings, RouterStore, UsageEntry,
};
use crate::tool_deduper::ToolDeduper;
use crate::translator::{ProtocolTranslator, SseStreamTranslator, SseUsageTap, WireFormat};
use crate::tunnel::TunnelManager;
use crate::web_cookies::{
    ChatGptWebClient, DeepSeekWebClient, GeminiWebClient, GeminiWebSession, GrokWebClient,
    WebCookieManager, WebSessionConfig, CHATGPT_CONVERSATION_URL, DEEPSEEK_COMPLETION_URL,
    GEMINI_CHAT_API, GROK_CHAT_API,
};
use async_stream::stream;
use axum::{
    body::Body,
    http::{header, HeaderMap as AxumHeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use dardcor_agent_engine::InlineCompletionEngine;
use futures_util::future::join_all;
use futures_util::StreamExt;
use parking_lot::RwLock;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[cfg(windows)]
const CREATE_NO_WINDOW_FLAG: u32 = 0x0800_0000;

static OPENCODE_BUN_BRIDGE: OnceLock<parking_lot::Mutex<Option<(std::process::Child, u16)>>> =
    OnceLock::new();

const OPENCODE_BUN_BRIDGE_SCRIPT: &str = r#"
const HOP = new Set(["connection","keep-alive","transfer-encoding","content-encoding","proxy-authenticate","proxy-authorization","te","trailer","upgrade"]);
const srv = Bun.serve({
  port: 0,
  hostname: "127.0.0.1",
  idleTimeout: 0,
  maxRequestBodySize: 134217728,
  async fetch(req) {
    const target = req.headers.get("x-target-url");
    if (!target) return new Response(JSON.stringify({ error: "Missing x-target-url" }), { status: 400 });
    const h = new Headers();
    for (const [k, v] of req.headers.entries()) {
      const l = k.toLowerCase();
      if (l !== "x-target-url" && l !== "host" && l !== "content-length") h.set(k, v);
    }
    try {
      const up = await fetch(target, {
        method: req.method,
        headers: h,
        body: req.method !== "GET" && req.method !== "HEAD" ? req.body : undefined
      });
      const rh = new Headers();
      for (const [k, v] of up.headers.entries()) {
        if (!HOP.has(k.toLowerCase())) rh.set(k, v);
      }
      return new Response(up.body, { status: up.status, statusText: up.statusText, headers: rh });
    } catch (e) {
      return new Response(JSON.stringify({ error: String(e && e.message ? e.message : e) }), { status: 502 });
    }
  }
});
console.log("READY:" + srv.port);
"#;

fn find_bun_executable() -> Option<std::path::PathBuf> {
    if let Ok(custom) = std::env::var("OPENCODE_BUN_PATH") {
        let p = std::path::PathBuf::from(custom);
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_name = if cfg!(windows) { "bun.exe" } else { "bun" };
    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    if let Some(h) = home {
        let candidate = std::path::PathBuf::from(h)
            .join(".bun")
            .join("bin")
            .join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn ensure_opencode_bun_bridge() -> Option<u16> {
    if std::env::var_os("DARDCOR_DISABLE_BUN_BRIDGE").is_some() {
        return None;
    }
    let lock = OPENCODE_BUN_BRIDGE.get_or_init(|| parking_lot::Mutex::new(None));
    let mut guard = lock.lock();
    if let Some((ref mut child, port)) = *guard {
        if matches!(child.try_wait(), Ok(None)) {
            return Some(port);
        }
        *guard = None;
    }
    let bun_path = find_bun_executable()?;
    let mut cmd = std::process::Command::new(&bun_path);
    cmd.args(["-e", OPENCODE_BUN_BRIDGE_SCRIPT])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW_FLAG);
    }
    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::BufRead;
        let mut reader = std::io::BufReader::new(stdout);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            if let Some(port_str) = line.trim().strip_prefix("READY:") {
                if let Ok(port) = port_str.trim().parse::<u16>() {
                    let _ = tx.send(port);
                    break;
                }
            }
            line.clear();
        }
    });
    match rx.recv_timeout(Duration::from_secs(4)) {
        Ok(port) if port > 0 => {
            *guard = Some((child, port));
            Some(port)
        }
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

fn reset_opencode_bun_bridge() {
    if let Some(lock) = OPENCODE_BUN_BRIDGE.get() {
        let mut guard = lock.lock();
        if let Some((mut child, _)) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub fn parse_live_opencode_models(val: &Value) -> (Vec<ModelCatalogEntry>, HashSet<String>) {
    let mut entries = Vec::new();
    let mut responses_ids = HashSet::new();
    let Some(items) = val.get("data").and_then(|v| v.as_array()) else {
        return (entries, responses_ids);
    };
    for item in items {
        let Some(id) = item.get("id").and_then(|v| v.as_str()).map(str::trim) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let price_input = item
            .pointer("/cost/text/input/price")
            .and_then(|v| v.as_f64());
        let is_free = price_input == Some(0.0)
            || id.ends_with("-free")
            || id.eq_ignore_ascii_case("big-pickle");
        if !is_free {
            continue;
        }
        let rec_api = item
            .get("recommended_api")
            .and_then(|v| v.as_str())
            .unwrap_or("chat-completions");
        if rec_api == "systemone" {
            continue;
        }
        if rec_api == "responses" {
            responses_ids.insert(id.to_ascii_lowercase());
        }
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(id)
            .to_string();
        let context_length = item.pointer("/limit/context").and_then(|v| v.as_u64());
        let max_output = item.pointer("/limit/output").and_then(|v| v.as_u64());
        let vision = item
            .pointer("/modalities/input")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| arr.iter().any(|x| x.as_str() == Some("image")));
        let reasoning = item
            .pointer("/capabilities/reasoning/supported")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let tools = item
            .pointer("/capabilities/tools/supported")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        entries.push(ModelCatalogEntry {
            id: id.to_string(),
            name,
            upstream_model_id: None,
            context_length,
            max_output,
            vision,
            reasoning,
            tools,
        });
    }
    (entries, responses_ids)
}

pub fn parse_live_antigravity_models(val: &Value) -> Vec<ModelCatalogEntry> {
    let mut entries = Vec::new();
    let Some(map) = val.get("models").and_then(|v| v.as_object()) else {
        return entries;
    };
    for (id, info) in map {
        let low = id.to_ascii_lowercase();
        if low.ends_with("-disabled") || low.starts_with("tab_") {
            continue;
        }
        let name = info
            .get("displayName")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(id)
            .to_string();
        let context_length = info
            .get("maxTokens")
            .and_then(|v| v.as_u64())
            .or(Some(1_000_000));
        let max_output = info
            .get("outputTokenLimit")
            .and_then(|v| v.as_u64())
            .or(Some(65536));
        entries.push(ModelCatalogEntry {
            id: id.clone(),
            name,
            upstream_model_id: None,
            context_length,
            max_output,
            vision: true,
            reasoning: low.contains("thinking") || low.contains("3.8") || low.contains("pro"),
            tools: !low.contains("image"),
        });
    }
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    entries
}

pub async fn sync_live_models_once(state: Arc<AppState>) {
    if let Ok(resp) = state
        .http
        .get("https://opencode.ai/zen/v1/models")
        .timeout(Duration::from_secs(6))
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<Value>().await {
                let (entries, resp_ids) = parse_live_opencode_models(&val);
                state.set_live_provider_models("opencode", entries, Some(resp_ids));
            }
        }
    }

    let ag_conns = state.store.get_available_connections("antigravity");
    for conn in ag_conns.into_iter().take(2) {
        let Some(tok) = conn.credential_secret().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        let url = "https://daily-cloudcode-pa.googleapis.com/v1internal:fetchAvailableModels";
        if let Ok(resp) = state
            .http
            .post(url)
            .header("Authorization", format!("Bearer {tok}"))
            .header("Content-Type", "application/json")
            .header("User-Agent", "antigravity/ide/2.29.0 win32/x64")
            .json(&json!({}))
            .timeout(Duration::from_secs(6))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>().await {
                    let entries = parse_live_antigravity_models(&val);
                    if !entries.is_empty() {
                        state.set_live_provider_models("antigravity", entries, None);
                        break;
                    }
                }
            }
        }
    }
}

pub fn prepare_opencode_relay_target(
    provider_id: &str,
    upstream_url: &str,
    headers: &mut HeaderMap,
    bridge_port: Option<u16>,
) -> String {
    if provider_id.eq_ignore_ascii_case("opencode") {
        if let Some(port) = bridge_port {
            if let Ok(hv) = HeaderValue::from_str(upstream_url) {
                headers.insert(HeaderName::from_static("x-target-url"), hv);
                return format!("http://127.0.0.1:{port}/");
            }
        }
    }
    upstream_url.to_string()
}

pub struct InFlightGuard {
    provider_id: String,
    active_requests: Arc<RwLock<HashMap<String, usize>>>,
    total_in_flight: Arc<AtomicUsize>,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.total_in_flight.fetch_sub(1, Ordering::SeqCst);
        let mut guard = self.active_requests.write();
        if let Some(count) = guard.get_mut(&self.provider_id) {
            if *count <= 1 {
                guard.remove(&self.provider_id);
            } else {
                *count -= 1;
            }
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub store: RouterStore,
    pub http: reqwest::Client,
    pub registry: &'static ProviderRegistry,
    pub oauth: Arc<OAuthManager>,
    pub tunnel: Arc<TunnelManager>,
    pub web_cookies: Arc<WebCookieManager>,
    pub inline_completion: Arc<InlineCompletionEngine>,
    pub active_requests: Arc<RwLock<HashMap<String, usize>>>,
    pub total_in_flight: Arc<AtomicUsize>,
    pub rtk_stats: Arc<RtkStats>,
    pub internal_token: String,
    pub live_models_cache: Arc<RwLock<HashMap<String, Vec<ModelCatalogEntry>>>>,
    pub live_responses_models: Arc<RwLock<HashMap<String, HashSet<String>>>>,
}

impl AppState {
    pub fn new(store: RouterStore) -> Arc<Self> {
        let port = store.get_settings().port;
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(300))
            .user_agent("Dardcor-Code/1.0.1")
            .build()
            .expect("Failed to construct HTTP client");
        Arc::new(Self {
            store,
            http,
            registry: ProviderRegistry::global(),
            oauth: Arc::new(OAuthManager::new()),
            tunnel: Arc::new(TunnelManager::new(port)),
            web_cookies: Arc::new(WebCookieManager::new()),
            inline_completion: Arc::new(InlineCompletionEngine::new()),
            active_requests: Arc::new(RwLock::new(HashMap::new())),
            total_in_flight: Arc::new(AtomicUsize::new(0)),
            rtk_stats: Arc::new(RtkStats::new()),
            internal_token: Uuid::new_v4().simple().to_string(),
            live_models_cache: Arc::new(RwLock::new(HashMap::new())),
            live_responses_models: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    pub fn set_live_provider_models(
        &self,
        provider_id: &str,
        entries: Vec<ModelCatalogEntry>,
        responses_ids: Option<HashSet<String>>,
    ) {
        let key = provider_id.trim().to_ascii_lowercase();
        if !entries.is_empty() {
            self.live_models_cache.write().insert(key.clone(), entries);
        }
        if let Some(resp_set) = responses_ids {
            self.live_responses_models.write().insert(key, resp_set);
        }
    }

    pub fn effective_provider_models(&self, provider_id: &str) -> Vec<ModelCatalogEntry> {
        let key = provider_id.trim().to_ascii_lowercase();
        if let Some(live) = self.live_models_cache.read().get(&key) {
            if !live.is_empty() {
                return live.clone();
            }
        }
        self.registry
            .get(&key)
            .map(|p| p.models.clone())
            .unwrap_or_default()
    }

    pub fn is_live_responses_model(&self, provider_id: &str, model: &str) -> bool {
        let key = provider_id.trim().to_ascii_lowercase();
        let mkey = model.trim().to_ascii_lowercase();
        self.live_responses_models
            .read()
            .get(&key)
            .is_some_and(|set| set.contains(&mkey))
    }

    pub fn track_in_flight(&self, provider_id: &str) -> InFlightGuard {
        let key = provider_id.trim().to_lowercase();
        self.total_in_flight.fetch_add(1, Ordering::SeqCst);
        {
            let mut guard = self.active_requests.write();
            *guard.entry(key.clone()).or_insert(0) += 1;
        }
        InFlightGuard {
            provider_id: key,
            active_requests: Arc::clone(&self.active_requests),
            total_in_flight: Arc::clone(&self.total_in_flight),
        }
    }

    pub fn active_requests_snapshot(&self) -> HashMap<String, usize> {
        self.active_requests.read().clone()
    }

    pub fn total_in_flight_count(&self) -> usize {
        self.total_in_flight.load(Ordering::SeqCst)
    }

    pub fn open_default() -> Arc<Self> {
        Self::new(RouterStore::open_default())
    }

    pub fn in_memory() -> Arc<Self> {
        Self::new(RouterStore::new_in_memory())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointKind {
    Chat,
    Embeddings,
    Images,
    Speech,
    Transcriptions,
    Videos,
    Search,
    SystemOne,
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn error_response(
    status: StatusCode,
    incoming: WireFormat,
    err_type: &str,
    message: &str,
) -> Response {
    let body = if incoming == WireFormat::AnthropicMessages {
        json!({
            "type": "error",
            "error": {
                "type": err_type,
                "message": message
            }
        })
    } else {
        json!({
            "error": {
                "message": message,
                "type": err_type,
                "code": status.as_u16()
            }
        })
    };
    (status, Json(body)).into_response()
}

fn derive_media_url(base: &str, suffix: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    if trimmed.ends_with(suffix) {
        return trimmed.to_string();
    }
    if let Some(root) = trimmed
        .strip_suffix("/chat/completions")
        .or_else(|| trimmed.strip_suffix("/responses"))
        .or_else(|| trimmed.strip_suffix("/messages"))
    {
        return format!("{}{}", root, suffix);
    }
    format!("{}{}", trimmed, suffix)
}

fn host_matches_no_proxy(target_url: &str, no_proxy: &str) -> bool {
    let host = url::Url::parse(target_url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()))
        .unwrap_or_default();
    if host.is_empty() {
        return false;
    }
    for raw_rule in no_proxy.split([',', ';', ' ']) {
        let rule = raw_rule.trim().to_lowercase();
        if rule.is_empty() {
            continue;
        }
        if rule == "*" || rule == host {
            return true;
        }
        let clean_rule = rule.trim_start_matches('.');
        if host == clean_rule || host.ends_with(&format!(".{}", clean_rule)) {
            return true;
        }
    }
    false
}

pub fn build_http_client_for_connection(
    state: &AppState,
    conn: &ProviderConnection,
    target_url: &str,
    timeout_secs: u64,
) -> reqwest::Client {
    let mut selected_proxy: Option<String> = None;

    if let Some(pool_id) = conn.proxy_pool_id() {
        if let Some(pool) = state.store.get_proxy_pool(pool_id) {
            let bypassed = pool
                .no_proxy
                .as_deref()
                .map(|np| host_matches_no_proxy(target_url, np))
                .unwrap_or(false);
            if pool.is_active && !bypassed && !pool.url.trim().is_empty() {
                selected_proxy = Some(pool.url);
            }
        }
    }

    if selected_proxy.is_none() {
        let settings = state.store.get_settings();
        if settings.outbound_proxy_enabled {
            if let Some(ref url) = settings.outbound_proxy_url {
                let bypassed = settings
                    .outbound_no_proxy
                    .as_deref()
                    .map(|np| host_matches_no_proxy(target_url, np))
                    .unwrap_or(false);
                if !bypassed && !url.trim().is_empty() {
                    selected_proxy = Some(url.clone());
                }
            }
        }
    }

    if let Some(proxy_url) = selected_proxy {
        if let Ok(proxy) = reqwest::Proxy::all(&proxy_url) {
            if let Ok(client) = reqwest::Client::builder()
                .proxy(proxy)
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(timeout_secs))
                .user_agent("Dardcor-Code/1.0.1")
                .build()
            {
                return client;
            }
        }
    }

    if timeout_secs != 300 {
        if let Ok(client) = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(timeout_secs.min(15)))
            .timeout(Duration::from_secs(timeout_secs))
            .user_agent("Dardcor-Code/1.0.1")
            .build()
        {
            return client;
        }
    }

    state.http.clone()
}

pub fn build_upstream_urls(
    provider: Option<&ProviderInfo>,
    conn: &ProviderConnection,
    node: Option<&ProviderNode>,
    model: &str,
    stream: bool,
    kind: EndpointKind,
) -> Vec<String> {
    if let Some(custom) = conn
        .custom_base_url()
        .or_else(|| node.and_then(|n| n.base_url.as_deref()))
    {
        let normalized = custom.trim_end_matches('/');
        let url = match kind {
            EndpointKind::Chat => {
                if conn.provider.starts_with("anthropic-compatible-")
                    || provider.map(|p| p.format == "claude").unwrap_or(false)
                {
                    if normalized.ends_with("/messages") {
                        normalized.to_string()
                    } else {
                        format!("{}/messages", normalized)
                    }
                } else if provider.map(|p| p.format == "gemini").unwrap_or(false) {
                    let action = if stream {
                        "streamGenerateContent?alt=sse"
                    } else {
                        "generateContent"
                    };
                    format!("{}/models/{}:{}", normalized, model, action)
                } else if provider.map(|p| p.format == "ollama").unwrap_or(false) {
                    if normalized.ends_with("/api/chat")
                        || normalized.ends_with("/chat/completions")
                    {
                        normalized.to_string()
                    } else {
                        format!("{}/api/chat", normalized)
                    }
                } else if normalized.ends_with("/chat/completions")
                    || normalized.ends_with("/responses")
                {
                    normalized.to_string()
                } else if node
                    .and_then(|n| n.api_type.as_deref())
                    .map(|t| t == "responses")
                    .unwrap_or(false)
                {
                    format!("{}/responses", normalized)
                } else {
                    format!("{}/chat/completions", normalized)
                }
            }
            EndpointKind::Embeddings => derive_media_url(normalized, "/embeddings"),
            EndpointKind::Images => derive_media_url(normalized, "/images/generations"),
            EndpointKind::Speech => derive_media_url(normalized, "/audio/speech"),
            EndpointKind::Transcriptions => derive_media_url(normalized, "/audio/transcriptions"),
            EndpointKind::Videos => derive_media_url(normalized, "/videos/generations"),
            EndpointKind::Search => derive_media_url(normalized, "/search"),
            EndpointKind::SystemOne => derive_media_url(normalized, "/systemone"),
        };
        return vec![url];
    }

    let Some(prov) = provider else {
        return Vec::new();
    };

    match kind {
        EndpointKind::Embeddings => {
            if let Some(ref u) = prov.embedding_base_url {
                return vec![u.clone()];
            }
            if !prov.base_url.is_empty() {
                return vec![derive_media_url(&prov.base_url, "/embeddings")];
            }
            return Vec::new();
        }
        EndpointKind::Images => {
            if let Some(ref u) = prov.image_base_url {
                return vec![u.clone()];
            }
            if !prov.base_url.is_empty() {
                return vec![derive_media_url(&prov.base_url, "/images/generations")];
            }
            return Vec::new();
        }
        EndpointKind::Speech => {
            if let Some(ref u) = prov.tts_base_url {
                return vec![u.clone()];
            }
            if !prov.base_url.is_empty() {
                return vec![derive_media_url(&prov.base_url, "/audio/speech")];
            }
            return Vec::new();
        }
        EndpointKind::Transcriptions => {
            if let Some(ref u) = prov.stt_base_url {
                return vec![u.clone()];
            }
            if !prov.base_url.is_empty() {
                return vec![derive_media_url(&prov.base_url, "/audio/transcriptions")];
            }
            return Vec::new();
        }
        EndpointKind::Videos => {
            if !prov.base_url.is_empty() {
                return vec![derive_media_url(&prov.base_url, "/videos/generations")];
            }
            return Vec::new();
        }
        EndpointKind::Search => {
            if !prov.base_url.is_empty() {
                return vec![prov.base_url.clone()];
            }
            return Vec::new();
        }
        EndpointKind::SystemOne => {
            if !prov.base_url.is_empty() {
                return vec![derive_media_url(&prov.base_url, "/systemone")];
            }
            return Vec::new();
        }
        EndpointKind::Chat => {}
    }

    let raw_urls = if !prov.base_urls.is_empty() {
        prov.base_urls.clone()
    } else if !prov.base_url.is_empty() {
        vec![prov.base_url.clone()]
    } else {
        Vec::new()
    };

    raw_urls
        .into_iter()
        .map(|u| {
            let mut url = u;
            if prov.id == "ollama-local" && url.is_empty() {
                url = "http://127.0.0.1:11434/api/chat".to_string();
            }
            if prov.format == "gemini" {
                let base = url.trim_end_matches('/');
                let action = if stream {
                    "streamGenerateContent?alt=sse"
                } else {
                    "generateContent"
                };
                if base.ends_with("/models") {
                    return format!("{}/{}:{}", base, model, action);
                }
                if !base.contains(":generateContent") && !base.contains(":streamGenerateContent") {
                    return format!("{}/models/{}:{}", base, model, action);
                }
            }
            if url.contains("{model}") {
                url = url.replace("{model}", model);
            }
            if let Some(resource) = conn.specific_str("resource") {
                url = url.replace("{resource}", resource);
            }
            if let Some(region) = conn.specific_str("region") {
                url = url.replace("{region}", region);
            }
            url
        })
        .collect()
}

pub fn build_upstream_headers(
    provider: Option<&ProviderInfo>,
    conn: &ProviderConnection,
    target_format: WireFormat,
    stream: bool,
) -> HeaderMap {
    if conn.provider.eq_ignore_ascii_case("cursor") {
        if let Some(secret) = conn.credential_secret() {
            let mut headers = CursorChecksumGenerator::build_cursor_headers(
                secret,
                conn.specific_str("machineId"),
                true,
            );
            headers.insert(
                reqwest::header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            for (k, v) in conn.custom_headers() {
                if let (Ok(hn), Ok(hv)) = (
                    HeaderName::from_bytes(k.as_bytes()),
                    HeaderValue::from_str(&v),
                ) {
                    headers.insert(hn, hv);
                }
            }
            return headers;
        }
    }

    let mut map = HeaderMap::new();
    map.insert(
        reqwest::header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );

    if let Some(prov) = provider {
        for (k, v) in &prov.headers {
            if let (Ok(hn), Ok(hv)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                map.insert(hn, hv);
            }
        }
    }

    for (k, v) in conn.custom_headers() {
        if let (Ok(hn), Ok(hv)) = (
            HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(&v),
        ) {
            map.insert(hn, hv);
        }
    }

    let is_anthropic = target_format == WireFormat::AnthropicMessages
        || conn.provider.starts_with("anthropic-compatible-");
    let is_gemini = target_format == WireFormat::Gemini;
    let is_azure = conn.provider == "azure" || conn.provider == "azure-openai";

    if is_anthropic {
        if let Some(key) = conn.api_key.as_deref().filter(|s| !s.is_empty()) {
            let compat = ClaudeCompat::build_anthropic_headers(key);
            for (k, v) in &compat {
                if k != reqwest::header::AUTHORIZATION {
                    map.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            if let Ok(hv) = HeaderValue::from_str(key) {
                map.insert(HeaderName::from_static("x-api-key"), hv);
            }
        } else if let Some(tok) = conn.access_token.as_deref().filter(|s| !s.is_empty()) {
            if let Ok(hv) = HeaderValue::from_str(&format!("Bearer {}", tok)) {
                map.insert(reqwest::header::AUTHORIZATION, hv);
            }
        }
        if !map.contains_key("anthropic-version") {
            map.insert(
                HeaderName::from_static("anthropic-version"),
                HeaderValue::from_static("2023-06-01"),
            );
        }
    } else if is_gemini {
        if let Some(tok) = conn.access_token.as_deref().filter(|s| !s.is_empty()) {
            if let Ok(hv) = HeaderValue::from_str(&format!("Bearer {}", tok)) {
                map.insert(reqwest::header::AUTHORIZATION, hv);
            }
        } else if let Some(key) = conn.api_key.as_deref().filter(|s| !s.is_empty()) {
            if let Ok(hv) = HeaderValue::from_str(key) {
                map.insert(HeaderName::from_static("x-goog-api-key"), hv);
            }
        }
    } else if is_azure {
        if let Some(secret) = conn.credential_secret() {
            if let Ok(hv) = HeaderValue::from_str(secret) {
                map.insert(HeaderName::from_static("api-key"), hv);
            }
        }
    } else if let Some(secret) = conn.credential_secret() {
        if let Ok(hv) = HeaderValue::from_str(&format!("Bearer {}", secret)) {
            map.insert(reqwest::header::AUTHORIZATION, hv);
        }
    }

    if stream {
        map.insert(
            reqwest::header::ACCEPT,
            HeaderValue::from_static("text/event-stream"),
        );
    }

    map
}

fn extract_aws_credentials(conn: &ProviderConnection) -> Option<AwsCredentials> {
    let ak = conn
        .specific_str("accessKeyId")
        .or_else(|| conn.specific_str("awsAccessKeyId"))
        .map(str::to_owned);
    let sk = conn
        .specific_str("secretAccessKey")
        .or_else(|| conn.specific_str("awsSecretAccessKey"))
        .map(str::to_owned);
    let st = conn
        .specific_str("sessionToken")
        .or_else(|| conn.specific_str("awsSessionToken"))
        .map(str::to_owned);
    if let (Some(access_key_id), Some(secret_access_key)) = (ak, sk) {
        return Some(AwsCredentials {
            access_key_id,
            secret_access_key,
            session_token: st,
        });
    }
    if let Some(raw) = conn.credential_secret() {
        if let Some((a, s)) = raw.split_once(':') {
            if !a.trim().is_empty() && !s.trim().is_empty() {
                return Some(AwsCredentials {
                    access_key_id: a.trim().to_string(),
                    secret_access_key: s.trim().to_string(),
                    session_token: st,
                });
            }
        }
    }
    if let (Ok(a), Ok(s)) = (
        std::env::var("AWS_ACCESS_KEY_ID"),
        std::env::var("AWS_SECRET_ACCESS_KEY"),
    ) {
        if !a.trim().is_empty() && !s.trim().is_empty() {
            return Some(AwsCredentials {
                access_key_id: a,
                secret_access_key: s,
                session_token: std::env::var("AWS_SESSION_TOKEN").ok(),
            });
        }
    }
    None
}

fn format_amz_timestamps(epoch: u64) -> (String, String) {
    let date_key = crate::store::epoch_secs_to_date_key(epoch).replace('-', "");
    let rem = epoch % 86400;
    let h = rem / 3600;
    let m = (rem % 3600) / 60;
    let s = rem % 60;
    let amz_date = format!("{}T{:02}{:02}{:02}Z", date_key, h, m, s);
    (date_key, amz_date)
}

fn sign_bedrock_headers(
    headers: &mut HeaderMap,
    conn: &ProviderConnection,
    url_str: &str,
    body_bytes: &[u8],
) {
    let Some(creds) = extract_aws_credentials(conn) else {
        return;
    };
    let Ok(parsed) = url::Url::parse(url_str) else {
        return;
    };
    let host = parsed
        .host_str()
        .unwrap_or("bedrock-runtime.us-east-1.amazonaws.com");
    let canonical_uri = parsed.path();
    let canonical_query = parsed.query().unwrap_or("");
    let region = conn
        .specific_str("region")
        .or_else(|| conn.specific_str("awsRegion"))
        .unwrap_or("us-east-1");
    let service = "bedrock";
    let (date_stamp, amz_date) = format_amz_timestamps(now_secs());
    let payload_hash = AwsSigv4Signer::sha256_hex(body_bytes);

    let canonical_headers = format!(
        "host:{}\nx-amz-content-sha256:{}\nx-amz-date:{}\n",
        host, payload_hash, amz_date
    );
    let signed_headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical_request = format!(
        "POST\n{}\n{}\n{}\n{}\n{}",
        canonical_uri, canonical_query, canonical_headers, signed_headers, payload_hash
    );
    let scope = format!("{}/{}/{}/aws4_request", date_stamp, region, service);
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{}\n{}\n{}",
        amz_date,
        scope,
        AwsSigv4Signer::sha256_hex(canonical_request.as_bytes())
    );
    let signing_key =
        AwsSigv4Signer::derive_signing_key(&creds.secret_access_key, &date_stamp, region, service);
    let signature = AwsSigv4Signer::calculate_signature(&signing_key, &string_to_sign);
    let auth_header = AwsSigv4Signer::build_authorization_header(
        &creds.access_key_id,
        &date_stamp,
        region,
        service,
        signed_headers,
        &signature,
    );

    if let Ok(v) = HeaderValue::from_str(&amz_date) {
        headers.insert(HeaderName::from_static("x-amz-date"), v);
    }
    if let Ok(v) = HeaderValue::from_str(&payload_hash) {
        headers.insert(HeaderName::from_static("x-amz-content-sha256"), v);
    }
    if let Ok(v) = HeaderValue::from_str(&auth_header) {
        headers.insert(reqwest::header::AUTHORIZATION, v);
    }
    if let Some(st) = creds.session_token {
        if let Ok(v) = HeaderValue::from_str(&st) {
            headers.insert(HeaderName::from_static("x-amz-security-token"), v);
        }
    }
}

fn parse_retry_after(headers: &HeaderMap) -> u64 {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(30)
}

fn refresh_lock_for_connection(conn_id: &str) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: std::sync::OnceLock<
        std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    > = std::sync::OnceLock::new();
    let map = LOCKS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap();
    Arc::clone(
        guard
            .entry(conn_id.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
    )
}

async fn try_refresh_oauth(
    state: &AppState,
    provider: &ProviderInfo,
    conn: &ProviderConnection,
) -> Option<ProviderConnection> {
    let conn_lock = refresh_lock_for_connection(&conn.id);
    let _guard = conn_lock.lock().await;

    if let Some(latest) = state.store.get_connection_by_id(&conn.id) {
        if !latest.is_active {
            return None;
        }
        if latest.access_token != conn.access_token && latest.access_token.is_some() {
            return Some(latest);
        }
    }

    let refresh_token = conn.refresh_token.as_deref()?;
    if provider.id.eq_ignore_ascii_case("kiro") {
        let resp = state
            .http
            .post("https://prod.us-east-1.auth.desktop.kiro.dev/refreshToken")
            .json(&json!({ "refreshToken": refresh_token }))
            .send()
            .await
            .ok()?;
        let status = resp.status().as_u16();
        if !resp.status().is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            if crate::oauth::is_unrecoverable_refresh_error(status, &err_body) {
                state.store.deactivate_connection(
                    &conn.id,
                    &format!("OAuth refresh failed ({}): {}", status, err_body),
                );
            }
            return None;
        }
        let val: Value = resp.json().await.ok()?;
        let new_token = val.get("accessToken")?.as_str()?.to_string();
        let new_refresh = val
            .get("refreshToken")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        return state
            .store
            .update_connection_tokens(&conn.id, new_token, new_refresh, None);
    }

    let csec_owned = executors::oauth_secret_for_provider(&provider.id, Some(provider));
    let profile = crate::oauth::build_refresh_profile(
        &provider.id,
        refresh_token,
        provider.oauth_client_id.as_deref(),
        csec_owned.as_deref(),
        provider.oauth_token_url.as_deref(),
    );
    if profile.url.is_empty() {
        return None;
    }

    let mut req = state
        .http
        .post(&profile.url)
        .header("Accept", "application/json");
    for (k, v) in &profile.headers {
        req = req.header(k.as_str(), v.as_str());
    }
    let req = if profile.is_json {
        req.header("Content-Type", "application/json")
            .json(&profile.body_json.unwrap_or_else(|| json!({})))
    } else {
        req.form(&profile.body_form)
    };

    let resp = req.send().await.ok()?;
    let status = resp.status().as_u16();
    if !resp.status().is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        if crate::oauth::is_unrecoverable_refresh_error(status, &err_body) {
            state.store.deactivate_connection(
                &conn.id,
                &format!("OAuth refresh failed ({}): {}", status, err_body),
            );
        }
        return None;
    }
    let val: Value = resp.json().await.ok()?;
    let tokens = crate::oauth::parse_token_response_value(&provider.id, &val).ok()?;
    let expires_at = tokens.expires_in.map(|secs| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        (now + secs).to_string()
    });
    state.store.update_connection_tokens(
        &conn.id,
        tokens.access_token,
        tokens.refresh_token,
        expires_at,
    )
}

fn extract_usage_tokens(val: &Value) -> (u64, u64, u64) {
    let inner = val.get("response").unwrap_or(val);
    if let Some(usage) = inner.get("usage").or_else(|| val.get("usage")) {
        let p = usage
            .get("prompt_tokens")
            .or_else(|| usage.get("input_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let c = usage
            .get("completion_tokens")
            .or_else(|| usage.get("output_tokens"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let cached = usage
            .get("cached_tokens")
            .or_else(|| usage.get("cache_read_input_tokens"))
            .or_else(|| {
                usage
                    .get("prompt_tokens_details")
                    .and_then(|d| d.get("cached_tokens"))
            })
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        return (p, c, cached);
    }
    if let Some(usage) = inner
        .get("usageMetadata")
        .or_else(|| val.get("usageMetadata"))
    {
        let p = usage
            .get("promptTokenCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let c = usage
            .get("candidatesTokenCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let cached = usage
            .get("cachedContentTokenCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        return (p, c, cached);
    }
    (0, 0, 0)
}

fn synthetic_anonymous_connection(provider_id: &str) -> ProviderConnection {
    ProviderConnection {
        id: format!("anon-{}", provider_id),
        provider: provider_id.to_string(),
        auth_type: "none".to_string(),
        name: Some("Local".to_string()),
        email: None,
        api_key: None,
        access_token: None,
        refresh_token: None,
        expires_at: None,
        priority: 0,
        is_active: true,
        provider_specific_data: None,
        test_status: None,
        last_error: None,
        rate_limited_until: None,
        created_at: None,
        updated_at: None,
        extra: HashMap::new(),
    }
}

fn request_contains_vision(body: &Value) -> bool {
    if let Some(msgs) = body.get("messages").and_then(|v| v.as_array()) {
        for m in msgs {
            if let Some(parts) = m.get("content").and_then(|c| c.as_array()) {
                for p in parts {
                    if let Some(t) = p.get("type").and_then(|v| v.as_str()) {
                        if t == "image_url" || t == "image" || t == "input_image" {
                            return true;
                        }
                    }
                    if p.get("image_url").is_some() || p.get("inlineData").is_some() {
                        return true;
                    }
                }
            }
        }
    }
    if let Some(contents) = body.get("contents").and_then(|v| v.as_array()) {
        for c in contents {
            if let Some(parts) = c.get("parts").and_then(|v| v.as_array()) {
                for p in parts {
                    if p.get("inlineData").is_some() || p.get("inline_data").is_some() {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn request_contains_audio(body: &Value) -> bool {
    if let Some(msgs) = body.get("messages").and_then(|v| v.as_array()) {
        for m in msgs {
            if let Some(parts) = m.get("content").and_then(|c| c.as_array()) {
                for p in parts {
                    if let Some(t) = p.get("type").and_then(|v| v.as_str()) {
                        if t == "input_audio" || t == "audio" {
                            return true;
                        }
                    }
                    if p.get("input_audio").is_some() {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn target_supports_vision(registry: &ProviderRegistry, target: &ResolvedTarget) -> bool {
    if let Some(prov) = registry.get(&target.provider_id) {
        if let Some(entry) = prov
            .models
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&target.model))
        {
            return entry.vision;
        }
    }
    let lower = target.model.to_lowercase();
    lower.contains("gpt-4o")
        || lower.contains("gpt-5")
        || lower.contains("claude")
        || lower.contains("gemini")
        || lower.contains("vision")
}

fn apply_request_middleware(body: &mut Value, settings: &RouterSettings, rtk_stats: &RtkStats) {
    if let Some(tools_arr) = body.get("tools").and_then(|v| v.as_array()).cloned() {
        let (deduped, _stripped) = ToolDeduper::dedupe_tools(&tools_arr);
        body["tools"] = Value::Array(deduped);
    }

    apply_token_saver_with_stats(body, settings, Some(rtk_stats));

    if settings.identity_sanitizer_enabled {
        DardcorIdentitySanitizer::inject_identity_mandate(body);
    }
}

fn is_web_cookie_provider(provider_id: &str, conn: &ProviderConnection) -> bool {
    matches!(
        provider_id.to_lowercase().as_str(),
        "chatgpt-web" | "deepseek-web" | "gemini-web" | "grok-web"
    ) || conn.auth_type.eq_ignore_ascii_case("cookie")
}

fn extract_last_user_prompt(body: &Value) -> String {
    if let Some(msgs) = body.get("messages").and_then(|v| v.as_array()) {
        for m in msgs.iter().rev() {
            if m.get("role").and_then(|v| v.as_str()) == Some("user") {
                if let Some(s) = m.get("content").and_then(|v| v.as_str()) {
                    return s.to_string();
                }
                if let Some(parts) = m.get("content").and_then(|v| v.as_array()) {
                    let joined: Vec<&str> = parts
                        .iter()
                        .filter_map(|p| p.get("text").and_then(|v| v.as_str()))
                        .collect();
                    if !joined.is_empty() {
                        return joined.join("\n");
                    }
                }
            }
        }
    }
    body.get("prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

async fn execute_web_cookie_connection(
    state: &Arc<AppState>,
    target: &ResolvedTarget,
    conn: &ProviderConnection,
    incoming_format: WireFormat,
    raw_body: &Value,
    stream: bool,
) -> Result<Response, (StatusCode, String, bool)> {
    let _in_flight = state.track_in_flight(&target.provider_id);
    let started = Instant::now();
    let provider_lower = target.provider_id.to_lowercase();
    let secret = conn.credential_secret().unwrap_or("");
    let cookie_val = conn
        .specific_str("cookie")
        .or_else(|| conn.specific_str("sessionCookie"))
        .unwrap_or(secret);

    if state.web_cookies.get_session(&provider_lower).is_none() && !cookie_val.is_empty() {
        state.web_cookies.set_session(WebSessionConfig {
            provider: provider_lower.clone(),
            session_cookie: cookie_val.to_string(),
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36".to_string(),
            access_token: conn.access_token.clone(),
        });
    }

    let prompt = extract_last_user_prompt(raw_body);
    let custom_url = conn.custom_base_url();

    let (url, headers, req_json, raw_form_body): (
        String,
        HeaderMap,
        Option<Value>,
        Option<String>,
    ) = match provider_lower.as_str() {
        "chatgpt-web" => {
            let u = custom_url.unwrap_or(CHATGPT_CONVERSATION_URL).to_string();
            let h = ChatGptWebClient::build_headers(secret);
            let payload = ChatGptWebClient::build_payload(
                &target.model,
                &prompt,
                &Uuid::new_v4().to_string(),
            );
            (
                u,
                h,
                Some(serde_json::to_value(payload).unwrap_or_default()),
                None,
            )
        }
        "deepseek-web" => {
            let u = custom_url.unwrap_or(DEEPSEEK_COMPLETION_URL).to_string();
            let h = DeepSeekWebClient::build_headers(secret);
            let thinking = target.model.to_lowercase().contains("reasoner")
                || target.model.to_lowercase().contains("r1");
            let payload = DeepSeekWebClient::build_payload(
                &Uuid::new_v4().to_string(),
                None,
                &prompt,
                thinking,
                false,
            );
            (
                u,
                h,
                Some(serde_json::to_value(payload).unwrap_or_default()),
                None,
            )
        }
        "gemini-web" => {
            let u = custom_url.unwrap_or(GEMINI_CHAT_API).to_string();
            let snlm0e = conn
                .specific_str("snlm0e")
                .or_else(|| conn.specific_str("snlm0eToken"))
                .unwrap_or("");
            let sess = GeminiWebSession {
                secure_1psid: cookie_val.to_string(),
                snlm0e_token: snlm0e.to_string(),
            };
            let h = GeminiWebClient::build_headers(&sess);
            let form = GeminiWebClient::build_envelope(&prompt, &sess.snlm0e_token);
            (u, h, None, Some(form))
        }
        "grok-web" => {
            let u = custom_url.unwrap_or(GROK_CHAT_API).to_string();
            let h = GrokWebClient::build_headers(cookie_val);
            let payload = GrokWebClient::build_payload(&target.model, &prompt);
            (
                u,
                h,
                Some(serde_json::to_value(payload).unwrap_or_default()),
                None,
            )
        }
        _ => {
            let u = custom_url.unwrap_or("").to_string();
            if u.is_empty() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Web cookie provider '{}' requires a baseUrl",
                        target.provider_id
                    ),
                    false,
                ));
            }
            let h = state
                .web_cookies
                .build_headers(&provider_lower)
                .unwrap_or_default();
            (u, h, Some(raw_body.clone()), None)
        }
    };

    let client = build_http_client_for_connection(state, conn, &url, 300);
    let send_res = if let Some(form) = raw_form_body {
        client.post(&url).headers(headers).body(form).send().await
    } else if let Some(ref body_val) = req_json {
        client
            .post(&url)
            .headers(headers)
            .json(body_val)
            .send()
            .await
    } else {
        client.post(&url).headers(headers).send().await
    };

    let resp = send_res.map_err(|e| {
        state
            .store
            .mark_account_unavailable(&conn.id, 20, &e.to_string());
        (
            StatusCode::BAD_GATEWAY,
            format!("Web cookie provider network error: {}", e),
            true,
        )
    })?;

    let status_code = resp.status();
    let status_axum = StatusCode::from_u16(status_code.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let raw_text = resp.text().await.unwrap_or_default();
    if !status_code.is_success() {
        return Err((
            status_axum,
            raw_text,
            status_code.as_u16() == 429 || status_code.is_server_error(),
        ));
    }

    let extracted_text = match provider_lower.as_str() {
        "chatgpt-web" => {
            let mut last = String::new();
            for line in raw_text.lines() {
                if let Some(chunk) = ChatGptWebClient::parse_sse_event(line) {
                    last = chunk;
                }
            }
            if last.is_empty() {
                raw_text.clone()
            } else {
                last
            }
        }
        "deepseek-web" => {
            let mut acc = String::new();
            for line in raw_text.lines() {
                if let Some(chunk) = DeepSeekWebClient::parse_sse_line(line) {
                    acc.push_str(&chunk.content);
                }
            }
            if acc.is_empty() {
                raw_text.clone()
            } else {
                acc
            }
        }
        "gemini-web" => {
            GeminiWebClient::parse_batse_response(&raw_text).unwrap_or(raw_text.clone())
        }
        "grok-web" => {
            let mut acc = String::new();
            for line in raw_text.lines() {
                if let Some(tok) = GrokWebClient::parse_ndjson_line(line) {
                    acc.push_str(&tok);
                }
            }
            if acc.is_empty() {
                raw_text.clone()
            } else {
                acc
            }
        }
        _ => raw_text.clone(),
    };

    let prompt_tokens = crate::tokenizer::TokenCounter::count_text(&target.model, &prompt) as u64;
    let completion_tokens =
        crate::tokenizer::TokenCounter::count_text(&target.model, &extracted_text) as u64;
    let duration_ms = started.elapsed().as_millis() as u64;

    state.store.clear_account_error(&conn.id);
    state.store.record_usage(UsageEntry {
        timestamp: now_secs(),
        provider: target.provider_id.clone(),
        model: target.model.clone(),
        connection_id: Some(conn.id.clone()),
        prompt_tokens,
        completion_tokens,
        total_tokens: prompt_tokens + completion_tokens,
        status: 200,
        duration_ms,
        cached_tokens: 0,
    });

    let mut oa_resp = json!({
        "id": format!("chatcmpl-web-{}", Uuid::new_v4().simple()),
        "object": "chat.completion",
        "created": now_secs(),
        "model": target.model,
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": extracted_text },
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": prompt_tokens,
            "completion_tokens": completion_tokens,
            "total_tokens": prompt_tokens + completion_tokens
        }
    });
    if state.store.get_settings().identity_sanitizer_enabled {
        DardcorIdentitySanitizer::sanitize_chunk(&mut oa_resp);
    }

    if stream {
        let content_out = oa_resp["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let sse_body = format!(
            "data: {}\n\ndata: [DONE]\n\n",
            json!({
                "id": oa_resp["id"],
                "object": "chat.completion.chunk",
                "created": now_secs(),
                "model": target.model,
                "choices": [{
                    "index": 0,
                    "delta": { "role": "assistant", "content": content_out },
                    "finish_reason": "stop"
                }],
                "usage": oa_resp["usage"]
            })
        );
        return Ok(Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(sse_body))
            .unwrap());
    }

    let final_json = ProtocolTranslator::translate_response(
        WireFormat::OpenAiChat,
        incoming_format,
        &oa_resp,
        &target.model,
    );
    Ok(Json(final_json).into_response())
}

pub async fn dispatch_llm(
    state: Arc<AppState>,
    incoming_format: WireFormat,
    raw_body: Value,
    model_str: &str,
    stream: bool,
) -> Response {
    dispatch_llm_with_headers(state, None, incoming_format, raw_body, model_str, stream).await
}

pub async fn dispatch_llm_with_headers(
    state: Arc<AppState>,
    incoming_headers: Option<&AxumHeaderMap>,
    incoming_format: WireFormat,
    raw_body: Value,
    model_str: &str,
    stream: bool,
) -> Response {
    if let Some(hdrs) = incoming_headers {
        let mut reqwest_hdrs = HeaderMap::new();
        for (k, v) in hdrs.iter() {
            if let (Ok(hn), Ok(hv)) = (
                HeaderName::from_bytes(k.as_str().as_bytes()),
                HeaderValue::from_bytes(v.as_bytes()),
            ) {
                reqwest_hdrs.insert(hn, hv);
            }
        }
        let detected = ClientDetector::detect_client(&reqwest_hdrs);
        if detected.client != ClientType::Unknown {
            state.store.push_log(
                "INFO",
                format!(
                    "Detected client {:?} ({}) for model '{}'",
                    detected.client,
                    detected.client_version.as_deref().unwrap_or("unknown"),
                    model_str
                ),
            );
        }
    }

    let settings = state.store.get_settings();
    let mut prepared_body = raw_body.clone();
    apply_request_middleware(&mut prepared_body, &settings, &state.rtk_stats);
    let _ = apply_headroom_compression(
        &state.http,
        &mut prepared_body,
        &settings,
        Some(&state.rtk_stats),
    )
    .await;

    let mut plan = resolve_combo_plan(&state.store, state.registry, model_str);

    if !plan.targets.is_empty() {
        let needs_vision = settings.vision_adapter_enabled
            && !settings.vision_fallback_models.is_empty()
            && request_contains_vision(&raw_body)
            && !target_supports_vision(state.registry, &plan.targets[0]);

        if needs_vision {
            let mut adapted = Vec::new();
            for fb in &settings.vision_fallback_models {
                adapted.extend(resolve_targets(&state.store, state.registry, fb));
            }
            if !adapted.is_empty() {
                state.store.push_log(
                    "INFO",
                    format!(
                        "Vision adapter rerouted '{}' to '{}/{}'",
                        model_str, adapted[0].provider_id, adapted[0].model
                    ),
                );
                plan.targets = adapted;
                plan.strategy = "fallback".to_string();
            }
        } else if settings.audio_adapter_enabled
            && !settings.audio_fallback_models.is_empty()
            && request_contains_audio(&raw_body)
        {
            let mut adapted = Vec::new();
            for fb in &settings.audio_fallback_models {
                adapted.extend(resolve_targets(&state.store, state.registry, fb));
            }
            if !adapted.is_empty() {
                state.store.push_log(
                    "INFO",
                    format!(
                        "Audio adapter rerouted '{}' to '{}/{}'",
                        model_str, adapted[0].provider_id, adapted[0].model
                    ),
                );
                plan.targets = adapted;
                plan.strategy = "fallback".to_string();
            }
        }
    }

    if plan.targets.is_empty() {
        return error_response(
            StatusCode::BAD_REQUEST,
            incoming_format,
            "invalid_request_error",
            &format!(
                "Unable to resolve target provider for model '{}'",
                model_str
            ),
        );
    }

    if plan.strategy == "fusion" && plan.targets.len() >= 2 {
        if let Some(resp) = execute_fusion_combo(
            &state,
            &plan.targets,
            plan.judge.as_ref(),
            incoming_format,
            &prepared_body,
            stream,
        )
        .await
        {
            return resp;
        }
    }

    let nodes = state.store.list_nodes();
    let mut last_err_status = StatusCode::SERVICE_UNAVAILABLE;
    let mut last_err_msg = String::new();

    for target in &plan.targets {
        let provider_info = state.registry.get(&target.provider_id);
        let custom_node = target
            .custom_node
            .as_deref()
            .and_then(|nid| nodes.iter().find(|n| n.id == nid));

        let target_format = if let Some(node) = custom_node {
            if node.node_type == "anthropic-compatible" {
                WireFormat::AnthropicMessages
            } else if node.api_type.as_deref() == Some("responses") {
                WireFormat::OpenAiResponses
            } else {
                WireFormat::OpenAiChat
            }
        } else if let Some(prov) = provider_info {
            WireFormat::from_provider_format(&prov.format)
        } else {
            WireFormat::OpenAiChat
        };

        let mut connections = state.store.get_available_connections(&target.provider_id);
        if connections.is_empty() {
            let allow_anon = provider_info.map(|p| p.no_auth).unwrap_or(false)
                || target.provider_id == "ollama-local"
                || custom_node.is_some();
            if allow_anon {
                connections.push(synthetic_anonymous_connection(&target.provider_id));
            } else {
                last_err_status = StatusCode::SERVICE_UNAVAILABLE;
                last_err_msg = format!(
                    "No active credentials configured for provider '{}' (model '{}'). Add a connection via POST /api/providers/connections or ~/.dardcor/provider.",
                    target.provider_id, target.model
                );
                continue;
            }
        }

        for conn in connections {
            if is_web_cookie_provider(&target.provider_id, &conn) {
                match execute_web_cookie_connection(
                    &state,
                    target,
                    &conn,
                    incoming_format,
                    &prepared_body,
                    stream,
                )
                .await
                {
                    Ok(response) => return response,
                    Err((status, msg, retryable)) => {
                        last_err_status = status;
                        last_err_msg = msg;
                        if !retryable && plan.targets.len() == 1 {
                            return error_response(
                                status,
                                incoming_format,
                                "upstream_error",
                                &last_err_msg,
                            );
                        }
                        continue;
                    }
                }
            }

            let res = execute_single_connection(
                &state,
                target,
                provider_info,
                custom_node,
                &conn,
                incoming_format,
                target_format,
                &raw_body,
                &prepared_body,
                stream,
            )
            .await;

            match res {
                Ok(response) => return response,
                Err((status, msg, retryable)) => {
                    last_err_status = status;
                    last_err_msg = msg;
                    if !retryable && plan.targets.len() == 1 {
                        return error_response(
                            status,
                            incoming_format,
                            "upstream_error",
                            &last_err_msg,
                        );
                    }
                }
            }
        }
    }

    error_response(
        last_err_status,
        incoming_format,
        "provider_unavailable",
        if last_err_msg.is_empty() {
            "All configured upstream providers failed"
        } else {
            &last_err_msg
        },
    )
}

async fn execute_fusion_candidate(
    state: Arc<AppState>,
    target: ResolvedTarget,
    prepared_body: Value,
) -> Option<(String, String, Value)> {
    let nodes = state.store.list_nodes();
    let provider_info = state.registry.get(&target.provider_id);
    let custom_node = target
        .custom_node
        .as_deref()
        .and_then(|nid| nodes.iter().find(|n| n.id == nid));
    let target_format = provider_info
        .map(|p| WireFormat::from_provider_format(&p.format))
        .unwrap_or(WireFormat::OpenAiChat);
    let mut connections = state.store.get_available_connections(&target.provider_id);
    if connections.is_empty()
        && (provider_info.map(|p| p.no_auth).unwrap_or(false)
            || target.provider_id == "ollama-local"
            || custom_node.is_some())
    {
        connections.push(synthetic_anonymous_connection(&target.provider_id));
    }
    let conn = connections.into_iter().next()?;
    let urls = build_upstream_urls(
        provider_info,
        &conn,
        custom_node,
        &target.model,
        false,
        EndpointKind::Chat,
    );
    let url = urls.first()?;
    let translated = ProtocolTranslator::translate_request(
        WireFormat::OpenAiChat,
        target_format,
        &prepared_body,
        &target.model,
        false,
    );
    let headers = build_upstream_headers(provider_info, &conn, target_format, false);
    let client = build_http_client_for_connection(&state, &conn, url, 120);
    let resp = client
        .post(url)
        .headers(headers)
        .json(&translated)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let upstream_json: Value = resp.json().await.ok()?;
    let oa_json = ProtocolTranslator::translate_response(
        target_format,
        WireFormat::OpenAiChat,
        &upstream_json,
        &target.model,
    );
    let text = oa_json["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .to_string();
    Some((
        format!("{}/{}", target.provider_id, target.model),
        text,
        oa_json,
    ))
}

async fn execute_fusion_combo(
    state: &Arc<AppState>,
    targets: &[ResolvedTarget],
    judge: Option<&ResolvedTarget>,
    incoming_format: WireFormat,
    prepared_body: &Value,
    stream: bool,
) -> Option<Response> {
    let futs: Vec<_> = targets
        .iter()
        .cloned()
        .map(|t| execute_fusion_candidate(Arc::clone(state), t, prepared_body.clone()))
        .collect();
    let results: Vec<(String, String, Value)> =
        join_all(futs).await.into_iter().flatten().collect();
    if results.is_empty() {
        return None;
    }

    if results.len() == 1 {
        let (_, _, single_oa) = &results[0];
        let model_name = single_oa["model"].as_str().unwrap_or("fusion");
        let final_json = ProtocolTranslator::translate_response(
            WireFormat::OpenAiChat,
            incoming_format,
            single_oa,
            model_name,
        );
        return Some(Json(final_json).into_response());
    }

    let mut synthesis_prompt = String::from(
        "Synthesize the strongest, most accurate unified response from these candidate model outputs:\n\n",
    );
    for (idx, (label, text, _)) in results.iter().enumerate() {
        synthesis_prompt.push_str(&format!(
            "--- Candidate {} ({}) ---\n{}\n\n",
            idx + 1,
            label,
            text
        ));
    }
    let judge_target = judge.cloned().unwrap_or_else(|| targets[0].clone());
    let judge_body = json!({
        "model": judge_target.model,
        "messages": [
            { "role": "system", "content": "You are a synthesis judge. Merge the candidate answers into one concise, accurate final answer." },
            { "role": "user", "content": synthesis_prompt }
        ],
        "stream": stream
    });

    let nodes = state.store.list_nodes();
    let provider_info = state.registry.get(&judge_target.provider_id);
    let custom_node = judge_target
        .custom_node
        .as_deref()
        .and_then(|nid| nodes.iter().find(|n| n.id == nid));
    let target_format = provider_info
        .map(|p| WireFormat::from_provider_format(&p.format))
        .unwrap_or(WireFormat::OpenAiChat);
    let connections = state
        .store
        .get_available_connections(&judge_target.provider_id);
    if let Some(conn) = connections.first() {
        if let Ok(resp) = execute_single_connection(
            state,
            &judge_target,
            provider_info,
            custom_node,
            conn,
            incoming_format,
            target_format,
            prepared_body,
            &judge_body,
            stream,
        )
        .await
        {
            return Some(resp);
        }
    }

    let (_, _, fallback_oa) = &results[0];
    let final_json = ProtocolTranslator::translate_response(
        WireFormat::OpenAiChat,
        incoming_format,
        fallback_oa,
        &judge_target.model,
    );
    Some(Json(final_json).into_response())
}

#[allow(clippy::too_many_arguments)]
async fn execute_single_connection(
    state: &Arc<AppState>,
    target: &ResolvedTarget,
    provider_info: Option<&ProviderInfo>,
    custom_node: Option<&ProviderNode>,
    conn: &ProviderConnection,
    incoming_format: WireFormat,
    target_format: WireFormat,
    client_raw_body: &Value,
    prepared_body: &Value,
    stream: bool,
) -> Result<Response, (StatusCode, String, bool)> {
    let mut in_flight_guard = Some(state.track_in_flight(&target.provider_id));
    let (clean_model, thinking_override) =
        executors::resolve_upstream_model(&target.provider_id, provider_info, &target.model);
    let mut effective_target_fmt =
        executors::effective_target_format(&target.provider_id, &clean_model, target_format);
    if state.is_live_responses_model(&target.provider_id, &clean_model) {
        effective_target_fmt = WireFormat::OpenAiResponses;
    }
    let force_stream = provider_info.map(|p| p.force_stream).unwrap_or(false)
        || executors::is_forced_stream_provider(&target.provider_id);
    let upstream_stream = if force_stream { true } else { stream };

    let default_urls = build_upstream_urls(
        provider_info,
        conn,
        custom_node,
        &clean_model,
        upstream_stream,
        EndpointKind::Chat,
    );

    let settings = state.store.get_settings();
    let mut translated_req = ProtocolTranslator::translate_request(
        incoming_format,
        effective_target_fmt,
        prepared_body,
        &clean_model,
        upstream_stream,
    );

    if effective_target_fmt == WireFormat::AnthropicMessages {
        ClaudeCompat::normalize_thinking_signatures(&mut translated_req);
        if settings.prompt_cache_enabled {
            ClaudeCompat::apply_prompt_cache_breakpoints(&mut translated_req);
        }
    }

    if upstream_stream && effective_target_fmt == WireFormat::OpenAiChat {
        if let Some(obj) = translated_req.as_object_mut() {
            obj.entry("stream_options".to_string())
                .or_insert_with(|| json!({ "include_usage": true }));
        }
    }

    let mut current_conn = conn.clone();
    let mut refreshed = false;

    loop {
        let default_headers = build_upstream_headers(
            provider_info,
            &current_conn,
            effective_target_fmt,
            upstream_stream,
        );
        let prepared = executors::prepare_upstream_request(
            state,
            &target.provider_id,
            provider_info,
            custom_node,
            &current_conn,
            &clean_model,
            thinking_override.as_deref(),
            default_urls.clone(),
            default_headers,
            translated_req.clone(),
            effective_target_fmt,
            upstream_stream,
        )
        .await?;

        if prepared.urls.is_empty() {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "Provider '{}' has no upstream URL configured",
                    target.provider_id
                ),
                false,
            ));
        }

        let mut url_idx = 0usize;
        let req_timeout_secs = settings
            .extra
            .get("requestTimeoutMs")
            .and_then(|v| v.as_u64())
            .map(|ms| (ms / 1000).clamp(5, 600))
            .unwrap_or(300);
        let (started, resp, used_url) = loop {
            let url = &prepared.urls[url_idx];
            let client =
                build_http_client_for_connection(state, &current_conn, url, req_timeout_secs);
            let started = Instant::now();
            let mut headers = prepared.headers.clone();
            let body_bytes = prepared.body_bytes.clone();

            if target.provider_id.eq_ignore_ascii_case("bedrock")
                || target.provider_id.eq_ignore_ascii_case("bedrock-xai")
            {
                sign_bedrock_headers(&mut headers, &current_conn, url, &body_bytes);
            }

            let relay_port = if target.provider_id.eq_ignore_ascii_case("opencode")
                && !settings.outbound_proxy_enabled
                && current_conn.proxy_pool_id().is_none()
            {
                ensure_opencode_bun_bridge()
            } else {
                None
            };
            let dispatch_url =
                prepare_opencode_relay_target(&target.provider_id, url, &mut headers, relay_port);

            let send_res = client
                .post(&dispatch_url)
                .headers(headers)
                .body(body_bytes)
                .send()
                .await;

            match send_res {
                Ok(r) => {
                    let st = r.status().as_u16();
                    if (st == 401 || st == 403 || st == 404 || st == 429)
                        && url_idx + 1 < prepared.urls.len()
                    {
                        url_idx += 1;
                        continue;
                    }
                    break (started, r, url.clone());
                }
                Err(e) => {
                    if relay_port.is_some() {
                        reset_opencode_bun_bridge();
                    }
                    if url_idx + 1 < prepared.urls.len() {
                        url_idx += 1;
                        continue;
                    }
                    state
                        .store
                        .mark_account_unavailable(&current_conn.id, 15, &e.to_string());
                    return Err((
                        StatusCode::BAD_GATEWAY,
                        format!("Upstream network error: {}", e),
                        true,
                    ));
                }
            }
        };

        let status_code = resp.status();
        let status_axum =
            StatusCode::from_u16(status_code.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);

        if status_code.as_u16() == 401 && !refreshed {
            if let Some(prov) = provider_info {
                if let Some(updated) = try_refresh_oauth(state, prov, &current_conn).await {
                    current_conn = updated;
                    refreshed = true;
                    continue;
                }
            }
        }

        if status_code.as_u16() == 429 || status_code.is_server_error() {
            let retry_after = parse_retry_after(resp.headers());
            let err_body = resp.text().await.unwrap_or_default();
            state
                .store
                .mark_account_unavailable(&current_conn.id, retry_after, &err_body);
            return Err((status_axum, err_body, true));
        }

        if !status_code.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            return Err((
                status_axum,
                format!("{} (upstream: {})", err_body, used_url),
                false,
            ));
        }

        state.store.clear_account_error(&current_conn.id);

        if upstream_stream && !stream {
            let raw_bytes = resp.bytes().await.map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    format!("Failed to read forced SSE stream: {}", e),
                    false,
                )
            })?;
            let mut dec = executors::EventStreamDecoderState::new();
            let decoded_chunks = dec.feed_and_decode(&raw_bytes, &prepared.decoder);
            let combined = decoded_chunks.concat();
            let oa_json = crate::translator::sse_to_openai_chat_json(&combined, &target.model);
            let duration_ms = started.elapsed().as_millis() as u64;
            let (prompt_tokens, completion_tokens, cached_tokens) = extract_usage_tokens(&oa_json);
            state.store.record_usage(UsageEntry {
                timestamp: now_secs(),
                provider: target.provider_id.clone(),
                model: target.model.clone(),
                connection_id: Some(current_conn.id.clone()),
                prompt_tokens,
                completion_tokens,
                total_tokens: prompt_tokens + completion_tokens,
                status: 200,
                duration_ms,
                cached_tokens,
            });
            let mut final_json = ProtocolTranslator::translate_response(
                WireFormat::OpenAiChat,
                incoming_format,
                &oa_json,
                &target.model,
            );
            if settings.identity_sanitizer_enabled {
                DardcorIdentitySanitizer::sanitize_chunk(&mut final_json);
            }
            if settings.enable_observability {
                state.store.record_request_detail(RequestDetailRecord {
                    id: Uuid::new_v4().to_string(),
                    timestamp: now_secs(),
                    provider: target.provider_id.clone(),
                    model: target.model.clone(),
                    status: 200,
                    latency_ms: duration_ms,
                    prompt_tokens,
                    completion_tokens,
                    cached_tokens,
                    client_request: client_raw_body.clone(),
                    provider_request: prepared.body_for_log,
                    provider_response: oa_json,
                    client_response: final_json.clone(),
                });
            }
            return Ok(Json(final_json).into_response());
        }

        if upstream_stream {
            let state_clone = Arc::clone(state);
            let prov_id = target.provider_id.clone();
            let model_name = target.model.clone();
            let conn_id = current_conn.id.clone();
            let enable_obs = settings.enable_observability;
            let client_req_snap = client_raw_body.clone();
            let prov_req_snap = prepared.body_for_log;
            let decoder_kind = prepared.decoder.clone();

            if incoming_format == prepared.target_format {
                let mut upstream_stream_rx = resp.bytes_stream();
                let stream_guard = in_flight_guard.take();
                let tapped_stream = stream! {
                    let _stream_guard = stream_guard;
                    let mut tap = SseUsageTap::new();
                    let mut dec = executors::EventStreamDecoderState::new();
                    while let Some(chunk_res) = upstream_stream_rx.next().await {
                        match chunk_res {
                            Ok(bytes) => {
                                for out_bytes in dec.feed_and_decode(&bytes, &decoder_kind) {
                                    tap.feed_bytes(&out_bytes);
                                    yield Ok::<_, std::io::Error>(axum::body::Bytes::from(out_bytes));
                                }
                            }
                            Err(e) => {
                                yield Err(std::io::Error::other(e));
                                break;
                            }
                        }
                    }
                    let total_ms = started.elapsed().as_millis() as u64;
                    state_clone.store.record_usage(UsageEntry {
                        timestamp: now_secs(),
                        provider: prov_id.clone(),
                        model: model_name.clone(),
                        connection_id: Some(conn_id.clone()),
                        prompt_tokens: tap.prompt_tokens,
                        completion_tokens: tap.completion_tokens,
                        total_tokens: tap.prompt_tokens + tap.completion_tokens,
                        status: 200,
                        duration_ms: total_ms,
                        cached_tokens: tap.cached_tokens,
                    });
                    if enable_obs {
                        state_clone.store.record_request_detail(RequestDetailRecord {
                            id: Uuid::new_v4().to_string(),
                            timestamp: now_secs(),
                            provider: prov_id,
                            model: model_name,
                            status: 200,
                            latency_ms: total_ms,
                            prompt_tokens: tap.prompt_tokens,
                            completion_tokens: tap.completion_tokens,
                            cached_tokens: tap.cached_tokens,
                            client_request: client_req_snap,
                            provider_request: prov_req_snap,
                            provider_response: json!({ "stream": true, "preview": tap.preview_text }),
                            client_response: json!({ "stream": true, "preview": tap.preview_text }),
                        });
                    }
                };
                return Ok(Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "text/event-stream")
                    .header(header::CACHE_CONTROL, "no-cache")
                    .header(header::CONNECTION, "keep-alive")
                    .body(Body::from_stream(tapped_stream))
                    .unwrap());
            }

            let mut translator =
                SseStreamTranslator::new(prepared.target_format, incoming_format, &target.model);
            let mut upstream_stream_rx = resp.bytes_stream();
            let stream_guard = in_flight_guard.take();
            let translated_stream = stream! {
                let _stream_guard = stream_guard;
                let mut dec = executors::EventStreamDecoderState::new();
                while let Some(chunk_res) = upstream_stream_rx.next().await {
                    match chunk_res {
                        Ok(bytes) => {
                            for out_bytes in dec.feed_and_decode(&bytes, &decoder_kind) {
                                for event in translator.feed(&out_bytes) {
                                    yield Ok::<_, std::io::Error>(event);
                                }
                            }
                        }
                        Err(e) => {
                            yield Err(std::io::Error::other(e));
                            break;
                        }
                    }
                }
                for tail in translator.finish() {
                    yield Ok::<_, std::io::Error>(tail);
                }
                let (p_tok, c_tok, cache_tok, preview) = translator.usage_snapshot();
                let total_ms = started.elapsed().as_millis() as u64;
                state_clone.store.record_usage(UsageEntry {
                    timestamp: now_secs(),
                    provider: prov_id.clone(),
                    model: model_name.clone(),
                    connection_id: Some(conn_id.clone()),
                    prompt_tokens: p_tok,
                    completion_tokens: c_tok,
                    total_tokens: p_tok + c_tok,
                    status: 200,
                    duration_ms: total_ms,
                    cached_tokens: cache_tok,
                });
                if enable_obs {
                    state_clone.store.record_request_detail(RequestDetailRecord {
                        id: Uuid::new_v4().to_string(),
                        timestamp: now_secs(),
                        provider: prov_id,
                        model: model_name,
                        status: 200,
                        latency_ms: total_ms,
                        prompt_tokens: p_tok,
                        completion_tokens: c_tok,
                        cached_tokens: cache_tok,
                        client_request: client_req_snap,
                        provider_request: prov_req_snap,
                        provider_response: json!({ "stream": true, "preview": preview }),
                        client_response: json!({ "stream": true, "translated": true, "preview": preview }),
                    });
                }
            };

            return Ok(Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/event-stream")
                .header(header::CACHE_CONTROL, "no-cache")
                .header(header::CONNECTION, "keep-alive")
                .body(Body::from_stream(translated_stream))
                .unwrap());
        }

        let upstream_json: Value = resp.json().await.map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                format!("Failed to parse upstream JSON: {}", e),
                false,
            )
        })?;

        let duration_ms = started.elapsed().as_millis() as u64;
        let (prompt_tokens, completion_tokens, cached_tokens) =
            extract_usage_tokens(&upstream_json);
        state.store.record_usage(UsageEntry {
            timestamp: now_secs(),
            provider: target.provider_id.clone(),
            model: target.model.clone(),
            connection_id: Some(current_conn.id.clone()),
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens + completion_tokens,
            status: 200,
            duration_ms,
            cached_tokens,
        });

        let mut final_json = ProtocolTranslator::translate_response(
            prepared.target_format,
            incoming_format,
            &upstream_json,
            &target.model,
        );
        if settings.identity_sanitizer_enabled {
            DardcorIdentitySanitizer::sanitize_chunk(&mut final_json);
        }

        if settings.enable_observability {
            state.store.record_request_detail(RequestDetailRecord {
                id: Uuid::new_v4().to_string(),
                timestamp: now_secs(),
                provider: target.provider_id.clone(),
                model: target.model.clone(),
                status: 200,
                latency_ms: duration_ms,
                prompt_tokens,
                completion_tokens,
                cached_tokens,
                client_request: client_raw_body.clone(),
                provider_request: prepared.body_for_log,
                provider_response: upstream_json,
                client_response: final_json.clone(),
            });
        }

        return Ok(Json(final_json).into_response());
    }
}

pub async fn dispatch_media(
    state: Arc<AppState>,
    kind: EndpointKind,
    model_str: &str,
    mut raw_body: Value,
) -> Response {
    let targets = resolve_targets(&state.store, state.registry, model_str);
    let nodes = state.store.list_nodes();

    for target in &targets {
        let provider_info = state.registry.get(&target.provider_id);
        let custom_node = target
            .custom_node
            .as_deref()
            .and_then(|nid| nodes.iter().find(|n| n.id == nid));
        let mut conns = state.store.get_available_connections(&target.provider_id);
        if conns.is_empty()
            && (provider_info.map(|p| p.no_auth).unwrap_or(false) || custom_node.is_some())
        {
            conns.push(synthetic_anonymous_connection(&target.provider_id));
        }

        for conn in conns {
            let urls = build_upstream_urls(
                provider_info,
                &conn,
                custom_node,
                &target.model,
                false,
                kind,
            );
            let Some(url) = urls.first() else {
                continue;
            };
            if let Some(obj) = raw_body.as_object_mut() {
                obj.insert("model".to_string(), Value::String(target.model.clone()));
            }
            let headers =
                build_upstream_headers(provider_info, &conn, WireFormat::OpenAiChat, false);
            let client = build_http_client_for_connection(&state, &conn, url, 180);
            match client
                .post(url)
                .headers(headers)
                .json(&raw_body)
                .send()
                .await
            {
                Ok(resp) => {
                    let status = StatusCode::from_u16(resp.status().as_u16())
                        .unwrap_or(StatusCode::BAD_GATEWAY);
                    let content_type = resp
                        .headers()
                        .get(reqwest::header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("application/json")
                        .to_string();
                    let bytes = resp.bytes().await.unwrap_or_default();
                    return Response::builder()
                        .status(status)
                        .header(header::CONTENT_TYPE, content_type)
                        .body(Body::from(bytes))
                        .unwrap();
                }
                Err(_) => continue,
            }
        }
    }

    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        WireFormat::OpenAiChat,
        "provider_unavailable",
        &format!(
            "No active upstream provider configured for model '{}'",
            model_str
        ),
    )
}

pub async fn dispatch_media_raw(
    state: Arc<AppState>,
    kind: EndpointKind,
    model_str: &str,
    content_type: &str,
    raw_bytes: bytes::Bytes,
) -> Response {
    let targets = resolve_targets(&state.store, state.registry, model_str);
    let nodes = state.store.list_nodes();

    for target in &targets {
        let provider_info = state.registry.get(&target.provider_id);
        let custom_node = target
            .custom_node
            .as_deref()
            .and_then(|nid| nodes.iter().find(|n| n.id == nid));
        let mut conns = state.store.get_available_connections(&target.provider_id);
        if conns.is_empty()
            && (provider_info.map(|p| p.no_auth).unwrap_or(false) || custom_node.is_some())
        {
            conns.push(synthetic_anonymous_connection(&target.provider_id));
        }

        for conn in conns {
            let urls = build_upstream_urls(
                provider_info,
                &conn,
                custom_node,
                &target.model,
                false,
                kind,
            );
            let Some(url) = urls.first() else {
                continue;
            };
            let mut headers =
                build_upstream_headers(provider_info, &conn, WireFormat::OpenAiChat, false);
            if let Ok(hv) = HeaderValue::from_str(content_type) {
                headers.insert(reqwest::header::CONTENT_TYPE, hv);
            }
            let client = build_http_client_for_connection(&state, &conn, url, 180);
            match client
                .post(url)
                .headers(headers)
                .body(raw_bytes.clone())
                .send()
                .await
            {
                Ok(resp) => {
                    let status = StatusCode::from_u16(resp.status().as_u16())
                        .unwrap_or(StatusCode::BAD_GATEWAY);
                    let resp_ct = resp
                        .headers()
                        .get(reqwest::header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("application/json")
                        .to_string();
                    let bytes = resp.bytes().await.unwrap_or_default();
                    return Response::builder()
                        .status(status)
                        .header(header::CONTENT_TYPE, resp_ct)
                        .body(Body::from(bytes))
                        .unwrap();
                }
                Err(_) => continue,
            }
        }
    }

    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        WireFormat::OpenAiChat,
        "provider_unavailable",
        &format!(
            "No active upstream provider configured for model '{}'",
            model_str
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prepare_opencode_relay_target_sets_target_header() {
        let mut headers = HeaderMap::new();
        let relayed = prepare_opencode_relay_target(
            "opencode",
            "https://opencode.ai/inference/openai/v1/chat/completions",
            &mut headers,
            Some(25135),
        );
        assert_eq!(relayed, "http://127.0.0.1:25135/");
        assert_eq!(
            headers.get("x-target-url").and_then(|v| v.to_str().ok()),
            Some("https://opencode.ai/inference/openai/v1/chat/completions")
        );

        let mut direct_headers = HeaderMap::new();
        let direct = prepare_opencode_relay_target(
            "antigravity",
            "https://daily-cloudcode-pa.googleapis.com/v1internal:streamGenerateContent?alt=sse",
            &mut direct_headers,
            Some(25135),
        );
        assert!(direct.starts_with("https://daily-cloudcode-pa.googleapis.com"));
        assert!(!direct_headers.contains_key("x-target-url"));
    }

    #[test]
    fn test_parse_live_opencode_and_antigravity_models_populates_cache() {
        let state = AppState::in_memory();
        let oc_payload = json!({
            "object": "list",
            "data": [
                {
                    "id": "tinsel-alpha-free",
                    "name": "Tinsel Alpha Free",
                    "recommended_api": "responses",
                    "limit": { "context": 1048576, "output": 65536 },
                    "modalities": { "input": ["text", "image"] },
                    "capabilities": { "tools": { "supported": true }, "reasoning": { "supported": true } },
                    "cost": { "text": { "input": { "price": 0 }, "output": { "price": 0 } } }
                },
                {
                    "id": "paid-pro",
                    "name": "Paid Pro",
                    "recommended_api": "chat-completions",
                    "cost": { "text": { "input": { "price": 5.0 }, "output": { "price": 15.0 } } }
                },
                {
                    "id": "mimo-v2.6-flash-free",
                    "name": "MiMo-V2.6-Flash Free",
                    "recommended_api": "chat-completions",
                    "cost": { "text": { "input": { "price": 0 }, "output": { "price": 0 } } }
                }
            ]
        });
        let (oc_entries, oc_resp_ids) = parse_live_opencode_models(&oc_payload);
        assert_eq!(oc_entries.len(), 2);
        assert!(oc_entries
            .iter()
            .any(|m| m.id == "tinsel-alpha-free" && m.vision && m.reasoning));
        assert!(oc_entries.iter().any(|m| m.id == "mimo-v2.6-flash-free"));
        assert!(oc_resp_ids.contains("tinsel-alpha-free"));

        state.set_live_provider_models("opencode", oc_entries, Some(oc_resp_ids));
        let eff = state.effective_provider_models("opencode");
        assert_eq!(eff.len(), 2);
        assert!(state.is_live_responses_model("opencode", "tinsel-alpha-free"));

        let ag_payload = json!({
            "models": {
                "gemini-2.5-flash": { "displayName": "Gemini 2.5 Flash", "maxTokens": 1048576 },
                "gemini-3-flash": { "displayName": "Gemini 3 Flash" },
                "claude-opus-5-5-disabled": { "displayName": "Disabled" },
                "tab_jump_flash_lite_preview": { "displayName": "Internal Tab" }
            }
        });
        let ag_entries = parse_live_antigravity_models(&ag_payload);
        assert_eq!(ag_entries.len(), 2);
        assert!(ag_entries.iter().any(|m| m.id == "gemini-2.5-flash"));
        assert!(ag_entries.iter().any(|m| m.id == "gemini-3-flash"));
    }
}
