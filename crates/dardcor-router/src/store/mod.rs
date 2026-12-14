/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use parking_lot::RwLock;
use ring::digest::{digest, SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use uuid::Uuid;

pub type ComboConfig = ComboRecord;
pub type ProxyPool = ProxyPoolRecord;
pub type CustomProviderNode = ProviderNode;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouterSettings {
    #[serde(default)]
    pub require_api_key: bool,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub default_model: Option<String>,
    #[serde(default)]
    pub cloud_enabled: bool,
    #[serde(default)]
    pub token_saver_enabled: bool,
    #[serde(default = "default_true")]
    pub prompt_cache_enabled: bool,
    #[serde(default = "default_true")]
    pub enable_translator: bool,
    #[serde(default = "default_off")]
    pub caveman_mode: String,
    #[serde(default = "default_off")]
    pub ponytail_mode: String,
    #[serde(default)]
    pub rtk_filters: Vec<String>,
    #[serde(default = "default_true")]
    pub identity_sanitizer_enabled: bool,
    #[serde(default = "default_true")]
    pub enable_observability: bool,
    #[serde(default = "default_fallback_strategy")]
    pub fallback_strategy: String,
    #[serde(default = "default_sticky_limit")]
    pub sticky_round_robin_limit: u32,
    #[serde(default = "default_combo_strategy")]
    pub combo_strategy: String,
    #[serde(default = "default_sticky_limit")]
    pub combo_sticky_limit: u32,
    #[serde(default)]
    pub vision_adapter_enabled: bool,
    #[serde(default)]
    pub vision_fallback_models: Vec<String>,
    #[serde(default)]
    pub audio_adapter_enabled: bool,
    #[serde(default)]
    pub audio_fallback_models: Vec<String>,
    #[serde(default)]
    pub outbound_proxy_enabled: bool,
    #[serde(default)]
    pub outbound_proxy_url: Option<String>,
    #[serde(default)]
    pub outbound_no_proxy: Option<String>,
    #[serde(default)]
    pub require_login: bool,
    #[serde(default)]
    pub password_hash: Option<String>,
    #[serde(default)]
    pub tunnel_dashboard_access: bool,
    #[serde(default = "default_locale")]
    pub locale: String,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

fn default_port() -> u16 {
    25128
}

fn default_off() -> String {
    "off".to_string()
}

fn default_fallback_strategy() -> String {
    "fill-first".to_string()
}

fn default_combo_strategy() -> String {
    "fallback".to_string()
}

fn default_sticky_limit() -> u32 {
    3
}

fn default_locale() -> String {
    "en".to_string()
}

impl Default for RouterSettings {
    fn default() -> Self {
        Self {
            require_api_key: false,
            port: 25128,
            default_model: None,
            cloud_enabled: false,
            token_saver_enabled: false,
            prompt_cache_enabled: true,
            enable_translator: true,
            caveman_mode: default_off(),
            ponytail_mode: default_off(),
            rtk_filters: Vec::new(),
            identity_sanitizer_enabled: true,
            enable_observability: true,
            fallback_strategy: default_fallback_strategy(),
            sticky_round_robin_limit: default_sticky_limit(),
            combo_strategy: default_combo_strategy(),
            combo_sticky_limit: default_sticky_limit(),
            vision_adapter_enabled: false,
            vision_fallback_models: Vec::new(),
            audio_adapter_enabled: false,
            audio_fallback_models: Vec::new(),
            outbound_proxy_enabled: false,
            outbound_proxy_url: None,
            outbound_no_proxy: None,
            require_login: false,
            password_hash: None,
            tunnel_dashboard_access: false,
            locale: default_locale(),
            extra: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConnection {
    pub id: String,
    pub provider: String,
    #[serde(default = "default_auth_type")]
    pub auth_type: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub priority: i32,
    #[serde(default = "default_true")]
    pub is_active: bool,
    #[serde(default)]
    pub provider_specific_data: Option<Value>,
    #[serde(default)]
    pub test_status: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub rate_limited_until: Option<u64>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

fn default_auth_type() -> String {
    "apikey".to_string()
}

fn default_true() -> bool {
    true
}

impl ProviderConnection {
    pub fn credential_secret(&self) -> Option<&str> {
        self.access_token
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| self.api_key.as_deref().filter(|s| !s.trim().is_empty()))
    }

    pub fn custom_base_url(&self) -> Option<&str> {
        self.provider_specific_data
            .as_ref()
            .and_then(|v| v.get("baseUrl").or_else(|| v.get("base_url")))
            .and_then(|v| v.as_str())
            .or_else(|| {
                self.extra
                    .get("baseUrl")
                    .or_else(|| self.extra.get("base_url"))
                    .and_then(|v| v.as_str())
            })
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
    }

    pub fn proxy_pool_id(&self) -> Option<&str> {
        self.provider_specific_data
            .as_ref()
            .and_then(|v| v.get("proxyPoolId").or_else(|| v.get("proxy_pool_id")))
            .and_then(|v| v.as_str())
            .or_else(|| {
                self.extra
                    .get("proxyPoolId")
                    .or_else(|| self.extra.get("proxy_pool_id"))
                    .and_then(|v| v.as_str())
            })
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
    }

    pub fn custom_headers(&self) -> HashMap<String, String> {
        let mut out = HashMap::new();
        if let Some(obj) = self
            .provider_specific_data
            .as_ref()
            .and_then(|v| v.get("headers"))
            .and_then(|v| v.as_object())
        {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    out.insert(k.clone(), s.to_string());
                }
            }
        }
        out
    }

    pub fn specific_str(&self, key: &str) -> Option<&str> {
        self.provider_specific_data
            .as_ref()
            .and_then(|v| v.get(key))
            .and_then(|v| v.as_str())
            .or_else(|| self.extra.get(key).and_then(|v| v.as_str()))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
    }

    pub fn display_label(&self) -> &str {
        self.name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                self.extra
                    .get("displayName")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
            })
            .or_else(|| self.email.as_deref().filter(|s| !s.trim().is_empty()))
            .unwrap_or(&self.id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderNode {
    pub id: String,
    #[serde(rename = "type")]
    pub node_type: String,
    pub name: String,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub api_type: Option<String>,
    #[serde(default)]
    pub models: Vec<Value>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPoolRecord {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default = "default_true")]
    pub is_active: bool,
    #[serde(default)]
    pub test_status: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub no_proxy: Option<String>,
    #[serde(default)]
    pub strict_proxy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyRecord {
    pub id: String,
    pub key: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_true")]
    pub is_active: bool,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub restrict_access: bool,
    #[serde(default)]
    pub allowed_models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComboRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub models: Vec<Value>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

impl ComboRecord {
    pub fn model_strings(&self) -> Vec<String> {
        self.models
            .iter()
            .filter_map(|item| {
                if let Some(s) = item.as_str() {
                    Some(s.to_string())
                } else {
                    item.get("model")
                        .or_else(|| item.get("id"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                }
            })
            .collect()
    }

    pub fn strategy(&self) -> &str {
        self.kind
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("fallback")
    }

    pub fn judge_model(&self) -> Option<String> {
        for item in &self.models {
            if item
                .get("role")
                .and_then(|v| v.as_str())
                .map(|r| r.eq_ignore_ascii_case("judge"))
                .unwrap_or(false)
            {
                if let Some(m) = item
                    .get("model")
                    .or_else(|| item.get("id"))
                    .and_then(|v| v.as_str())
                {
                    return Some(m.to_string());
                }
            }
        }
        self.model_strings().last().cloned()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AliasesFile {
    #[serde(default)]
    pub model_aliases: HashMap<String, String>,
    #[serde(default)]
    pub custom_models: Vec<Value>,
    #[serde(default)]
    pub mitm_alias: HashMap<String, Value>,
    #[serde(default)]
    pub disabled_models: HashMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntry {
    pub timestamp: u64,
    pub provider: String,
    pub model: String,
    pub connection_id: Option<String>,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub status: u16,
    pub duration_ms: u64,
    #[serde(default)]
    pub cached_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestDetailRecord {
    pub id: String,
    pub timestamp: u64,
    pub provider: String,
    pub model: String,
    pub status: u16,
    pub latency_ms: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_tokens: u64,
    pub client_request: Value,
    pub provider_request: Value,
    pub provider_response: Value,
    pub client_response: Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyProviderBucket {
    pub requests: u64,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    #[serde(default)]
    pub cached_tokens: u64,
    #[serde(default)]
    pub cost: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyBucket {
    pub date_key: String,
    pub requests: u64,
    pub prompt_tokens: u64,
    pub cached_tokens: u64,
    pub completion_tokens: u64,
    pub cost: f64,
    #[serde(default)]
    pub by_provider: HashMap<String, DailyProviderBucket>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AggregatedDailyTotals {
    pub requests: u64,
    pub prompt_tokens: u64,
    pub cached_tokens: u64,
    pub completion_tokens: u64,
    pub cost: f64,
    pub by_provider: HashMap<String, u64>,
    pub loaded_from_daily: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsoleLogEntry {
    pub timestamp: u64,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StoreData {
    pub settings: RouterSettings,
    pub connections: Vec<ProviderConnection>,
    pub nodes: Vec<ProviderNode>,
    pub proxy_pools: Vec<ProxyPoolRecord>,
    pub api_keys: Vec<ApiKeyRecord>,
    pub combos: Vec<ComboRecord>,
    pub aliases: AliasesFile,
    pub pricing: HashMap<String, Value>,
    pub provider_statuses: HashMap<String, bool>,
    pub usage_history: Vec<UsageEntry>,
    #[serde(default)]
    pub daily_totals: AggregatedDailyTotals,
    #[serde(default)]
    pub daily_buckets: HashMap<String, DailyBucket>,
    #[serde(default)]
    pub console_logs: Vec<ConsoleLogEntry>,
    #[serde(default)]
    pub request_details: Vec<RequestDetailRecord>,
    #[serde(default)]
    pub translator_state: Value,
}

#[derive(Clone)]
pub struct RouterStore {
    data_dir: Option<PathBuf>,
    inner: Arc<RwLock<StoreData>>,
    cooldowns: Arc<RwLock<HashMap<String, (u64, String)>>>,
    rr_counters: Arc<RwLock<HashMap<String, Arc<AtomicUsize>>>>,
}

fn now_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn now_iso_approx() -> String {
    format!("{}", now_epoch_secs())
}

pub fn epoch_secs_to_date_key(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02}", year, m, d)
}

pub fn hash_password(password: &str) -> String {
    let rng = SystemRandom::new();
    let mut salt = [0u8; 16];
    if rng.fill(&mut salt).is_err() {
        salt.copy_from_slice(Uuid::new_v4().as_bytes());
    }
    let salt_hex = hex_encode(&salt);
    let mut payload = Vec::with_capacity(salt_hex.len() + 1 + password.len());
    payload.extend_from_slice(salt_hex.as_bytes());
    payload.push(b':');
    payload.extend_from_slice(password.as_bytes());
    let hash = digest(&SHA256, &payload);
    format!("sha256${}${}", salt_hex, hex_encode(hash.as_ref()))
}

pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    let parts: Vec<&str> = stored_hash.split('$').collect();
    if parts.len() != 3 || parts[0] != "sha256" {
        return false;
    }
    let salt_hex = parts[1];
    let expected_hex = parts[2];
    let mut payload = Vec::with_capacity(salt_hex.len() + 1 + password.len());
    payload.extend_from_slice(salt_hex.as_bytes());
    payload.push(b':');
    payload.extend_from_slice(password.as_bytes());
    let actual_hex = hex_encode(digest(&SHA256, &payload).as_ref());
    constant_time_eq(actual_hex.as_bytes(), expected_hex.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

pub fn default_model_pricing(provider: &str, model: &str) -> (f64, f64, f64) {
    let prov = provider.to_lowercase();
    let m = model.to_lowercase();
    if prov == "ollama-local"
        || prov == "local-device"
        || m.starts_with("cline-free/")
        || m.ends_with(":free")
    {
        return (0.0, 0.0, 0.0);
    }
    if m.contains("claude-opus-4-6")
        || m.contains("claude-opus-4.6")
        || m.contains("claude-opus-4-5")
        || m.contains("claude-opus-4.5")
    {
        return (5.0, 25.0, 0.5);
    }
    if m.contains("claude-opus-5") {
        return (4.0, 20.0, 0.2);
    }
    if m.contains("claude-opus") {
        return (15.0, 75.0, 1.5);
    }
    if m.contains("claude-sonnet-5") {
        return (2.0, 10.0, 0.2);
    }
    if m.contains("claude-sonnet") || m.contains("claude-3-5-sonnet") {
        return (3.0, 15.0, 0.3);
    }
    if m.contains("claude-haiku-5") {
        return (0.10, 0.50, 0.01);
    }
    if m.contains("claude-haiku") {
        return (0.80, 4.00, 0.08);
    }
    if m.contains("gpt-4o-mini")
        || m.contains("gpt-4.1-mini")
        || m.contains("gpt-5-mini")
        || m.contains("gpt-5.4-mini")
    {
        return (0.15, 0.60, 0.075);
    }
    if m.contains("gpt-4.1-nano") || m.contains("gpt-5-nano") {
        return (0.10, 0.40, 0.025);
    }
    if m.contains("gpt-4o") || m.contains("gpt-4.1") || m.contains("gpt-5") {
        return (2.50, 10.00, 1.25);
    }
    if m.starts_with("o1") || m.starts_with("o3") || m.starts_with("o4") {
        return (3.00, 12.00, 0.75);
    }
    if m.contains("gemini-2.5-flash-lite") || m.contains("gemini-3.5-flash-lite") {
        return (0.15, 1.25, 0.015);
    }
    if m.contains("gemini-2.5-flash")
        || m.contains("gemini-3-flash")
        || m.contains("gemini-3.0-flash")
    {
        return (0.30, 2.50, 0.03);
    }
    if m.contains("gemini-3.6-flash")
        || m.contains("gemini-3.7-flash")
        || m.contains("gemini-3.8-flash")
    {
        return (1.50, 7.50, 0.15);
    }
    if m.contains("gemini-2.5-pro") || m.contains("gemini-3-pro") || m.contains("gemini-3.1-pro") {
        return (2.00, 12.00, 0.25);
    }
    if m.contains("deepseek-reasoner") || m.contains("deepseek-r1") {
        return (0.55, 2.19, 0.14);
    }
    if m.contains("deepseek") {
        return (0.27, 1.10, 0.07);
    }
    if m.contains("kimi-k3") {
        return (3.00, 15.00, 0.30);
    }
    if m.contains("kimi") || m.contains("moonshot") {
        return (1.00, 4.00, 0.20);
    }
    if m.contains("qwen") {
        return (0.80, 3.20, 0.20);
    }
    if m.contains("glm") {
        return (0.60, 2.40, 0.15);
    }
    if m.contains("minimax") {
        return (0.50, 2.00, 0.10);
    }
    if m.contains("grok") {
        return (3.00, 15.00, 0.75);
    }
    if m.contains("mistral") || m.contains("codestral") {
        return (0.30, 0.90, 0.10);
    }
    match prov.as_str() {
        "anthropic" | "claude" => (3.0, 15.0, 0.3),
        "openai" | "codex" => (2.5, 10.0, 1.25),
        "gemini" | "gemini-cli" | "antigravity" => (0.5, 3.0, 0.05),
        "deepseek" => (0.27, 1.10, 0.07),
        "groq" | "cerebras" => (0.20, 0.60, 0.05),
        _ => (1.0, 4.0, 0.2),
    }
}

fn lookup_pricing_rates(
    pricing: &HashMap<String, Value>,
    provider: &str,
    model: &str,
) -> (f64, f64, f64) {
    let full_key = format!("{}/{}", provider, model);
    let candidate = pricing
        .get(&full_key)
        .or_else(|| pricing.get(model))
        .or_else(|| {
            let lower = model.to_lowercase();
            pricing
                .iter()
                .find(|(k, _)| k.to_lowercase() == lower)
                .map(|(_, v)| v)
        });
    if let Some(val) = candidate {
        let input = val
            .get("input")
            .or_else(|| val.get("inputPer1M"))
            .or_else(|| val.get("input_per_1m"))
            .and_then(|v| v.as_f64());
        let output = val
            .get("output")
            .or_else(|| val.get("outputPer1M"))
            .or_else(|| val.get("output_per_1m"))
            .and_then(|v| v.as_f64());
        let cached = val
            .get("cached")
            .or_else(|| val.get("cachedPer1M"))
            .or_else(|| val.get("cached_per_1m"))
            .and_then(|v| v.as_f64());
        let def = default_model_pricing(provider, model);
        return (
            input.unwrap_or(def.0),
            output.unwrap_or(def.1),
            cached.unwrap_or(def.2),
        );
    }
    default_model_pricing(provider, model)
}

fn compute_cost(
    prompt_tokens: u64,
    completion_tokens: u64,
    cached_tokens: u64,
    rates: (f64, f64, f64),
) -> f64 {
    let non_cached_prompt = prompt_tokens.saturating_sub(cached_tokens);
    let (in_rate, out_rate, cache_rate) = rates;
    (non_cached_prompt as f64 / 1_000_000.0) * in_rate
        + (cached_tokens as f64 / 1_000_000.0) * cache_rate
        + (completion_tokens as f64 / 1_000_000.0) * out_rate
}

pub fn parse_flexible_timestamp(val: &Value) -> u64 {
    if let Some(n) = val.as_u64() {
        return if n > 10_000_000_000 { n / 1000 } else { n };
    }
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        if let Ok(n) = trimmed.parse::<u64>() {
            return if n > 10_000_000_000 { n / 1000 } else { n };
        }
        if let Some(secs) = parse_iso8601_secs(trimmed) {
            return secs;
        }
    }
    0
}

fn parse_iso8601_secs(s: &str) -> Option<u64> {
    if s.len() < 19 {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: i64 = s.get(5..7)?.parse().ok()?;
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    let min: i64 = s.get(14..16)?.parse().ok()?;
    let sec: i64 = s.get(17..19)?.parse().ok()?;
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    if days < 0 {
        return None;
    }
    Some((days as u64) * 86400 + (hour as u64) * 3600 + (min as u64) * 60 + (sec as u64))
}

pub fn default_data_dir() -> PathBuf {
    if let Ok(configured) = std::env::var("DATA_DIR").or_else(|_| std::env::var("DARDCOR_DATA_DIR"))
    {
        let trimmed = configured.trim();
        if !trimmed.is_empty() && !(cfg!(windows) && trimmed.starts_with('/')) {
            return PathBuf::from(trimmed);
        }
    }
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    let primary = PathBuf::from(&home).join(".dardcor").join("provider");
    if primary.exists() {
        return primary;
    }
    let legacy_router = PathBuf::from(&home).join(".dardcor").join("router");
    if legacy_router.exists() {
        return legacy_router;
    }
    primary
}

fn known_provider_dir(provider_id: &str) -> String {
    match provider_id.to_lowercase().as_str() {
        "antigravity" => "Antigravity".to_string(),
        "gemini" => "Gemini".to_string(),
        "gemini-cli" => "Gemini-CLI".to_string(),
        "openai" => "OpenAI".to_string(),
        "codex" => "OpenAI-Codex".to_string(),
        "claude" => "Claude".to_string(),
        "anthropic" => "Anthropic".to_string(),
        "deepseek" => "DeepSeek".to_string(),
        "xai" => "Grok".to_string(),
        "grok-cli" => "Grok-CLI".to_string(),
        "grok-web" => "Grok-Web".to_string(),
        "qoder" => "Qoder".to_string(),
        "groq" => "Groq".to_string(),
        "mistral" => "Mistral".to_string(),
        "openrouter" => "OpenRouter".to_string(),
        "ollama" => "Ollama".to_string(),
        "ollama-local" => "Ollama-Local".to_string(),
        "gitlab" => "GitLab-Duo".to_string(),
        "github" => "GitHub-Copilot".to_string(),
        "kimi" => "Kimi".to_string(),
        "kiro" => "Kiro".to_string(),
        "kilocode" => "KiloCode".to_string(),
        "perplexity" => "Perplexity".to_string(),
        "perplexity-web" => "Perplexity-Web".to_string(),
        "minimax" => "Minimax".to_string(),
        "minimax-cn" => "Minimax-CN".to_string(),
        "glm" => "GLM".to_string(),
        "glm-cn" => "GLM-CN".to_string(),
        "together" => "Together".to_string(),
        "cohere" => "Cohere".to_string(),
        "fireworks" => "Fireworks".to_string(),
        "cerebras" => "Cerebras".to_string(),
        "chutes" => "Chutes".to_string(),
        "nebius" => "Nebius".to_string(),
        "nvidia" => "Nvidia".to_string(),
        "siliconflow" => "SiliconFlow".to_string(),
        "volcengine-ark" => "Volcengine".to_string(),
        "alicode" => "AliCode".to_string(),
        "alicode-intl" => "AliCode-Intl".to_string(),
        "opencode" => "OpenCode".to_string(),
        "opencode-go" => "OpenCode-Go".to_string(),
        "cursor" => "Cursor".to_string(),
        "qwen" => "Qwen".to_string(),
        "xiaomi-mimo" => "Xiaomi-MiMo".to_string(),
        other => other
            .split(['-', '_', ' '])
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join("-"),
    }
}

fn dir_name_to_provider_id(dir_name: &str) -> String {
    match dir_name.to_ascii_lowercase().as_str() {
        "antigravity" => "antigravity".to_string(),
        "gemini" => "gemini".to_string(),
        "gemini-cli" => "gemini-cli".to_string(),
        "openai" => "openai".to_string(),
        "openai-codex" => "codex".to_string(),
        "claude" => "claude".to_string(),
        "anthropic" => "anthropic".to_string(),
        "deepseek" => "deepseek".to_string(),
        "grok" => "xai".to_string(),
        "grok-cli" => "grok-cli".to_string(),
        "grok-web" => "grok-web".to_string(),
        "gitlab-duo" => "gitlab".to_string(),
        "github-copilot" => "github".to_string(),
        "kilocode" => "kilocode".to_string(),
        "volcengine" => "volcengine-ark".to_string(),
        "alicode" => "alicode".to_string(),
        "alicode-intl" => "alicode-intl".to_string(),
        "opencode" => "opencode".to_string(),
        "opencode-go" => "opencode-go".to_string(),
        "xiaomi-mimo" => "xiaomi-mimo".to_string(),
        other => other.to_string(),
    }
}

fn read_json_value(path: &Path) -> Option<Value> {
    let raw = std::fs::read_to_string(path).ok()?;
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return None;
    }
    serde_json::from_str(trimmed).ok()
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", Uuid::new_v4().simple()));
    let body = serde_json::to_string_pretty(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(&tmp, body)?;
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path)
}

fn parse_bool_flag(v: Option<&Value>, default_val: bool) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().map(|x| x != 0).unwrap_or(default_val),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "0" | "false" | "no" | "off" => false,
            "1" | "true" | "yes" | "on" => true,
            _ => default_val,
        },
        _ => default_val,
    }
}

fn val_as_opt_string(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn val_as_string_vec(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect(),
        Some(Value::String(s)) => {
            if let Ok(parsed) = serde_json::from_str::<Vec<String>>(s) {
                parsed
            } else {
                s.split(',')
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect()
            }
        }
        _ => Vec::new(),
    }
}

fn flatten_data_field(obj: &mut serde_json::Map<String, Value>) {
    if let Some(data_val) = obj.remove("data") {
        let parsed = match data_val {
            Value::String(s) => serde_json::from_str::<Value>(&s).ok(),
            other => Some(other),
        };
        if let Some(Value::Object(inner)) = parsed {
            for (k, val) in inner {
                obj.entry(k).or_insert(val);
            }
        }
    }
}

fn flatten_connection_value(mut v: Value, fallback_provider: &str) -> Option<ProviderConnection> {
    let obj = v.as_object_mut()?;
    flatten_data_field(obj);

    let id = val_as_opt_string(obj.get("id")).unwrap_or_else(|| Uuid::new_v4().to_string());
    let provider =
        val_as_opt_string(obj.get("provider")).unwrap_or_else(|| fallback_provider.to_string());
    let auth_type = val_as_opt_string(obj.get("authType").or_else(|| obj.get("auth_type")))
        .unwrap_or_else(default_auth_type);
    let name = val_as_opt_string(obj.get("name").or_else(|| obj.get("displayName")));
    let email = val_as_opt_string(obj.get("email"));
    let api_key = val_as_opt_string(obj.get("apiKey").or_else(|| obj.get("api_key")));
    let access_token =
        val_as_opt_string(obj.get("accessToken").or_else(|| obj.get("access_token")));
    let refresh_token =
        val_as_opt_string(obj.get("refreshToken").or_else(|| obj.get("refresh_token")));
    let expires_at = val_as_opt_string(obj.get("expiresAt").or_else(|| obj.get("expires_at")));
    let priority = obj
        .get("priority")
        .and_then(|p| {
            p.as_i64()
                .or_else(|| p.as_f64().map(|f| f as i64))
                .or_else(|| p.as_str().and_then(|s| s.parse::<i64>().ok()))
        })
        .unwrap_or(1) as i32;
    let is_active = parse_bool_flag(obj.get("isActive").or_else(|| obj.get("is_active")), true);
    let provider_specific_data = obj
        .get("providerSpecificData")
        .or_else(|| obj.get("provider_specific_data"))
        .cloned()
        .filter(|val| !val.is_null());
    let test_status = val_as_opt_string(obj.get("testStatus").or_else(|| obj.get("test_status")));
    let last_error = val_as_opt_string(obj.get("lastError").or_else(|| obj.get("last_error")));
    let rate_limited_until = obj
        .get("rateLimitedUntil")
        .or_else(|| obj.get("rate_limited_until"))
        .map(parse_flexible_timestamp)
        .filter(|&ts| ts > 0);
    let created_at = val_as_opt_string(obj.get("createdAt").or_else(|| obj.get("created_at")));
    let updated_at = val_as_opt_string(obj.get("updatedAt").or_else(|| obj.get("updated_at")));

    let known_keys = [
        "id",
        "provider",
        "authType",
        "auth_type",
        "name",
        "email",
        "apiKey",
        "api_key",
        "accessToken",
        "access_token",
        "refreshToken",
        "refresh_token",
        "expiresAt",
        "expires_at",
        "priority",
        "isActive",
        "is_active",
        "providerSpecificData",
        "provider_specific_data",
        "testStatus",
        "test_status",
        "lastError",
        "last_error",
        "rateLimitedUntil",
        "rate_limited_until",
        "createdAt",
        "created_at",
        "updatedAt",
        "updated_at",
    ];
    let mut extra = HashMap::new();
    for (k, val) in obj.iter() {
        if !known_keys.contains(&k.as_str()) {
            extra.insert(k.clone(), val.clone());
        }
    }

    Some(ProviderConnection {
        id,
        provider,
        auth_type,
        name,
        email,
        api_key,
        access_token,
        refresh_token,
        expires_at,
        priority,
        is_active,
        provider_specific_data,
        test_status,
        last_error,
        rate_limited_until,
        created_at,
        updated_at,
        extra,
    })
}

const KNOWN_SETTINGS_KEYS: &[&str] = &[
    "requireApiKey",
    "require_api_key",
    "port",
    "defaultModel",
    "default_model",
    "cloudEnabled",
    "cloud_enabled",
    "tokenSaverEnabled",
    "token_saver_enabled",
    "enableTokenSaver",
    "promptCacheEnabled",
    "prompt_cache_enabled",
    "enablePromptCache",
    "enableTranslator",
    "enable_translator",
    "cavemanMode",
    "caveman_mode",
    "ponytailMode",
    "ponytail_mode",
    "rtkFilters",
    "rtk_filters",
    "identitySanitizerEnabled",
    "identity_sanitizer_enabled",
    "enableObservability",
    "enable_observability",
    "fallbackStrategy",
    "fallback_strategy",
    "stickyRoundRobinLimit",
    "sticky_round_robin_limit",
    "comboStrategy",
    "combo_strategy",
    "comboStickyLimit",
    "combo_sticky_limit",
    "visionAdapterEnabled",
    "vision_adapter_enabled",
    "visionFallbackModels",
    "vision_fallback_models",
    "audioAdapterEnabled",
    "audio_adapter_enabled",
    "audioFallbackModels",
    "audio_fallback_models",
    "outboundProxyEnabled",
    "outbound_proxy_enabled",
    "outboundProxyUrl",
    "outbound_proxy_url",
    "outboundNoProxy",
    "outbound_no_proxy",
    "requireLogin",
    "require_login",
    "passwordHash",
    "password_hash",
    "tunnelDashboardAccess",
    "tunnel_dashboard_access",
    "locale",
];

fn apply_settings_map(settings: &mut RouterSettings, m: &serde_json::Map<String, Value>) {
    if let Some(v) = m.get("requireApiKey").or_else(|| m.get("require_api_key")) {
        settings.require_api_key = parse_bool_flag(Some(v), settings.require_api_key);
    }
    if let Some(port) = m.get("port").and_then(|p| p.as_u64()) {
        settings.port = port as u16;
    }
    if let Some(v) = m.get("defaultModel").or_else(|| m.get("default_model")) {
        settings.default_model = val_as_opt_string(Some(v));
    }
    if let Some(v) = m.get("cloudEnabled").or_else(|| m.get("cloud_enabled")) {
        settings.cloud_enabled = parse_bool_flag(Some(v), settings.cloud_enabled);
    }
    if let Some(v) = m
        .get("tokenSaverEnabled")
        .or_else(|| m.get("token_saver_enabled"))
        .or_else(|| m.get("enableTokenSaver"))
    {
        settings.token_saver_enabled = parse_bool_flag(Some(v), settings.token_saver_enabled);
    }
    if let Some(v) = m
        .get("promptCacheEnabled")
        .or_else(|| m.get("prompt_cache_enabled"))
        .or_else(|| m.get("enablePromptCache"))
    {
        settings.prompt_cache_enabled = parse_bool_flag(Some(v), settings.prompt_cache_enabled);
    }
    if let Some(v) = m
        .get("enableTranslator")
        .or_else(|| m.get("enable_translator"))
    {
        settings.enable_translator = parse_bool_flag(Some(v), settings.enable_translator);
    }
    if let Some(s) = val_as_opt_string(m.get("cavemanMode").or_else(|| m.get("caveman_mode"))) {
        settings.caveman_mode = s;
    }
    if let Some(s) = val_as_opt_string(m.get("ponytailMode").or_else(|| m.get("ponytail_mode"))) {
        settings.ponytail_mode = s;
    }
    if let Some(v) = m.get("rtkFilters").or_else(|| m.get("rtk_filters")) {
        settings.rtk_filters = val_as_string_vec(Some(v));
    }
    if let Some(v) = m
        .get("identitySanitizerEnabled")
        .or_else(|| m.get("identity_sanitizer_enabled"))
    {
        settings.identity_sanitizer_enabled =
            parse_bool_flag(Some(v), settings.identity_sanitizer_enabled);
    }
    if let Some(v) = m
        .get("enableObservability")
        .or_else(|| m.get("enable_observability"))
    {
        settings.enable_observability = parse_bool_flag(Some(v), settings.enable_observability);
    }
    if let Some(s) = val_as_opt_string(
        m.get("fallbackStrategy")
            .or_else(|| m.get("fallback_strategy")),
    ) {
        settings.fallback_strategy = s;
    }
    if let Some(n) = m
        .get("stickyRoundRobinLimit")
        .or_else(|| m.get("sticky_round_robin_limit"))
        .and_then(|v| v.as_u64())
    {
        settings.sticky_round_robin_limit = (n as u32).max(1);
    }
    if let Some(s) = val_as_opt_string(m.get("comboStrategy").or_else(|| m.get("combo_strategy"))) {
        settings.combo_strategy = s;
    }
    if let Some(n) = m
        .get("comboStickyLimit")
        .or_else(|| m.get("combo_sticky_limit"))
        .and_then(|v| v.as_u64())
    {
        settings.combo_sticky_limit = (n as u32).max(1);
    }
    if let Some(v) = m
        .get("visionAdapterEnabled")
        .or_else(|| m.get("vision_adapter_enabled"))
    {
        settings.vision_adapter_enabled = parse_bool_flag(Some(v), settings.vision_adapter_enabled);
    }
    if let Some(v) = m
        .get("visionFallbackModels")
        .or_else(|| m.get("vision_fallback_models"))
    {
        settings.vision_fallback_models = val_as_string_vec(Some(v));
    }
    if let Some(v) = m
        .get("audioAdapterEnabled")
        .or_else(|| m.get("audio_adapter_enabled"))
    {
        settings.audio_adapter_enabled = parse_bool_flag(Some(v), settings.audio_adapter_enabled);
    }
    if let Some(v) = m
        .get("audioFallbackModels")
        .or_else(|| m.get("audio_fallback_models"))
    {
        settings.audio_fallback_models = val_as_string_vec(Some(v));
    }
    if let Some(v) = m
        .get("outboundProxyEnabled")
        .or_else(|| m.get("outbound_proxy_enabled"))
    {
        settings.outbound_proxy_enabled = parse_bool_flag(Some(v), settings.outbound_proxy_enabled);
    }
    if let Some(v) = m
        .get("outboundProxyUrl")
        .or_else(|| m.get("outbound_proxy_url"))
    {
        settings.outbound_proxy_url = val_as_opt_string(Some(v));
    }
    if let Some(v) = m
        .get("outboundNoProxy")
        .or_else(|| m.get("outbound_no_proxy"))
    {
        settings.outbound_no_proxy = val_as_opt_string(Some(v));
    }
    if let Some(v) = m.get("requireLogin").or_else(|| m.get("require_login")) {
        settings.require_login = parse_bool_flag(Some(v), settings.require_login);
    }
    if let Some(v) = m.get("passwordHash").or_else(|| m.get("password_hash")) {
        settings.password_hash = val_as_opt_string(Some(v));
    }
    if let Some(v) = m
        .get("tunnelDashboardAccess")
        .or_else(|| m.get("tunnel_dashboard_access"))
    {
        settings.tunnel_dashboard_access =
            parse_bool_flag(Some(v), settings.tunnel_dashboard_access);
    }
    if let Some(s) = val_as_opt_string(m.get("locale")) {
        settings.locale = s;
    }
    for (k, val) in m {
        if !KNOWN_SETTINGS_KEYS.contains(&k.as_str()) {
            settings.extra.insert(k.clone(), val.clone());
        }
    }
}

fn parse_settings_value(v: Value) -> Option<RouterSettings> {
    let target = match v {
        Value::Array(mut arr) => {
            let mut first = arr.drain(..).next()?;
            if let Some(obj) = first.as_object_mut() {
                flatten_data_field(obj);
            }
            first
        }
        mut obj @ Value::Object(_) => {
            if let Some(m) = obj.as_object_mut() {
                flatten_data_field(m);
            }
            obj
        }
        _ => return None,
    };
    let m = target.as_object()?;
    let mut settings = RouterSettings::default();
    apply_settings_map(&mut settings, m);
    Some(settings)
}

fn parse_api_key_value(v: &Value) -> Option<ApiKeyRecord> {
    let m = v.as_object()?;
    let id = val_as_opt_string(m.get("id")).unwrap_or_else(|| Uuid::new_v4().to_string());
    let key = val_as_opt_string(m.get("key"))?;
    let name = val_as_opt_string(m.get("name")).unwrap_or_else(|| "API Key".to_string());
    let is_active = parse_bool_flag(m.get("isActive").or_else(|| m.get("is_active")), true);
    let created_at = val_as_opt_string(m.get("createdAt").or_else(|| m.get("created_at")));
    let restrict_access = parse_bool_flag(
        m.get("restrictAccess").or_else(|| m.get("restrict_access")),
        false,
    );
    let allowed_models =
        val_as_string_vec(m.get("allowedModels").or_else(|| m.get("allowed_models")));
    Some(ApiKeyRecord {
        id,
        key,
        name,
        is_active,
        created_at,
        restrict_access,
        allowed_models,
    })
}

fn parse_combo_value(v: &Value) -> Option<ComboRecord> {
    let m = v.as_object()?;
    let id = val_as_opt_string(m.get("id")).unwrap_or_else(|| Uuid::new_v4().to_string());
    let name = val_as_opt_string(m.get("name"))?;
    let kind = val_as_opt_string(m.get("kind").or_else(|| m.get("strategy")));
    let models = match m.get("models") {
        Some(Value::Array(arr)) => arr.clone(),
        Some(Value::String(s)) => serde_json::from_str::<Vec<Value>>(s).unwrap_or_default(),
        _ => Vec::new(),
    };
    let created_at = val_as_opt_string(m.get("createdAt").or_else(|| m.get("created_at")));
    let updated_at = val_as_opt_string(m.get("updatedAt").or_else(|| m.get("updated_at")));
    Some(ComboRecord {
        id,
        name,
        kind,
        models,
        created_at,
        updated_at,
    })
}

fn parse_node_value(mut v: Value) -> Option<ProviderNode> {
    let m = v.as_object_mut()?;
    flatten_data_field(m);
    let id = val_as_opt_string(m.get("id")).unwrap_or_else(|| Uuid::new_v4().to_string());
    let node_type =
        val_as_opt_string(m.get("type")).unwrap_or_else(|| "openai-compatible".to_string());
    let name = val_as_opt_string(m.get("name")).unwrap_or_else(|| id.clone());
    let prefix = val_as_opt_string(m.get("prefix"));
    let base_url = val_as_opt_string(m.get("baseUrl").or_else(|| m.get("base_url")));
    let api_type = val_as_opt_string(m.get("apiType").or_else(|| m.get("api_type")));
    let models = match m.get("models") {
        Some(Value::Array(a)) => a.clone(),
        Some(Value::String(s)) => serde_json::from_str::<Vec<Value>>(s).unwrap_or_default(),
        _ => Vec::new(),
    };
    Some(ProviderNode {
        id,
        node_type,
        name,
        prefix,
        base_url,
        api_type,
        models,
        extra: HashMap::new(),
    })
}

fn parse_proxy_pool_value(mut v: Value) -> Option<ProxyPoolRecord> {
    let m = v.as_object_mut()?;
    flatten_data_field(m);
    let id = val_as_opt_string(m.get("id")).unwrap_or_else(|| Uuid::new_v4().to_string());
    let name = val_as_opt_string(m.get("name")).unwrap_or_else(|| "Proxy Pool".to_string());
    let url = val_as_opt_string(
        m.get("url")
            .or_else(|| m.get("proxyUrl"))
            .or_else(|| m.get("endpoint")),
    )
    .unwrap_or_default();
    let is_active = parse_bool_flag(m.get("isActive").or_else(|| m.get("is_active")), true);
    let test_status = val_as_opt_string(m.get("testStatus").or_else(|| m.get("test_status")));
    let created_at = val_as_opt_string(m.get("createdAt").or_else(|| m.get("created_at")));
    let no_proxy = val_as_opt_string(m.get("noProxy").or_else(|| m.get("no_proxy")));
    let strict_proxy = parse_bool_flag(
        m.get("strictProxy").or_else(|| m.get("strict_proxy")),
        false,
    );
    Some(ProxyPoolRecord {
        id,
        name,
        url,
        is_active,
        test_status,
        created_at,
        no_proxy,
        strict_proxy,
    })
}

fn parse_aliases_value(v: Value) -> AliasesFile {
    let mut out = AliasesFile::default();
    let Some(m) = v.as_object() else {
        return out;
    };
    if let Some(Value::Object(ma)) = m.get("modelAliases").or_else(|| m.get("model_aliases")) {
        for (k, target) in ma {
            if let Some(s) = target.as_str() {
                out.model_aliases.insert(k.clone(), s.to_string());
            } else if let Some(s) = target
                .get("target")
                .or_else(|| target.get("model"))
                .and_then(|x| x.as_str())
            {
                out.model_aliases.insert(k.clone(), s.to_string());
            }
        }
    }
    if let Some(Value::Array(cm)) = m.get("customModels").or_else(|| m.get("custom_models")) {
        out.custom_models = cm.clone();
    }
    if let Some(Value::Object(mitm)) = m.get("mitmAlias").or_else(|| m.get("mitm_alias")) {
        for (k, val) in mitm {
            out.mitm_alias.insert(k.clone(), val.clone());
        }
    }
    if let Some(Value::Object(dm)) = m.get("disabledModels").or_else(|| m.get("disabled_models")) {
        for (prov, list) in dm {
            let parsed_list = match list {
                Value::Array(arr) => arr
                    .iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect(),
                Value::String(s) => serde_json::from_str::<Vec<String>>(s).unwrap_or_default(),
                _ => Vec::new(),
            };
            out.disabled_models.insert(prov.clone(), parsed_list);
        }
    }
    out
}

fn parse_usage_entry_value(v: &Value) -> Option<UsageEntry> {
    let m = v.as_object()?;
    let timestamp = m
        .get("timestamp")
        .map(parse_flexible_timestamp)
        .unwrap_or_else(now_epoch_secs);
    let provider = val_as_opt_string(m.get("provider")).unwrap_or_else(|| "unknown".to_string());
    let model = val_as_opt_string(m.get("model")).unwrap_or_else(|| "unknown".to_string());
    let connection_id = val_as_opt_string(m.get("connectionId").or_else(|| m.get("connection_id")));

    let tokens_obj = match m.get("tokens") {
        Some(Value::String(s)) => serde_json::from_str::<Value>(s).ok(),
        Some(other @ Value::Object(_)) => Some(other.clone()),
        _ => None,
    };

    let mut prompt_tokens = m
        .get("promptTokens")
        .or_else(|| m.get("prompt_tokens"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let mut completion_tokens = m
        .get("completionTokens")
        .or_else(|| m.get("completion_tokens"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);
    let mut cached_tokens = m
        .get("cachedTokens")
        .or_else(|| m.get("cached_tokens"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);

    if let Some(tok) = &tokens_obj {
        if prompt_tokens == 0 {
            prompt_tokens = tok
                .get("prompt_tokens")
                .or_else(|| tok.get("input_tokens"))
                .or_else(|| tok.get("promptTokens"))
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
        }
        if completion_tokens == 0 {
            completion_tokens = tok
                .get("completion_tokens")
                .or_else(|| tok.get("output_tokens"))
                .or_else(|| tok.get("completionTokens"))
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
        }
        if cached_tokens == 0 {
            cached_tokens = tok
                .get("cached_tokens")
                .or_else(|| tok.get("cache_read_input_tokens"))
                .or_else(|| tok.get("cachedTokens"))
                .and_then(|x| x.as_u64())
                .unwrap_or(0);
        }
    }

    let total_tokens = m
        .get("totalTokens")
        .or_else(|| m.get("total_tokens"))
        .and_then(|x| x.as_u64())
        .filter(|&t| t > 0)
        .unwrap_or(prompt_tokens + completion_tokens);

    let status = match m.get("status") {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(200) as u16,
        Some(Value::String(s)) => {
            let low = s.trim().to_ascii_lowercase();
            if low == "ok" || low == "success" || low == "completed" {
                200
            } else if let Ok(code) = low.parse::<u16>() {
                code
            } else if low.contains("err") || low.contains("fail") {
                500
            } else {
                200
            }
        }
        _ => 200,
    };

    let duration_ms = m
        .get("durationMs")
        .or_else(|| m.get("duration_ms"))
        .or_else(|| m.get("latencyMs"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0);

    Some(UsageEntry {
        timestamp,
        provider,
        model,
        connection_id,
        prompt_tokens,
        completion_tokens,
        total_tokens,
        status,
        duration_ms,
        cached_tokens,
    })
}

fn parse_daily_file(val: Value) -> (AggregatedDailyTotals, HashMap<String, DailyBucket>) {
    let mut totals = AggregatedDailyTotals::default();
    let mut buckets: HashMap<String, DailyBucket> = HashMap::new();
    let mut day_entries: Vec<(String, Value)> = Vec::new();

    match val {
        Value::Array(arr) => {
            for item in arr {
                let dk = item
                    .get("dateKey")
                    .or_else(|| item.get("date_key"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                if let Some(data_val) = item.get("data") {
                    match data_val {
                        Value::String(s) => {
                            if let Ok(parsed) = serde_json::from_str::<Value>(s) {
                                day_entries.push((dk, parsed));
                            }
                        }
                        other @ Value::Object(_) => day_entries.push((dk, other.clone())),
                        _ => {}
                    }
                } else if item.is_object() {
                    day_entries.push((dk, item));
                }
            }
        }
        Value::Object(map) => {
            for (dk, v) in map {
                match v {
                    Value::String(s) => {
                        if let Ok(parsed) = serde_json::from_str::<Value>(&s) {
                            day_entries.push((dk, parsed));
                        }
                    }
                    other @ Value::Object(_) => day_entries.push((dk, other)),
                    _ => {}
                }
            }
        }
        _ => {}
    }

    for (date_key, day) in day_entries {
        let Some(m) = day.as_object() else {
            continue;
        };
        totals.loaded_from_daily = true;
        let requests = m.get("requests").and_then(|x| x.as_u64()).unwrap_or(0);
        let prompt_tokens = m.get("promptTokens").and_then(|x| x.as_u64()).unwrap_or(0);
        let cached_tokens = m.get("cachedTokens").and_then(|x| x.as_u64()).unwrap_or(0);
        let completion_tokens = m
            .get("completionTokens")
            .and_then(|x| x.as_u64())
            .unwrap_or(0);
        let cost = m.get("cost").and_then(|x| x.as_f64()).unwrap_or(0.0);

        totals.requests += requests;
        totals.prompt_tokens += prompt_tokens;
        totals.cached_tokens += cached_tokens;
        totals.completion_tokens += completion_tokens;
        totals.cost += cost;

        let mut bucket = DailyBucket {
            date_key: date_key.clone(),
            requests,
            prompt_tokens,
            cached_tokens,
            completion_tokens,
            cost,
            by_provider: HashMap::new(),
        };

        if let Some(Value::Object(by_prov)) = m.get("byProvider") {
            for (prov_name, stats) in by_prov {
                let p_prompt = stats
                    .get("promptTokens")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0);
                let p_comp = stats
                    .get("completionTokens")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0);
                let p_cached = stats
                    .get("cachedTokens")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0);
                let req_cnt = stats.get("requests").and_then(|x| x.as_u64()).unwrap_or(0);
                let p_cost = stats.get("cost").and_then(|x| x.as_f64()).unwrap_or(0.0);
                *totals.by_provider.entry(prov_name.clone()).or_insert(0) +=
                    (p_prompt + p_comp).max(req_cnt);
                bucket.by_provider.insert(
                    prov_name.clone(),
                    DailyProviderBucket {
                        requests: req_cnt,
                        prompt_tokens: p_prompt,
                        completion_tokens: p_comp,
                        cached_tokens: p_cached,
                        cost: p_cost,
                    },
                );
            }
        }
        buckets.insert(date_key, bucket);
    }
    (totals, buckets)
}

fn serialize_daily_buckets(buckets: &HashMap<String, DailyBucket>) -> Value {
    let mut keys: Vec<&String> = buckets.keys().collect();
    keys.sort();
    let arr: Vec<Value> = keys
        .into_iter()
        .filter_map(|k| {
            let b = buckets.get(k)?;
            let data_obj = json!({
                "requests": b.requests,
                "promptTokens": b.prompt_tokens,
                "cachedTokens": b.cached_tokens,
                "completionTokens": b.completion_tokens,
                "cost": b.cost,
                "byProvider": b.by_provider
            });
            Some(json!({
                "dateKey": b.date_key,
                "data": data_obj
            }))
        })
        .collect();
    Value::Array(arr)
}

fn pattern_matches_model(pattern: &str, model: &str) -> bool {
    let p = pattern.trim().to_lowercase();
    let m = model.trim().to_lowercase();
    if p.is_empty() {
        return false;
    }
    if p == "*" || p == m {
        return true;
    }
    if let Some(prefix) = p.strip_suffix('*') {
        return m.starts_with(prefix);
    }
    if let Some(suffix) = p.strip_prefix('*') {
        return m.ends_with(suffix);
    }
    if let Some((_, rest)) = m.split_once('/') {
        if p == rest {
            return true;
        }
    }
    false
}

impl RouterStore {
    pub fn new_in_memory() -> Self {
        Self {
            data_dir: None,
            inner: Arc::new(RwLock::new(StoreData::default())),
            cooldowns: Arc::new(RwLock::new(HashMap::new())),
            rr_counters: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn open_default() -> Self {
        Self::open_dir(default_data_dir())
    }

    pub fn open_dir<P: AsRef<Path>>(dir: P) -> Self {
        let base = dir.as_ref().to_path_buf();
        let mut data = StoreData::default();
        if base.exists() {
            Self::load_from_disk(&base, &mut data);
        }
        data.console_logs.push(ConsoleLogEntry {
            timestamp: now_epoch_secs(),
            level: "INFO".to_string(),
            message: format!(
                "Router initialized ({} active connections, {} total requests loaded)",
                data.connections.iter().filter(|c| c.is_active).count(),
                if data.daily_totals.loaded_from_daily {
                    data.daily_totals.requests
                } else {
                    data.usage_history.len() as u64
                }
            ),
        });
        Self {
            data_dir: Some(base),
            inner: Arc::new(RwLock::new(data)),
            cooldowns: Arc::new(RwLock::new(HashMap::new())),
            rr_counters: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    fn load_from_disk(base: &Path, data: &mut StoreData) {
        let sys_db = base.join("system").join("db");
        let sys_usage = base.join("system").join("usage");

        let settings_val = read_json_value(&sys_db.join("settings.json"));
        let settings_empty = settings_val
            .as_ref()
            .and_then(|v| v.as_object())
            .map(|m| m.is_empty())
            .unwrap_or(true);
        if let Some(val) = settings_val {
            if let Some(s) = parse_settings_value(val) {
                data.settings = s;
            }
        }
        if let Some(Value::Array(arr)) = read_json_value(&sys_db.join("api-keys.json")) {
            data.api_keys = arr.iter().filter_map(parse_api_key_value).collect();
        }
        if let Some(Value::Array(arr)) = read_json_value(&sys_db.join("combos.json")) {
            data.combos = arr.iter().filter_map(parse_combo_value).collect();
        }
        if let Some(Value::Array(arr)) = read_json_value(&sys_db.join("nodes.json")) {
            data.nodes = arr.into_iter().filter_map(parse_node_value).collect();
        }
        if let Some(Value::Array(arr)) = read_json_value(&sys_db.join("proxy-pools.json")) {
            data.proxy_pools = arr.into_iter().filter_map(parse_proxy_pool_value).collect();
        }
        if let Some(val) = read_json_value(&sys_db.join("aliases.json")) {
            data.aliases = parse_aliases_value(val);
        }
        if let Some(Value::Object(pricing)) = read_json_value(&sys_db.join("pricing.json")) {
            data.pricing = pricing.into_iter().collect();
        }
        if let Some(val) = read_json_value(&sys_db.join("translator.json")) {
            data.translator_state = val;
        }
        if let Some(Value::Array(arr)) = read_json_value(&sys_usage.join("history.json")) {
            data.usage_history = arr.iter().filter_map(parse_usage_entry_value).collect();
        }
        let daily_path = if sys_usage.join("daily.json").exists() {
            sys_usage.join("daily.json")
        } else {
            sys_usage.join("daily.json.bak")
        };
        if let Some(val) = read_json_value(&daily_path) {
            let (totals, buckets) = parse_daily_file(val);
            data.daily_totals = totals;
            data.daily_buckets = buckets;
        }
        let req_details_path = if sys_usage.join("request-details.json").exists() {
            sys_usage.join("request-details.json")
        } else {
            base.join("request-details.json")
        };
        if let Some(Value::Array(arr)) = read_json_value(&req_details_path) {
            let mut parsed: Vec<RequestDetailRecord> = arr
                .into_iter()
                .filter_map(|v| serde_json::from_value::<RequestDetailRecord>(v).ok())
                .collect();
            if parsed.len() > 200 {
                let overflow = parsed.len() - 200;
                parsed.drain(0..overflow);
            }
            data.request_details = parsed;
        }
        if data.aliases.disabled_models.is_empty() {
            for candidate in [
                sys_db.join("disabledModels.json"),
                base.join("db").join("disabledModels.json"),
                base.join("disabledModels.json"),
            ] {
                if let Some(Value::Object(dm)) = read_json_value(&candidate) {
                    for (prov, list_val) in dm {
                        if let Ok(list) = serde_json::from_value::<Vec<String>>(list_val) {
                            data.aliases.disabled_models.insert(prov, list);
                        }
                    }
                    if !data.aliases.disabled_models.is_empty() {
                        break;
                    }
                }
            }
        }

        let prov_root = base.join("provider");
        if let Ok(entries) = std::fs::read_dir(&prov_root) {
            for entry in entries.flatten() {
                if !entry.path().is_dir() {
                    continue;
                }
                let dir_name = entry.file_name().to_string_lossy().to_string();
                let fallback_prov = dir_name_to_provider_id(&dir_name);
                let status_path = entry.path().join("status.json");
                if let Some(status_val) = read_json_value(&status_path) {
                    if let (Some(prov), Some(enabled)) = (
                        status_val.get("provider").and_then(|v| v.as_str()),
                        status_val.get("enabled").and_then(|v| v.as_bool()),
                    ) {
                        data.provider_statuses.insert(prov.to_lowercase(), enabled);
                    }
                }

                let preferred_file = entry.path().join(format!("{}.json", dir_name));
                let json_file = if preferred_file.exists() {
                    Some(preferred_file)
                } else {
                    std::fs::read_dir(entry.path()).ok().and_then(|rd| {
                        rd.flatten().map(|e| e.path()).find(|p| {
                            p.extension().and_then(|e| e.to_str()) == Some("json")
                                && p.file_name().and_then(|n| n.to_str()) != Some("status.json")
                        })
                    })
                };

                if let Some(file_path) = json_file {
                    if let Some(raw_val) = read_json_value(&file_path) {
                        let arr = match raw_val {
                            Value::Array(a) => a,
                            Value::Object(mut m) => m
                                .remove("connections")
                                .or_else(|| m.remove("providerConnections"))
                                .and_then(|v| v.as_array().cloned())
                                .unwrap_or_default(),
                            _ => Vec::new(),
                        };
                        for item in arr {
                            if let Some(conn) = flatten_connection_value(item, &fallback_prov) {
                                data.connections.push(conn);
                            }
                        }
                    }
                }
            }
        }

        if data.connections.is_empty()
            || settings_empty
            || data.api_keys.is_empty()
            || data.combos.is_empty()
        {
            let legacy_db = base.join("db").join("database.json");
            let fallback_db = if legacy_db.exists() {
                legacy_db
            } else {
                base.join("database.json")
            };
            if let Some(Value::Object(legacy)) = read_json_value(&fallback_db) {
                if data.connections.is_empty() {
                    if let Some(Value::Array(conns)) = legacy.get("providerConnections") {
                        for item in conns {
                            if let Some(conn) = flatten_connection_value(item.clone(), "unknown") {
                                data.connections.push(conn);
                            }
                        }
                    }
                }
                if settings_empty {
                    if let Some(s_val) = legacy.get("settings").cloned() {
                        if let Some(s) = parse_settings_value(s_val) {
                            data.settings = s;
                        }
                    }
                }
                if data.combos.is_empty() {
                    if let Some(Value::Array(arr)) = legacy.get("combos") {
                        data.combos = arr.iter().filter_map(parse_combo_value).collect();
                    }
                }
                if data.api_keys.is_empty() {
                    if let Some(Value::Array(arr)) = legacy.get("apiKeys") {
                        data.api_keys = arr.iter().filter_map(parse_api_key_value).collect();
                    }
                }
                if data.aliases.disabled_models.is_empty() {
                    if let Some(Value::Object(dm)) = legacy.get("disabledModels") {
                        for (prov, list_val) in dm {
                            if let Ok(list) =
                                serde_json::from_value::<Vec<String>>(list_val.clone())
                            {
                                data.aliases.disabled_models.insert(prov.clone(), list);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }

    pub fn next_round_robin_index(&self, key: &str, len: usize, sticky_limit: u32) -> usize {
        if len <= 1 {
            return 0;
        }
        let counter = {
            let read_guard = self.rr_counters.read();
            if let Some(existing) = read_guard.get(key) {
                Arc::clone(existing)
            } else {
                drop(read_guard);
                let mut write_guard = self.rr_counters.write();
                Arc::clone(
                    write_guard
                        .entry(key.to_string())
                        .or_insert_with(|| Arc::new(AtomicUsize::new(0))),
                )
            }
        };
        let step = counter.fetch_add(1, Ordering::Relaxed);
        let sticky = (sticky_limit as usize).max(1);
        (step / sticky) % len
    }

    pub fn get_settings(&self) -> RouterSettings {
        self.inner.read().settings.clone()
    }

    pub fn update_settings(&self, patch: Value) -> RouterSettings {
        let mut guard = self.inner.write();
        if let Some(obj) = patch.as_object() {
            apply_settings_map(&mut guard.settings, obj);
        }
        let updated = guard.settings.clone();
        drop(guard);
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("settings.json"),
                &updated,
            );
        }
        updated
    }

    pub fn list_connections(&self) -> Vec<ProviderConnection> {
        self.inner.read().connections.clone()
    }

    pub fn get_connection_by_id(&self, id: &str) -> Option<ProviderConnection> {
        self.inner
            .read()
            .connections
            .iter()
            .find(|c| c.id == id)
            .cloned()
    }

    pub fn is_provider_enabled(&self, provider_id: &str) -> bool {
        let key = provider_id.trim().to_lowercase();
        self.inner
            .read()
            .provider_statuses
            .get(&key)
            .copied()
            .unwrap_or(true)
    }

    pub fn get_available_connections(&self, provider_id: &str) -> Vec<ProviderConnection> {
        let target = provider_id.to_lowercase();
        let now = now_epoch_secs();
        let cooldowns = self.cooldowns.read();
        let guard = self.inner.read();
        let strategy = guard.settings.fallback_strategy.clone();
        let sticky_limit = guard.settings.sticky_round_robin_limit;

        let mut list: Vec<ProviderConnection> = guard
            .connections
            .iter()
            .filter(|c| c.is_active && c.provider.to_lowercase() == target)
            .filter(|c| match cooldowns.get(&c.id) {
                Some((until, _)) => *until <= now,
                None => true,
            })
            .cloned()
            .collect();
        drop(guard);
        drop(cooldowns);

        list.sort_by_key(|c| c.priority);
        if list.len() > 1 && strategy.eq_ignore_ascii_case("round-robin") {
            let start =
                self.next_round_robin_index(&format!("conn:{}", target), list.len(), sticky_limit);
            list.rotate_left(start);
        }
        list
    }

    pub fn upsert_connection(&self, mut conn: ProviderConnection) -> ProviderConnection {
        if conn.id.trim().is_empty() {
            conn.id = Uuid::new_v4().to_string();
        }
        let now = now_iso_approx();
        if conn.created_at.is_none() {
            conn.created_at = Some(now.clone());
        }
        conn.updated_at = Some(now);
        let provider_id = conn.provider.clone();

        let provider_conns: Vec<ProviderConnection> = {
            let mut guard = self.inner.write();
            if let Some(existing) = guard.connections.iter_mut().find(|c| c.id == conn.id) {
                *existing = conn.clone();
            } else {
                guard.connections.push(conn.clone());
            }
            guard
                .provider_statuses
                .insert(provider_id.to_lowercase(), true);
            guard
                .connections
                .iter()
                .filter(|c| c.provider.eq_ignore_ascii_case(&provider_id))
                .cloned()
                .collect()
        };

        if let Some(base) = &self.data_dir {
            let dir_name = known_provider_dir(&provider_id);
            let dir_path = base.join("provider").join(&dir_name);
            let _ = write_json_atomic(
                &dir_path.join(format!("{}.json", dir_name)),
                &provider_conns,
            );
            let _ = write_json_atomic(
                &dir_path.join("status.json"),
                &json!({ "provider": provider_id, "enabled": true, "updatedAt": now_iso_approx() }),
            );
        }

        self.push_log(
            "INFO",
            format!("Updated connection for provider '{}'", provider_id),
        );
        conn
    }

    pub fn update_connection(
        &self,
        id: &str,
        name: Option<String>,
        api_key: Option<String>,
        proxy_pool_id: Option<String>,
        custom_headers: Option<HashMap<String, String>>,
    ) -> Option<ProviderConnection> {
        let updated = {
            let mut guard = self.inner.write();
            let conn = guard.connections.iter_mut().find(|c| c.id == id)?;
            if let Some(n) = name {
                conn.name = if n.trim().is_empty() { None } else { Some(n) };
            }
            if let Some(k) = api_key {
                if !k.trim().is_empty() {
                    if conn.auth_type.eq_ignore_ascii_case("oauth") {
                        conn.access_token = Some(k);
                    } else {
                        conn.api_key = Some(k);
                    }
                }
            }
            if proxy_pool_id.is_some() || custom_headers.is_some() {
                let mut spec_map = match conn.provider_specific_data.take() {
                    Some(Value::Object(m)) => m,
                    _ => serde_json::Map::new(),
                };
                if let Some(pid) = proxy_pool_id {
                    if pid.trim().is_empty() {
                        spec_map.remove("proxyPoolId");
                        conn.extra.remove("proxyPoolId");
                    } else {
                        spec_map.insert("proxyPoolId".to_string(), Value::String(pid.clone()));
                        conn.extra
                            .insert("proxyPoolId".to_string(), Value::String(pid));
                    }
                }
                if let Some(hdrs) = custom_headers {
                    let mut hm = serde_json::Map::new();
                    for (hk, hv) in hdrs {
                        hm.insert(hk, Value::String(hv));
                    }
                    spec_map.insert("headers".to_string(), Value::Object(hm));
                }
                conn.provider_specific_data = if spec_map.is_empty() {
                    None
                } else {
                    Some(Value::Object(spec_map))
                };
            }
            conn.updated_at = Some(now_iso_approx());
            conn.clone()
        };
        Some(self.upsert_connection(updated))
    }

    pub fn set_connection_test_result(&self, id: &str, status: &str, last_error: Option<String>) {
        let updated = {
            let mut guard = self.inner.write();
            let Some(conn) = guard.connections.iter_mut().find(|c| c.id == id) else {
                return;
            };
            conn.test_status = Some(status.to_string());
            conn.last_error = last_error;
            conn.updated_at = Some(now_iso_approx());
            conn.clone()
        };
        let _ = self.upsert_connection(updated);
    }

    pub fn delete_connection(&self, id: &str) -> bool {
        let removed_provider = {
            let mut guard = self.inner.write();
            if let Some(pos) = guard.connections.iter().position(|c| c.id == id) {
                let removed = guard.connections.remove(pos);
                Some(removed.provider)
            } else {
                None
            }
        };

        if let Some(provider_id) = removed_provider {
            if let Some(base) = &self.data_dir {
                let remaining: Vec<ProviderConnection> = self
                    .inner
                    .read()
                    .connections
                    .iter()
                    .filter(|c| c.provider.eq_ignore_ascii_case(&provider_id))
                    .cloned()
                    .collect();
                let dir_name = known_provider_dir(&provider_id);
                let dir_path = base.join("provider").join(&dir_name);
                let _ = write_json_atomic(&dir_path.join(format!("{}.json", dir_name)), &remaining);
            }
            self.push_log(
                "WARN",
                format!("Deleted connection {} ({})", id, provider_id),
            );
            true
        } else {
            false
        }
    }

    pub fn update_connection_tokens(
        &self,
        id: &str,
        access_token: String,
        refresh_token: Option<String>,
        expires_at: Option<String>,
    ) -> Option<ProviderConnection> {
        let updated = {
            let mut guard = self.inner.write();
            let conn = guard.connections.iter_mut().find(|c| c.id == id)?;
            conn.access_token = Some(access_token);
            if let Some(rt) = refresh_token {
                conn.refresh_token = Some(rt);
            }
            if let Some(exp) = expires_at {
                conn.expires_at = Some(exp);
            }
            conn.updated_at = Some(now_iso_approx());
            conn.clone()
        };
        Some(self.upsert_connection(updated))
    }

    pub fn mark_account_unavailable(&self, conn_id: &str, cooldown_secs: u64, reason: &str) {
        let until = now_epoch_secs() + cooldown_secs.max(1);
        self.cooldowns
            .write()
            .insert(conn_id.to_string(), (until, reason.to_string()));
        if let Some(conn) = self
            .inner
            .write()
            .connections
            .iter_mut()
            .find(|c| c.id == conn_id)
        {
            conn.last_error = Some(reason.to_string());
            conn.rate_limited_until = Some(until);
        }
        self.push_log(
            "WARN",
            format!(
                "Account {} cooldown {}s: {}",
                conn_id, cooldown_secs, reason
            ),
        );
    }

    pub fn clear_account_error(&self, conn_id: &str) {
        self.cooldowns.write().remove(conn_id);
        if let Some(conn) = self
            .inner
            .write()
            .connections
            .iter_mut()
            .find(|c| c.id == conn_id)
        {
            conn.last_error = None;
            conn.rate_limited_until = None;
            conn.test_status = Some("active".to_string());
        }
    }

    pub fn deactivate_connection(&self, conn_id: &str, reason: &str) -> Option<ProviderConnection> {
        self.cooldowns.write().remove(conn_id);
        let updated = {
            let mut guard = self.inner.write();
            let conn = guard.connections.iter_mut().find(|c| c.id == conn_id)?;
            conn.is_active = false;
            conn.last_error = Some(reason.to_string());
            conn.test_status = Some("error".to_string());
            conn.updated_at = Some(now_iso_approx());
            conn.clone()
        };
        let saved = self.upsert_connection(updated);
        self.push_log(
            "ERROR",
            format!(
                "Deactivated connection {} due to unrecoverable error: {}",
                conn_id, reason
            ),
        );
        Some(saved)
    }

    pub fn toggle_connection(&self, id: &str) -> Option<bool> {
        let updated = {
            let mut guard = self.inner.write();
            let conn = guard.connections.iter_mut().find(|c| c.id == id)?;
            conn.is_active = !conn.is_active;
            conn.updated_at = Some(now_iso_approx());
            conn.clone()
        };
        let active = updated.is_active;
        let _ = self.upsert_connection(updated);
        Some(active)
    }

    pub fn move_connection_priority(&self, id: &str, delta: i32) -> bool {
        let updated = {
            let mut guard = self.inner.write();
            let Some(conn) = guard.connections.iter_mut().find(|c| c.id == id) else {
                return false;
            };
            conn.priority = (conn.priority + delta).clamp(1, 999);
            conn.updated_at = Some(now_iso_approx());
            conn.clone()
        };
        let _ = self.upsert_connection(updated);
        true
    }

    pub fn list_nodes(&self) -> Vec<ProviderNode> {
        self.inner.read().nodes.clone()
    }

    pub fn upsert_node(&self, mut node: ProviderNode) -> ProviderNode {
        if node.id.trim().is_empty() {
            node.id = format!("{}-{}", node.node_type, Uuid::new_v4().simple());
        }
        let all_nodes = {
            let mut guard = self.inner.write();
            if let Some(existing) = guard.nodes.iter_mut().find(|n| n.id == node.id) {
                *existing = node.clone();
            } else {
                guard.nodes.push(node.clone());
            }
            guard.nodes.clone()
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("nodes.json"),
                &all_nodes,
            );
        }
        node
    }

    pub fn delete_node(&self, id: &str) -> bool {
        let mut guard = self.inner.write();
        if let Some(pos) = guard.nodes.iter().position(|n| n.id == id) {
            guard.nodes.remove(pos);
            let all = guard.nodes.clone();
            drop(guard);
            if let Some(base) = &self.data_dir {
                let _ = write_json_atomic(&base.join("system").join("db").join("nodes.json"), &all);
            }
            true
        } else {
            false
        }
    }

    pub fn list_proxy_pools(&self) -> Vec<ProxyPoolRecord> {
        self.inner.read().proxy_pools.clone()
    }

    pub fn get_proxy_pool(&self, id: &str) -> Option<ProxyPoolRecord> {
        self.inner
            .read()
            .proxy_pools
            .iter()
            .find(|p| p.id == id)
            .cloned()
    }

    pub fn upsert_proxy_pool(&self, mut pool: ProxyPoolRecord) -> ProxyPoolRecord {
        if pool.id.trim().is_empty() {
            pool.id = Uuid::new_v4().to_string();
        }
        if pool.created_at.is_none() {
            pool.created_at = Some(now_iso_approx());
        }
        let all = {
            let mut guard = self.inner.write();
            if let Some(existing) = guard.proxy_pools.iter_mut().find(|p| p.id == pool.id) {
                *existing = pool.clone();
            } else {
                guard.proxy_pools.push(pool.clone());
            }
            guard.proxy_pools.clone()
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("proxy-pools.json"),
                &all,
            );
        }
        pool
    }

    pub fn update_proxy_pool(
        &self,
        id: &str,
        name: Option<String>,
        url: Option<String>,
        is_active: Option<bool>,
        test_status: Option<String>,
    ) -> Option<ProxyPoolRecord> {
        let (updated, all) = {
            let mut guard = self.inner.write();
            let pool = guard.proxy_pools.iter_mut().find(|p| p.id == id)?;
            if let Some(n) = name {
                pool.name = n;
            }
            if let Some(u) = url {
                pool.url = u;
            }
            if let Some(active) = is_active {
                pool.is_active = active;
            }
            if let Some(status) = test_status {
                pool.test_status = Some(status);
            }
            let clone = pool.clone();
            (clone, guard.proxy_pools.clone())
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("proxy-pools.json"),
                &all,
            );
        }
        Some(updated)
    }

    pub fn update_proxy_pool_options(
        &self,
        id: &str,
        no_proxy: Option<Option<String>>,
        strict_proxy: Option<bool>,
    ) -> Option<ProxyPoolRecord> {
        let (updated, all) = {
            let mut guard = self.inner.write();
            let pool = guard.proxy_pools.iter_mut().find(|p| p.id == id)?;
            if let Some(np) = no_proxy {
                pool.no_proxy = np;
            }
            if let Some(sp) = strict_proxy {
                pool.strict_proxy = sp;
            }
            let clone = pool.clone();
            (clone, guard.proxy_pools.clone())
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("proxy-pools.json"),
                &all,
            );
        }
        Some(updated)
    }

    pub fn toggle_proxy_pool(&self, id: &str) -> Option<bool> {
        let (new_state, all) = {
            let mut guard = self.inner.write();
            let pool = guard.proxy_pools.iter_mut().find(|p| p.id == id)?;
            pool.is_active = !pool.is_active;
            (pool.is_active, guard.proxy_pools.clone())
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("proxy-pools.json"),
                &all,
            );
        }
        Some(new_state)
    }

    pub fn delete_proxy_pool(&self, id: &str) -> bool {
        let mut guard = self.inner.write();
        if let Some(pos) = guard.proxy_pools.iter().position(|p| p.id == id) {
            guard.proxy_pools.remove(pos);
            let all = guard.proxy_pools.clone();
            drop(guard);
            if let Some(base) = &self.data_dir {
                let _ = write_json_atomic(
                    &base.join("system").join("db").join("proxy-pools.json"),
                    &all,
                );
            }
            true
        } else {
            false
        }
    }

    pub fn list_combos(&self) -> Vec<ComboRecord> {
        self.inner.read().combos.clone()
    }

    pub fn get_combo_by_name(&self, name: &str) -> Option<ComboRecord> {
        self.inner
            .read()
            .combos
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))
            .cloned()
    }

    pub fn upsert_combo(&self, mut combo: ComboRecord) -> ComboRecord {
        if combo.id.trim().is_empty() {
            combo.id = Uuid::new_v4().to_string();
        }
        let now = now_iso_approx();
        if combo.created_at.is_none() {
            combo.created_at = Some(now.clone());
        }
        combo.updated_at = Some(now);
        let all_combos = {
            let mut guard = self.inner.write();
            if let Some(existing) = guard
                .combos
                .iter_mut()
                .find(|c| c.id == combo.id || c.name == combo.name)
            {
                *existing = combo.clone();
            } else {
                guard.combos.push(combo.clone());
            }
            guard.combos.clone()
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("combos.json"),
                &all_combos,
            );
        }
        combo
    }

    pub fn update_combo(
        &self,
        id: &str,
        name: Option<String>,
        kind: Option<String>,
        models: Option<Vec<Value>>,
    ) -> Option<ComboRecord> {
        let (updated, all) = {
            let mut guard = self.inner.write();
            let combo = guard
                .combos
                .iter_mut()
                .find(|c| c.id == id || c.name == id)?;
            if let Some(n) = name {
                combo.name = n;
            }
            if let Some(k) = kind {
                combo.kind = Some(k);
            }
            if let Some(m) = models {
                combo.models = m;
            }
            combo.updated_at = Some(now_iso_approx());
            let clone = combo.clone();
            (clone, guard.combos.clone())
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(&base.join("system").join("db").join("combos.json"), &all);
        }
        Some(updated)
    }

    pub fn delete_combo(&self, id: &str) -> bool {
        let mut guard = self.inner.write();
        if let Some(pos) = guard.combos.iter().position(|c| c.id == id || c.name == id) {
            guard.combos.remove(pos);
            let all = guard.combos.clone();
            drop(guard);
            if let Some(base) = &self.data_dir {
                let _ =
                    write_json_atomic(&base.join("system").join("db").join("combos.json"), &all);
            }
            true
        } else {
            false
        }
    }

    pub fn list_api_keys(&self) -> Vec<ApiKeyRecord> {
        self.inner.read().api_keys.clone()
    }

    pub fn create_api_key(&self, name: &str) -> ApiKeyRecord {
        let rec = ApiKeyRecord {
            id: Uuid::new_v4().to_string(),
            key: format!("sk-dc-{}", Uuid::new_v4().simple()),
            name: name.to_string(),
            is_active: true,
            created_at: Some(now_iso_approx()),
            restrict_access: false,
            allowed_models: Vec::new(),
        };
        let all = {
            let mut guard = self.inner.write();
            guard.api_keys.push(rec.clone());
            guard.api_keys.clone()
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(&base.join("system").join("db").join("api-keys.json"), &all);
        }
        rec
    }

    pub fn update_api_key_access(
        &self,
        id: &str,
        restrict_access: bool,
        allowed_models: Vec<String>,
    ) -> Option<ApiKeyRecord> {
        let (updated, all) = {
            let mut guard = self.inner.write();
            let item = guard.api_keys.iter_mut().find(|k| k.id == id)?;
            item.restrict_access = restrict_access;
            item.allowed_models = allowed_models;
            let clone = item.clone();
            (clone, guard.api_keys.clone())
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(&base.join("system").join("db").join("api-keys.json"), &all);
        }
        Some(updated)
    }

    pub fn is_model_allowed_for_key(&self, key: &str, model: &str) -> bool {
        let trimmed = key.trim();
        let guard = self.inner.read();
        let Some(rec) = guard
            .api_keys
            .iter()
            .find(|k| k.is_active && k.key == trimmed)
        else {
            return true;
        };
        if !rec.restrict_access {
            return true;
        }
        if rec.allowed_models.is_empty() {
            return false;
        }
        rec.allowed_models
            .iter()
            .any(|pattern| pattern_matches_model(pattern, model))
    }

    pub fn delete_api_key(&self, id: &str) -> bool {
        let mut guard = self.inner.write();
        if let Some(pos) = guard.api_keys.iter().position(|k| k.id == id) {
            guard.api_keys.remove(pos);
            let all = guard.api_keys.clone();
            drop(guard);
            if let Some(base) = &self.data_dir {
                let _ =
                    write_json_atomic(&base.join("system").join("db").join("api-keys.json"), &all);
            }
            true
        } else {
            false
        }
    }

    pub fn toggle_api_key(&self, id: &str) -> Option<bool> {
        let mut guard = self.inner.write();
        let state = if let Some(item) = guard.api_keys.iter_mut().find(|k| k.id == id) {
            item.is_active = !item.is_active;
            Some(item.is_active)
        } else {
            None
        };
        let all = guard.api_keys.clone();
        drop(guard);
        if state.is_some() {
            if let Some(base) = &self.data_dir {
                let _ =
                    write_json_atomic(&base.join("system").join("db").join("api-keys.json"), &all);
            }
        }
        state
    }

    pub fn validate_api_key(&self, candidate: &str) -> bool {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return false;
        }
        self.inner
            .read()
            .api_keys
            .iter()
            .any(|k| k.is_active && k.key == trimmed)
    }

    pub fn get_aliases(&self) -> AliasesFile {
        self.inner.read().aliases.clone()
    }

    pub fn set_model_alias(&self, alias: &str, target: &str) {
        let snapshot = {
            let mut guard = self.inner.write();
            guard
                .aliases
                .model_aliases
                .insert(alias.to_string(), target.to_string());
            guard.aliases.clone()
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("aliases.json"),
                &snapshot,
            );
        }
    }

    pub fn delete_model_alias(&self, alias: &str) -> bool {
        let (removed, snapshot) = {
            let mut guard = self.inner.write();
            let r = guard.aliases.model_aliases.remove(alias).is_some();
            (r, guard.aliases.clone())
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("aliases.json"),
                &snapshot,
            );
        }
        removed
    }

    pub fn add_custom_model(&self, provider: &str, model_id: &str, model_name: &str) -> Value {
        let entry = json!({
            "provider": provider,
            "id": model_id,
            "name": if model_name.trim().is_empty() { model_id } else { model_name }
        });
        let snapshot = {
            let mut guard = self.inner.write();
            guard.aliases.custom_models.retain(|m| {
                !(m.get("provider")
                    .and_then(|v| v.as_str())
                    .map(|p| p.eq_ignore_ascii_case(provider))
                    .unwrap_or(false)
                    && m.get("id")
                        .and_then(|v| v.as_str())
                        .map(|id| id.eq_ignore_ascii_case(model_id))
                        .unwrap_or(false))
            });
            guard.aliases.custom_models.push(entry.clone());
            guard.aliases.clone()
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("aliases.json"),
                &snapshot,
            );
        }
        entry
    }

    pub fn remove_custom_model(&self, provider: &str, model_id: &str) -> bool {
        let (removed, snapshot) = {
            let mut guard = self.inner.write();
            let before = guard.aliases.custom_models.len();
            guard.aliases.custom_models.retain(|m| {
                !(m.get("provider")
                    .and_then(|v| v.as_str())
                    .map(|p| p.eq_ignore_ascii_case(provider))
                    .unwrap_or(false)
                    && m.get("id")
                        .and_then(|v| v.as_str())
                        .map(|id| id.eq_ignore_ascii_case(model_id))
                        .unwrap_or(false))
            });
            (
                guard.aliases.custom_models.len() < before,
                guard.aliases.clone(),
            )
        };
        if removed {
            if let Some(base) = &self.data_dir {
                let _ = write_json_atomic(
                    &base.join("system").join("db").join("aliases.json"),
                    &snapshot,
                );
            }
        }
        removed
    }

    pub fn list_custom_models(&self, provider: Option<&str>) -> Vec<Value> {
        let guard = self.inner.read();
        match provider {
            Some(p) => guard
                .aliases
                .custom_models
                .iter()
                .filter(|m| {
                    m.get("provider")
                        .and_then(|v| v.as_str())
                        .map(|x| x.eq_ignore_ascii_case(p))
                        .unwrap_or(false)
                })
                .cloned()
                .collect(),
            None => guard.aliases.custom_models.clone(),
        }
    }

    pub fn is_model_disabled(&self, provider: &str, model: &str) -> bool {
        let guard = self.inner.read();
        if let Some(list) = guard.aliases.disabled_models.get(provider) {
            return list.iter().any(|m| m.eq_ignore_ascii_case(model));
        }
        false
    }

    pub fn toggle_disabled_model(&self, provider: &str, model: &str) -> bool {
        let (now_disabled, snapshot) = {
            let mut guard = self.inner.write();
            let entry = guard
                .aliases
                .disabled_models
                .entry(provider.to_string())
                .or_default();
            let disabled =
                if let Some(pos) = entry.iter().position(|m| m.eq_ignore_ascii_case(model)) {
                    entry.remove(pos);
                    false
                } else {
                    entry.push(model.to_string());
                    true
                };
            (disabled, guard.aliases.clone())
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("aliases.json"),
                &snapshot,
            );
        }
        now_disabled
    }

    pub fn list_disabled_models(&self, provider: &str) -> Vec<String> {
        self.inner
            .read()
            .aliases
            .disabled_models
            .get(provider)
            .cloned()
            .unwrap_or_default()
    }

    pub fn list_all_disabled_models(&self) -> HashMap<String, Vec<String>> {
        self.inner.read().aliases.disabled_models.clone()
    }

    pub fn set_disabled_models(&self, provider: &str, models: Vec<String>) {
        let snapshot = {
            let mut guard = self.inner.write();
            if models.is_empty() {
                guard.aliases.disabled_models.remove(provider);
            } else {
                guard
                    .aliases
                    .disabled_models
                    .insert(provider.to_string(), models);
            }
            guard.aliases.clone()
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("aliases.json"),
                &snapshot,
            );
        }
    }

    pub fn get_translator_state(&self) -> Value {
        let v = self.inner.read().translator_state.clone();
        if v.is_null() {
            json!({})
        } else {
            v
        }
    }

    pub fn save_translator_state(&self, state_val: Value) {
        {
            let mut guard = self.inner.write();
            guard.translator_state = state_val.clone();
        }
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("translator.json"),
                &state_val,
            );
        }
    }

    pub fn push_log(&self, level: &str, message: String) {
        let mut guard = self.inner.write();
        guard.console_logs.push(ConsoleLogEntry {
            timestamp: now_epoch_secs(),
            level: level.to_string(),
            message,
        });
        if guard.console_logs.len() > 400 {
            let overflow = guard.console_logs.len() - 400;
            guard.console_logs.drain(0..overflow);
        }
    }

    pub fn get_console_logs(&self, limit: usize) -> Vec<ConsoleLogEntry> {
        let guard = self.inner.read();
        let len = guard.console_logs.len();
        let start = len.saturating_sub(limit);
        guard.console_logs[start..].to_vec()
    }

    pub fn clear_console_logs(&self) {
        self.inner.write().console_logs.clear();
    }

    pub fn record_request_detail(&self, record: RequestDetailRecord) {
        let snapshot = {
            let mut guard = self.inner.write();
            guard.request_details.push(record);
            if guard.request_details.len() > 200 {
                let overflow = guard.request_details.len() - 200;
                guard.request_details.drain(0..overflow);
            }
            if self.data_dir.is_some() {
                Some(guard.request_details.clone())
            } else {
                None
            }
        };
        if let (Some(base), Some(details)) = (&self.data_dir, snapshot) {
            let _ = write_json_atomic(
                &base
                    .join("system")
                    .join("usage")
                    .join("request-details.json"),
                &details,
            );
        }
    }

    pub fn list_request_details(
        &self,
        provider: Option<&str>,
        search: Option<&str>,
        limit: usize,
    ) -> Vec<RequestDetailRecord> {
        let guard = self.inner.read();
        let prov_filter = provider
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let search_filter = search
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let mut matched: Vec<RequestDetailRecord> = guard
            .request_details
            .iter()
            .rev()
            .filter(|rec| {
                if let Some(ref pf) = prov_filter {
                    if !rec.provider.to_lowercase().contains(pf) {
                        return false;
                    }
                }
                if let Some(ref sf) = search_filter {
                    let in_model = rec.model.to_lowercase().contains(sf);
                    let in_prov = rec.provider.to_lowercase().contains(sf);
                    let in_id = rec.id.to_lowercase().contains(sf);
                    if !in_model && !in_prov && !in_id {
                        return false;
                    }
                }
                true
            })
            .take(limit.clamp(1, 200))
            .cloned()
            .collect();
        matched.reverse();
        matched
    }

    pub fn get_request_detail(&self, id: &str) -> Option<RequestDetailRecord> {
        self.inner
            .read()
            .request_details
            .iter()
            .find(|r| r.id == id)
            .cloned()
    }

    pub fn clear_request_details(&self) {
        self.inner.write().request_details.clear();
        if let Some(base) = &self.data_dir {
            let empty: Vec<RequestDetailRecord> = Vec::new();
            let _ = write_json_atomic(
                &base
                    .join("system")
                    .join("usage")
                    .join("request-details.json"),
                &empty,
            );
        }
    }

    pub fn clear_usage_history(&self) {
        {
            let mut guard = self.inner.write();
            guard.usage_history.clear();
            guard.daily_totals = AggregatedDailyTotals::default();
            guard.daily_buckets.clear();
        }
        if let Some(base) = &self.data_dir {
            let empty: Vec<UsageEntry> = Vec::new();
            let _ = write_json_atomic(
                &base.join("system").join("usage").join("history.json"),
                &empty,
            );
        }
    }

    pub fn record_usage(&self, entry: UsageEntry) {
        let log_msg = format!(
            "{} -> {}/{} [{}] ({}in {}out {}cached, {}ms)",
            entry.status,
            entry.provider,
            entry.model,
            entry.connection_id.as_deref().unwrap_or("direct"),
            entry.prompt_tokens,
            entry.completion_tokens,
            entry.cached_tokens,
            entry.duration_ms
        );
        let date_key = epoch_secs_to_date_key(entry.timestamp);
        let (history_snapshot, daily_snapshot) = {
            let mut guard = self.inner.write();
            let rates = lookup_pricing_rates(&guard.pricing, &entry.provider, &entry.model);
            let entry_cost = compute_cost(
                entry.prompt_tokens,
                entry.completion_tokens,
                entry.cached_tokens,
                rates,
            );

            if guard.daily_totals.loaded_from_daily {
                guard.daily_totals.requests += 1;
                guard.daily_totals.prompt_tokens += entry.prompt_tokens;
                guard.daily_totals.cached_tokens += entry.cached_tokens;
                guard.daily_totals.completion_tokens += entry.completion_tokens;
                guard.daily_totals.cost += entry_cost;
                *guard
                    .daily_totals
                    .by_provider
                    .entry(entry.provider.clone())
                    .or_insert(0) += entry.total_tokens.max(1);
            }

            let bucket = guard
                .daily_buckets
                .entry(date_key.clone())
                .or_insert_with(|| DailyBucket {
                    date_key: date_key.clone(),
                    ..Default::default()
                });
            bucket.requests += 1;
            bucket.prompt_tokens += entry.prompt_tokens;
            bucket.cached_tokens += entry.cached_tokens;
            bucket.completion_tokens += entry.completion_tokens;
            bucket.cost += entry_cost;
            let prov_bucket = bucket
                .by_provider
                .entry(entry.provider.clone())
                .or_default();
            prov_bucket.requests += 1;
            prov_bucket.prompt_tokens += entry.prompt_tokens;
            prov_bucket.completion_tokens += entry.completion_tokens;
            prov_bucket.cached_tokens += entry.cached_tokens;
            prov_bucket.cost += entry_cost;

            guard.console_logs.push(ConsoleLogEntry {
                timestamp: entry.timestamp,
                level: if entry.status < 400 { "OK" } else { "ERR" }.to_string(),
                message: log_msg,
            });
            if guard.console_logs.len() > 400 {
                let overflow = guard.console_logs.len() - 400;
                guard.console_logs.drain(0..overflow);
            }
            guard.usage_history.push(entry);
            if guard.usage_history.len() > 5000 {
                let overflow = guard.usage_history.len() - 5000;
                guard.usage_history.drain(0..overflow);
            }
            (
                guard.usage_history.clone(),
                serialize_daily_buckets(&guard.daily_buckets),
            )
        };
        if let Some(base) = &self.data_dir {
            let usage_dir = base.join("system").join("usage");
            let _ = write_json_atomic(&usage_dir.join("history.json"), &history_snapshot);
            let _ = write_json_atomic(&usage_dir.join("daily.json"), &daily_snapshot);
        }
    }

    pub fn get_usage_history(&self, limit: usize) -> Vec<UsageEntry> {
        let guard = self.inner.read();
        let len = guard.usage_history.len();
        let start = len.saturating_sub(limit);
        guard.usage_history[start..].to_vec()
    }

    pub fn get_usage_stats(&self) -> Value {
        self.get_usage_stats_for_period(None)
    }

    pub fn get_usage_stats_for_period(&self, since_ms: Option<u64>) -> Value {
        let guard = self.inner.read();
        let active_connections = guard.connections.iter().filter(|c| c.is_active).count();

        if since_ms.is_none()
            && guard.daily_totals.loaded_from_daily
            && guard.daily_totals.requests > 0
        {
            let total_tokens =
                guard.daily_totals.prompt_tokens + guard.daily_totals.completion_tokens;
            let est_cost = if guard.daily_totals.cost > 0.0 {
                guard.daily_totals.cost
            } else {
                compute_cost(
                    guard.daily_totals.prompt_tokens,
                    guard.daily_totals.completion_tokens,
                    guard.daily_totals.cached_tokens,
                    (1.0, 4.0, 0.2),
                )
            };
            return json!({
                "total_requests": guard.daily_totals.requests,
                "prompt_tokens": guard.daily_totals.prompt_tokens,
                "cached_tokens": guard.daily_totals.cached_tokens,
                "completion_tokens": guard.daily_totals.completion_tokens,
                "total_tokens": total_tokens,
                "est_cost": est_cost,
                "active_connections": active_connections,
                "by_provider": guard.daily_totals.by_provider,
                "engine": "rust-native"
            });
        }

        let cutoff_secs = since_ms.map(|ms| if ms > 10_000_000_000 { ms / 1000 } else { ms });
        let mut total_requests: u64 = 0;
        let mut prompt_tokens: u64 = 0;
        let mut cached_tokens: u64 = 0;
        let mut completion_tokens: u64 = 0;
        let mut est_cost: f64 = 0.0;
        let mut by_provider: HashMap<String, u64> = HashMap::new();

        for u in &guard.usage_history {
            if let Some(cutoff) = cutoff_secs {
                if u.timestamp < cutoff {
                    continue;
                }
            }
            total_requests += 1;
            prompt_tokens += u.prompt_tokens;
            cached_tokens += u.cached_tokens;
            completion_tokens += u.completion_tokens;
            let rates = lookup_pricing_rates(&guard.pricing, &u.provider, &u.model);
            est_cost += compute_cost(u.prompt_tokens, u.completion_tokens, u.cached_tokens, rates);
            *by_provider.entry(u.provider.clone()).or_insert(0) += u.total_tokens.max(1);
        }

        let total_tokens = prompt_tokens + completion_tokens;
        json!({
            "total_requests": total_requests,
            "prompt_tokens": prompt_tokens,
            "cached_tokens": cached_tokens,
            "completion_tokens": completion_tokens,
            "total_tokens": total_tokens,
            "est_cost": est_cost,
            "active_connections": active_connections,
            "by_provider": by_provider,
            "engine": "rust-native"
        })
    }

    pub fn get_usage_chart(&self, days: usize) -> Value {
        let clamped_days = days.clamp(1, 365);
        let now = now_epoch_secs();
        let guard = self.inner.read();
        let mut buckets_by_day: HashMap<String, (u64, u64, u64, u64, f64)> = HashMap::new();

        if !guard.daily_buckets.is_empty() {
            for (k, b) in &guard.daily_buckets {
                buckets_by_day.insert(
                    k.clone(),
                    (
                        b.requests,
                        b.prompt_tokens,
                        b.completion_tokens,
                        b.cached_tokens,
                        b.cost,
                    ),
                );
            }
        } else {
            for u in &guard.usage_history {
                let dk = epoch_secs_to_date_key(u.timestamp);
                let rates = lookup_pricing_rates(&guard.pricing, &u.provider, &u.model);
                let cost =
                    compute_cost(u.prompt_tokens, u.completion_tokens, u.cached_tokens, rates);
                let entry = buckets_by_day.entry(dk).or_insert((0, 0, 0, 0, 0.0));
                entry.0 += 1;
                entry.1 += u.prompt_tokens;
                entry.2 += u.completion_tokens;
                entry.3 += u.cached_tokens;
                entry.4 += cost;
            }
        }

        let mut points = Vec::with_capacity(clamped_days);
        for offset in (0..clamped_days).rev() {
            let day_secs = now.saturating_sub((offset as u64) * 86400);
            let dk = epoch_secs_to_date_key(day_secs);
            let (requests, prompt_tokens, completion_tokens, cached_tokens, cost) = buckets_by_day
                .get(&dk)
                .copied()
                .unwrap_or((0, 0, 0, 0, 0.0));
            points.push(json!({
                "date": dk,
                "requests": requests,
                "promptTokens": prompt_tokens,
                "completionTokens": completion_tokens,
                "cachedTokens": cached_tokens,
                "totalTokens": prompt_tokens + completion_tokens,
                "cost": cost
            }));
        }
        json!({
            "days": clamped_days,
            "series": points
        })
    }

    pub fn get_provider_usage_breakdown(&self) -> Value {
        self.get_provider_usage_breakdown_for_period(None)
    }

    pub fn get_provider_usage_breakdown_for_period(&self, since_ms: Option<u64>) -> Value {
        let cutoff_secs = since_ms.map(|ms| if ms > 10_000_000_000 { ms / 1000 } else { ms });
        let guard = self.inner.read();
        type ProvUsageAgg = (u64, u64, u64, u64, u64, f64, u64);
        let mut map: HashMap<String, ProvUsageAgg> = HashMap::new();
        for u in &guard.usage_history {
            if let Some(cutoff) = cutoff_secs {
                if u.timestamp < cutoff {
                    continue;
                }
            }
            let rates = lookup_pricing_rates(&guard.pricing, &u.provider, &u.model);
            let cost = compute_cost(u.prompt_tokens, u.completion_tokens, u.cached_tokens, rates);
            let entry = map
                .entry(u.provider.clone())
                .or_insert((0, 0, 0, 0, 0, 0.0, 0));
            entry.0 += 1;
            if u.status >= 400 {
                entry.1 += 1;
            }
            entry.2 += u.prompt_tokens;
            entry.3 += u.completion_tokens;
            entry.4 += u.cached_tokens;
            entry.5 += cost;
            entry.6 += u.duration_ms;
        }
        let mut providers: Vec<Value> = map
            .into_iter()
            .map(
                |(provider, (reqs, errs, p_tok, c_tok, cache_tok, cost, total_ms))| {
                    let conn_count = guard
                        .connections
                        .iter()
                        .filter(|c| c.provider.eq_ignore_ascii_case(&provider) && c.is_active)
                        .count();
                    let avg_latency_ms = total_ms.checked_div(reqs).unwrap_or(0);
                    let success_rate = if reqs > 0 {
                        ((reqs.saturating_sub(errs)) as f64 / reqs as f64) * 100.0
                    } else {
                        100.0
                    };
                    json!({
                        "provider": provider,
                        "requests": reqs,
                        "errors": errs,
                        "promptTokens": p_tok,
                        "completionTokens": c_tok,
                        "cachedTokens": cache_tok,
                        "totalTokens": p_tok + c_tok,
                        "cost": cost,
                        "avgLatencyMs": avg_latency_ms,
                        "successRate": success_rate,
                        "activeConnections": conn_count
                    })
                },
            )
            .collect();
        providers.sort_by(|a, b| {
            b["totalTokens"]
                .as_u64()
                .unwrap_or(0)
                .cmp(&a["totalTokens"].as_u64().unwrap_or(0))
        });
        json!({ "providers": providers, "count": providers.len() })
    }

    pub fn get_pricing(&self) -> Value {
        let guard = self.inner.read();
        let mut merged = serde_json::Map::new();
        let defaults = [
            ("claude-opus-4-6", 5.0, 25.0, 0.5),
            ("claude-sonnet-4-6", 3.0, 15.0, 0.3),
            ("claude-haiku-4-5-20251001", 1.0, 5.0, 0.1),
            ("gpt-4o", 2.5, 10.0, 1.25),
            ("gpt-4o-mini", 0.15, 0.60, 0.075),
            ("gpt-5", 2.5, 10.0, 1.25),
            ("gemini-2.5-pro", 2.0, 12.0, 0.25),
            ("gemini-2.5-flash", 0.30, 2.50, 0.03),
            ("deepseek-chat", 0.27, 1.10, 0.07),
            ("deepseek-reasoner", 0.55, 2.19, 0.14),
            ("kimi-k2.5", 1.20, 4.80, 0.60),
            ("glm-5", 0.60, 2.40, 0.15),
        ];
        for (model, inp, out, cached) in defaults {
            merged.insert(
                model.to_string(),
                json!({ "input": inp, "output": out, "cached": cached }),
            );
        }
        for (k, v) in &guard.pricing {
            merged.insert(k.clone(), v.clone());
        }
        json!({
            "pricing": Value::Object(merged),
            "custom": guard.pricing
        })
    }

    pub fn update_pricing(
        &self,
        model: &str,
        input_per_1m: f64,
        output_per_1m: f64,
        cached_per_1m: f64,
    ) -> Value {
        let entry = json!({
            "input": input_per_1m,
            "output": output_per_1m,
            "cached": cached_per_1m
        });
        let snapshot = {
            let mut guard = self.inner.write();
            guard.pricing.insert(model.to_string(), entry.clone());
            guard.pricing.clone()
        };
        if let Some(base) = &self.data_dir {
            let _ = write_json_atomic(
                &base.join("system").join("db").join("pricing.json"),
                &snapshot,
            );
        }
        entry
    }

    pub fn delete_pricing(&self, model: &str) -> bool {
        let (removed, snapshot) = {
            let mut guard = self.inner.write();
            let r = guard.pricing.remove(model).is_some();
            (r, guard.pricing.clone())
        };
        if removed {
            if let Some(base) = &self.data_dir {
                let _ = write_json_atomic(
                    &base.join("system").join("db").join("pricing.json"),
                    &snapshot,
                );
            }
        }
        removed
    }

    pub fn reset_pricing(&self) {
        {
            let mut guard = self.inner.write();
            guard.pricing.clear();
        }
        if let Some(base) = &self.data_dir {
            let empty: HashMap<String, Value> = HashMap::new();
            let _ = write_json_atomic(&base.join("system").join("db").join("pricing.json"), &empty);
        }
    }

    pub fn export_db(&self) -> Value {
        let guard = self.inner.read();
        json!({
            "settings": guard.settings,
            "providerConnections": guard.connections,
            "providerNodes": guard.nodes,
            "proxyPools": guard.proxy_pools,
            "apiKeys": guard.api_keys,
            "combos": guard.combos,
            "modelAliases": guard.aliases.model_aliases,
            "customModels": guard.aliases.custom_models,
            "mitmAlias": guard.aliases.mitm_alias,
            "pricing": guard.pricing
        })
    }

    pub fn import_db(&self, payload: Value) -> Result<(), String> {
        let obj = payload
            .as_object()
            .ok_or_else(|| "Invalid database payload".to_string())?;
        if let Some(s) = obj.get("settings") {
            self.update_settings(s.clone());
        }
        if let Some(Value::Array(conns)) = obj.get("providerConnections") {
            for item in conns {
                if let Some(conn) = flatten_connection_value(item.clone(), "unknown") {
                    self.upsert_connection(conn);
                }
            }
        }
        if let Some(Value::Array(combos)) = obj.get("combos") {
            for item in combos {
                if let Some(combo) = parse_combo_value(item) {
                    self.upsert_combo(combo);
                }
            }
        }
        if let Some(Value::Array(nodes)) = obj.get("providerNodes") {
            for item in nodes {
                if let Some(node) = parse_node_value(item.clone()) {
                    self.upsert_node(node);
                }
            }
        }
        if let Some(Value::Array(pools)) = obj.get("proxyPools") {
            for item in pools {
                if let Some(pool) = parse_proxy_pool_value(item.clone()) {
                    self.upsert_proxy_pool(pool);
                }
            }
        }
        if let Some(Value::Array(keys)) = obj.get("apiKeys") {
            let all_keys = {
                let mut guard = self.inner.write();
                for item in keys {
                    if let Some(parsed) = parse_api_key_value(item) {
                        if let Some(existing) = guard
                            .api_keys
                            .iter_mut()
                            .find(|k| k.id == parsed.id || k.key == parsed.key)
                        {
                            *existing = parsed;
                        } else {
                            guard.api_keys.push(parsed);
                        }
                    }
                }
                guard.api_keys.clone()
            };
            if let Some(base) = &self.data_dir {
                let _ = write_json_atomic(
                    &base.join("system").join("db").join("api-keys.json"),
                    &all_keys,
                );
            }
        }

        let mut aliases_dirty = false;
        if let Some(Value::Object(aliases)) = obj.get("modelAliases") {
            let mut guard = self.inner.write();
            for (k, v) in aliases {
                if let Some(target) = v.as_str() {
                    guard
                        .aliases
                        .model_aliases
                        .insert(k.clone(), target.to_string());
                    aliases_dirty = true;
                }
            }
        }
        if let Some(Value::Array(custom_models)) = obj.get("customModels") {
            let mut guard = self.inner.write();
            guard.aliases.custom_models = custom_models.clone();
            aliases_dirty = true;
        }
        if let Some(Value::Object(mitm_alias)) = obj.get("mitmAlias") {
            let mut guard = self.inner.write();
            for (k, v) in mitm_alias {
                guard.aliases.mitm_alias.insert(k.clone(), v.clone());
            }
            aliases_dirty = true;
        }
        if aliases_dirty {
            let snapshot = self.inner.read().aliases.clone();
            if let Some(base) = &self.data_dir {
                let _ = write_json_atomic(
                    &base.join("system").join("db").join("aliases.json"),
                    &snapshot,
                );
            }
        }

        if let Some(Value::Object(pricing)) = obj.get("pricing") {
            let snapshot = {
                let mut guard = self.inner.write();
                for (k, v) in pricing {
                    guard.pricing.insert(k.clone(), v.clone());
                }
                guard.pricing.clone()
            };
            if let Some(base) = &self.data_dir {
                let _ = write_json_atomic(
                    &base.join("system").join("db").join("pricing.json"),
                    &snapshot,
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_modular_store_roundtrip_and_reload() {
        let dir = tempdir().unwrap();
        let store = RouterStore::open_dir(dir.path());

        store.update_settings(json!({
            "requireApiKey": true,
            "defaultModel": "openai/gpt-4o",
            "cavemanMode": "lite",
            "ponytailMode": "balanced",
            "visionAdapterEnabled": true,
            "visionFallbackModels": ["openai/gpt-4o"]
        }));
        let key = store.create_api_key("primary-key");
        assert!(store.validate_api_key(&key.key));
        assert!(!store.validate_api_key("sk-wrong"));

        store.update_api_key_access(&key.id, true, vec!["openai/*".to_string()]);
        assert!(store.is_model_allowed_for_key(&key.key, "openai/gpt-4o"));
        assert!(!store.is_model_allowed_for_key(&key.key, "anthropic/claude-sonnet-4"));

        let conn = ProviderConnection {
            id: "conn-1".to_string(),
            provider: "openai".to_string(),
            auth_type: "apikey".to_string(),
            name: Some("Main OpenAI".to_string()),
            email: None,
            api_key: Some("sk-test-123".to_string()),
            access_token: None,
            refresh_token: None,
            expires_at: None,
            priority: 1,
            is_active: true,
            provider_specific_data: None,
            test_status: None,
            last_error: None,
            rate_limited_until: None,
            created_at: None,
            updated_at: None,
            extra: HashMap::new(),
        };
        store.upsert_connection(conn);
        store.set_model_alias("fast", "openai/gpt-4o-mini");

        let reloaded = RouterStore::open_dir(dir.path());
        assert!(reloaded.get_settings().require_api_key);
        assert_eq!(reloaded.get_settings().caveman_mode, "lite");
        assert_eq!(reloaded.get_settings().ponytail_mode, "balanced");
        assert!(reloaded.get_settings().vision_adapter_enabled);
        assert_eq!(
            reloaded.get_settings().default_model.as_deref(),
            Some("openai/gpt-4o")
        );
        assert!(reloaded.validate_api_key(&key.key));
        assert!(reloaded.is_model_allowed_for_key(&key.key, "openai/gpt-4o"));
        assert!(!reloaded.is_model_allowed_for_key(&key.key, "anthropic/claude-sonnet-4"));
        assert_eq!(reloaded.get_available_connections("openai").len(), 1);
        assert_eq!(
            reloaded
                .get_aliases()
                .model_aliases
                .get("fast")
                .map(String::as_str),
            Some("openai/gpt-4o-mini")
        );
    }

    #[test]
    fn test_history_and_daily_always_persist_and_import_all_10_collections() {
        let dir = tempdir().unwrap();
        let store = RouterStore::open_dir(dir.path());
        store.record_usage(UsageEntry {
            timestamp: now_epoch_secs(),
            provider: "openai".to_string(),
            model: "gpt-4o".to_string(),
            connection_id: Some("c1".to_string()),
            prompt_tokens: 1000,
            completion_tokens: 500,
            total_tokens: 1500,
            status: 200,
            duration_ms: 120,
            cached_tokens: 200,
        });
        store.record_usage(UsageEntry {
            timestamp: now_epoch_secs(),
            provider: "deepseek".to_string(),
            model: "deepseek-chat".to_string(),
            connection_id: Some("c2".to_string()),
            prompt_tokens: 2000,
            completion_tokens: 800,
            total_tokens: 2800,
            status: 200,
            duration_ms: 90,
            cached_tokens: 0,
        });

        let reloaded = RouterStore::open_dir(dir.path());
        assert_eq!(reloaded.get_usage_history(10).len(), 2);
        let chart = reloaded.get_usage_chart(7);
        assert_eq!(chart["series"].as_array().unwrap().len(), 7);

        store.update_pricing("gpt-4o", 10.0, 20.0, 1.0);
        store.add_custom_model("openai", "gpt-custom", "GPT Custom");
        store.upsert_node(ProviderNode {
            id: "node-1".to_string(),
            node_type: "openai-compatible".to_string(),
            name: "Local".to_string(),
            prefix: Some("loc".to_string()),
            base_url: Some("http://127.0.0.1:8000/v1".to_string()),
            api_type: Some("chat".to_string()),
            models: vec![json!("m1")],
            extra: HashMap::new(),
        });
        store.upsert_proxy_pool(ProxyPoolRecord {
            id: "pool-1".to_string(),
            name: "Corp Proxy".to_string(),
            url: "http://127.0.0.1:8888".to_string(),
            is_active: true,
            test_status: None,
            created_at: None,
            no_proxy: None,
            strict_proxy: false,
        });
        let _ = store.create_api_key("imported-key");

        let exported = store.export_db();
        let target_dir = tempdir().unwrap();
        let target = RouterStore::open_dir(target_dir.path());
        target.import_db(exported).unwrap();

        assert_eq!(target.list_nodes().len(), 1);
        assert_eq!(target.list_proxy_pools().len(), 1);
        assert_eq!(target.list_api_keys().len(), 1);
        assert_eq!(target.list_custom_models(Some("openai")).len(), 1);
        assert!(target.get_pricing()["custom"]["gpt-4o"].is_object());
    }

    #[test]
    fn test_v1_0_0_schema_compatibility_daily_history_and_null_fields() {
        let dir = tempdir().unwrap();
        let sys_db = dir.path().join("system").join("db");
        let sys_usage = dir.path().join("system").join("usage");
        let codex_dir = dir.path().join("provider").join("OpenAI-Codex");
        std::fs::create_dir_all(&sys_db).unwrap();
        std::fs::create_dir_all(&sys_usage).unwrap();
        std::fs::create_dir_all(&codex_dir).unwrap();

        std::fs::write(
            sys_db.join("api-keys.json"),
            r#"[{"id":"k1","key":"sk-v1-compat","name":"CLI","isActive":1,"createdAt":"2026-11-19T10:00:00Z"}]"#,
        )
        .unwrap();

        std::fs::write(
            codex_dir.join("OpenAI-Codex.json"),
            r#"[{"id":"c1","authType":"oauth","name":null,"priority":null,"isActive":1,"data":"{\"accessToken\":\"tok-xyz\",\"expiresAt\":1795590000000,\"displayName\":\"Codex Pro\"}"}]"#,
        )
        .unwrap();

        std::fs::write(
            sys_usage.join("history.json"),
            r#"[{"id":1,"timestamp":"2026-11-25T08:15:30.000Z","provider":"antigravity","model":"gemini-3.8-flash","status":"success","tokens":"{\"prompt_tokens\":7792,\"completion_tokens\":38,\"cached_tokens\":4000}","cost":0.012}]"#,
        )
        .unwrap();

        std::fs::write(
            sys_usage.join("daily.json"),
            r#"[{"dateKey":"2026-11-25","data":"{\"requests\":1126,\"promptTokens\":49744296,\"cachedTokens\":36960224,\"completionTokens\":566240,\"cost\":14.90,\"byProvider\":{\"antigravity\":{\"requests\":800,\"promptTokens\":30000000,\"completionTokens\":400000}}}"}]"#,
        )
        .unwrap();

        let store = RouterStore::open_dir(dir.path());
        assert!(store.validate_api_key("sk-v1-compat"));
        let codex_conns = store.get_available_connections("codex");
        assert_eq!(codex_conns.len(), 1);
        assert_eq!(codex_conns[0].display_label(), "Codex Pro");
        assert_eq!(codex_conns[0].credential_secret(), Some("tok-xyz"));

        let hist = store.get_usage_history(10);
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].prompt_tokens, 7792);
        assert_eq!(hist[0].completion_tokens, 38);
        assert_eq!(hist[0].cached_tokens, 4000);
        assert!(hist[0].timestamp > 1_700_000_000);

        let stats = store.get_usage_stats();
        assert_eq!(stats["total_requests"], 1126);
        assert_eq!(stats["prompt_tokens"], 49744296);
        assert_eq!(stats["cached_tokens"], 36960224);
        assert_eq!(stats["completion_tokens"], 566240);
    }

    #[test]
    fn test_connection_priority_and_cooldown_failover() {
        let store = RouterStore::new_in_memory();
        let mk = |id: &str, prio: i32| ProviderConnection {
            id: id.to_string(),
            provider: "openai".to_string(),
            auth_type: "apikey".to_string(),
            name: None,
            email: None,
            api_key: Some(format!("sk-{}", id)),
            access_token: None,
            refresh_token: None,
            expires_at: None,
            priority: prio,
            is_active: true,
            provider_specific_data: None,
            test_status: None,
            last_error: None,
            rate_limited_until: None,
            created_at: None,
            updated_at: None,
            extra: HashMap::new(),
        };
        store.upsert_connection(mk("backup", 20));
        store.upsert_connection(mk("primary", 10));

        let avail = store.get_available_connections("openai");
        assert_eq!(avail[0].id, "primary");
        assert_eq!(avail[1].id, "backup");

        store.mark_account_unavailable("primary", 60, "429 rate limited");
        let after_rl = store.get_available_connections("openai");
        assert_eq!(after_rl.len(), 1);
        assert_eq!(after_rl[0].id, "backup");

        store.clear_account_error("primary");
        assert_eq!(store.get_available_connections("openai").len(), 2);
    }

    #[test]
    fn test_password_hashing_and_request_details_ring_buffer() {
        let hashed = hash_password("s3cret-pass");
        assert!(hashed.starts_with("sha256$"));
        assert!(verify_password("s3cret-pass", &hashed));
        assert!(!verify_password("wrong-pass", &hashed));

        let store = RouterStore::new_in_memory();
        for i in 0..210 {
            store.record_request_detail(RequestDetailRecord {
                id: format!("req-{}", i),
                timestamp: now_epoch_secs(),
                provider: if i % 2 == 0 { "openai" } else { "anthropic" }.to_string(),
                model: "gpt-4o".to_string(),
                status: 200,
                latency_ms: 42,
                prompt_tokens: 10,
                completion_tokens: 5,
                cached_tokens: 0,
                client_request: json!({}),
                provider_request: json!({}),
                provider_response: json!({}),
                client_response: json!({}),
            });
        }
        assert_eq!(store.list_request_details(None, None, 250).len(), 200);
        assert_eq!(
            store.list_request_details(Some("openai"), None, 50).len(),
            50
        );
    }

    #[test]
    fn test_request_details_persists_to_disk_and_caps_at_200() {
        let dir = std::env::temp_dir().join(format!("dardcor_req_details_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        {
            let store = RouterStore::open_dir(&dir);
            for i in 0..210 {
                store.record_request_detail(RequestDetailRecord {
                    id: format!("req-{}", i),
                    timestamp: now_epoch_secs(),
                    provider: "openai".to_string(),
                    model: "gpt-4o".to_string(),
                    status: 200,
                    latency_ms: 15,
                    prompt_tokens: 5,
                    completion_tokens: 3,
                    cached_tokens: 0,
                    client_request: json!({}),
                    provider_request: json!({}),
                    provider_response: json!({}),
                    client_response: json!({}),
                });
            }
        }
        let persisted_path = dir
            .join("system")
            .join("usage")
            .join("request-details.json");
        assert!(persisted_path.exists());
        let reopened = RouterStore::open_dir(&dir);
        let loaded = reopened.list_request_details(None, None, 250);
        assert_eq!(loaded.len(), 200);
        assert_eq!(loaded[0].id, "req-10");
        assert_eq!(loaded[199].id, "req-209");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_legacy_migration_fallback_loads_database_json_and_disabled_models() {
        let dir = std::env::temp_dir().join(format!("dardcor_legacy_mig_{}", Uuid::new_v4()));
        let sys_db = dir.join("system").join("db");
        let sys_usage = dir.join("system").join("usage");
        let legacy_db_dir = dir.join("db");
        std::fs::create_dir_all(&sys_db).unwrap();
        std::fs::create_dir_all(&sys_usage).unwrap();
        std::fs::create_dir_all(&legacy_db_dir).unwrap();

        std::fs::write(sys_db.join("settings.json"), "{}").unwrap();
        std::fs::write(sys_db.join("api-keys.json"), "[]").unwrap();
        std::fs::write(sys_db.join("combos.json"), "[]").unwrap();
        std::fs::write(
            sys_db.join("disabledModels.json"),
            r#"{"openai":["gpt-3.5-turbo"]}"#,
        )
        .unwrap();
        std::fs::write(
            legacy_db_dir.join("database.json"),
            r#"{
                "settings": { "tokenSaverEnabled": true, "port": 25128 },
                "apiKeys": [{ "id": "k1", "name": "Legacy", "key": "sk-legacy-1" }],
                "combos": [{ "id": "c1", "name": "legacy-combo", "models": ["openai/gpt-4o"] }]
            }"#,
        )
        .unwrap();

        let store = RouterStore::open_dir(&dir);
        assert!(store.get_settings().token_saver_enabled);
        assert_eq!(store.list_api_keys().len(), 1);
        assert_eq!(store.list_combos().len(), 1);
        assert!(store.is_model_disabled("openai", "gpt-3.5-turbo"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
