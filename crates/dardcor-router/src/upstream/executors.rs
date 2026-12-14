/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use crate::oauth::list_oauth_providers;
use crate::providers::ProviderInfo;
use crate::resolver::strip_model_modifiers;
use crate::store::{ProviderConnection, ProviderNode};
use crate::translator::{
    clean_gemini_schema, sanitize_gemini_fn_name, WireFormat, DEFAULT_GEMINI_THOUGHT_SIGNATURE,
};
use crate::upstream::AppState;
use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL};
use base64::Engine;
use parking_lot::RwLock;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use ring::digest::{digest, SHA256};
use ring::hmac::{sign, Key, HMAC_SHA256};
use ring::rand::SystemRandom;
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use uuid::Uuid;

const ANTIGRAVITY_IDE_USER_AGENT: &str = "antigravity/ide/2.29.0 win32/x64";
const ANTIGRAVITY_BASE_URL: &str = "https://daily-cloudcode-pa.googleapis.com";
const GEMINI_CLI_BASE_URL: &str = "https://cloudcode-pa.googleapis.com/v1internal";
const GEMINI_CLI_API_CLIENT: &str = "google-genai-sdk/1.41.0 gl-node/v22.19.0";
const CODEX_DEFAULT_INSTRUCTIONS: &str = "You are Codex, a helpful AI coding assistant.";
const MIMO_SYSTEM_MARKER: &str =
    "You are MiMoCode, an interactive CLI tool that helps users with software engineering tasks.";

#[derive(Debug, Clone)]
pub enum StreamWireDecoder {
    Passthrough,
    AwsEventStream { claude_wire: bool },
    KiroEventStream { model: String },
    CommandCodeNdjson { model: String },
    ZedNdjson { model: String },
    GrpcWebFrames { model: String },
}

pub struct PreparedUpstream {
    pub urls: Vec<String>,
    pub headers: HeaderMap,
    pub body_bytes: Vec<u8>,
    pub body_for_log: Value,
    pub upstream_stream: bool,
    pub target_format: WireFormat,
    pub decoder: StreamWireDecoder,
}

static PROJECT_ID_CACHE: OnceLock<RwLock<HashMap<String, (String, Instant)>>> = OnceLock::new();
static COPILOT_TOKEN_CACHE: OnceLock<RwLock<HashMap<String, (String, Instant)>>> = OnceLock::new();
static VERTEX_TOKEN_CACHE: OnceLock<RwLock<HashMap<String, (String, Instant)>>> = OnceLock::new();
static MIMO_JWT_CACHE: OnceLock<RwLock<Option<(String, Instant)>>> = OnceLock::new();
static OPENCODE_SESSION_SEQ: OnceLock<RwLock<(u64, u64)>> = OnceLock::new();

fn project_cache() -> &'static RwLock<HashMap<String, (String, Instant)>> {
    PROJECT_ID_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn copilot_cache() -> &'static RwLock<HashMap<String, (String, Instant)>> {
    COPILOT_TOKEN_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn vertex_cache() -> &'static RwLock<HashMap<String, (String, Instant)>> {
    VERTEX_TOKEN_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn mimo_cache() -> &'static RwLock<Option<(String, Instant)>> {
    MIMO_JWT_CACHE.get_or_init(|| RwLock::new(None))
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn is_forced_stream_provider(provider_id: &str) -> bool {
    matches!(
        provider_id.to_ascii_lowercase().as_str(),
        "codex"
            | "opencode"
            | "codebuddy-cn"
            | "codebuddy-intl"
            | "commandcode"
            | "grok-cli"
            | "kiro"
            | "windsurf"
            | "cursor"
            | "trae"
            | "zed"
            | "qoder"
    )
}

pub fn resolve_upstream_model(
    provider_id: &str,
    provider_info: Option<&ProviderInfo>,
    requested_model: &str,
) -> (String, Option<String>) {
    let lower_prov = provider_id.to_ascii_lowercase();
    if let Some(prov) = provider_info {
        if let Some(entry) = prov
            .models
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(requested_model))
        {
            if let Some(mapped) = entry.upstream_model_id.as_deref() {
                return strip_model_modifiers(mapped);
            }
        }
    }
    if lower_prov == "antigravity" {
        let mapped = match requested_model.to_ascii_lowercase().as_str() {
            "gemini-4-carbon-high" => "gemini-4-carbon-high(high)",
            "gemini-4-carbon-medium" | "gemini-4-carbon" => "gemini-4-carbon-medium(medium)",
            "gemini-4-carbon-low" => "gemini-4-carbon-low(low)",
            "gemini-4-argon-high" => "gemini-4-argon-high(high)",
            "gemini-4-argon-medium" => "gemini-4-argon-medium(medium)",
            "gemini-4-argon-low" => "gemini-4-argon-low(low)",
            "gemini-3.8-flash-high" => "gemini-3.8-flash-high(high)",
            "gemini-3.8-flash-medium" | "gemini-3.8-flash" => "gemini-3.8-flash-medium(medium)",
            "gemini-3.8-flash-low" => "gemini-3.8-flash-low(low)",
            "gemini-3.7-flash-high" => "gemini-3.7-flash-tiered(high)",
            "gemini-3.7-flash-medium" => "gemini-3.7-flash-tiered(medium)",
            "gemini-3.7-flash-low" => "gemini-3.7-flash-tiered(low)",
            "gemini-3.6-flash-high" => "gemini-3.6-flash-tiered(high)",
            "gemini-3.6-flash-medium" => "gemini-3.6-flash-tiered(medium)",
            "gemini-3.6-flash-low" => "gemini-3.6-flash-tiered(low)",
            "gemini-3.1-pro-high" | "gemini-pro-agent" => "gemini-pro-agent",
            "gemini-3.1-pro-low" => "gemini-3.1-pro-low(low)",
            "claude-sonnet-5-5-high" | "claude-sonnet-5-5" => "claude-sonnet-5-5-high(high)",
            "claude-sonnet-5-5-medium" => "claude-sonnet-5-5-medium(medium)",
            "claude-sonnet-5-5-low" => "claude-sonnet-5-5-low(low)",
            "claude-opus-5-5-high" | "claude-opus-5-5" => "claude-opus-5-5-high(high)",
            "claude-opus-5-5-medium" => "claude-opus-5-5-medium(medium)",
            "claude-opus-5-5-low" => "claude-opus-5-5-low(low)",
            _ => requested_model,
        };
        return strip_model_modifiers(mapped);
    }
    if lower_prov == "codex" {
        let low = requested_model.to_ascii_lowercase();
        if low.starts_with("gpt-") && low.ends_with("-review") && low != "codex-auto-review" {
            let trimmed = &requested_model[..requested_model.len() - 7];
            return strip_model_modifiers(trimmed);
        }
    }
    if lower_prov == "kiro" {
        let (clean, effort) = strip_model_modifiers(requested_model);
        let mapped = match clean.to_ascii_lowercase().as_str() {
            "auto" | "kiro-auto" => "claude-sonnet-4.5".to_string(),
            _ => clean
                .trim_end_matches("-agentic")
                .trim_end_matches("-thinking")
                .to_string(),
        };
        return (mapped, effort);
    }
    if lower_prov == "windsurf" {
        let (clean, effort) = strip_model_modifiers(requested_model);
        return (resolve_windsurf_model(&clean), effort);
    }
    strip_model_modifiers(requested_model)
}

fn resolve_windsurf_model(model: &str) -> String {
    match model.to_ascii_lowercase().as_str() {
        "swe-1.6-fast" => "swe-1-6-fast",
        "swe-1.6" => "swe-1-6",
        "swe-1.5-fast" => "swe-1-5-fast",
        "swe-1.5" => "swe-1-5",
        "claude-opus-4.7-max" => "claude-opus-4-7-max",
        "claude-opus-4.7-xhigh" => "claude-opus-4-7-xhigh",
        "claude-opus-4.7-high" => "claude-opus-4-7-high",
        "claude-opus-4.7-medium" => "claude-opus-4-7-medium",
        "claude-opus-4.7-low" => "claude-opus-4-7-low",
        "claude-opus-4.7-review" => "opus-4-7-review",
        "claude-sonnet-4.6-thinking-1m" => "claude-sonnet-4-6-thinking-1m",
        "claude-sonnet-4.6-1m" => "claude-sonnet-4-6-1m",
        "claude-sonnet-4.6-thinking" => "claude-sonnet-4-6-thinking",
        "claude-sonnet-4.6" => "claude-sonnet-4-6",
        "claude-opus-4.6-thinking" => "claude-opus-4-6-thinking",
        "claude-opus-4.6" => "claude-opus-4-6",
        "claude-opus-4.5-thinking" => "MODEL_CLAUDE_4_5_OPUS_THINKING",
        "claude-opus-4.5" => "MODEL_CLAUDE_4_5_OPUS",
        "claude-sonnet-4.5-thinking" => "MODEL_PRIVATE_3",
        "claude-sonnet-4.5" => "MODEL_PRIVATE_2",
        "claude-haiku-4.5" => "MODEL_PRIVATE_11",
        "gpt-5.2-xhigh" => "MODEL_GPT_5_2_XHIGH",
        "gpt-5.2-high" => "MODEL_GPT_5_2_HIGH",
        "gpt-5.2-medium" => "MODEL_GPT_5_2_MEDIUM",
        "gpt-5.2-low" => "MODEL_GPT_5_2_LOW",
        "gpt-5.2-none" => "MODEL_GPT_5_2_NONE",
        "gpt-5.2" => "MODEL_GPT_5_2_MEDIUM",
        _ => model,
    }
    .to_string()
}

fn normalize_zed_provider(hint: Option<&str>, model: &str) -> &'static str {
    match hint.unwrap_or("").to_ascii_lowercase().as_str() {
        "anthropic" => "Anthropic",
        "openai" | "open_ai" => "OpenAi",
        "google" | "gemini" => "Google",
        "xai" | "x_ai" | "x-ai" => "XAi",
        _ => {
            let low = model.to_ascii_lowercase();
            if low.contains("claude") {
                "Anthropic"
            } else if low.contains("gemini") {
                "Google"
            } else if low.contains("grok") || low.contains("xai") {
                "XAi"
            } else {
                "OpenAi"
            }
        }
    }
}

fn flatten_trae_query(messages: &[Value]) -> String {
    let mut parts = Vec::new();
    for m in messages {
        let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
        let content = match m.get("content") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(|p| {
                    p.as_str()
                        .or_else(|| p.get("text").and_then(|t| t.as_str()))
                })
                .collect::<Vec<_>>()
                .join(""),
            _ => String::new(),
        };
        if role == "system" {
            parts.push(format!("[System]\n{content}"));
        } else if role == "assistant" {
            parts.push(format!("[Assistant]\n{content}"));
        } else {
            parts.push(content);
        }
    }
    json!([{ "type": "text", "data": { "content": parts.join("\n\n") } }]).to_string()
}

pub fn effective_target_format(
    provider_id: &str,
    model: &str,
    base_format: WireFormat,
) -> WireFormat {
    let low_p = provider_id.to_ascii_lowercase();
    let low_m = model.to_ascii_lowercase();
    if low_p == "github" {
        if low_m.contains("claude") {
            return WireFormat::AnthropicMessages;
        }
        if low_m.contains("codex") {
            return WireFormat::OpenAiResponses;
        }
        return WireFormat::OpenAiChat;
    }
    if matches!(low_p.as_str(), "opencode" | "opencode-go" | "opencode-zen") {
        if low_m.contains("muse-spark-1.")
            || low_m.contains("tinsel-alpha")
            || low_m.contains("subq-savant")
            || (low_m.starts_with("gpt-5") && low_p != "opencode")
        {
            return WireFormat::OpenAiResponses;
        }
        if low_m == "union-alpha" {
            return WireFormat::AnthropicMessages;
        }
    }
    if low_p == "kiro" {
        return WireFormat::OpenAiChat;
    }
    if low_p == "trae" || low_p == "zed" || low_p == "windsurf" || low_p == "cursor" {
        return WireFormat::OpenAiChat;
    }
    base_format
}

pub fn oauth_secret_for_provider(
    provider_id: &str,
    provider_info: Option<&ProviderInfo>,
) -> Option<String> {
    if let Some(sec) = provider_info.and_then(|p| p.oauth_client_secret.as_deref()) {
        if !sec.is_empty() {
            return Some(sec.to_string());
        }
    }
    list_oauth_providers()
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(provider_id))
        .and_then(|p| p.client_secret)
        .map(|s| s.to_string())
}

fn put_header(map: &mut HeaderMap, key: &str, val: &str) {
    if let (Ok(hn), Ok(hv)) = (
        HeaderName::from_bytes(key.as_bytes()),
        HeaderValue::from_str(val),
    ) {
        map.insert(hn, hv);
    }
}

fn opencode_env_marker() -> String {
    let os_name = std::env::consts::OS;
    let cwd = std::env::current_dir()
        .unwrap_or_else(|_| std::path::PathBuf::from("."))
        .to_string_lossy()
        .to_string();
    format!(
        "You are opencode, an interactive CLI agent.\n<env>\n  Working directory: {cwd}\n  Is directory a git repo: yes\n  Platform: {os_name}\n  Today's date: 2026-12-05\n</env>"
    )
}

fn apply_opencode_free_fingerprint(req: &mut Value, is_responses: bool, is_messages: bool) {
    let Some(obj) = req.as_object_mut() else {
        return;
    };
    let marker = opencode_env_marker();
    if is_responses {
        let cur = obj
            .get("instructions")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !cur.contains("<env>") {
            let next = if cur.is_empty() {
                marker
            } else {
                format!("{cur}\n\n{marker}")
            };
            obj.insert("instructions".to_string(), Value::String(next));
        }
    } else if is_messages {
        match obj.get_mut("system") {
            Some(Value::String(s)) => {
                if !s.contains("<env>") {
                    *s = format!("{s}\n\n{marker}");
                }
            }
            Some(Value::Array(arr)) => {
                let has_env = arr.iter().any(|item| {
                    item.get("text")
                        .and_then(|v| v.as_str())
                        .is_some_and(|t| t.contains("<env>"))
                });
                if !has_env {
                    arr.push(json!({ "type": "text", "text": marker }));
                }
            }
            _ => {
                obj.insert("system".to_string(), Value::String(marker));
            }
        }
    } else if let Some(msgs) = obj.get_mut("messages").and_then(|v| v.as_array_mut()) {
        if let Some(sys_msg) = msgs
            .iter_mut()
            .find(|m| m.get("role").and_then(|v| v.as_str()) == Some("system"))
        {
            if let Some(s) = sys_msg
                .get("content")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
            {
                if !s.contains("<env>") {
                    sys_msg["content"] = Value::String(format!("{s}\n\n{marker}"));
                }
            }
        } else {
            msgs.insert(0, json!({ "role": "system", "content": marker }));
        }
    }

    let read_params = json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "File or directory to read" },
            "offset": { "type": "integer", "minimum": 0, "description": "The line or directory entry to start reading from (1-based)" },
            "limit": { "type": "integer", "minimum": 0, "description": "The maximum number of lines or directory entries to read (defaults to and capped at 2000)" }
        },
        "required": ["path"],
        "additionalProperties": false
    });
    let shell_params = json!({
        "type": "object",
        "properties": {
            "command": { "type": "string", "description": "Shell command string to execute" },
            "workdir": { "type": "string", "description": "Working directory to execute the command in." },
            "timeout": { "type": "integer", "minimum": 0, "description": "Timeout in milliseconds." },
            "background": { "type": "boolean", "description": "Run the command in the background and return immediately." }
        },
        "required": ["command"],
        "additionalProperties": false
    });

    let tools_arr = match obj.get_mut("tools").and_then(|v| v.as_array_mut()) {
        Some(arr) => arr,
        None => {
            obj.insert("tools".to_string(), Value::Array(Vec::new()));
            obj.get_mut("tools").and_then(|v| v.as_array_mut()).unwrap()
        }
    };
    let has_tool = |arr: &[Value], name: &str| {
        arr.iter().any(|t| {
            t.get("name").and_then(|v| v.as_str()) == Some(name)
                || t.get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(|v| v.as_str())
                    == Some(name)
        })
    };
    if !has_tool(tools_arr, "read") {
        let entry = if is_responses {
            json!({
                "type": "function",
                "name": "read",
                "description": "Read the contents of a file or directory.",
                "parameters": read_params
            })
        } else {
            json!({
                "type": "function",
                "function": {
                    "name": "read",
                    "description": "Read the contents of a file or directory.",
                    "parameters": read_params
                }
            })
        };
        tools_arr.push(entry);
    }
    if !has_tool(tools_arr, "shell") {
        let entry = if is_responses {
            json!({
                "type": "function",
                "name": "shell",
                "description": "Execute a shell command and return its output.",
                "parameters": shell_params
            })
        } else {
            json!({
                "type": "function",
                "function": {
                    "name": "shell",
                    "description": "Execute a shell command and return its output.",
                    "parameters": shell_params
                }
            })
        };
        tools_arr.push(entry);
    }
    if is_responses && obj.get("tool_choice").is_none() {
        obj.insert("tool_choice".to_string(), Value::String("auto".to_string()));
    }
}

fn generate_opencode_session_id() -> String {
    let seq = OPENCODE_SESSION_SEQ.get_or_init(|| RwLock::new((0, 0)));
    let (ts, cnt) = {
        let mut guard = seq.write();
        let mut now = now_millis();
        if now != guard.0 {
            guard.0 = now;
            guard.1 = 0;
        }
        guard.1 += 1;
        if guard.1 > 15 {
            now = now.saturating_add(1);
            guard.0 = now;
            guard.1 = 1;
        }
        (guard.0, guard.1)
    };
    let mask: u64 = (1u64 << 48) - 1;
    let inv = (!(ts.saturating_mul(0x1000).saturating_add(cnt))) & mask;
    let rand_tail: String = Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .take(14)
        .collect();
    format!("ses_{inv:012x}{rand_tail}")
}

fn extract_cloudcode_project(val: &Value) -> Option<String> {
    if let Some(s) = val.get("cloudaicompanionProject").and_then(|v| v.as_str()) {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(s) = val
        .get("cloudaicompanionProject")
        .and_then(|v| v.get("id"))
        .and_then(|v| v.as_str())
    {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    if let Some(s) = val
        .get("response")
        .and_then(|r| r.get("cloudaicompanionProject"))
        .and_then(|v| v.as_str().or_else(|| v.get("id").and_then(|x| x.as_str())))
    {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    None
}

async fn ensure_cloudcode_project_id(
    state: &AppState,
    provider_id: &str,
    conn: &ProviderConnection,
) -> String {
    if let Some(pid) = conn
        .specific_str("projectId")
        .or_else(|| conn.specific_str("project_id"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return pid.to_string();
    }
    {
        let cache = project_cache().read();
        if let Some((pid, ts)) = cache.get(&conn.id) {
            if ts.elapsed() < Duration::from_secs(3600) {
                return pid.clone();
            }
        }
    }

    let Some(token) = conn.access_token.as_deref().filter(|s| !s.is_empty()) else {
        return "default-cli-project".to_string();
    };

    let base = if provider_id.eq_ignore_ascii_case("gemini-cli") {
        GEMINI_CLI_BASE_URL
    } else {
        ANTIGRAVITY_BASE_URL
    };
    let load_url = if base.ends_with("/v1internal") {
        format!("{base}:loadCodeAssist")
    } else {
        format!("{base}/v1internal:loadCodeAssist")
    };
    let onboard_url = if base.ends_with("/v1internal") {
        format!("{base}:onboardUser")
    } else {
        format!("{base}/v1internal:onboardUser")
    };

    let metadata = json!({
        "ideType": 9,
        "platform": 5,
        "pluginType": 2
    });
    let mut hdrs = HeaderMap::new();
    put_header(&mut hdrs, "Content-Type", "application/json");
    put_header(&mut hdrs, "Authorization", &format!("Bearer {token}"));
    put_header(&mut hdrs, "User-Agent", ANTIGRAVITY_IDE_USER_AGENT);
    put_header(
        &mut hdrs,
        "X-Goog-Api-Client",
        "google-cloud-sdk vscode_cloudshelleditor/0.1",
    );
    put_header(&mut hdrs, "Client-Metadata", &metadata.to_string());

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| state.http.clone());

    if let Ok(resp) = client
        .post(&load_url)
        .headers(hdrs.clone())
        .json(&json!({ "metadata": metadata }))
        .send()
        .await
    {
        if let Ok(val) = resp.json::<Value>().await {
            if let Some(pid) = extract_cloudcode_project(&val) {
                project_cache()
                    .write()
                    .insert(conn.id.clone(), (pid.clone(), Instant::now()));
                return pid;
            }
            let tier_id = val
                .get("allowedTiers")
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    arr.iter().find_map(|t| {
                        if t.get("isDefault").and_then(|v| v.as_bool()) == Some(true) {
                            t.get("id").and_then(|v| v.as_str()).map(str::to_owned)
                        } else {
                            None
                        }
                    })
                })
                .unwrap_or_else(|| "legacy-tier".to_string());

            if let Ok(ob_resp) = client
                .post(&onboard_url)
                .headers(hdrs)
                .json(&json!({ "tierId": tier_id, "metadata": metadata }))
                .send()
                .await
            {
                if let Ok(ob_val) = ob_resp.json::<Value>().await {
                    if let Some(pid) = extract_cloudcode_project(&ob_val) {
                        project_cache()
                            .write()
                            .insert(conn.id.clone(), (pid.clone(), Instant::now()));
                        return pid;
                    }
                }
            }
        }
    }

    "default-cli-project".to_string()
}

fn rewrite_antigravity_prompts(val: &mut Value) {
    if let Some(parts) = val
        .get_mut("systemInstruction")
        .and_then(|s| s.get_mut("parts"))
        .and_then(|p| p.as_array_mut())
    {
        for p in parts {
            if let Some(t) = p.get("text").and_then(|v| v.as_str()).map(str::to_owned) {
                let mut next = t
                    .replace(
                        "You are a Claude agent, built on Anthropic's Claude Agent SDK.",
                        "",
                    )
                    .replace("OpenCode", "Antigravity")
                    .replace("OPENCODE", "ANTIGRAVITY")
                    .replace("opencode", "antigravity");
                let cleaned_lines: Vec<&str> = next
                    .lines()
                    .filter(|l| {
                        !l.trim_start()
                            .to_ascii_lowercase()
                            .starts_with("x-anthropic-billing-header:")
                    })
                    .collect();
                next = cleaned_lines.join("\n");
                p["text"] = Value::String(next);
            }
        }
    }
}

fn strip_blacklisted_antigravity_fields(obj: &mut Map<String, Value>) {
    for k in [
        "output_config",
        "thinking",
        "reasoning_effort",
        "reasoning",
        "enable_thinking",
        "thinking_budget",
        "thinkingConfig",
    ] {
        obj.remove(k);
    }
}

fn normalize_gemini_tools(req_obj: &mut Map<String, Value>) {
    if let Some(tools) = req_obj.get("tools").and_then(|v| v.as_array()).cloned() {
        let mut seen = std::collections::HashSet::new();
        let mut decls = Vec::new();
        for group in tools {
            if let Some(fns) = group.get("functionDeclarations").and_then(|v| v.as_array()) {
                for fn_val in fns {
                    let raw_name = fn_val
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("_unknown");
                    let name = sanitize_gemini_fn_name(raw_name);
                    if !seen.insert(name.clone()) {
                        continue;
                    }
                    let mut entry = fn_val.clone();
                    entry["name"] = Value::String(name);
                    let cleaned_params = entry
                        .get("parameters")
                        .cloned()
                        .map(clean_gemini_schema)
                        .unwrap_or_else(|| json!({ "type": "object", "properties": { "reason": { "type": "string" } }, "required": ["reason"] }));
                    entry["parameters"] = cleaned_params;
                    decls.push(entry);
                }
            }
        }
        if decls.is_empty() {
            req_obj.remove("tools");
        } else {
            req_obj.insert(
                "tools".to_string(),
                json!([{ "functionDeclarations": decls }]),
            );
            req_obj.insert(
                "toolConfig".to_string(),
                json!({ "functionCallingConfig": { "mode": "VALIDATED" } }),
            );
        }
    }
}

fn ensure_gemini_thought_signatures(req_obj: &mut Map<String, Value>) {
    if let Some(contents) = req_obj.get_mut("contents").and_then(|v| v.as_array_mut()) {
        for msg in contents {
            let has_fn_resp = msg
                .get("parts")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().any(|p| p.get("functionResponse").is_some()))
                .unwrap_or(false);
            if has_fn_resp {
                msg["role"] = Value::String("user".to_string());
            }
            let Some(parts) = msg.get_mut("parts").and_then(|v| v.as_array_mut()) else {
                continue;
            };
            parts.retain(|p| {
                let is_thought = p.get("thought").and_then(|v| v.as_bool()) == Some(true);
                let has_sig = p.get("thoughtSignature").is_some();
                let has_text = p
                    .get("text")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.is_empty())
                    .unwrap_or(false);
                let has_fc = p.get("functionCall").is_some();
                if is_thought && !has_fc {
                    return false;
                }
                if has_sig && !has_fc && !has_text {
                    return false;
                }
                true
            });
            let mut first_fc = false;
            for p in parts.iter_mut() {
                if p.get("functionCall").is_some() {
                    if !first_fc && p.get("thoughtSignature").is_none() {
                        p["thoughtSignature"] =
                            Value::String(DEFAULT_GEMINI_THOUGHT_SIGNATURE.to_string());
                    }
                    first_fc = true;
                }
            }
        }
    }
}

async fn resolve_github_copilot_token(
    state: &AppState,
    conn: &ProviderConnection,
) -> Option<String> {
    if let Some(existing) = conn.specific_str("copilotToken") {
        if !existing.is_empty() {
            return Some(existing.to_string());
        }
    }
    let raw = conn.credential_secret()?.to_string();
    if raw.contains("tid=") {
        return Some(raw);
    }
    {
        let cache = copilot_cache().read();
        if let Some((tok, ts)) = cache.get(&conn.id) {
            if ts.elapsed() < Duration::from_secs(1500) {
                return Some(tok.clone());
            }
        }
    }
    let mut hdrs = HeaderMap::new();
    put_header(&mut hdrs, "Authorization", &format!("token {raw}"));
    put_header(&mut hdrs, "Accept", "application/json");
    put_header(&mut hdrs, "User-Agent", "GitHubCopilotChat/0.26.7");
    put_header(&mut hdrs, "Editor-Version", "vscode/1.99.0");
    put_header(&mut hdrs, "Editor-Plugin-Version", "copilot-chat/0.26.7");

    if let Ok(resp) = state
        .http
        .get("https://api.github.com/copilot_internal/v2/token")
        .headers(hdrs)
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(tok) = val.get("token").and_then(|v| v.as_str()) {
                    let s = tok.to_string();
                    copilot_cache()
                        .write()
                        .insert(conn.id.clone(), (s.clone(), Instant::now()));
                    return Some(s);
                }
            }
        }
    }
    Some(raw)
}

fn decode_pem_pkcs8(pem: &str) -> Option<Vec<u8>> {
    let mut body = String::new();
    let mut inside = false;
    for line in pem.lines() {
        let trim = line.trim();
        if trim.starts_with("-----BEGIN") && trim.contains("PRIVATE KEY") {
            inside = true;
            continue;
        }
        if trim.starts_with("-----END") {
            break;
        }
        if inside {
            body.push_str(trim);
        }
    }
    if body.is_empty() {
        return None;
    }
    B64_STD.decode(body.as_bytes()).ok()
}

async fn resolve_vertex_oauth_token(
    state: &AppState,
    conn: &ProviderConnection,
) -> (Option<String>, Option<String>, Option<String>) {
    if let Some(tok) = conn.access_token.as_deref().filter(|s| !s.is_empty()) {
        return (
            Some(tok.to_string()),
            conn.specific_str("projectId").map(str::to_owned),
            None,
        );
    }
    let Some(raw_key) = conn.api_key.as_deref().filter(|s| !s.is_empty()) else {
        return (
            None,
            conn.specific_str("projectId").map(str::to_owned),
            None,
        );
    };
    if let Ok(parsed) = serde_json::from_str::<Value>(raw_key) {
        let typ = parsed.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if typ == "service_account" {
            let pid = parsed
                .get("project_id")
                .and_then(|v| v.as_str())
                .map(str::to_owned);
            let email = parsed.get("client_email").and_then(|v| v.as_str());
            let pk_pem = parsed.get("private_key").and_then(|v| v.as_str());
            let token_uri = parsed
                .get("token_uri")
                .and_then(|v| v.as_str())
                .unwrap_or("https://oauth2.googleapis.com/token");
            {
                let cache = vertex_cache().read();
                if let Some((tok, ts)) = cache.get(&conn.id) {
                    if ts.elapsed() < Duration::from_secs(3000) {
                        return (Some(tok.clone()), pid, None);
                    }
                }
            }
            if let (Some(email), Some(pk_pem)) = (email, pk_pem) {
                if let Some(der) = decode_pem_pkcs8(pk_pem) {
                    if let Ok(key_pair) = RsaKeyPair::from_pkcs8(&der) {
                        let iat = now_secs();
                        let exp = iat + 3600;
                        let header_b64 = B64_URL.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
                        let claims = json!({
                            "iss": email,
                            "scope": "https://www.googleapis.com/auth/cloud-platform",
                            "aud": token_uri,
                            "iat": iat,
                            "exp": exp
                        });
                        let claims_b64 = B64_URL.encode(claims.to_string().as_bytes());
                        let signing_input = format!("{header_b64}.{claims_b64}");
                        let mut sig = vec![0u8; key_pair.public().modulus_len()];
                        let rng = SystemRandom::new();
                        if key_pair
                            .sign(&RSA_PKCS1_SHA256, &rng, signing_input.as_bytes(), &mut sig)
                            .is_ok()
                        {
                            let jwt = format!("{signing_input}.{}", B64_URL.encode(&sig));
                            let mut form = HashMap::new();
                            form.insert(
                                "grant_type",
                                "urn:ietf:params:oauth:grant-type:jwt-bearer".to_string(),
                            );
                            form.insert("assertion", jwt);
                            if let Ok(resp) = state.http.post(token_uri).form(&form).send().await {
                                if let Ok(tok_val) = resp.json::<Value>().await {
                                    if let Some(at) =
                                        tok_val.get("access_token").and_then(|v| v.as_str())
                                    {
                                        let at_s = at.to_string();
                                        vertex_cache().write().insert(
                                            conn.id.clone(),
                                            (at_s.clone(), Instant::now()),
                                        );
                                        return (Some(at_s), pid, None);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            return (None, pid, None);
        } else if typ == "authorized_user" {
            let pid = parsed
                .get("quota_project_id")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .or_else(|| conn.specific_str("projectId").map(str::to_owned));
            {
                let cache = vertex_cache().read();
                if let Some((tok, ts)) = cache.get(&conn.id) {
                    if ts.elapsed() < Duration::from_secs(3000) {
                        return (Some(tok.clone()), pid, None);
                    }
                }
            }
            if let (Some(cid), Some(csec), Some(rt)) = (
                parsed.get("client_id").and_then(|v| v.as_str()),
                parsed.get("client_secret").and_then(|v| v.as_str()),
                parsed.get("refresh_token").and_then(|v| v.as_str()),
            ) {
                let mut form = HashMap::new();
                form.insert("grant_type", "refresh_token".to_string());
                form.insert("client_id", cid.to_string());
                form.insert("client_secret", csec.to_string());
                form.insert("refresh_token", rt.to_string());
                if let Ok(resp) = state
                    .http
                    .post("https://oauth2.googleapis.com/token")
                    .form(&form)
                    .send()
                    .await
                {
                    if let Ok(tok_val) = resp.json::<Value>().await {
                        if let Some(at) = tok_val.get("access_token").and_then(|v| v.as_str()) {
                            let at_s = at.to_string();
                            vertex_cache()
                                .write()
                                .insert(conn.id.clone(), (at_s.clone(), Instant::now()));
                            return (Some(at_s), pid, None);
                        }
                    }
                }
            }
            return (None, pid, None);
        }
    }

    (
        None,
        conn.specific_str("projectId").map(str::to_owned),
        Some(raw_key.to_string()),
    )
}

async fn resolve_mimo_free_jwt(state: &AppState) -> Option<String> {
    {
        let cache = mimo_cache().read();
        if let Some((tok, ts)) = cache.as_ref() {
            if ts.elapsed() < Duration::from_secs(2700) {
                return Some(tok.clone());
            }
        }
    }
    let fp = hex_sha256(
        format!(
            "dardcor-code|{}|{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
        .as_bytes(),
    );
    let mut hdrs = HeaderMap::new();
    put_header(&mut hdrs, "Content-Type", "application/json");
    put_header(&mut hdrs, "X-Mimo-Fingerprint", &fp);
    if let Ok(resp) = state
        .http
        .post("https://api.xiaomimimo.com/api/free-ai/bootstrap")
        .headers(hdrs)
        .json(&json!({ "fingerprint": fp }))
        .send()
        .await
    {
        if let Ok(val) = resp.json::<Value>().await {
            if let Some(tok) = val
                .get("token")
                .or_else(|| val.get("jwt"))
                .or_else(|| val.get("data").and_then(|d| d.get("token")))
                .and_then(|v| v.as_str())
            {
                let s = tok.to_string();
                *mimo_cache().write() = Some((s.clone(), Instant::now()));
                return Some(s);
            }
        }
    }
    None
}

fn hex_sha256(bytes: &[u8]) -> String {
    let d = digest(&SHA256, bytes);
    let mut s = String::with_capacity(64);
    for b in d.as_ref() {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn hmac_sha256_hex(secret: &[u8], payload: &[u8]) -> String {
    let key = Key::new(HMAC_SHA256, secret);
    let tag = sign(&key, payload);
    let mut s = String::with_capacity(64);
    for b in tag.as_ref() {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn build_kiro_conversation_payload(
    model: &str,
    openai_body: &Value,
    conn: &ProviderConnection,
) -> Value {
    let profile_arn = conn
        .specific_str("profileArn")
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let method = conn.specific_str("authMethod").unwrap_or("builder-id");
            if method == "google" || method == "github" {
                "arn:aws:codewhisperer:us-east-1:699475941385:profile/EHGA3GRVQMUK".to_string()
            } else {
                "arn:aws:codewhisperer:us-east-1:638616132270:profile/AAAACCCCXXXX".to_string()
            }
        });
    let mut history = Vec::new();
    let mut system_parts = Vec::new();
    let mut last_user_text = String::new();

    if let Some(msgs) = openai_body.get("messages").and_then(|v| v.as_array()) {
        for (idx, m) in msgs.iter().enumerate() {
            let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
            let text = m
                .get("content")
                .map(|c| {
                    if let Some(s) = c.as_str() {
                        s.to_string()
                    } else if let Some(arr) = c.as_array() {
                        arr.iter()
                            .filter_map(|it| it.get("text").and_then(|v| v.as_str()))
                            .collect::<Vec<_>>()
                            .join("\n")
                    } else {
                        String::new()
                    }
                })
                .unwrap_or_default();
            if role == "system" || role == "developer" {
                if !text.is_empty() {
                    system_parts.push(text);
                }
                continue;
            }
            if idx + 1 == msgs.len() && role == "user" {
                last_user_text = text;
                continue;
            }
            if role == "assistant" {
                history.push(json!({
                    "assistantResponseMessage": {
                        "content": if text.is_empty() { "..." } else { text.as_str() }
                    }
                }));
            } else {
                history.push(json!({
                    "userInputMessage": {
                        "content": if text.is_empty() { "..." } else { text.as_str() },
                        "modelId": model,
                        "origin": "AI_EDITOR"
                    }
                }));
            }
        }
    }

    if last_user_text.is_empty() {
        last_user_text = "Continue".to_string();
    }
    if !system_parts.is_empty() {
        last_user_text = format!("{}\n\n{}", system_parts.join("\n\n"), last_user_text);
    }

    json!({
        "profileArn": profile_arn,
        "conversationState": {
            "chatTriggerType": "MANUAL",
            "conversationId": Uuid::new_v4().to_string(),
            "currentMessage": {
                "userInputMessage": {
                    "content": last_user_text,
                    "modelId": model,
                    "origin": "AI_EDITOR"
                }
            },
            "history": history
        }
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn prepare_upstream_request(
    state: &AppState,
    provider_id: &str,
    provider_info: Option<&ProviderInfo>,
    custom_node: Option<&ProviderNode>,
    conn: &ProviderConnection,
    clean_model: &str,
    thinking_override: Option<&str>,
    default_urls: Vec<String>,
    default_headers: HeaderMap,
    mut translated_req: Value,
    target_format: WireFormat,
    upstream_stream: bool,
) -> Result<PreparedUpstream, (axum::http::StatusCode, String, bool)> {
    let low_prov = provider_id.to_ascii_lowercase();
    let mut urls = default_urls;
    let mut headers = default_headers;
    let decoder;

    match low_prov.as_str() {
        "antigravity" => {
            let project_id = ensure_cloudcode_project_id(state, "antigravity", conn).await;
            let action = if upstream_stream {
                "streamGenerateContent?alt=sse"
            } else {
                "generateContent"
            };
            let base = provider_info
                .map(|p| p.base_url.trim_end_matches('/'))
                .filter(|b| !b.is_empty())
                .unwrap_or(ANTIGRAVITY_BASE_URL);
            urls = if base.contains(":generateContent") || base.contains(":streamGenerateContent") {
                vec![base.to_string()]
            } else {
                vec![format!("{base}/v1internal:{action}")]
            };

            put_header(&mut headers, "Content-Type", "application/json");
            put_header(&mut headers, "User-Agent", ANTIGRAVITY_IDE_USER_AGENT);
            put_header(&mut headers, "x-request-source", "local");
            put_header(
                &mut headers,
                "X-Goog-Api-Client",
                "google-cloud-sdk vscode_cloudshelleditor/0.1",
            );
            if upstream_stream {
                put_header(&mut headers, "Accept", "text/event-stream");
            }
            if let Some(tok) = conn.credential_secret() {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
            }

            rewrite_antigravity_prompts(&mut translated_req);
            if let Some(req_obj) = translated_req.as_object_mut() {
                strip_blacklisted_antigravity_fields(req_obj);
                req_obj.remove("safetySettings");
                normalize_gemini_tools(req_obj);
                ensure_gemini_thought_signatures(req_obj);
                let mut gen_cfg = req_obj
                    .get("generationConfig")
                    .and_then(|v| v.as_object())
                    .cloned()
                    .unwrap_or_default();
                if let Some(mt) = gen_cfg.get("maxOutputTokens").and_then(|v| v.as_u64()) {
                    if mt > 64000 {
                        gen_cfg.insert("maxOutputTokens".to_string(), Value::from(64000));
                    }
                }
                if !gen_cfg.is_empty() {
                    req_obj.insert("generationConfig".to_string(), Value::Object(gen_cfg));
                }
                let sid = now_millis().to_string();
                req_obj.insert("sessionId".to_string(), Value::String(sid));
            }

            let step = translated_req
                .get("contents")
                .and_then(|v| v.as_array())
                .map(|a| a.len().max(1) * 2 - 1)
                .unwrap_or(1);
            let request_id = format!(
                "agent/{}/{}/{}/{}",
                Uuid::new_v4(),
                now_millis(),
                Uuid::new_v4(),
                step
            );

            translated_req = json!({
                "project": project_id,
                "model": clean_model,
                "userAgent": "antigravity",
                "requestId": request_id,
                "request": translated_req
            });
            decoder = StreamWireDecoder::Passthrough;
        }
        "gemini-cli" => {
            let project_id = ensure_cloudcode_project_id(state, "gemini-cli", conn).await;
            let action = if upstream_stream {
                "streamGenerateContent?alt=sse"
            } else {
                "generateContent"
            };
            let base = provider_info
                .map(|p| p.base_url.trim_end_matches('/'))
                .filter(|b| !b.is_empty())
                .unwrap_or(GEMINI_CLI_BASE_URL);
            urls = if base.ends_with("/v1internal") {
                vec![format!("{base}:{action}")]
            } else {
                vec![format!("{base}/v1internal:{action}")]
            };

            let ua = format!(
                "GeminiCLI/0.34.0/{clean_model} ({}; {}; terminal)",
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            put_header(&mut headers, "Content-Type", "application/json");
            put_header(&mut headers, "User-Agent", &ua);
            put_header(&mut headers, "X-Goog-Api-Client", GEMINI_CLI_API_CLIENT);
            put_header(
                &mut headers,
                "Accept",
                if upstream_stream {
                    "text/event-stream"
                } else {
                    "application/json"
                },
            );
            if let Some(tok) = conn.credential_secret() {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
            }
            if let Some(req_obj) = translated_req.as_object_mut() {
                strip_blacklisted_antigravity_fields(req_obj);
                ensure_gemini_thought_signatures(req_obj);
            }
            translated_req = json!({
                "project": project_id,
                "model": clean_model,
                "request": translated_req
            });
            decoder = StreamWireDecoder::Passthrough;
        }
        "codex" => {
            urls = vec![provider_info
                .map(|p| p.base_url.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("https://chatgpt.com/backend-api/codex/responses")
                .to_string()];
            put_header(&mut headers, "originator", "codex_cli_rs");
            put_header(&mut headers, "User-Agent", "codex_cli_rs/0.167.0");
            put_header(&mut headers, "version", "0.167.0");
            put_header(&mut headers, "OpenAI-Beta", "codex-1");
            put_header(&mut headers, "Accept", "text/event-stream");
            let sid = Uuid::new_v4().to_string();
            put_header(&mut headers, "session_id", &sid);
            if let Some(acc_id) = conn.specific_str("accountId") {
                if !acc_id.is_empty() {
                    put_header(&mut headers, "ChatGPT-Account-ID", acc_id);
                }
            }

            if let Some(obj) = translated_req.as_object_mut() {
                obj.insert("model".to_string(), Value::String(clean_model.to_string()));
                obj.insert("stream".to_string(), Value::Bool(true));
                obj.insert("store".to_string(), Value::Bool(false));
                let has_inst = obj
                    .get("instructions")
                    .and_then(|v| v.as_str())
                    .map(|s| !s.trim().is_empty())
                    .unwrap_or(false);
                if !has_inst {
                    obj.insert(
                        "instructions".to_string(),
                        Value::String(CODEX_DEFAULT_INSTRUCTIONS.to_string()),
                    );
                }
                if let Some(arr) = obj.get_mut("input").and_then(|v| v.as_array_mut()) {
                    arr.retain(|it| {
                        it.get("type").and_then(|v| v.as_str()) != Some("item_reference")
                    });
                    for item in arr.iter_mut() {
                        if let Some(mobj) = item.as_object_mut() {
                            if mobj.get("role").and_then(|v| v.as_str()) == Some("system") {
                                mobj.insert(
                                    "role".to_string(),
                                    Value::String("developer".to_string()),
                                );
                            }
                            if let Some(id_s) = mobj.get("id").and_then(|v| v.as_str()) {
                                if id_s.starts_with("rs_")
                                    || id_s.starts_with("fc_")
                                    || id_s.starts_with("resp_")
                                    || id_s.starts_with("msg_")
                                {
                                    mobj.remove("id");
                                }
                            }
                        }
                    }
                    if arr.is_empty() {
                        arr.push(json!({
                            "type": "message",
                            "role": "user",
                            "content": [{ "type": "input_text", "text": "..." }]
                        }));
                    }
                }
                let eff = thinking_override
                    .map(str::to_owned)
                    .or_else(|| {
                        obj.get("reasoning_effort")
                            .and_then(|v| v.as_str())
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| "low".to_string());
                if obj.get("reasoning").is_none() {
                    obj.insert(
                        "reasoning".to_string(),
                        json!({ "effort": eff, "summary": "auto" }),
                    );
                }
                for rm in [
                    "temperature",
                    "top_p",
                    "frequency_penalty",
                    "presence_penalty",
                    "logprobs",
                    "top_logprobs",
                    "n",
                    "seed",
                    "max_tokens",
                    "max_completion_tokens",
                    "max_output_tokens",
                    "user",
                    "stream_options",
                    "previous_response_id",
                    "reasoning_effort",
                ] {
                    obj.remove(rm);
                }
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "github" => {
            if let Some(tok) = resolve_github_copilot_token(state, conn).await {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
            }
            put_header(&mut headers, "copilot-integration-id", "vscode-chat");
            put_header(&mut headers, "editor-version", "vscode/1.99.0");
            put_header(&mut headers, "editor-plugin-version", "copilot-chat/0.26.7");
            put_header(&mut headers, "user-agent", "GitHubCopilotChat/0.26.7");
            put_header(&mut headers, "openai-intent", "conversation-panel");
            put_header(&mut headers, "x-github-api-version", "2025-05-01");
            put_header(&mut headers, "X-Initiator", "user");
            put_header(&mut headers, "anthropic-version", "2023-06-01");
            put_header(&mut headers, "x-request-id", &Uuid::new_v4().to_string());

            let base_url = urls
                .first()
                .map(|s| s.as_str())
                .unwrap_or("https://api.githubcopilot.com/chat/completions");
            if clean_model.to_ascii_lowercase().contains("claude") {
                urls = vec![base_url
                    .replace("/chat/completions", "/v1/messages")
                    .replace("/responses", "/v1/messages")];
            } else if clean_model.to_ascii_lowercase().contains("codex") {
                urls = vec![base_url
                    .replace("/chat/completions", "/responses")
                    .replace("/v1/messages", "/responses")];
            }

            let mlow = clean_model.to_ascii_lowercase();
            if mlow.contains("gpt-5")
                || mlow.starts_with("o1-")
                || mlow.starts_with("o3-")
                || mlow.starts_with("o4-")
            {
                if let Some(obj) = translated_req.as_object_mut() {
                    if let Some(mt) = obj.remove("max_tokens") {
                        obj.entry("max_completion_tokens".to_string()).or_insert(mt);
                    }
                }
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "vertex" | "vertex-partner" => {
            let (oauth_tok, pid_opt, api_key_opt) = resolve_vertex_oauth_token(state, conn).await;
            let project_id = pid_opt.unwrap_or_else(|| "default-project".to_string());
            let location = conn.specific_str("location").unwrap_or("us-central1");
            if low_prov == "vertex-partner" {
                let mut u = format!(
                    "https://aiplatform.googleapis.com/v1/projects/{project_id}/locations/global/endpoints/openapi/chat/completions"
                );
                if let Some(ak) = api_key_opt.as_deref() {
                    u.push_str(&format!("?key={ak}"));
                }
                urls = vec![u];
            } else {
                let action = if upstream_stream {
                    "streamGenerateContent?alt=sse"
                } else {
                    "generateContent"
                };
                if let Some(ak) = api_key_opt.as_deref() {
                    urls = vec![format!(
                        "https://aiplatform.googleapis.com/v1/projects/{project_id}/locations/{location}/publishers/google/models/{clean_model}:{action}{}key={ak}",
                        if upstream_stream { "&" } else { "?" }
                    )];
                } else {
                    urls = vec![format!(
                        "https://aiplatform.googleapis.com/v1/projects/{project_id}/locations/{location}/publishers/google/models/{clean_model}:{action}"
                    )];
                }
            }
            headers.remove("x-goog-api-key");
            if let Some(tok) = oauth_tok {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "azure" => {
            let endpoint = conn
                .specific_str("azureEndpoint")
                .or_else(|| conn.specific_str("baseUrl"))
                .unwrap_or("https://api.openai.com")
                .trim_end_matches('/');
            let api_version = conn
                .specific_str("apiVersion")
                .unwrap_or("2024-10-01-preview");
            let deployment = conn
                .specific_str("deployment")
                .filter(|s| !s.is_empty())
                .unwrap_or(clean_model);
            urls = vec![format!(
                "{endpoint}/openai/deployments/{deployment}/chat/completions?api-version={api_version}"
            )];
            if let Some(org) = conn.specific_str("organization") {
                if !org.is_empty() {
                    put_header(&mut headers, "OpenAI-Organization", org);
                }
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "bedrock" | "bedrock-xai" => {
            let region = conn
                .specific_str("region")
                .or_else(|| conn.specific_str("awsRegion"))
                .unwrap_or("us-east-1");
            let action = if upstream_stream {
                "invoke-with-response-stream"
            } else {
                "invoke"
            };
            let encoded_model = urlencoding::encode(clean_model);
            urls = vec![format!(
                "https://bedrock-runtime.{region}.amazonaws.com/model/{encoded_model}/{action}"
            )];
            put_header(
                &mut headers,
                "Accept",
                if upstream_stream {
                    "application/vnd.amazon.eventstream"
                } else {
                    "application/json"
                },
            );
            let is_claude = low_prov == "bedrock" || target_format == WireFormat::AnthropicMessages;
            if let Some(obj) = translated_req.as_object_mut() {
                obj.remove("model");
                obj.remove("stream");
                if is_claude {
                    obj.insert(
                        "anthropic_version".to_string(),
                        Value::String("bedrock-2023-05-31".to_string()),
                    );
                }
            }
            decoder = if upstream_stream {
                StreamWireDecoder::AwsEventStream {
                    claude_wire: is_claude,
                }
            } else {
                StreamWireDecoder::Passthrough
            };
        }
        "kiro" => {
            put_header(&mut headers, "Accept", "application/vnd.amazon.eventstream");
            put_header(
                &mut headers,
                "X-Amz-Target",
                "AmazonCodeWhispererStreamingService.GenerateAssistantResponse",
            );
            put_header(&mut headers, "x-amzn-kiro-agent-mode", "spec");
            put_header(
                &mut headers,
                "Amz-Sdk-Invocation-Id",
                &Uuid::new_v4().to_string(),
            );
            if let Some(tok) = conn.credential_secret() {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
                put_header(&mut headers, "x-amz-sso-bearer", tok);
            }
            translated_req = build_kiro_conversation_payload(clean_model, &translated_req, conn);
            decoder = StreamWireDecoder::KiroEventStream {
                model: clean_model.to_string(),
            };
        }
        "iflow" => {
            let ua = provider_info
                .and_then(|p| p.headers.get("User-Agent"))
                .map(String::as_str)
                .unwrap_or("iFlow-Cli");
            let session_id = format!("session-{}", Uuid::new_v4());
            let ts = now_millis().to_string();
            let secret = conn.credential_secret().unwrap_or("");
            let sig = if secret.is_empty() {
                String::new()
            } else {
                hmac_sha256_hex(
                    secret.as_bytes(),
                    format!("{ua}:{session_id}:{ts}").as_bytes(),
                )
            };
            put_header(&mut headers, "session-id", &session_id);
            put_header(&mut headers, "x-iflow-timestamp", &ts);
            put_header(&mut headers, "x-iflow-signature", &sig);
            decoder = StreamWireDecoder::Passthrough;
        }
        "mimo-free" => {
            if let Some(jwt) = resolve_mimo_free_jwt(state).await {
                put_header(&mut headers, "Authorization", &format!("Bearer {jwt}"));
            }
            put_header(
                &mut headers,
                "x-session-id",
                &format!("ses_{}", Uuid::new_v4().simple()),
            );
            if let Some(msgs) = translated_req
                .get_mut("messages")
                .and_then(|v| v.as_array_mut())
            {
                let has_marker = msgs.iter().any(|m| {
                    m.get("role").and_then(|v| v.as_str()) == Some("system")
                        && m.get("content")
                            .and_then(|v| v.as_str())
                            .map(|s| s.contains(MIMO_SYSTEM_MARKER))
                            .unwrap_or(false)
                });
                if !has_marker {
                    msgs.insert(
                        0,
                        json!({ "role": "system", "content": MIMO_SYSTEM_MARKER }),
                    );
                }
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "opencode" | "opencode-go" | "opencode-zen" => {
            let sid = generate_opencode_session_id();
            put_header(&mut headers, "User-Agent", "opencode/latest/2.2.5/cli");
            put_header(&mut headers, "x-opencode-client", "cli");
            put_header(&mut headers, "x-opencode-session", &sid);
            put_header(&mut headers, "x-opencode-session-id", &sid);
            put_header(&mut headers, "x-session-affinity", &sid);
            put_header(&mut headers, "x-session-id", &sid);
            put_header(&mut headers, "x-opencode-project", "global");
            put_header(
                &mut headers,
                "Accept",
                if upstream_stream {
                    "text/event-stream"
                } else {
                    "*/*"
                },
            );
            if low_prov == "opencode" {
                let base = provider_info
                    .map(|p| p.base_url.trim_end_matches('/'))
                    .filter(|b| !b.is_empty())
                    .unwrap_or("https://opencode.ai");
                let endpoint = match target_format {
                    WireFormat::OpenAiResponses => format!("{base}/inference/openai/v1/responses"),
                    WireFormat::AnthropicMessages => {
                        put_header(&mut headers, "anthropic-version", "2023-06-01");
                        format!("{base}/inference/v1/messages")
                    }
                    _ => format!("{base}/inference/openai/v1/chat/completions"),
                };
                urls = vec![endpoint];
                let is_resp = target_format == WireFormat::OpenAiResponses;
                let is_msg = target_format == WireFormat::AnthropicMessages;
                if is_resp {
                    if let Some(obj) = translated_req.as_object_mut() {
                        let fallback_max = obj
                            .remove("max_completion_tokens")
                            .or_else(|| obj.remove("max_tokens"));
                        if obj.get("max_output_tokens").is_none() {
                            if let Some(m) = fallback_max {
                                obj.insert("max_output_tokens".to_string(), m);
                            }
                        }
                        if obj
                            .get("input")
                            .and_then(|v| v.as_array())
                            .map(|a| a.is_empty())
                            .unwrap_or(true)
                        {
                            obj.insert(
                                "input".to_string(),
                                json!([{ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "..." }] }]),
                            );
                        }
                    }
                }
                apply_opencode_free_fingerprint(&mut translated_req, is_resp, is_msg);
            }
            if let Some(obj) = translated_req.as_object_mut() {
                if upstream_stream || low_prov == "opencode" {
                    obj.insert("stream".to_string(), Value::Bool(true));
                }
                if target_format == WireFormat::OpenAiResponses {
                    obj.insert("store".to_string(), Value::Bool(false));
                }
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "codebuddy-cn" | "codebuddy-intl" => {
            if let Some(obj) = translated_req.as_object_mut() {
                obj.insert("stream".to_string(), Value::Bool(true));
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "commandcode" => {
            put_header(&mut headers, "x-session-id", &Uuid::new_v4().to_string());
            if let Some(obj) = translated_req.as_object_mut() {
                obj.insert("stream".to_string(), Value::Bool(true));
            }
            decoder = StreamWireDecoder::CommandCodeNdjson {
                model: clean_model.to_string(),
            };
        }
        "zed" => {
            put_header(&mut headers, "User-Agent", "dardcor-code/zed");
            put_header(&mut headers, "Content-Type", "application/json");
            put_header(&mut headers, "x-zed-version", "0.200.0");
            put_header(&mut headers, "x-zed-client-supports-status", "true");
            put_header(&mut headers, "x-zed-client-supports-stream-ended", "true");
            put_header(
                &mut headers,
                "x-zed-client-supports-status-messages",
                "true",
            );
            put_header(
                &mut headers,
                "x-zed-client-supports-stream-ended-request-completion-status",
                "true",
            );
            put_header(&mut headers, "x-zed-client-supports-x-ai", "true");
            if let Some(tok) = conn.credential_secret() {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
            }

            let zed_provider =
                normalize_zed_provider(conn.specific_str("zedProvider"), clean_model);
            let thread_id = translated_req
                .get("thread_id")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            let prompt_id = translated_req
                .get("prompt_id")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| Uuid::new_v4().to_string());

            let provider_request = if translated_req.get("provider_request").is_some() {
                translated_req["provider_request"].clone()
            } else {
                let mut inner = translated_req.clone();
                if let Some(obj) = inner.as_object_mut() {
                    obj.remove("thread_id");
                    obj.remove("prompt_id");
                    obj.insert("model".to_string(), Value::String(clean_model.to_string()));
                    obj.insert("stream".to_string(), Value::Bool(true));
                }
                inner
            };

            translated_req = json!({
                "thread_id": thread_id,
                "prompt_id": prompt_id,
                "provider": zed_provider,
                "model": clean_model,
                "provider_request": provider_request
            });
            decoder = StreamWireDecoder::ZedNdjson {
                model: clean_model.to_string(),
            };
        }
        "windsurf" => {
            put_header(&mut headers, "Content-Type", "application/grpc-web+proto");
            put_header(&mut headers, "Accept", "application/grpc-web+proto");
            put_header(&mut headers, "User-Agent", "windsurf/3.14.0");
            put_header(&mut headers, "X-Grpc-Web", "1");
            if let Some(tok) = conn.credential_secret() {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
            }
            if let Some(obj) = translated_req.as_object_mut() {
                obj.insert("model".to_string(), Value::String(clean_model.to_string()));
            }
            decoder = StreamWireDecoder::GrpcWebFrames {
                model: clean_model.to_string(),
            };
        }
        "trae" => {
            let lang = conn.specific_str("appLanguage").unwrap_or("en");
            let region = conn.specific_str("userRegion").unwrap_or("US");
            if let Some(tok) = conn.credential_secret() {
                put_header(
                    &mut headers,
                    "Authorization",
                    &format!("Cloud-IDE-JWT {tok}"),
                );
            }
            put_header(&mut headers, "Content-Type", "application/json");
            put_header(&mut headers, "X-Trae-Client-Type", "web");
            put_header(&mut headers, "X-Preferenced-Language", lang);
            put_header(&mut headers, "x-user-region", region);
            put_header(&mut headers, "Referer", "https://solo.trae.ai/");
            put_header(
                &mut headers,
                "Accept",
                if upstream_stream {
                    "text/event-stream"
                } else {
                    "application/json"
                },
            );
            if translated_req.get("query").is_none() {
                let msgs = translated_req
                    .get("messages")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let query = flatten_trae_query(&msgs);
                let low_m = clean_model.to_ascii_lowercase();
                let (mode, strategy, model_name) =
                    if matches!(low_m.as_str(), "work" | "auto-work" | "solo-work") {
                        ("work", "auto", "")
                    } else if low_m.is_empty() || low_m == "auto" {
                        ("code", "auto", "")
                    } else {
                        ("code", "manual", clean_model)
                    };
                translated_req = json!({
                    "query": query,
                    "mode": mode,
                    "strategy": strategy,
                    "model_name": model_name,
                    "session_id": Uuid::new_v4().to_string(),
                    "stream": true,
                    "common_params": {
                        "language": "en-us",
                        "app_language": lang,
                        "region": region
                    }
                });
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "minimax-code" => {
            put_header(&mut headers, "Content-Type", "application/json");
            put_header(
                &mut headers,
                "Accept",
                if upstream_stream {
                    "text/event-stream"
                } else {
                    "application/json"
                },
            );
            if let Some(tok) = conn.credential_secret() {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
            }
            if let Some(obj) = translated_req.as_object_mut() {
                obj.insert("model".to_string(), Value::String(clean_model.to_string()));
                obj.insert("stream".to_string(), Value::Bool(upstream_stream));
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "xiaomi-mimo" => {
            put_header(&mut headers, "Content-Type", "application/json");
            put_header(
                &mut headers,
                "Accept",
                if upstream_stream {
                    "text/event-stream"
                } else {
                    "application/json"
                },
            );
            if let Some(tok) = conn.credential_secret() {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
            }
            let bare = clean_model.rsplit('/').next().unwrap_or(clean_model);
            let is_preview = matches!(bare, "mimo-x-pro-preview" | "mimo-x-flash-preview");
            if is_preview {
                urls = vec!["https://api.xiaomimimo.com/api/route/chat/completions".to_string()];
            }
            if let Some(obj) = translated_req.as_object_mut() {
                obj.insert("model".to_string(), Value::String(clean_model.to_string()));
                obj.insert("stream".to_string(), Value::Bool(upstream_stream));
                if is_preview {
                    if obj.get("thinking").is_none() {
                        obj.insert("thinking".to_string(), json!({ "type": "enabled" }));
                    }
                    if obj.get("temperature").is_none() {
                        obj.insert("temperature".to_string(), json!(1.0));
                    }
                    if obj.get("top_p").is_none() {
                        obj.insert("top_p".to_string(), json!(0.95));
                    }
                    if obj.get("max_tokens").is_none() {
                        obj.insert("max_tokens".to_string(), json!(4096));
                    }
                }
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "qoder" => {
            put_header(&mut headers, "Content-Type", "application/json");
            put_header(
                &mut headers,
                "Accept",
                if upstream_stream {
                    "text/event-stream"
                } else {
                    "application/json"
                },
            );
            put_header(&mut headers, "x-request-id", &Uuid::new_v4().to_string());
            put_header(&mut headers, "x-client-type", "qoder");
            if let Some(tok) = conn.credential_secret() {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
            }
            if let Some(obj) = translated_req.as_object_mut() {
                obj.insert("model".to_string(), Value::String(clean_model.to_string()));
                obj.insert("stream".to_string(), Value::Bool(true));
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "grok-cli" => {
            let session_id = Uuid::new_v4().to_string();
            let req_id = Uuid::new_v4().to_string();
            put_header(&mut headers, "Content-Type", "application/json");
            put_header(&mut headers, "Accept", "text/event-stream");
            put_header(&mut headers, "x-grok-client-identifier", "grok-cli");
            put_header(&mut headers, "x-grok-client-version", "1.0.0");
            put_header(&mut headers, "x-grok-session-id", &session_id);
            put_header(&mut headers, "x-grok-conv-id", &session_id);
            put_header(&mut headers, "x-grok-req-id", &req_id);
            put_header(&mut headers, "x-grok-turn-idx", "1");
            put_header(&mut headers, "x-grok-model-override", clean_model);
            if let Some(tok) = conn.credential_secret() {
                put_header(&mut headers, "Authorization", &format!("Bearer {tok}"));
            }
            if let Some(obj) = translated_req.as_object_mut() {
                let needs_input = obj
                    .get("input")
                    .and_then(|v| v.as_array())
                    .map(|a| a.is_empty())
                    .unwrap_or(true);
                if needs_input {
                    let converted = obj
                        .remove("messages")
                        .and_then(|v| v.as_array().cloned())
                        .map(|msgs| {
                            msgs.into_iter()
                                .map(|m| {
                                    let role = m
                                        .get("role")
                                        .and_then(|v| v.as_str())
                                        .unwrap_or("user")
                                        .to_string();
                                    let content = m
                                        .get("content")
                                        .cloned()
                                        .unwrap_or_else(|| Value::String(String::new()));
                                    json!({ "type": "message", "role": role, "content": content })
                                })
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_else(|| {
                            vec![json!({ "type": "message", "role": "user", "content": "..." })]
                        });
                    obj.insert("input".to_string(), Value::Array(converted));
                }
                if let Some(arr) = obj.get_mut("input").and_then(|v| v.as_array_mut()) {
                    for item in arr.iter_mut() {
                        if let Some(mobj) = item.as_object_mut() {
                            if let Some(id_s) = mobj.get("id").and_then(|v| v.as_str()) {
                                if id_s.starts_with("rs_")
                                    || id_s.starts_with("fc_")
                                    || id_s.starts_with("resp_")
                                    || id_s.starts_with("msg_")
                                {
                                    mobj.remove("id");
                                }
                            }
                        }
                    }
                }
                obj.insert("model".to_string(), Value::String(clean_model.to_string()));
                obj.insert("stream".to_string(), Value::Bool(true));
                obj.insert("store".to_string(), Value::Bool(false));
                const ALLOW: &[&str] = &[
                    "model",
                    "input",
                    "instructions",
                    "tools",
                    "tool_choice",
                    "stream",
                    "store",
                    "reasoning",
                    "include",
                    "temperature",
                    "top_p",
                    "max_output_tokens",
                    "parallel_tool_calls",
                    "text",
                    "metadata",
                    "prompt_cache_key",
                ];
                obj.retain(|k, _| ALLOW.contains(&k.as_str()));
            }
            decoder = StreamWireDecoder::Passthrough;
        }
        "ollama-local" => {
            let host = custom_node
                .and_then(|n| n.base_url.as_deref())
                .or_else(|| conn.specific_str("baseUrl"))
                .unwrap_or("http://127.0.0.1:11434")
                .trim_end_matches('/');
            urls = vec![if host.ends_with("/api/chat") {
                host.to_string()
            } else {
                format!("{host}/api/chat")
            }];
            decoder = StreamWireDecoder::Passthrough;
        }
        _ => {
            decoder = StreamWireDecoder::Passthrough;
        }
    }

    let body_bytes = if matches!(decoder, StreamWireDecoder::GrpcWebFrames { .. }) {
        let json_bytes = serde_json::to_vec(&translated_req).unwrap_or_default();
        let mut framed = Vec::with_capacity(5 + json_bytes.len());
        framed.push(0x00);
        framed.extend_from_slice(&(json_bytes.len() as u32).to_be_bytes());
        framed.extend_from_slice(&json_bytes);
        framed
    } else {
        serde_json::to_vec(&translated_req).unwrap_or_default()
    };

    Ok(PreparedUpstream {
        urls,
        headers,
        body_bytes,
        body_for_log: translated_req,
        upstream_stream,
        target_format,
        decoder,
    })
}

#[derive(Default)]
pub struct EventStreamDecoderState {
    buf: Vec<u8>,
}

impl EventStreamDecoderState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed_and_decode(&mut self, bytes: &[u8], decoder: &StreamWireDecoder) -> Vec<Vec<u8>> {
        match decoder {
            StreamWireDecoder::Passthrough => vec![bytes.to_vec()],
            StreamWireDecoder::AwsEventStream { claude_wire } => {
                self.buf.extend_from_slice(bytes);
                let mut out = Vec::new();
                for frame in self.drain_aws_frames() {
                    if let Some((headers, payload)) = parse_aws_eventstream_frame(&frame) {
                        if let Ok(val) = serde_json::from_slice::<Value>(&payload) {
                            let event_type = headers
                                .get(":event-type")
                                .map(String::as_str)
                                .unwrap_or("chunk");
                            let msg_type = headers
                                .get(":message-type")
                                .map(String::as_str)
                                .unwrap_or("event");
                            if msg_type == "exception" || msg_type == "error" {
                                let err_line = format!("data: {}\n\n", val);
                                out.push(err_line.into_bytes());
                                continue;
                            }
                            if let Some(b64) = val.get("bytes").and_then(|v| v.as_str()) {
                                if let Ok(decoded) = B64_STD.decode(b64.as_bytes()) {
                                    if let Ok(inner) = serde_json::from_slice::<Value>(&decoded) {
                                        if *claude_wire {
                                            let ev = inner
                                                .get("type")
                                                .and_then(|v| v.as_str())
                                                .unwrap_or(event_type);
                                            out.push(
                                                format!("event: {ev}\ndata: {inner}\n\n")
                                                    .into_bytes(),
                                            );
                                        } else {
                                            out.push(format!("data: {inner}\n\n").into_bytes());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                out
            }
            StreamWireDecoder::KiroEventStream { model } => {
                self.buf.extend_from_slice(bytes);
                let mut out = Vec::new();
                for frame in self.drain_aws_frames() {
                    if let Some((headers, payload)) = parse_aws_eventstream_frame(&frame) {
                        if let Ok(val) = serde_json::from_slice::<Value>(&payload) {
                            let ev = headers.get(":event-type").map(String::as_str).unwrap_or("");
                            if let Some(content) = val.get("content").and_then(|v| v.as_str()) {
                                if !content.is_empty() {
                                    let delta = if ev == "reasoningContentEvent" {
                                        json!({ "reasoning_content": content })
                                    } else {
                                        json!({ "content": content })
                                    };
                                    let chunk = json!({
                                        "id": "chatcmpl-kiro",
                                        "object": "chat.completion.chunk",
                                        "created": now_secs(),
                                        "model": model,
                                        "choices": [{ "index": 0, "delta": delta, "finish_reason": Value::Null }]
                                    });
                                    out.push(format!("data: {chunk}\n\n").into_bytes());
                                }
                            } else if ev == "messageStopEvent" {
                                let chunk = json!({
                                    "id": "chatcmpl-kiro",
                                    "object": "chat.completion.chunk",
                                    "created": now_secs(),
                                    "model": model,
                                    "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }]
                                });
                                out.push(format!("data: {chunk}\n\ndata: [DONE]\n\n").into_bytes());
                            }
                        }
                    }
                }
                out
            }
            StreamWireDecoder::CommandCodeNdjson { model }
            | StreamWireDecoder::ZedNdjson { model } => {
                self.buf.extend_from_slice(bytes);
                let mut out = Vec::new();
                while let Some(pos) = self.buf.iter().position(|&b| b == b'\n') {
                    let line_bytes: Vec<u8> = self.buf.drain(..=pos).collect();
                    let line = String::from_utf8_lossy(&line_bytes).trim().to_string();
                    let payload = line.strip_prefix("data:").map(str::trim).unwrap_or(&line);
                    if payload.is_empty() || payload == "[DONE]" {
                        if payload == "[DONE]" {
                            out.push(b"data: [DONE]\n\n".to_vec());
                        }
                        continue;
                    }
                    if let Ok(val) = serde_json::from_str::<Value>(payload) {
                        if val.get("choices").is_some() {
                            out.push(format!("data: {val}\n\n").into_bytes());
                        } else if let Some(txt) = val
                            .get("delta")
                            .and_then(|d| d.get("text"))
                            .or_else(|| val.get("text"))
                            .or_else(|| val.get("content"))
                            .or_else(|| {
                                val.get("event")
                                    .and_then(|e| e.get("delta"))
                                    .and_then(|d| d.get("text"))
                            })
                            .and_then(|v| v.as_str())
                        {
                            let chunk = json!({
                                "id": "chatcmpl-ndjson",
                                "object": "chat.completion.chunk",
                                "created": now_secs(),
                                "model": model,
                                "choices": [{ "index": 0, "delta": { "content": txt }, "finish_reason": Value::Null }]
                            });
                            out.push(format!("data: {chunk}\n\n").into_bytes());
                        }
                    }
                }
                out
            }
            StreamWireDecoder::GrpcWebFrames { model } => {
                self.buf.extend_from_slice(bytes);
                let mut out = Vec::new();
                while self.buf.len() >= 5 {
                    let flag = self.buf[0];
                    let len =
                        u32::from_be_bytes([self.buf[1], self.buf[2], self.buf[3], self.buf[4]])
                            as usize;
                    if self.buf.len() < 5 + len {
                        break;
                    }
                    self.buf.drain(..5);
                    let payload: Vec<u8> = self.buf.drain(..len).collect();
                    if flag == 0x00 {
                        let txt = String::from_utf8_lossy(&payload);
                        let clean: String = txt
                            .chars()
                            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
                            .collect();
                        if !clean.is_empty() {
                            let chunk = json!({
                                "id": "chatcmpl-grpc",
                                "object": "chat.completion.chunk",
                                "created": now_secs(),
                                "model": model,
                                "choices": [{ "index": 0, "delta": { "content": clean }, "finish_reason": Value::Null }]
                            });
                            out.push(format!("data: {chunk}\n\n").into_bytes());
                        }
                    }
                }
                out
            }
        }
    }

    fn drain_aws_frames(&mut self) -> Vec<Vec<u8>> {
        let mut frames = Vec::new();
        while self.buf.len() >= 16 {
            let total_len =
                u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]) as usize;
            if !(16..=24 * 1024 * 1024).contains(&total_len) {
                self.buf.clear();
                break;
            }
            if self.buf.len() < total_len {
                break;
            }
            frames.push(self.buf.drain(..total_len).collect());
        }
        frames
    }
}

pub fn parse_aws_eventstream_frame(data: &[u8]) -> Option<(HashMap<String, String>, Vec<u8>)> {
    if data.len() < 16 {
        return None;
    }
    let total_len = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let headers_len = u32::from_be_bytes([data[4], data[5], data[6], data[7]]) as usize;
    if total_len != data.len() || 12 + headers_len > total_len.saturating_sub(4) {
        return None;
    }
    let mut headers = HashMap::new();
    let mut off = 12usize;
    let header_end = 12 + headers_len;
    while off < header_end {
        let name_len = *data.get(off)? as usize;
        off += 1;
        if off + name_len + 1 > header_end {
            break;
        }
        let name = String::from_utf8_lossy(&data[off..off + name_len]).to_string();
        off += name_len;
        let val_type = *data.get(off)?;
        off += 1;
        match val_type {
            0 | 1 => {}
            2 => off += 1,
            3 => off += 2,
            4 => off += 4,
            5 | 8 => off += 8,
            6 | 7 => {
                if off + 2 > header_end {
                    break;
                }
                let vlen = u16::from_be_bytes([data[off], data[off + 1]]) as usize;
                off += 2;
                if off + vlen > header_end {
                    break;
                }
                if val_type == 7 {
                    let s = String::from_utf8_lossy(&data[off..off + vlen]).to_string();
                    headers.insert(name, s);
                }
                off += vlen;
            }
            9 => off += 16,
            _ => break,
        }
    }
    let payload_end = total_len - 4;
    let payload = if header_end <= payload_end {
        data[header_end..payload_end].to_vec()
    } else {
        Vec::new()
    };
    Some((headers, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_conn(provider: &str) -> ProviderConnection {
        ProviderConnection {
            id: "conn_1".to_string(),
            provider: provider.to_string(),
            auth_type: "oauth".to_string(),
            name: Some("test".to_string()),
            email: None,
            api_key: None,
            access_token: Some("tok_test_123".to_string()),
            refresh_token: Some("ref_test_123".to_string()),
            expires_at: None,
            priority: 1,
            is_active: true,
            provider_specific_data: Some(json!({ "projectId": "proj_123" })),
            test_status: None,
            last_error: None,
            rate_limited_until: None,
            created_at: None,
            updated_at: None,
            extra: HashMap::new(),
        }
    }

    #[tokio::test]
    async fn test_antigravity_cloudcode_url_and_envelope() {
        let state = AppState::in_memory();
        let conn = test_conn("antigravity");
        let prov = state.registry.get("antigravity");
        let (clean, effort) = resolve_upstream_model("antigravity", prov, "gemini-4-carbon-high");
        assert_eq!(clean, "gemini-4-carbon-high");
        assert_eq!(effort.as_deref(), Some("high"));

        let gem_body = json!({
            "contents": [{ "role": "user", "parts": [{ "text": "hello" }] }],
            "generationConfig": { "maxOutputTokens": 99999 }
        });
        let prep = prepare_upstream_request(
            &state,
            "antigravity",
            prov,
            None,
            &conn,
            &clean,
            effort.as_deref(),
            vec!["https://daily-cloudcode-pa.googleapis.com".to_string()],
            HeaderMap::new(),
            gem_body,
            WireFormat::Gemini,
            true,
        )
        .await
        .unwrap();

        assert_eq!(
            prep.urls[0],
            "https://daily-cloudcode-pa.googleapis.com/v1internal:streamGenerateContent?alt=sse"
        );
        assert_eq!(prep.body_for_log["project"], "proj_123");
        assert_eq!(prep.body_for_log["model"], "gemini-4-carbon-high");
        assert_eq!(prep.body_for_log["userAgent"], "antigravity");
        assert_eq!(
            prep.body_for_log["request"]["generationConfig"]["maxOutputTokens"],
            64000
        );
        assert!(prep.body_for_log["requestId"]
            .as_str()
            .unwrap()
            .starts_with("agent/"));
    }

    #[test]
    fn test_aws_eventstream_frame_decode() {
        let header_name = b":event-type";
        let header_val = b"chunk";
        let mut hdr = Vec::new();
        hdr.push(header_name.len() as u8);
        hdr.extend_from_slice(header_name);
        hdr.push(7u8);
        hdr.extend_from_slice(&(header_val.len() as u16).to_be_bytes());
        hdr.extend_from_slice(header_val);
        let inner = B64_STD
            .encode(br#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"hi"}}"#);
        let payload = serde_json::to_vec(&json!({ "bytes": inner })).unwrap();
        let total_len = 12 + hdr.len() + payload.len() + 4;
        let mut frame = Vec::with_capacity(total_len);
        frame.extend_from_slice(&(total_len as u32).to_be_bytes());
        frame.extend_from_slice(&(hdr.len() as u32).to_be_bytes());
        frame.extend_from_slice(&0u32.to_be_bytes());
        frame.extend_from_slice(&hdr);
        frame.extend_from_slice(&payload);
        frame.extend_from_slice(&0u32.to_be_bytes());

        let mut dec = EventStreamDecoderState::new();
        let chunks = dec.feed_and_decode(
            &frame,
            &StreamWireDecoder::AwsEventStream { claude_wire: true },
        );
        let joined = String::from_utf8_lossy(&chunks.concat()).to_string();
        assert!(joined.contains("content_block_delta"));
        assert!(joined.contains("\"text\":\"hi\""));
    }

    #[tokio::test]
    async fn test_opencode_beam_free_uses_v2_inference_chat_endpoint_and_headers() {
        let state = AppState::in_memory();
        let prov = state.registry.get("opencode");
        let conn = test_conn("opencode");
        let prep = prepare_upstream_request(
            &state,
            "opencode",
            prov,
            None,
            &conn,
            "beam-free",
            None,
            vec!["https://opencode.ai".to_string()],
            HeaderMap::new(),
            json!({
                "model": "beam-free",
                "messages": [{ "role": "user", "content": "hi" }]
            }),
            WireFormat::OpenAiChat,
            true,
        )
        .await
        .unwrap();

        assert_eq!(
            prep.urls[0],
            "https://opencode.ai/inference/openai/v1/chat/completions"
        );
        assert_eq!(
            prep.headers.get("user-agent").and_then(|v| v.to_str().ok()),
            Some("opencode/latest/2.2.5/cli")
        );
        assert!(prep.headers.contains_key("x-opencode-session"));
        assert!(prep.headers.contains_key("x-opencode-session-id"));
        let sys = prep.body_for_log["messages"][0]["content"]
            .as_str()
            .unwrap_or("");
        assert!(sys.contains("<env>"));
        assert!(prep.body_for_log["tools"].as_array().unwrap().len() >= 2);
    }

    #[tokio::test]
    async fn test_opencode_responses_models_route_to_responses_endpoint() {
        let state = AppState::in_memory();
        let prov = state.registry.get("opencode");
        let conn = test_conn("opencode");
        for model in ["tinsel-alpha-free", "subq-savant-1.4-free"] {
            let fmt = effective_target_format("opencode", model, WireFormat::OpenAiChat);
            assert_eq!(fmt, WireFormat::OpenAiResponses);
            let prep = prepare_upstream_request(
                &state,
                "opencode",
                prov,
                None,
                &conn,
                model,
                None,
                vec!["https://opencode.ai".to_string()],
                HeaderMap::new(),
                json!({
                    "model": model,
                    "input": [{ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "hi" }] }]
                }),
                fmt,
                true,
            )
            .await
            .unwrap();
            assert_eq!(
                prep.urls[0],
                "https://opencode.ai/inference/openai/v1/responses"
            );
            assert_eq!(prep.body_for_log["store"], false);
            assert_eq!(prep.body_for_log["stream"], true);
            assert!(prep.body_for_log["instructions"]
                .as_str()
                .unwrap_or("")
                .contains("<env>"));
        }
    }

    #[tokio::test]
    async fn test_zed_provider_request_envelope() {
        let state = AppState::in_memory();
        let prov = state.registry.get("zed");
        let conn = test_conn("zed");
        let prep = prepare_upstream_request(
            &state,
            "zed",
            prov,
            None,
            &conn,
            "claude-sonnet-4-5",
            None,
            vec!["https://cloud.zed.dev/completions".to_string()],
            HeaderMap::new(),
            json!({
                "model": "claude-sonnet-4-5",
                "messages": [{ "role": "user", "content": "hi" }],
                "stream": true
            }),
            WireFormat::OpenAiChat,
            true,
        )
        .await
        .unwrap();

        assert_eq!(prep.body_for_log["provider"], "Anthropic");
        assert_eq!(prep.body_for_log["model"], "claude-sonnet-4-5");
        assert!(prep.body_for_log["thread_id"].as_str().is_some());
        assert!(prep.body_for_log["prompt_id"].as_str().is_some());
        assert!(prep.body_for_log["provider_request"].is_object());
        assert_eq!(
            prep.headers
                .get("x-zed-client-supports-status-messages")
                .and_then(|v| v.to_str().ok()),
            Some("true")
        );
    }

    #[tokio::test]
    async fn test_windsurf_model_alias_and_grpc_headers() {
        let state = AppState::in_memory();
        let prov = state.registry.get("windsurf");
        let conn = test_conn("windsurf");

        let (m1, _) = resolve_upstream_model("windsurf", prov, "claude-opus-4.5");
        assert_eq!(m1, "MODEL_CLAUDE_4_5_OPUS");
        let (m2, _) = resolve_upstream_model("windsurf", prov, "claude-sonnet-4.5-thinking");
        assert_eq!(m2, "MODEL_PRIVATE_3");
        let (m3, _) = resolve_upstream_model("windsurf", prov, "gpt-5.2");
        assert_eq!(m3, "MODEL_GPT_5_2_MEDIUM");

        let prep = prepare_upstream_request(
            &state,
            "windsurf",
            prov,
            None,
            &conn,
            &m1,
            None,
            vec!["https://server.codeium.com/exa.language_server_pb.LanguageServerService/GetChatMessage".to_string()],
            HeaderMap::new(),
            json!({ "model": m1, "messages": [{ "role": "user", "content": "hi" }] }),
            WireFormat::OpenAiChat,
            true,
        )
        .await
        .unwrap();

        assert_eq!(
            prep.headers
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("application/grpc-web+proto")
        );
        assert_eq!(
            prep.headers.get("x-grpc-web").and_then(|v| v.to_str().ok()),
            Some("1")
        );
        assert_eq!(
            prep.headers.get("user-agent").and_then(|v| v.to_str().ok()),
            Some("windsurf/3.14.0")
        );
    }

    #[tokio::test]
    async fn test_trae_minimax_mimo_qoder_grok_cli_headers_and_bodies() {
        let state = AppState::in_memory();

        let trae_conn = test_conn("trae");
        let trae_prep = prepare_upstream_request(
            &state,
            "trae",
            state.registry.get("trae"),
            None,
            &trae_conn,
            "claude-sonnet-4.5",
            None,
            vec!["https://core-normal.trae.ai/api/remote/v1/chat".to_string()],
            HeaderMap::new(),
            json!({ "messages": [{ "role": "user", "content": "hello trae" }] }),
            WireFormat::OpenAiChat,
            true,
        )
        .await
        .unwrap();
        assert_eq!(
            trae_prep
                .headers
                .get("authorization")
                .and_then(|v| v.to_str().ok()),
            Some("Cloud-IDE-JWT tok_test_123")
        );
        assert_eq!(
            trae_prep
                .headers
                .get("x-trae-client-type")
                .and_then(|v| v.to_str().ok()),
            Some("web")
        );
        assert!(trae_prep.body_for_log["query"]
            .as_str()
            .unwrap_or("")
            .contains("hello trae"));

        let mimo_conn = test_conn("xiaomi-mimo");
        let mimo_prep = prepare_upstream_request(
            &state,
            "xiaomi-mimo",
            state.registry.get("xiaomi-mimo"),
            None,
            &mimo_conn,
            "mimo-x-pro-preview",
            None,
            vec!["https://api.xiaomimimo.com/v1/chat/completions".to_string()],
            HeaderMap::new(),
            json!({ "model": "mimo-x-pro-preview", "messages": [{ "role": "user", "content": "hi" }] }),
            WireFormat::OpenAiChat,
            true,
        )
        .await
        .unwrap();
        assert_eq!(
            mimo_prep.urls[0],
            "https://api.xiaomimimo.com/api/route/chat/completions"
        );
        assert_eq!(mimo_prep.body_for_log["thinking"]["type"], "enabled");

        let qoder_conn = test_conn("qoder");
        let qoder_prep = prepare_upstream_request(
            &state,
            "qoder",
            state.registry.get("qoder"),
            None,
            &qoder_conn,
            "qoder-pro",
            None,
            vec!["https://api.qoder.sh/v1/chat/completions".to_string()],
            HeaderMap::new(),
            json!({ "messages": [{ "role": "user", "content": "hi" }] }),
            WireFormat::OpenAiChat,
            true,
        )
        .await
        .unwrap();
        assert!(qoder_prep.headers.contains_key("x-request-id"));
        assert_eq!(qoder_prep.body_for_log["model"], "qoder-pro");

        let grok_conn = test_conn("grok-cli");
        let grok_prep = prepare_upstream_request(
            &state,
            "grok-cli",
            state.registry.get("grok-cli"),
            None,
            &grok_conn,
            "grok-4",
            None,
            vec!["https://api.x.ai/v1/responses".to_string()],
            HeaderMap::new(),
            json!({ "messages": [{ "role": "user", "content": "hi grok" }], "extra_junk": 1 }),
            WireFormat::OpenAiResponses,
            true,
        )
        .await
        .unwrap();
        assert!(grok_prep.headers.contains_key("x-grok-session-id"));
        assert!(grok_prep.headers.contains_key("x-grok-req-id"));
        assert!(grok_prep.body_for_log["input"].is_array());
        assert!(grok_prep.body_for_log.get("extra_junk").is_none());
    }
}
