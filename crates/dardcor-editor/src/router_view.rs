/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{
    icons::{icon_button, paint_ui_icon, LogoTextures, UiIcon},
    theme::{contrast_ratio, ThemePalette},
};
use dardcor_mitm::{CaManager, MitmProxy, ProxyConfig};
use dardcor_router::{
    cli_tools::{apply_cli_tool_config, list_all_cli_tools, reset_cli_tool_config, CliToolInfo},
    oauth::{auto_import_local_credentials, services::OAUTH_PROVIDERS, LocalImportResult},
    store::{
        default_data_dir, default_model_pricing, hash_password, ComboRecord, ConsoleLogEntry,
        ProviderConnection, ProviderNode, ProxyPoolRecord, RequestDetailRecord, UsageEntry,
    },
    translator::{ProtocolTranslator, WireFormat},
    tunnel::{check_tailscale_status, TunnelType},
    AppState,
};
use eframe::egui::{
    self, Align2, Color32, Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, Vec2,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UsageRange {
    Hours24,
    Days7,
    Days30,
    Days90,
    Days180,
    Days360,
    All,
}

impl UsageRange {
    pub fn label(self) -> &'static str {
        match self {
            Self::Hours24 => "24h",
            Self::Days7 => "7d",
            Self::Days30 => "30d",
            Self::Days90 => "90d",
            Self::Days180 => "180d",
            Self::Days360 => "360d",
            Self::All => "All",
        }
    }

    pub fn max_age_secs(self) -> Option<u64> {
        match self {
            Self::Hours24 => Some(86_400),
            Self::Days7 => Some(86_400 * 7),
            Self::Days30 => Some(86_400 * 30),
            Self::Days90 => Some(86_400 * 90),
            Self::Days180 => Some(86_400 * 180),
            Self::Days360 => Some(86_400 * 360),
            Self::All => None,
        }
    }

    pub fn since_ms(self, now_ms: u64) -> Option<u64> {
        self.max_age_secs()
            .map(|s| now_ms.saturating_sub(s.saturating_mul(1000)))
    }

    pub fn chart_days(self) -> usize {
        match self {
            Self::Hours24 | Self::Days7 => 7,
            Self::Days30 | Self::All => 30,
            Self::Days90 => 90,
            Self::Days180 => 180,
            Self::Days360 => 360,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UsageSubTab {
    Overview,
    RequestDetails,
    RequestLogs,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChartMetric {
    Tokens,
    Cost,
}

#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BreakdownGroup {
    ByModel,
    ByProvider,
    ByAccount,
    ByApiKey,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QuotaSort {
    Name,
    Remaining,
    Errors,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouterSection {
    Endpoint,
    BasicChat,
    Providers,
    Combos,
    Usage,
    Quota,
    TokenSaver,
    CliTools,
    Translator,
    MediaProviders,
    ProxyPools,
    Skills,
    ConsoleLog,
    Mitm,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    Embedding,
    Image,
    Video,
    Tts,
    Stt,
    WebSearch,
    SystemOne,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProviderFilter {
    All,
    Configured,
    OAuth,
    ApiKey,
    WebCookie,
    Free,
    OpenAiCompatible,
    AnthropicCompatible,
    LocalOllama,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToastLevel {
    Info,
    Success,
    Warning,
    Error,
}

struct ToastEntry {
    text: String,
    level: ToastLevel,
    created_at: Instant,
}

pub enum RouterUiEvent {
    CopyText(String),
    ToggleTheme,
}

#[derive(Clone)]
struct ConnTestOutcome {
    ok: bool,
    status: u16,
    latency_ms: u64,
    message: String,
}

#[derive(Clone)]
struct ProxyTestOutcome {
    ok: bool,
    status: u16,
    latency_ms: u64,
    error: Option<String>,
}

struct MitmRuntimeCounters {
    total: Arc<AtomicU64>,
    intercepted: Arc<AtomicU64>,
    tunneled: Arc<AtomicU64>,
    stop_flag: Arc<AtomicBool>,
    bound_addr: Arc<Mutex<Option<String>>>,
}

impl MitmRuntimeCounters {
    fn new() -> Self {
        Self {
            total: Arc::new(AtomicU64::new(0)),
            intercepted: Arc::new(AtomicU64::new(0)),
            tunneled: Arc::new(AtomicU64::new(0)),
            stop_flag: Arc::new(AtomicBool::new(false)),
            bound_addr: Arc::new(Mutex::new(None)),
        }
    }
}

enum AsyncTaskResult {
    Ping(Result<(u16, u128), String>),
    ConnTest {
        conn_id: String,
        outcome: ConnTestOutcome,
    },
    BatchTest {
        total: usize,
        passed: usize,
        failed: usize,
        outcomes: Vec<(String, ConnTestOutcome)>,
    },
    AutoImport(Vec<LocalImportResult>),
    QuotaSingle {
        conn_id: String,
        report: Value,
    },
    QuotaAll(Vec<(String, Value)>),
    ProxyPoolTest {
        pool_id: String,
        outcome: ProxyTestOutcome,
    },
    GlobalProxyTest(ProxyTestOutcome),
    TunnelAction(Result<String, String>),
    TailscaleStatus(Value),
    TranslatorSend(Result<(u16, u128, String), String>),
    MediaTryIt(Result<(u16, u128, String), String>),
    CliToolsScan(Vec<CliToolInfo>),
    MitmStartResult(Result<String, String>),
    HeadroomTest(Value),
    ModelPing {
        model_id: String,
        ok: bool,
        latency_ms: u128,
        detail: String,
    },
    DeviceOAuthStart(Result<Value, String>),
    DeviceOAuthPoll(Result<Value, String>),
    ManualOAuthCallback(Result<String, String>),
    ProxyPoolBulkTest(Vec<(String, ProxyTestOutcome)>),
    BasicChatReply(Result<String, String>),
}

const ALL_RTK_FILTERS: &[(&str, &str, &str)] = &[
    (
        "git_diff",
        "Git Diff",
        "Strip index headers and collapse unchanged context lines",
    ),
    (
        "git_status",
        "Git Status",
        "Remove git usage hints and boilerplate lines",
    ),
    (
        "git_log",
        "Git Log",
        "Compact commit metadata to short hash and subject",
    ),
    (
        "grep",
        "Grep Output",
        "Group matches by file and cap lines per file",
    ),
    (
        "build_output",
        "Build Output",
        "Collapse Cargo, webpack, and npm progress lines",
    ),
    (
        "dedup_log",
        "Dedup Logs",
        "Collapse consecutive identical log lines",
    ),
    (
        "smart_truncate",
        "Smart Truncate",
        "Preserve head and tail of outputs over 12,000 chars",
    ),
];

const BUILTIN_ROUTER_SKILLS: &[(&str, &str, &str, &str)] = &[
    (
        "Dardcor Router Entry",
        "GET /v1/models",
        "Discover all 148 registered providers, combos, and model routing rules through the local gateway.",
        "Read this skill and use it: Query GET {base}/v1/models to discover available providers, aliases, and failover combos on Dardcor Router before sending LLM calls.",
    ),
    (
        "Chat Completions",
        "POST /v1/chat/completions",
        "Send OpenAI, Anthropic Messages, or Gemini chat completions with streaming, tool calling, and automatic failover.",
        "Read this skill and use it: Route chat requests through POST {base}/v1/chat/completions (or /v1/messages for Anthropic) using provider/model identifiers or combo names.",
    ),
    (
        "Image Generation",
        "POST /v1/images/generations",
        "Generate images across OpenAI, Black Forest Labs, Together, Fireworks, and Antigravity image adapters.",
        "Read this skill and use it: Call POST {base}/v1/images/generations with model, prompt, and size fields to generate images via Dardcor Router.",
    ),
    (
        "Text to Speech",
        "POST /v1/audio/speech",
        "Synthesize spoken audio using OpenAI TTS, ElevenLabs, Deepgram, and AWS Polly voices.",
        "Read this skill and use it: Call POST {base}/v1/audio/speech with model, input, and voice fields to synthesize speech audio.",
    ),
    (
        "Speech to Text",
        "POST /v1/audio/transcriptions",
        "Transcribe audio recordings using Whisper, Groq, AssemblyAI, and Deepgram STT endpoints.",
        "Read this skill and use it: Call POST {base}/v1/audio/transcriptions with model and audio payload to transcribe speech to text.",
    ),
    (
        "Embeddings",
        "POST /v1/embeddings",
        "Generate dense vector embeddings through OpenAI, Cohere, Voyage, and Jina models.",
        "Read this skill and use it: Call POST {base}/v1/embeddings with model and input text to generate semantic embedding vectors.",
    ),
    (
        "Web Search",
        "POST /v1/search",
        "Run live web search queries across Brave Search, Exa, Tavily, and Perplexity adapters.",
        "Read this skill and use it: Call POST {base}/v1/search with query and provider/model to retrieve live web search results.",
    ),
    (
        "Web Fetch",
        "POST /v1/web/fetch",
        "Fetch and extract readable content from external URLs with SSRF protection enabled.",
        "Read this skill and use it: Call POST {base}/v1/web/fetch with url to extract clean text from a web page.",
    ),
];

pub struct RouterViewState {
    pub section: RouterSection,
    pub media_open: bool,
    pub media_kind: MediaKind,
    pub locale_id: bool,
    pub zoom: f32,
    pub pan: Vec2,
    pub compact_grid: bool,
    pub ping_result: String,
    pub snippet_lang: usize,
    pub donate_open: bool,
    pub provider_search: String,
    pub provider_filter: ProviderFilter,
    pub selected_provider: Option<String>,
    pub new_conn_name: String,
    pub new_conn_secret: String,
    pub new_conn_base_url: String,
    pub new_key_name: String,
    pub new_combo_name: String,
    pub new_node_name: String,
    pub new_node_url: String,
    pub new_pool_name: String,
    pub new_pool_url: String,
    pub import_json_buf: String,
    pub ca_status: String,
    pub status_msg: String,
    pub usage_range: UsageRange,
    pub selected_request_idx: Option<usize>,
    pub log_level_filter: String,
    pub log_search: String,
    pub translator_from: WireFormat,
    pub translator_to: WireFormat,
    pub translator_input: String,
    pub translator_output: String,

    tx: mpsc::Sender<AsyncTaskResult>,
    rx: mpsc::Receiver<AsyncTaskResult>,
    active_tasks: HashSet<String>,
    settings_synced: bool,

    usage_sub_tab: UsageSubTab,
    chart_metric: ChartMetric,
    breakdown_group: BreakdownGroup,
    detail_provider_filter: String,
    detail_search: String,
    expanded_detail_id: Option<String>,
    req_log_search: String,
    req_log_status_filter: usize,

    editing_key_access_id: Option<String>,
    key_access_restrict: bool,
    key_access_models_buf: String,
    tunnel_cf_token: String,
    tailscale_report: Option<Value>,

    bulk_add_mode: bool,
    bulk_keys_buf: String,
    new_conn_show_secret: bool,
    new_conn_proxy_pool_id: String,
    editing_conn_id: Option<String>,
    edit_conn_name: String,
    edit_conn_key: String,
    edit_conn_proxy_pool_id: String,
    edit_conn_headers_json: String,
    confirm_delete_conn_id: Option<String>,
    conn_test_results: HashMap<String, ConnTestOutcome>,
    batch_test_summary: String,
    oauth_hint: String,
    model_catalog_search: String,
    custom_model_id_buf: String,
    custom_model_name_buf: String,
    alias_from_buf: String,
    alias_to_buf: String,
    new_node_type: String,
    new_node_prefix: String,
    new_node_api_type: String,
    new_node_api_key: String,
    editing_node_id: Option<String>,
    compatible_nodes_open: bool,

    editing_combo_id: Option<String>,
    combo_strategy: String,
    combo_judge_model: String,
    combo_draft_models: Vec<String>,
    combo_model_search: String,
    combo_manual_model: String,
    vision_model_input: String,
    audio_model_input: String,

    quota_reports: HashMap<String, Value>,
    quota_sort: QuotaSort,
    quota_compact: bool,

    cli_tools_cache: Vec<CliToolInfo>,
    cli_tools_loaded: bool,
    cli_search: String,
    cli_status_filter: usize,
    cli_model_override: String,
    cli_use_tunnel: bool,

    mitm_proxy: Arc<MitmProxy>,
    mitm_counters: MitmRuntimeCounters,
    mitm_bind_port_buf: String,
    mitm_new_host_buf: String,
    mitm_alias_from_buf: String,
    mitm_alias_to_buf: String,

    media_try_payload: String,
    media_try_last_kind: Option<MediaKind>,
    media_try_response: String,
    media_web_use_fetch: bool,

    editing_pool_id: Option<String>,
    new_pool_no_proxy: String,
    pool_test_results: HashMap<String, ProxyTestOutcome>,

    selected_local_skill: Option<(String, String)>,

    translator_direction_response: bool,
    translator_model: String,
    translator_stream: bool,
    translator_live_reply: String,

    log_auto_scroll: bool,

    settings_default_model_buf: String,
    settings_outbound_url_buf: String,
    settings_outbound_no_proxy_buf: String,
    settings_global_proxy_test: Option<ProxyTestOutcome>,
    settings_pw_new: String,
    settings_pw_confirm: String,
    pricing_model_buf: String,
    pricing_in_buf: String,
    pricing_out_buf: String,
    pricing_cached_buf: String,
    pricing_search: String,
    settings_scroll_to_pricing: bool,
    header_search: String,
    changelog_open: bool,
    headroom_url_buf: String,
    headroom_timeout_buf: String,
    pxpipe_min_buf: String,
    pub(crate) pxpipe_logs_expanded: bool,

    toast: Option<ToastEntry>,
    last_status_mirror: String,
    topology_show_all: bool,
    usage_confirm_clear_logs: bool,
    revealed_key_ids: HashSet<String>,
    confirm_delete_key_id: Option<String>,
    provider_status_filter: usize,
    new_conn_azure_endpoint: String,
    new_conn_azure_deployment: String,
    new_conn_azure_api_version: String,
    new_conn_cf_account_id: String,
    new_conn_vertex_project: String,
    new_conn_vertex_region: String,
    new_conn_vertex_sa_json: String,
    new_conn_aws_region: String,
    new_conn_aws_access_key: String,
    new_conn_aws_secret_key: String,
    new_conn_ag_project_id: String,
    device_oauth_session: Option<Value>,
    device_oauth_status: String,
    manual_oauth_callback_buf: String,
    model_ping_results: HashMap<String, (bool, u128, String)>,
    confirm_delete_combo_id: Option<String>,
    combo_preset_selected: usize,
    combo_name_error: String,
    combo_search_filter: String,
    quota_provider_filter: String,
    quota_status_filter: usize,
    quota_search: String,
    quota_auto_refresh: bool,
    quota_next_refresh_at: Option<Instant>,
    headroom_test_result: Option<Value>,
    expanded_cli_tool_id: Option<String>,
    cli_selected_key_id: String,
    cli_claude_opus_buf: String,
    cli_claude_sonnet_buf: String,
    cli_claude_haiku_buf: String,
    cli_codex_model_buf: String,
    new_pool_strict: bool,
    confirm_delete_pool_id: Option<String>,
    settings_timeout_ms_buf: String,
    settings_max_retries_buf: String,
    settings_cooldown_secs_buf: String,
    settings_confirm_reset_pricing: bool,
    pub sidebar_drawer_open: bool,
    sidebar_collapsed: bool,
    settings_auth_mode_buf: String,
    settings_oidc_issuer_buf: String,
    settings_saml_entry_buf: String,
    server_action_confirm: Option<String>,
    quick_import_open: bool,
    quick_import_provider: usize,
    quick_import_name: String,
    quick_import_secret: String,
    mcp_registry_open: bool,
    mcp_registry_search: String,
    cli_codex_profile: String,
    cli_hermes_profile: String,
    detail_start_date: String,
    detail_end_date: String,
    detail_page: usize,
    selected_proxy_pool_ids: HashSet<String>,
    proxy_batch_import_open: bool,
    proxy_batch_buf: String,
    proxy_deploy_open: bool,
    proxy_deploy_platform: usize,
    proxy_deploy_upstream: String,
    proxy_deploy_output: String,
    settings_sso_tab: usize,
    settings_oidc_client_id_buf: String,
    settings_oidc_secret_buf: String,
    settings_oidc_redirect_buf: String,
    settings_saml_issuer_buf: String,
    settings_saml_cert_buf: String,
    settings_sso_test_msg: String,
    auto_ping_conn_id: Option<String>,
    auto_ping_interval_buf: String,
    auto_ping_schedules: HashMap<String, u64>,
    pub basic_chat_model: String,
    pub basic_chat_input: String,
    pub basic_chat_messages: Vec<(String, String)>,
    pub basic_chat_error: String,
}

impl Default for RouterViewState {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for RouterViewState {
    fn drop(&mut self) {
        self.mitm_counters.stop_flag.store(true, Ordering::Relaxed);
        self.mitm_proxy.stop();
    }
}

impl RouterViewState {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let mitm_proxy = Arc::new(MitmProxy::new(ProxyConfig::default()));
        Self {
            section: RouterSection::Endpoint,
            media_open: false,
            media_kind: MediaKind::Embedding,
            locale_id: false,
            zoom: 1.0,
            pan: Vec2::ZERO,
            compact_grid: false,
            ping_result: String::new(),
            snippet_lang: 0,
            donate_open: false,
            provider_search: String::new(),
            provider_filter: ProviderFilter::All,
            selected_provider: None,
            new_conn_name: String::new(),
            new_conn_secret: String::new(),
            new_conn_base_url: String::new(),
            new_key_name: String::new(),
            new_combo_name: String::new(),
            new_node_name: String::new(),
            new_node_url: String::new(),
            new_pool_name: String::new(),
            new_pool_url: String::new(),
            import_json_buf: String::new(),
            ca_status: String::new(),
            status_msg: String::new(),
            usage_range: UsageRange::All,
            selected_request_idx: None,
            log_level_filter: "ALL".to_string(),
            log_search: String::new(),
            translator_from: WireFormat::OpenAiChat,
            translator_to: WireFormat::AnthropicMessages,
            translator_input: "{\n  \"model\": \"claude-sonnet-4\",\n  \"messages\": [\n    {\"role\": \"system\", \"content\": \"Be concise\"},\n    {\"role\": \"user\", \"content\": \"Hello Dardcor Router\"}\n  ]\n}".to_string(),
            translator_output: String::new(),

            tx,
            rx,
            active_tasks: HashSet::new(),
            settings_synced: false,

            usage_sub_tab: UsageSubTab::Overview,
            chart_metric: ChartMetric::Tokens,
            breakdown_group: BreakdownGroup::ByModel,
            detail_provider_filter: String::new(),
            detail_search: String::new(),
            expanded_detail_id: None,
            req_log_search: String::new(),
            req_log_status_filter: 0,

            editing_key_access_id: None,
            key_access_restrict: false,
            key_access_models_buf: String::new(),
            tunnel_cf_token: String::new(),
            tailscale_report: None,

            bulk_add_mode: false,
            bulk_keys_buf: String::new(),
            new_conn_show_secret: false,
            new_conn_proxy_pool_id: String::new(),
            editing_conn_id: None,
            edit_conn_name: String::new(),
            edit_conn_key: String::new(),
            edit_conn_proxy_pool_id: String::new(),
            edit_conn_headers_json: String::new(),
            confirm_delete_conn_id: None,
            conn_test_results: HashMap::new(),
            batch_test_summary: String::new(),
            oauth_hint: String::new(),
            model_catalog_search: String::new(),
            custom_model_id_buf: String::new(),
            custom_model_name_buf: String::new(),
            alias_from_buf: String::new(),
            alias_to_buf: String::new(),
            new_node_type: "openai-compatible".to_string(),
            new_node_prefix: String::new(),
            new_node_api_type: "chat".to_string(),
            new_node_api_key: String::new(),
            editing_node_id: None,
            compatible_nodes_open: false,

            editing_combo_id: None,
            combo_strategy: "fallback".to_string(),
            combo_judge_model: String::new(),
            combo_draft_models: Vec::new(),
            combo_model_search: String::new(),
            combo_manual_model: String::new(),
            vision_model_input: String::new(),
            audio_model_input: String::new(),

            quota_reports: HashMap::new(),
            quota_sort: QuotaSort::Name,
            quota_compact: false,

            cli_tools_cache: Vec::new(),
            cli_tools_loaded: false,
            cli_search: String::new(),
            cli_status_filter: 0,
            cli_model_override: "openai/gpt-4o".to_string(),
            cli_use_tunnel: false,

            mitm_proxy,
            mitm_counters: MitmRuntimeCounters::new(),
            mitm_bind_port_buf: "25000".to_string(),
            mitm_new_host_buf: String::new(),
            mitm_alias_from_buf: String::new(),
            mitm_alias_to_buf: String::new(),

            media_try_payload: String::new(),
            media_try_last_kind: None,
            media_try_response: String::new(),
            media_web_use_fetch: false,

            editing_pool_id: None,
            new_pool_no_proxy: String::new(),
            pool_test_results: HashMap::new(),

            selected_local_skill: None,

            translator_direction_response: false,
            translator_model: "openai/gpt-4o".to_string(),
            translator_stream: false,
            translator_live_reply: String::new(),

            log_auto_scroll: true,

            settings_default_model_buf: String::new(),
            settings_outbound_url_buf: String::new(),
            settings_outbound_no_proxy_buf: String::new(),
            settings_global_proxy_test: None,
            settings_pw_new: String::new(),
            settings_pw_confirm: String::new(),
            pricing_model_buf: String::new(),
            pricing_in_buf: "1.0".to_string(),
            pricing_out_buf: "4.0".to_string(),
            pricing_cached_buf: "0.2".to_string(),
            pricing_search: String::new(),
            settings_scroll_to_pricing: false,
            header_search: String::new(),
            changelog_open: false,
            headroom_url_buf: "http://localhost:8787".to_string(),
            headroom_timeout_buf: "3000".to_string(),
            pxpipe_min_buf: "25000".to_string(),
            pxpipe_logs_expanded: false,

            toast: None,
            last_status_mirror: String::new(),
            topology_show_all: false,
            usage_confirm_clear_logs: false,
            revealed_key_ids: HashSet::new(),
            confirm_delete_key_id: None,
            provider_status_filter: 0,
            new_conn_azure_endpoint: String::new(),
            new_conn_azure_deployment: String::new(),
            new_conn_azure_api_version: "2024-10-21".to_string(),
            new_conn_cf_account_id: String::new(),
            new_conn_vertex_project: String::new(),
            new_conn_vertex_region: "us-central1".to_string(),
            new_conn_vertex_sa_json: String::new(),
            new_conn_aws_region: "us-east-1".to_string(),
            new_conn_aws_access_key: String::new(),
            new_conn_aws_secret_key: String::new(),
            new_conn_ag_project_id: String::new(),
            device_oauth_session: None,
            device_oauth_status: String::new(),
            manual_oauth_callback_buf: String::new(),
            model_ping_results: HashMap::new(),
            confirm_delete_combo_id: None,
            combo_preset_selected: 0,
            combo_name_error: String::new(),
            combo_search_filter: String::new(),
            quota_provider_filter: String::new(),
            quota_status_filter: 0,
            quota_search: String::new(),
            quota_auto_refresh: false,
            quota_next_refresh_at: None,
            headroom_test_result: None,
            expanded_cli_tool_id: None,
            cli_selected_key_id: String::new(),
            cli_claude_opus_buf: "claude/claude-opus-4-6".to_string(),
            cli_claude_sonnet_buf: "claude/claude-sonnet-4-6".to_string(),
            cli_claude_haiku_buf: "claude/claude-haiku-4-5-20251001".to_string(),
            cli_codex_model_buf: "codex/gpt-5.3-codex".to_string(),
            new_pool_strict: false,
            confirm_delete_pool_id: None,
            settings_timeout_ms_buf: "300000".to_string(),
            settings_max_retries_buf: "2".to_string(),
            settings_cooldown_secs_buf: "60".to_string(),
            settings_confirm_reset_pricing: false,
            sidebar_drawer_open: false,
            sidebar_collapsed: false,
            settings_auth_mode_buf: "local".to_string(),
            settings_oidc_issuer_buf: String::new(),
            settings_saml_entry_buf: String::new(),
            server_action_confirm: None,
            quick_import_open: false,
            quick_import_provider: 0,
            quick_import_name: String::new(),
            quick_import_secret: String::new(),
            mcp_registry_open: false,
            mcp_registry_search: String::new(),
            cli_codex_profile: "default".to_string(),
            cli_hermes_profile: "default".to_string(),
            detail_start_date: String::new(),
            detail_end_date: String::new(),
            detail_page: 1,
            selected_proxy_pool_ids: HashSet::new(),
            proxy_batch_import_open: false,
            proxy_batch_buf: String::new(),
            proxy_deploy_open: false,
            proxy_deploy_platform: 0,
            proxy_deploy_upstream: "https://api.openai.com".to_string(),
            proxy_deploy_output: String::new(),
            settings_sso_tab: 0,
            settings_oidc_client_id_buf: String::new(),
            settings_oidc_secret_buf: String::new(),
            settings_oidc_redirect_buf: String::new(),
            settings_saml_issuer_buf: String::new(),
            settings_saml_cert_buf: String::new(),
            settings_sso_test_msg: String::new(),
            auto_ping_conn_id: None,
            auto_ping_interval_buf: "300".to_string(),
            auto_ping_schedules: HashMap::new(),
            basic_chat_model: String::new(),
            basic_chat_input: String::new(),
            basic_chat_messages: Vec::new(),
            basic_chat_error: String::new(),
        }
    }

    fn notify(&mut self, level: ToastLevel, text: impl Into<String>) {
        let msg = text.into();
        self.status_msg = msg.clone();
        self.last_status_mirror = msg.clone();
        self.toast = Some(ToastEntry {
            text: msg,
            level,
            created_at: Instant::now(),
        });
    }

    fn tr<'a>(&self, en: &'a str, id: &'a str) -> &'a str {
        if self.locale_id {
            id
        } else {
            en
        }
    }

    fn sync_initial_settings(&mut self, state: &AppState) {
        if self.settings_synced {
            return;
        }
        self.settings_synced = true;
        let s = state.store.get_settings();
        self.locale_id = s.locale.eq_ignore_ascii_case("id");
        self.settings_default_model_buf = s.default_model.clone().unwrap_or_default();
        self.settings_outbound_url_buf = s.outbound_proxy_url.clone().unwrap_or_default();
        self.settings_outbound_no_proxy_buf = s.outbound_no_proxy.clone().unwrap_or_default();
        if let Some(dm) = s.default_model.filter(|m| !m.trim().is_empty()) {
            self.cli_model_override = dm.clone();
            self.translator_model = dm;
        }
        if let Some(u) = s.extra.get("headroomUrl").and_then(|v| v.as_str()) {
            self.headroom_url_buf = u.to_string();
        }
        if let Some(ms) = s.extra.get("headroomTimeoutMs").and_then(|v| v.as_u64()) {
            self.headroom_timeout_buf = ms.to_string();
        }
        if let Some(mc) = s.extra.get("pxpipeMinChars").and_then(|v| v.as_u64()) {
            self.pxpipe_min_buf = mc.to_string();
        }
        if let Some(t) = s.extra.get("requestTimeoutMs").and_then(|v| v.as_u64()) {
            self.settings_timeout_ms_buf = t.to_string();
        }
        if let Some(r) = s.extra.get("maxRetries").and_then(|v| v.as_u64()) {
            self.settings_max_retries_buf = r.to_string();
        }
        if let Some(cd) = s.extra.get("cooldownSeconds").and_then(|v| v.as_u64()) {
            self.settings_cooldown_secs_buf = cd.to_string();
        }
        if let Some(am) = s.extra.get("authMode").and_then(|v| v.as_str()) {
            self.settings_auth_mode_buf = am.to_string();
        }
        if let Some(oidc) = s.extra.get("oidcIssuerUrl").and_then(|v| v.as_str()) {
            self.settings_oidc_issuer_buf = oidc.to_string();
        }
        if let Some(saml) = s.extra.get("samlEntryPoint").and_then(|v| v.as_str()) {
            self.settings_saml_entry_buf = saml.to_string();
        }
    }

    fn poll_async_tasks(&mut self) {
        while let Ok(res) = self.rx.try_recv() {
            match res {
                AsyncTaskResult::Ping(Ok((status, ms))) => {
                    self.active_tasks.remove("ping");
                    self.ping_result = format!("HTTP {status} OK ({ms}ms)");
                }
                AsyncTaskResult::Ping(Err(e)) => {
                    self.active_tasks.remove("ping");
                    self.ping_result = format!("Gateway unreachable: {e}");
                }
                AsyncTaskResult::ConnTest { conn_id, outcome } => {
                    self.active_tasks.remove(&format!("test_conn:{conn_id}"));
                    self.status_msg = outcome.message.clone();
                    self.conn_test_results.insert(conn_id, outcome);
                }
                AsyncTaskResult::BatchTest {
                    total,
                    passed,
                    failed,
                    outcomes,
                } => {
                    self.active_tasks.remove("batch_test");
                    for (cid, outcome) in outcomes {
                        self.conn_test_results.insert(cid, outcome);
                    }
                    self.batch_test_summary =
                        format!("Batch test: {passed}/{total} passed, {failed} failed");
                    self.status_msg = self.batch_test_summary.clone();
                }
                AsyncTaskResult::AutoImport(items) => {
                    self.active_tasks.remove("auto_import");
                    if items.is_empty() {
                        self.status_msg = self
                            .tr(
                                "No local CLI credentials found on disk",
                                "Tidak ada kredensial CLI lokal ditemukan di disk",
                            )
                            .to_string();
                    } else {
                        let names: Vec<String> = items.iter().map(|i| i.provider.clone()).collect();
                        self.status_msg = format!(
                            "Imported {} local credential(s): {}",
                            items.len(),
                            names.join(", ")
                        );
                    }
                }
                AsyncTaskResult::QuotaSingle { conn_id, report } => {
                    self.active_tasks.remove(&format!("quota:{conn_id}"));
                    self.quota_reports.insert(conn_id, report);
                }
                AsyncTaskResult::QuotaAll(list) => {
                    self.active_tasks.remove("quota_all");
                    let cnt = list.len();
                    for (cid, rep) in list {
                        self.quota_reports.insert(cid, rep);
                    }
                    self.status_msg = format!("Refreshed live quota for {cnt} account(s)");
                }
                AsyncTaskResult::ProxyPoolTest { pool_id, outcome } => {
                    self.active_tasks.remove(&format!("proxy:{pool_id}"));
                    self.status_msg = if outcome.ok {
                        format!(
                            "Proxy OK: HTTP {} ({}ms)",
                            outcome.status, outcome.latency_ms
                        )
                    } else {
                        format!(
                            "Proxy failed: {}",
                            outcome.error.as_deref().unwrap_or("unreachable")
                        )
                    };
                    self.pool_test_results.insert(pool_id, outcome);
                }
                AsyncTaskResult::GlobalProxyTest(outcome) => {
                    self.active_tasks.remove("global_proxy");
                    self.status_msg = if outcome.ok {
                        format!(
                            "Global proxy OK: HTTP {} ({}ms)",
                            outcome.status, outcome.latency_ms
                        )
                    } else {
                        format!(
                            "Global proxy failed: {}",
                            outcome.error.as_deref().unwrap_or("unreachable")
                        )
                    };
                    self.settings_global_proxy_test = Some(outcome);
                }
                AsyncTaskResult::TunnelAction(Ok(msg)) => {
                    self.active_tasks.remove("tunnel");
                    self.status_msg = msg;
                }
                AsyncTaskResult::TunnelAction(Err(e)) => {
                    self.active_tasks.remove("tunnel");
                    self.status_msg = format!("Tunnel error: {e}");
                }
                AsyncTaskResult::TailscaleStatus(val) => {
                    self.active_tasks.remove("tailscale");
                    self.tailscale_report = Some(val);
                    self.status_msg = "Updated Tailscale status".to_string();
                }
                AsyncTaskResult::TranslatorSend(Ok((status, ms, body))) => {
                    self.active_tasks.remove("translator_send");
                    self.translator_live_reply = format!("HTTP {status} ({ms}ms)\n{body}");
                }
                AsyncTaskResult::TranslatorSend(Err(e)) => {
                    self.active_tasks.remove("translator_send");
                    self.translator_live_reply = format!("Error: {e}");
                }
                AsyncTaskResult::MediaTryIt(Ok((status, ms, body))) => {
                    self.active_tasks.remove("media_try");
                    self.media_try_response = format!("HTTP {status} ({ms}ms)\n{body}");
                }
                AsyncTaskResult::MediaTryIt(Err(e)) => {
                    self.active_tasks.remove("media_try");
                    self.media_try_response = format!("Error: {e}");
                }
                AsyncTaskResult::CliToolsScan(tools) => {
                    self.active_tasks.remove("cli_scan");
                    self.cli_tools_cache = tools;
                    self.cli_tools_loaded = true;
                }
                AsyncTaskResult::MitmStartResult(Ok(addr)) => {
                    self.active_tasks.remove("mitm_start");
                    self.status_msg = format!("MITM proxy active on http://{addr}");
                }
                AsyncTaskResult::MitmStartResult(Err(e)) => {
                    self.active_tasks.remove("mitm_start");
                    self.notify(ToastLevel::Error, format!("MITM proxy failed: {e}"));
                }
                AsyncTaskResult::HeadroomTest(val) => {
                    self.active_tasks.remove("headroom_test");
                    let ok = val["reachable"].as_bool().unwrap_or(false);
                    if ok {
                        let ms = val["latencyMs"].as_u64().unwrap_or(0);
                        self.notify(
                            ToastLevel::Success,
                            format!("Headroom sidecar reachable ({ms}ms)"),
                        );
                    } else {
                        let err = val["error"].as_str().unwrap_or("unreachable");
                        self.notify(ToastLevel::Warning, format!("Headroom unreachable: {err}"));
                    }
                    self.headroom_test_result = Some(val);
                }
                AsyncTaskResult::ModelPing {
                    model_id,
                    ok,
                    latency_ms,
                    detail,
                } => {
                    self.active_tasks.remove(&format!("model_ping:{model_id}"));
                    let lvl = if ok {
                        ToastLevel::Success
                    } else {
                        ToastLevel::Error
                    };
                    self.notify(lvl, format!("{model_id}: {detail} ({latency_ms}ms)"));
                    self.model_ping_results
                        .insert(model_id, (ok, latency_ms, detail));
                }
                AsyncTaskResult::DeviceOAuthStart(Ok(val)) => {
                    self.active_tasks.remove("device_oauth_start");
                    let code = val["user_code"].as_str().unwrap_or("").to_string();
                    self.device_oauth_status = format!("Waiting for authorization (code {code})");
                    self.device_oauth_session = Some(val);
                    self.notify(ToastLevel::Info, format!("Device code ready: {code}"));
                }
                AsyncTaskResult::DeviceOAuthStart(Err(e)) => {
                    self.active_tasks.remove("device_oauth_start");
                    self.device_oauth_status = format!("Device flow error: {e}");
                    self.notify(ToastLevel::Error, format!("Device flow failed: {e}"));
                }
                AsyncTaskResult::DeviceOAuthPoll(Ok(val)) => {
                    self.active_tasks.remove("device_oauth_poll");
                    let st = val["status"].as_str().unwrap_or("pending");
                    if st == "authorized" {
                        let prov = val["provider"].as_str().unwrap_or("provider");
                        self.device_oauth_session = None;
                        self.device_oauth_status = format!("Connected {prov} via device code!");
                        self.notify(
                            ToastLevel::Success,
                            format!("Authorized {prov} via Device Code"),
                        );
                    } else if st == "expired" {
                        self.device_oauth_session = None;
                        self.device_oauth_status = "Device code expired. Start again.".to_string();
                        self.notify(ToastLevel::Warning, "Device code expired");
                    } else {
                        self.device_oauth_status =
                            "Still waiting for browser confirmation...".to_string();
                    }
                }
                AsyncTaskResult::DeviceOAuthPoll(Err(e)) => {
                    self.active_tasks.remove("device_oauth_poll");
                    self.device_oauth_status = format!("Poll error: {e}");
                    self.notify(ToastLevel::Error, format!("Device poll failed: {e}"));
                }
                AsyncTaskResult::ManualOAuthCallback(Ok(msg)) => {
                    self.active_tasks.remove("manual_oauth_cb");
                    self.manual_oauth_callback_buf.clear();
                    self.oauth_hint = msg.clone();
                    self.notify(ToastLevel::Success, msg);
                }
                AsyncTaskResult::ManualOAuthCallback(Err(e)) => {
                    self.active_tasks.remove("manual_oauth_cb");
                    self.notify(ToastLevel::Error, format!("Callback exchange failed: {e}"));
                }
                AsyncTaskResult::ProxyPoolBulkTest(outcomes) => {
                    self.active_tasks.remove("proxy_bulk_test");
                    let total = outcomes.len();
                    let ok_cnt = outcomes.iter().filter(|(_, o)| o.ok).count();
                    for (pid, out) in outcomes {
                        self.pool_test_results.insert(pid, out);
                    }
                    self.notify(
                        if ok_cnt == total {
                            ToastLevel::Success
                        } else {
                            ToastLevel::Warning
                        },
                        format!("Proxy health check: {ok_cnt}/{total} reachable"),
                    );
                }
                AsyncTaskResult::BasicChatReply(res) => {
                    self.active_tasks.remove("basic_chat");
                    match res {
                        Ok(reply) => {
                            self.basic_chat_error.clear();
                            self.basic_chat_messages
                                .push(("assistant".to_string(), reply));
                        }
                        Err(e) => {
                            self.basic_chat_error = e.clone();
                            self.notify(ToastLevel::Error, format!("Basic Chat: {e}"));
                        }
                    }
                }
            }
        }
    }

    fn spawn_ping(&mut self, ctx: egui::Context, port: u16) {
        if !self.active_tasks.insert("ping".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let url = format!("http://127.0.0.1:{port}/api/health");
            let res = local_http_get(&url, 3).map(|(st, _)| (st, started.elapsed().as_millis()));
            let _ = tx.send(AsyncTaskResult::Ping(res));
            ctx.request_repaint();
        });
    }

    fn spawn_test_connection(&mut self, ctx: egui::Context, port: u16, conn_id: String) {
        let key = format!("test_conn:{conn_id}");
        if !self.active_tasks.insert(key) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let url = format!("http://127.0.0.1:{port}/api/providers/{conn_id}/test");
            let outcome = match local_http_post_json(&url, &json!({}), None, 15) {
                Ok((_http_code, body)) => {
                    if let Ok(v) = serde_json::from_str::<Value>(&body) {
                        ConnTestOutcome {
                            ok: v["success"].as_bool().unwrap_or(false),
                            status: v["status"].as_u64().unwrap_or(0) as u16,
                            latency_ms: v["latencyMs"].as_u64().unwrap_or(0),
                            message: v["message"]
                                .as_str()
                                .or_else(|| v["error"].as_str())
                                .unwrap_or("Completed")
                                .to_string(),
                        }
                    } else {
                        ConnTestOutcome {
                            ok: false,
                            status: 0,
                            latency_ms: 0,
                            message: body,
                        }
                    }
                }
                Err(e) => ConnTestOutcome {
                    ok: false,
                    status: 0,
                    latency_ms: 0,
                    message: format!("Gateway error: {e}"),
                },
            };
            let _ = tx.send(AsyncTaskResult::ConnTest { conn_id, outcome });
            ctx.request_repaint();
        });
    }

    fn spawn_batch_test(&mut self, ctx: egui::Context, port: u16) {
        if !self.active_tasks.insert("batch_test".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let url = format!("http://127.0.0.1:{port}/api/providers/test-batch");
            let res = match local_http_post_json(&url, &json!({}), None, 30) {
                Ok((_, body)) => {
                    if let Ok(v) = serde_json::from_str::<Value>(&body) {
                        let total = v["total"].as_u64().unwrap_or(0) as usize;
                        let passed = v["passed"].as_u64().unwrap_or(0) as usize;
                        let failed = v["failed"].as_u64().unwrap_or(0) as usize;
                        let mut outcomes = Vec::new();
                        if let Some(arr) = v["results"].as_array() {
                            for item in arr {
                                if let Some(cid) = item["connectionId"].as_str() {
                                    outcomes.push((
                                        cid.to_string(),
                                        ConnTestOutcome {
                                            ok: item["success"].as_bool().unwrap_or(false),
                                            status: item["status"].as_u64().unwrap_or(0) as u16,
                                            latency_ms: item["latencyMs"].as_u64().unwrap_or(0),
                                            message: item["message"]
                                                .as_str()
                                                .or_else(|| item["error"].as_str())
                                                .unwrap_or("")
                                                .to_string(),
                                        },
                                    ));
                                }
                            }
                        }
                        AsyncTaskResult::BatchTest {
                            total,
                            passed,
                            failed,
                            outcomes,
                        }
                    } else {
                        AsyncTaskResult::BatchTest {
                            total: 0,
                            passed: 0,
                            failed: 0,
                            outcomes: Vec::new(),
                        }
                    }
                }
                Err(_) => AsyncTaskResult::BatchTest {
                    total: 0,
                    passed: 0,
                    failed: 0,
                    outcomes: Vec::new(),
                },
            };
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }

    fn spawn_auto_import(&mut self, ctx: egui::Context, state: Arc<AppState>) {
        if !self.active_tasks.insert("auto_import".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let imported = auto_import_local_credentials(&state.store);
            let _ = tx.send(AsyncTaskResult::AutoImport(imported));
            ctx.request_repaint();
        });
    }

    fn spawn_quota_single(&mut self, ctx: egui::Context, port: u16, conn_id: String) {
        let key = format!("quota:{conn_id}");
        if !self.active_tasks.insert(key) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let url = format!("http://127.0.0.1:{port}/api/usage/{conn_id}");
            let report = match local_http_get(&url, 10) {
                Ok((_, body)) => serde_json::from_str::<Value>(&body)
                    .unwrap_or_else(|_| json!({ "remoteError": body })),
                Err(e) => json!({ "remoteError": e }),
            };
            let _ = tx.send(AsyncTaskResult::QuotaSingle { conn_id, report });
            ctx.request_repaint();
        });
    }

    fn spawn_quota_all(&mut self, ctx: egui::Context, port: u16, conn_ids: Vec<String>) {
        if !self.active_tasks.insert("quota_all".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let mut results = Vec::with_capacity(conn_ids.len());
            for cid in conn_ids {
                let url = format!("http://127.0.0.1:{port}/api/usage/{cid}");
                let report = match local_http_get(&url, 10) {
                    Ok((_, body)) => serde_json::from_str::<Value>(&body)
                        .unwrap_or_else(|_| json!({ "remoteError": body })),
                    Err(e) => json!({ "remoteError": e }),
                };
                results.push((cid, report));
            }
            let _ = tx.send(AsyncTaskResult::QuotaAll(results));
            ctx.request_repaint();
        });
    }

    fn spawn_proxy_pool_test(&mut self, ctx: egui::Context, port: u16, pool_id: String) {
        let key = format!("proxy:{pool_id}");
        if !self.active_tasks.insert(key) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let url = format!("http://127.0.0.1:{port}/api/proxy-pools/{pool_id}/test");
            let outcome =
                parse_proxy_test_response(local_http_post_json(&url, &json!({}), None, 12));
            let _ = tx.send(AsyncTaskResult::ProxyPoolTest { pool_id, outcome });
            ctx.request_repaint();
        });
    }

    fn spawn_global_proxy_test(&mut self, ctx: egui::Context, port: u16, proxy_url: String) {
        if !self.active_tasks.insert("global_proxy".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let url = format!("http://127.0.0.1:{port}/api/settings/proxy-test");
            let outcome = parse_proxy_test_response(local_http_post_json(
                &url,
                &json!({ "url": proxy_url }),
                None,
                12,
            ));
            let _ = tx.send(AsyncTaskResult::GlobalProxyTest(outcome));
            ctx.request_repaint();
        });
    }

    fn spawn_tunnel_start(
        &mut self,
        ctx: egui::Context,
        port: u16,
        kind: &'static str,
        token: Option<String>,
    ) {
        if !self.active_tasks.insert("tunnel".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let url = format!("http://127.0.0.1:{port}/api/tunnel/start");
            let payload = json!({
                "type": kind,
                "token": token.filter(|t| !t.trim().is_empty())
            });
            let res = match local_http_post_json(&url, &payload, None, 15) {
                Ok((st, body)) => {
                    if let Ok(v) = serde_json::from_str::<Value>(&body) {
                        if let Some(err) = v["error"].as_str() {
                            Err(err.to_string())
                        } else if let Some(pu) = v["public_url"].as_str() {
                            Ok(format!("Tunnel active: {pu}"))
                        } else if st < 400 {
                            Ok(format!("Started {kind} tunnel (connecting...)"))
                        } else {
                            Err(format!("HTTP {st}: {body}"))
                        }
                    } else if st < 400 {
                        Ok(format!("Started {kind} tunnel"))
                    } else {
                        Err(format!("HTTP {st}: {body}"))
                    }
                }
                Err(e) => Err(e),
            };
            let _ = tx.send(AsyncTaskResult::TunnelAction(res));
            ctx.request_repaint();
        });
    }

    fn spawn_tunnel_stop(&mut self, ctx: egui::Context, state: Arc<AppState>, port: u16) {
        if !self.active_tasks.insert("tunnel".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            state.tunnel.stop_active();
            let _ = local_http_post_json(
                &format!("http://127.0.0.1:{port}/api/tunnel/stop"),
                &json!({}),
                None,
                5,
            );
            let _ = tx.send(AsyncTaskResult::TunnelAction(Ok(
                "Tunnel stopped".to_string()
            )));
            ctx.request_repaint();
        });
    }

    fn spawn_tailscale_check(&mut self, ctx: egui::Context) {
        if !self.active_tasks.insert("tailscale".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let report = check_tailscale_status();
            let _ = tx.send(AsyncTaskResult::TailscaleStatus(report));
            ctx.request_repaint();
        });
    }

    fn spawn_translator_send(
        &mut self,
        ctx: egui::Context,
        port: u16,
        from: WireFormat,
        model: String,
        body: Value,
    ) {
        if !self.active_tasks.insert("translator_send".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        let from_str = wire_format_api_name(from).to_string();
        std::thread::spawn(move || {
            let started = Instant::now();
            let url = format!("http://127.0.0.1:{port}/api/translator/send");
            let payload = json!({
                "from": from_str,
                "model": model,
                "stream": false,
                "body": body
            });
            let res = local_http_post_json(&url, &payload, None, 60).map(|(st, raw)| {
                let pretty = serde_json::from_str::<Value>(&raw)
                    .and_then(|v| serde_json::to_string_pretty(&v))
                    .unwrap_or(raw);
                (st, started.elapsed().as_millis(), pretty)
            });
            let _ = tx.send(AsyncTaskResult::TranslatorSend(res));
            ctx.request_repaint();
        });
    }

    fn spawn_media_try_it(
        &mut self,
        ctx: egui::Context,
        port: u16,
        endpoint_path: String,
        payload: Value,
        api_key: Option<String>,
    ) {
        if !self.active_tasks.insert("media_try".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let url = format!("http://127.0.0.1:{port}{endpoint_path}");
            let res =
                local_http_post_json(&url, &payload, api_key.as_deref(), 60).map(|(st, raw)| {
                    let pretty = serde_json::from_str::<Value>(&raw)
                        .and_then(|v| serde_json::to_string_pretty(&v))
                        .unwrap_or(raw);
                    (st, started.elapsed().as_millis(), pretty)
                });
            let _ = tx.send(AsyncTaskResult::MediaTryIt(res));
            ctx.request_repaint();
        });
    }

    fn spawn_cli_scan(&mut self, ctx: egui::Context) {
        if !self.active_tasks.insert("cli_scan".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let tools = list_all_cli_tools();
            let _ = tx.send(AsyncTaskResult::CliToolsScan(tools));
            ctx.request_repaint();
        });
    }

    fn spawn_headroom_test(&mut self, ctx: egui::Context, port: u16, url: String, timeout_ms: u64) {
        if !self.active_tasks.insert("headroom_test".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ep = format!("http://127.0.0.1:{port}/api/headroom/test");
            let payload = json!({ "url": url, "timeoutMs": timeout_ms });
            let out = match local_http_post_json(&ep, &payload, None, 8) {
                Ok((_, body)) => serde_json::from_str::<Value>(&body)
                    .unwrap_or_else(|_| json!({ "reachable": false, "error": body })),
                Err(e) => json!({ "reachable": false, "error": e }),
            };
            let _ = tx.send(AsyncTaskResult::HeadroomTest(out));
            ctx.request_repaint();
        });
    }

    fn spawn_model_ping(&mut self, ctx: egui::Context, port: u16, model_id: String) {
        let key = format!("model_ping:{model_id}");
        if !self.active_tasks.insert(key) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let ep = format!("http://127.0.0.1:{port}/api/models/test");
            let payload = json!({ "model": model_id });
            let (ok, detail) = match local_http_post_json(&ep, &payload, None, 20) {
                Ok((st, body)) => {
                    let parsed = serde_json::from_str::<Value>(&body).ok();
                    let passed = parsed
                        .as_ref()
                        .and_then(|v| v.get("success").and_then(|b| b.as_bool()))
                        .unwrap_or(st < 400);
                    let msg = parsed
                        .as_ref()
                        .and_then(|v| {
                            v.get("reply")
                                .or_else(|| v.get("error"))
                                .or_else(|| v.get("message"))
                                .and_then(|s| s.as_str())
                        })
                        .map(|s| truncate_str(s, 48))
                        .unwrap_or_else(|| format!("HTTP {st}"));
                    (passed, msg)
                }
                Err(e) => (false, truncate_str(&e, 48)),
            };
            let _ = tx.send(AsyncTaskResult::ModelPing {
                model_id,
                ok,
                latency_ms: started.elapsed().as_millis(),
                detail,
            });
            ctx.request_repaint();
        });
    }

    fn spawn_device_oauth_start(&mut self, ctx: egui::Context, port: u16, provider: String) {
        if !self.active_tasks.insert("device_oauth_start".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ep = format!("http://127.0.0.1:{port}/api/oauth/device/start");
            let res = match local_http_post_json(&ep, &json!({ "provider": provider }), None, 12) {
                Ok((st, body)) => {
                    let val = serde_json::from_str::<Value>(&body).unwrap_or_default();
                    if st < 400 {
                        Ok(val)
                    } else {
                        Err(val["error"]
                            .as_str()
                            .unwrap_or(&format!("HTTP {st}"))
                            .to_string())
                    }
                }
                Err(e) => Err(e),
            };
            let _ = tx.send(AsyncTaskResult::DeviceOAuthStart(res));
            ctx.request_repaint();
        });
    }

    fn spawn_device_oauth_poll(&mut self, ctx: egui::Context, port: u16, session_id: String) {
        if !self.active_tasks.insert("device_oauth_poll".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ep = format!("http://127.0.0.1:{port}/api/oauth/device/poll");
            let res =
                match local_http_post_json(&ep, &json!({ "session_id": session_id }), None, 12) {
                    Ok((st, body)) => {
                        let val = serde_json::from_str::<Value>(&body).unwrap_or_default();
                        if st < 400 || val.get("status").is_some() {
                            Ok(val)
                        } else {
                            Err(val["error"]
                                .as_str()
                                .unwrap_or(&format!("HTTP {st}"))
                                .to_string())
                        }
                    }
                    Err(e) => Err(e),
                };
            let _ = tx.send(AsyncTaskResult::DeviceOAuthPoll(res));
            ctx.request_repaint();
        });
    }

    fn spawn_manual_oauth_callback(&mut self, ctx: egui::Context, port: u16, callback_url: String) {
        if !self.active_tasks.insert("manual_oauth_cb".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let ep = format!("http://127.0.0.1:{port}/api/oauth/manual-callback");
            let res =
                match local_http_post_json(&ep, &json!({ "callback_url": callback_url }), None, 15)
                {
                    Ok((st, body)) => {
                        let val = serde_json::from_str::<Value>(&body).unwrap_or_default();
                        if st < 400 {
                            let prov = val["provider"].as_str().unwrap_or("provider");
                            Ok(format!("Connected {prov} via manual callback URL"))
                        } else {
                            Err(val["error"]
                                .as_str()
                                .unwrap_or(&format!("HTTP {st}"))
                                .to_string())
                        }
                    }
                    Err(e) => Err(e),
                };
            let _ = tx.send(AsyncTaskResult::ManualOAuthCallback(res));
            ctx.request_repaint();
        });
    }

    fn spawn_proxy_pool_bulk_test(&mut self, ctx: egui::Context, port: u16, pool_ids: Vec<String>) {
        if pool_ids.is_empty() || !self.active_tasks.insert("proxy_bulk_test".to_string()) {
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let mut results = Vec::with_capacity(pool_ids.len());
            for pid in pool_ids {
                let url = format!("http://127.0.0.1:{port}/api/proxy-pools/{pid}/test");
                let out =
                    parse_proxy_test_response(local_http_post_json(&url, &json!({}), None, 10));
                results.push((pid, out));
            }
            let _ = tx.send(AsyncTaskResult::ProxyPoolBulkTest(results));
            ctx.request_repaint();
        });
    }

    fn start_mitm_server(&mut self, ctx: egui::Context, router_port: u16) {
        if !self.active_tasks.insert("mitm_start".to_string()) {
            return;
        }
        self.stop_mitm_server();
        let bind_port: u16 = self.mitm_bind_port_buf.trim().parse().unwrap_or(25000);
        let hosts: HashSet<String> = self
            .mitm_proxy
            .list_intercepted_hosts()
            .into_iter()
            .collect();
        let proxy = Arc::new(MitmProxy::new(ProxyConfig {
            bind_port,
            router_target_port: router_port,
            intercepted_hosts: hosts,
        }));
        self.mitm_proxy = Arc::clone(&proxy);
        self.mitm_counters.stop_flag.store(false, Ordering::Relaxed);
        let stop_flag = Arc::clone(&self.mitm_counters.stop_flag);
        let total = Arc::clone(&self.mitm_counters.total);
        let intercepted = Arc::clone(&self.mitm_counters.intercepted);
        let tunneled = Arc::clone(&self.mitm_counters.tunneled);
        let bound_addr_slot = Arc::clone(&self.mitm_counters.bound_addr);
        let tx = self.tx.clone();

        std::thread::spawn(move || match TcpListener::bind(("127.0.0.1", bind_port)) {
            Ok(listener) => {
                let addr_str = listener
                    .local_addr()
                    .map(|a| a.to_string())
                    .unwrap_or_else(|_| format!("127.0.0.1:{bind_port}"));
                let _ = listener.set_nonblocking(true);
                proxy.start();
                if let Ok(mut guard) = bound_addr_slot.lock() {
                    *guard = Some(addr_str.clone());
                }
                let _ = tx.send(AsyncTaskResult::MitmStartResult(Ok(addr_str)));
                ctx.request_repaint();

                while !stop_flag.load(Ordering::Relaxed) && proxy.is_active() {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let p = Arc::clone(&proxy);
                            let t_cnt = Arc::clone(&total);
                            let i_cnt = Arc::clone(&intercepted);
                            let u_cnt = Arc::clone(&tunneled);
                            std::thread::spawn(move || {
                                handle_mitm_tcp_conn(stream, p, t_cnt, i_cnt, u_cnt);
                            });
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(25));
                        }
                        Err(_) => break,
                    }
                }
                proxy.stop();
                if let Ok(mut guard) = bound_addr_slot.lock() {
                    *guard = None;
                }
            }
            Err(e) => {
                let _ = tx.send(AsyncTaskResult::MitmStartResult(Err(e.to_string())));
                ctx.request_repaint();
            }
        });
    }

    fn stop_mitm_server(&mut self) {
        self.mitm_counters.stop_flag.store(true, Ordering::Relaxed);
        self.mitm_proxy.stop();
        if let Ok(mut guard) = self.mitm_counters.bound_addr.lock() {
            *guard = None;
        }
    }

    pub fn render(
        &mut self,
        ui: &mut egui::Ui,
        state: &Arc<AppState>,
        port: u16,
        logos: Option<&LogoTextures>,
        palette: &ThemePalette,
    ) -> Vec<RouterUiEvent> {
        self.sync_initial_settings(state);
        self.poll_async_tasks();

        if !self.status_msg.is_empty() && self.status_msg != self.last_status_mirror {
            let lower = self.status_msg.to_ascii_lowercase();
            let lvl =
                if lower.contains("fail") || lower.contains("error") || lower.contains("invalid") {
                    ToastLevel::Error
                } else if lower.contains("warn")
                    || lower.contains("expired")
                    || lower.contains("unreachable")
                {
                    ToastLevel::Warning
                } else if lower.contains("saved")
                    || lower.contains("copied")
                    || lower.contains("updated")
                    || lower.contains("created")
                    || lower.contains("connected")
                    || lower.contains("imported")
                    || lower.contains("ok")
                {
                    ToastLevel::Success
                } else {
                    ToastLevel::Info
                };
            self.last_status_mirror = self.status_msg.clone();
            self.toast = Some(ToastEntry {
                text: self.status_msg.clone(),
                level: lvl,
                created_at: Instant::now(),
            });
        }

        if let Some(ref t) = self.toast {
            if t.created_at.elapsed() >= Duration::from_secs(6) {
                self.toast = None;
                self.status_msg.clear();
                self.last_status_mirror.clear();
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(250));
            }
        }

        if !self.active_tasks.is_empty() || state.total_in_flight_count() > 0 {
            ui.ctx().request_repaint();
        }

        let mut events = Vec::new();
        let settings = state.store.get_settings();
        let sidebar_bg = surface_sidebar(palette);
        let canvas_bg = surface_canvas(palette);
        let collapse_sidebar = should_collapse_sidebar(ui.available_width());
        self.sidebar_collapsed = collapse_sidebar;
        let prev_section = self.section;

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if !collapse_sidebar {
                self.render_sidebar(ui, &settings, sidebar_bg, logos, palette);
            }

            egui::Frame::none()
                .fill(canvas_bg)
                .inner_margin(egui::Margin::symmetric(22.0, 16.0))
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    self.render_top_header(ui, state, port, logos, palette, &mut events);
                    ui.add_space(10.0);

                    if !self.active_tasks.is_empty() {
                        let card_bg = surface_card(palette);
                        egui::Frame::none()
                            .fill(card_bg)
                            .stroke(Stroke::new(1.0_f32, palette.accent))
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::Spinner::new()
                                            .size(13.0)
                                            .color(palette.accent_bright),
                                    );
                                    let count = self.active_tasks.len();
                                    ui.label(
                                        RichText::new(if self.locale_id {
                                            format!(
                                                "Menjalankan {count} tugas jaringan latar belakang..."
                                            )
                                        } else {
                                            format!(
                                                "Running {count} background network task(s)..."
                                            )
                                        })
                                        .size(11.8)
                                        .color(text_primary(palette)),
                                    );
                                });
                            });
                        ui.add_space(8.0);
                    }

                    if let Some(toast) = self.toast.as_ref().map(|t| (t.text.clone(), t.level, t.created_at.elapsed().as_secs_f32())) {
                        let (accent_col, badge) = match toast.1 {
                            ToastLevel::Success => (color_green(palette), "OK"),
                            ToastLevel::Warning => (color_amber(palette), "WARN"),
                            ToastLevel::Error => (color_red(palette), "ERR"),
                            ToastLevel::Info => (color_blue(palette), "INFO"),
                        };
                        let rem = (6.0 - toast.2).max(0.0);
                        let banner_bg = surface_card(palette);
                        let banner_fg = readable_on(banner_bg, text_primary(palette));
                        egui::Frame::none()
                            .fill(banner_bg)
                            .stroke(Stroke::new(1.2_f32, accent_col))
                            .rounding(Rounding::same(7.0))
                            .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    status_pill(ui, badge, accent_col, palette);
                                    ui.label(
                                        RichText::new(&toast.0)
                                            .size(12.0)
                                            .color(banner_fg),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_button(
                                                ui,
                                                UiIcon::Close,
                                                palette.muted,
                                                palette.list_hover,
                                                self.tr("Dismiss", "Tutup"),
                                            )
                                            .clicked()
                                            {
                                                self.toast = None;
                                                self.status_msg.clear();
                                                self.last_status_mirror.clear();
                                            }
                                            ui.label(
                                                RichText::new(format!("{rem:.0}s"))
                                                    .size(10.0)
                                                    .color(palette.muted),
                                            );
                                        },
                                    );
                                });
                            });
                        ui.add_space(8.0);
                    }

                    ScrollArea::vertical()
                        .id_salt("router_main_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| match self.section {
                            RouterSection::Usage => {
                                self.render_usage(ui, state, logos, palette, &mut events)
                            }
                            RouterSection::Endpoint => {
                                self.render_endpoint(ui, state, port, palette, &mut events)
                            }
                            RouterSection::BasicChat => {
                                self.render_basic_chat(ui, state, port, palette, &mut events)
                            }
                            RouterSection::Providers => {
                                self.render_providers(ui, state, port, logos, palette, &mut events)
                            }
                            RouterSection::Combos => {
                                self.render_combos(ui, state, palette, &mut events)
                            }
                            RouterSection::Quota => {
                                self.render_quota(ui, state, port, logos, palette)
                            }
                            RouterSection::TokenSaver => {
                                self.render_token_saver(ui, state, port, palette)
                            }
                            RouterSection::CliTools => {
                                self.render_cli_tools(ui, state, port, palette, &mut events)
                            }
                            RouterSection::Translator => {
                                self.render_translator(ui, state, port, palette, &mut events)
                            }
                            RouterSection::MediaProviders => {
                                self.render_media_providers(ui, state, port, logos, palette, &mut events)
                            }
                            RouterSection::ProxyPools => {
                                self.render_proxy_pools(ui, state, port, palette)
                            }
                            RouterSection::Skills => {
                                self.render_skills(ui, port, palette, &mut events)
                            }
                            RouterSection::ConsoleLog => {
                                self.render_console_log(ui, state, palette, &mut events)
                            }
                            RouterSection::Mitm => {
                                self.render_mitm(ui, state, port, palette, &mut events)
                            }
                            RouterSection::Settings => {
                                self.render_settings(ui, state, port, palette, &mut events)
                            }
                        });
                });
        });

        if self.donate_open {
            let mut open = self.donate_open;
            let pink = color_pink(palette);
            egui::Window::new(self.tr("Support Dardcor Code", "Dukung Dardcor Code"))
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.set_min_width(380.0);
                    ui.label(
                        RichText::new(self.tr(
                            "Dardcor Code and Dardcor Router are built as a pure Rust, open-source AI developer ecosystem.",
                            "Dardcor Code dan Dardcor Router dibangun sebagai ekosistem pengembang AI Rust murni sumber terbuka.",
                        ))
                        .size(12.5)
                        .color(text_primary(palette)),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("https://github.com/dardcor/dardcor-code")
                            .monospace()
                            .size(12.0)
                            .color(pink),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button(self.tr("Open GitHub", "Buka GitHub")).clicked() {
                            open_url_in_browser("https://github.com/dardcor/dardcor-code");
                        }
                        if ui.button(self.tr("Copy Repository URL", "Salin URL Repositori")).clicked() {
                            events.push(RouterUiEvent::CopyText(
                                "https://github.com/dardcor/dardcor-code".to_string(),
                            ));
                            self.notify(ToastLevel::Success, "Copied repository URL");
                        }
                    });
                });
            self.donate_open = open;
        }

        if self.changelog_open {
            let mut open = self.changelog_open;
            egui::Window::new(format!("Dardcor Router v{} Changelog", dardcor_router::version()))
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.set_min_width(430.0);
                    ui.label(
                        RichText::new("v1.0.1 Pure Rust Router Parity")
                            .size(13.5)
                            .color(palette.accent_bright)
                            .strong(),
                    );
                    ui.add_space(6.0);
                    for bullet in [
                        "- Live in-flight request tracking and 3-layer Kame electric orbital topology",
                        "- Unified multi-window Quota Tracker across 12+ live provider probes",
                        "- Real PXPIPE large-tool interception, Headroom sidecar probe, and RTK counters",
                        "- OAuth Device Code flow (GitHub Copilot / Kiro) + manual callback URL fallback",
                        "- Provider-specific credential fields (Azure, Cloudflare, Vertex, Bedrock, Ollama)",
                        "- Built-in Combo Presets, API key masking, MITM CA install, and JSON file backup",
                    ] {
                        ui.label(
                            RichText::new(bullet)
                                .size(11.8)
                                .color(text_primary(palette)),
                        );
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("v1.0.0 Foundation")
                            .size(12.0)
                            .color(palette.muted)
                            .strong(),
                    );
                    ui.label(
                        RichText::new("148 registered providers, CloudCode v1internal, Codex Responses, Bedrock EventStream, and 26 CLI tool integrations.")
                            .size(11.0)
                            .color(palette.muted),
                    );
                });
            self.changelog_open = open;
        }

        if collapse_sidebar && self.sidebar_drawer_open {
            let mut open = self.sidebar_drawer_open;
            egui::Window::new("router_sidebar_drawer")
                .title_bar(false)
                .resizable(false)
                .collapsible(false)
                .anchor(Align2::LEFT_TOP, Vec2::new(8.0, 48.0))
                .default_width(272.0)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(self.tr("Navigation", "Navigasi"))
                                .size(12.0)
                                .color(text_primary(palette))
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("x").clicked() {
                                self.sidebar_drawer_open = false;
                            }
                        });
                    });
                    ui.separator();
                    self.render_sidebar(ui, &settings, sidebar_bg, logos, palette);
                });
            if !open || self.section != prev_section {
                self.sidebar_drawer_open = false;
            }
        }

        events
    }

    fn render_sidebar(
        &mut self,
        ui: &mut egui::Ui,
        settings: &dardcor_router::RouterSettings,
        sidebar_bg: Color32,
        logos: Option<&LogoTextures>,
        palette: &ThemePalette,
    ) {
        egui::Frame::none()
            .fill(sidebar_bg)
            .inner_margin(egui::Margin::symmetric(12.0, 14.0))
            .show(ui, |ui| {
                ui.set_width(256.0);
                ui.set_min_height(ui.available_height());
                let sb_rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        Pos2::new(sb_rect.right() + 12.0, sb_rect.top() - 14.0),
                        Pos2::new(sb_rect.right() + 12.0, sb_rect.bottom() + 14.0),
                    ],
                    Stroke::new(1.0_f32, palette.border),
                );

                ui.horizontal(|ui| {
                    if let Some(tex) = logos {
                        ui.add(
                            egui::Image::new(&tex.small_icon)
                                .fit_to_exact_size(Vec2::splat(26.0))
                                .rounding(Rounding::same(6.0)),
                        );
                    }
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Dardcor Router")
                                .size(14.0)
                                .color(text_primary(palette))
                                .strong(),
                        );
                        ui.label(
                            RichText::new(format!("v{}", dardcor_router::version()))
                                .size(10.5)
                                .color(palette.muted),
                        );
                    });
                });
                ui.add_space(16.0);

                ScrollArea::vertical()
                    .id_salt("router_sidebar_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let main_nav: &[(RouterSection, UiIcon, &str, &str)] = &[
                            (
                                RouterSection::Endpoint,
                                UiIcon::Endpoint,
                                "Endpoint & Key",
                                "Endpoint & Kunci",
                            ),
                            (
                                RouterSection::BasicChat,
                                UiIcon::Sparkle,
                                "Basic Chat",
                                "Obrolan Dasar",
                            ),
                            (
                                RouterSection::Providers,
                                UiIcon::ServerStack,
                                "Providers",
                                "Penyedia AI",
                            ),
                            (
                                RouterSection::Combos,
                                UiIcon::Layers,
                                "Combo & Vision Adapter",
                                "Combo & Adaptor Visi",
                            ),
                            (
                                RouterSection::Usage,
                                UiIcon::BarChart,
                                "Usage",
                                "Penggunaan",
                            ),
                            (
                                RouterSection::Quota,
                                UiIcon::PieQuota,
                                "Quota Tracker",
                                "Pelacak Kuota",
                            ),
                            (
                                RouterSection::TokenSaver,
                                UiIcon::TokenVault,
                                "Token Saver",
                                "Penghemat Token",
                            ),
                            (
                                RouterSection::CliTools,
                                UiIcon::TerminalPrompt,
                                "CLI Tools",
                                "Alat CLI",
                            ),
                        ];
                        for &(sec, ic, en, id) in main_nav {
                            let label = self.tr(en, id);
                            if nav_item(ui, ic, label, self.section == sec, None, palette) {
                                self.section = sec;
                            }
                        }

                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(self.tr("SYSTEM", "SISTEM"))
                                    .size(10.0)
                                    .color(palette.muted)
                                    .strong(),
                            );
                        });
                        ui.add_space(4.0);

                        let chev = if self.media_open {
                            UiIcon::ChevronDown
                        } else {
                            UiIcon::ChevronRight
                        };
                        let media_lbl = self.tr("Media Providers", "Penyedia Media");
                        if nav_item(
                            ui,
                            UiIcon::MediaFrame,
                            media_lbl,
                            self.section == RouterSection::MediaProviders,
                            Some(chev),
                            palette,
                        ) {
                            self.media_open = !self.media_open;
                            self.section = RouterSection::MediaProviders;
                        }
                        if self.media_open {
                            let media_items: &[(MediaKind, &str, &str)] = &[
                                (MediaKind::Embedding, "Embedding", "Embedding"),
                                (MediaKind::Image, "Image", "Gambar"),
                                (MediaKind::Video, "Video", "Video"),
                                (MediaKind::Tts, "TTS", "TTS"),
                                (MediaKind::Stt, "STT", "STT"),
                                (MediaKind::SystemOne, "SystemOne", "SystemOne"),
                                (
                                    MediaKind::WebSearch,
                                    "Web Fetch & Search",
                                    "Ambil & Cari Web",
                                ),
                            ];
                            for &(mk, en, id) in media_items {
                                let sel = self.section == RouterSection::MediaProviders
                                    && self.media_kind == mk;
                                ui.horizontal(|ui| {
                                    ui.add_space(28.0);
                                    if ui
                                        .selectable_label(
                                            sel,
                                            RichText::new(self.tr(en, id)).size(11.5).color(
                                                if sel {
                                                    palette.accent_bright
                                                } else {
                                                    palette.muted
                                                },
                                            ),
                                        )
                                        .clicked()
                                    {
                                        self.section = RouterSection::MediaProviders;
                                        self.media_kind = mk;
                                    }
                                });
                            }
                        }

                        let sys_nav_before: &[(RouterSection, UiIcon, &str, &str)] = &[
                            (
                                RouterSection::ProxyPools,
                                UiIcon::ProxyTree,
                                "Proxy Pools",
                                "Pool Proksi",
                            ),
                            (RouterSection::Skills, UiIcon::Puzzle, "Skills", "Keahlian"),
                            (
                                RouterSection::ConsoleLog,
                                UiIcon::TerminalPrompt,
                                "Console Log",
                                "Log Konsol",
                            ),
                        ];
                        for &(sec, ic, en, id) in sys_nav_before {
                            let label = self.tr(en, id);
                            if nav_item(ui, ic, label, self.section == sec, None, palette) {
                                self.section = sec;
                            }
                        }
                        if settings.enable_translator {
                            let tr_lbl = self.tr("Translator", "Penerjemah");
                            if nav_item(
                                ui,
                                UiIcon::Replace,
                                tr_lbl,
                                self.section == RouterSection::Translator,
                                None,
                                palette,
                            ) {
                                self.section = RouterSection::Translator;
                            }
                        }
                        let sys_nav_after: &[(RouterSection, UiIcon, &str, &str)] = &[
                            (
                                RouterSection::Mitm,
                                UiIcon::Shield,
                                "MITM Proxy",
                                "Proksi MITM",
                            ),
                            (
                                RouterSection::Settings,
                                UiIcon::Gear,
                                "Settings",
                                "Pengaturan",
                            ),
                        ];
                        for &(sec, ic, en, id) in sys_nav_after {
                            let label = self.tr(en, id);
                            if nav_item(ui, ic, label, self.section == sec, None, palette) {
                                self.section = sec;
                            }
                        }

                        ui.add_space(16.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .small_button(format!("v{} Changelog", dardcor_router::version()))
                                .clicked()
                            {
                                self.changelog_open = true;
                            }
                        });
                    });
            });
    }

    fn render_top_header(
        &mut self,
        ui: &mut egui::Ui,
        state: &Arc<AppState>,
        port: u16,
        logos: Option<&LogoTextures>,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let prov_count = state.registry.len();
        let (icon, title, subtitle): (UiIcon, String, String) = match self.section {
            RouterSection::Usage => (
                UiIcon::BarChart,
                self.tr("Usage & Analytics", "Penggunaan & Analitik")
                    .to_string(),
                self.tr(
                    "Monitor your API usage, token consumption, and request logs",
                    "Pantau penggunaan API, konsumsi token, dan log permintaan",
                )
                .to_string(),
            ),
            RouterSection::Endpoint => (
                UiIcon::Endpoint,
                self.tr("Endpoint & API Keys", "Endpoint & Kunci API")
                    .to_string(),
                self.tr(
                    "Unified OpenAI, Anthropic, and Gemini compatible local gateway and tunnels",
                    "Gateway lokal terpadu kompatibel OpenAI, Anthropic, dan Gemini serta tunnel",
                )
                .to_string(),
            ),
            RouterSection::BasicChat => (
                UiIcon::Sparkle,
                self.tr("Basic Chat Playground", "Playground Obrolan Dasar")
                    .to_string(),
                self.tr(
                    "Test active Router providers, combos, and aliases directly against /v1/chat/completions",
                    "Uji penyedia aktif Router, combo, dan alias langsung ke /v1/chat/completions",
                )
                .to_string(),
            ),
            RouterSection::Providers => (
                UiIcon::ServerStack,
                self.tr("AI Providers", "Penyedia AI").to_string(),
                if self.locale_id {
                    format!(
                        "Konfigurasi kunci API, akun OAuth PKCE, dan sesi Web Cookie untuk {prov_count} penyedia"
                    )
                } else {
                    format!(
                        "Configure API keys, OAuth PKCE accounts, and Web Cookie sessions across {prov_count} providers"
                    )
                },
            ),
            RouterSection::Combos => (
                UiIcon::Layers,
                self.tr("Combo & Vision Adapter", "Combo & Adaptor Visi")
                    .to_string(),
                self.tr(
                    "Build multi-model fallback, round-robin, and fusion routes plus vision/audio adapters",
                    "Susun rute fallback, round-robin, dan fusi multi-model beserta adaptor visi dan audio",
                )
                .to_string(),
            ),
            RouterSection::Quota => (
                UiIcon::PieQuota,
                self.tr("Quota Tracker", "Pelacak Kuota").to_string(),
                self.tr(
                    "Inspect live provider balances, rate-limit cooldowns, and account health",
                    "Periksa saldo penyedia langsung, jeda batas kecepatan, dan kesehatan akun",
                )
                .to_string(),
            ),
            RouterSection::TokenSaver => (
                UiIcon::TokenVault,
                self.tr("Token Saver", "Penghemat Token").to_string(),
                self.tr(
                    "RTK tool compression, prompt cache breakpoints, Caveman and Ponytail modes",
                    "Kompresi keluaran RTK, titik cache prompt, mode Caveman dan Ponytail",
                )
                .to_string(),
            ),
            RouterSection::CliTools => (
                UiIcon::TerminalPrompt,
                self.tr("CLI Tools", "Alat CLI").to_string(),
                self.tr(
                    "Detect, configure, and reset 26 external coding CLIs with one click",
                    "Deteksi, konfigurasi, dan atur ulang 26 alat CLI pengkodean eksternal sekali klik",
                )
                .to_string(),
            ),
            RouterSection::Translator => (
                UiIcon::Replace,
                self.tr("Protocol Translator", "Penerjemah Protokol")
                    .to_string(),
                self.tr(
                    "Translate requests and responses across OpenAI, Anthropic, Gemini, and Ollama wire formats",
                    "Terjemahkan permintaan dan respons antar format OpenAI, Anthropic, Gemini, dan Ollama",
                )
                .to_string(),
            ),
            RouterSection::MediaProviders => (
                UiIcon::MediaFrame,
                self.tr("Media & Multimodal Providers", "Penyedia Media & Multimodal")
                    .to_string(),
                self.tr(
                    "Embeddings, Image/Video generation, TTS, STT, Web Search, and System One endpoints",
                    "Endpoint Embedding, Generasi Gambar/Video, TTS, STT, Pencarian Web, dan System One",
                )
                .to_string(),
            ),
            RouterSection::ProxyPools => (
                UiIcon::ProxyTree,
                self.tr("Proxy Pools", "Pool Proksi").to_string(),
                self.tr(
                    "Configure and test upstream HTTP/SOCKS5 proxy pools for provider connections",
                    "Atur dan uji pool proksi HTTP/SOCKS5 hulu untuk koneksi penyedia",
                )
                .to_string(),
            ),
            RouterSection::Skills => (
                UiIcon::Puzzle,
                self.tr("Agent Skills", "Keahlian Agen").to_string(),
                self.tr(
                    "Built-in Dardcor Router agent skills and local ~/.dardcor/skills definitions",
                    "Keahlian agen bawaan Dardcor Router dan definisi lokal di ~/.dardcor/skills",
                )
                .to_string(),
            ),
            RouterSection::ConsoleLog => (
                UiIcon::TerminalPrompt,
                self.tr("Router Console Log", "Log Konsol Router").to_string(),
                self.tr(
                    "Live request routing, failover diagnostics, and system events",
                    "Rute permintaan langsung, diagnostik failover, dan kejadian sistem",
                )
                .to_string(),
            ),
            RouterSection::Mitm => (
                UiIcon::Shield,
                self.tr("MITM Proxy & Interception", "Proksi MITM & Intersepsi")
                    .to_string(),
                self.tr(
                    "Local X.509 Root CA, transparent domain interception, and model alias mapping",
                    "Root CA X.509 lokal, intersepsi domain transparan, dan pemetaan alias model",
                )
                .to_string(),
            ),
            RouterSection::Settings => (
                UiIcon::Gear,
                self.tr("Router Settings & Backup", "Pengaturan & Cadangan Router")
                    .to_string(),
                self.tr(
                    "Routing strategies, security, outbound proxy, pricing table, and database backup",
                    "Strategi rute, keamanan, proksi keluar, tabel harga, dan cadangan basis data",
                )
                .to_string(),
            ),
        };

        ui.horizontal(|ui| {
            if self.sidebar_collapsed {
                let drawer_btn = ui
                    .button(
                        RichText::new(if self.sidebar_drawer_open {
                            "✕"
                        } else {
                            "☰"
                        })
                        .size(16.0)
                        .color(text_primary(palette)),
                    )
                    .on_hover_text(self.tr("Toggle Navigation Drawer", "Buka/Tutup Menu Navigasi"));
                if drawer_btn.clicked() {
                    self.sidebar_drawer_open = !self.sidebar_drawer_open;
                }
                ui.add_space(4.0);
            }
            ui.vertical(|ui| {
                if self.section == RouterSection::Providers {
                    if let Some(sel_id) = self.selected_provider.clone() {
                        let p_name = state
                            .registry
                            .get(&sel_id)
                            .map(|p| p.name.as_str())
                            .unwrap_or(&sel_id);
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(self.tr("Providers", "Penyedia"))
                                        .size(11.5)
                                        .color(palette.accent_bright),
                                )
                                .clicked()
                            {
                                self.selected_provider = None;
                            }
                            ui.label(RichText::new("/").size(11.5).color(palette.muted));
                            if let Some(tex) = logos.and_then(|l| l.provider_icon(&sel_id)) {
                                ui.add(
                                    egui::Image::new(&tex)
                                        .fit_to_exact_size(Vec2::splat(14.0))
                                        .rounding(Rounding::same(3.0)),
                                );
                            }
                            ui.label(
                                RichText::new(p_name)
                                    .size(11.5)
                                    .color(text_primary(palette)),
                            );
                        });
                    }
                } else if self.section == RouterSection::MediaProviders {
                    let (media_lbl, sample_icon) = match self.media_kind {
                        MediaKind::Embedding => ("Embedding", "openai"),
                        MediaKind::Image => ("Image Generation", "bfl"),
                        MediaKind::Video => ("Video", "google"),
                        MediaKind::Tts => ("Text to Speech", "elevenlabs"),
                        MediaKind::Stt => ("Speech to Text", "deepgram"),
                        MediaKind::WebSearch => ("Web Fetch & Search", "perplexity"),
                        MediaKind::SystemOne => ("System One", "openai"),
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(self.tr("Media Providers", "Penyedia Media"))
                                .size(11.5)
                                .color(palette.accent_bright),
                        );
                        ui.label(RichText::new("/").size(11.5).color(palette.muted));
                        if let Some(tex) = logos.and_then(|l| l.provider_icon(sample_icon)) {
                            ui.add(
                                egui::Image::new(&tex)
                                    .fit_to_exact_size(Vec2::splat(14.0))
                                    .rounding(Rounding::same(3.0)),
                            );
                        }
                        ui.label(
                            RichText::new(media_lbl)
                                .size(11.5)
                                .color(text_primary(palette)),
                        );
                    });
                } else if self.section == RouterSection::CliTools {
                    if let Some(ref tid) = self.expanded_cli_tool_id.clone() {
                        let t_name = self
                            .cli_tools_cache
                            .iter()
                            .find(|t| &t.id == tid)
                            .map(|t| t.name.clone())
                            .unwrap_or_else(|| tid.clone());
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(self.tr("CLI Tools", "Alat CLI"))
                                        .size(11.5)
                                        .color(palette.accent_bright),
                                )
                                .clicked()
                            {
                                self.expanded_cli_tool_id = None;
                            }
                            ui.label(RichText::new("/").size(11.5).color(palette.muted));
                            if let Some(tex) = logos.and_then(|l| l.provider_icon(tid)) {
                                ui.add(
                                    egui::Image::new(&tex)
                                        .fit_to_exact_size(Vec2::splat(14.0))
                                        .rounding(Rounding::same(3.0)),
                                );
                            }
                            ui.label(
                                RichText::new(t_name)
                                    .size(11.5)
                                    .color(text_primary(palette)),
                            );
                        });
                    }
                }
                ui.horizontal(|ui| {
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    paint_ui_icon(
                        &ui.painter_at(ic_r),
                        ic_r.center(),
                        icon,
                        palette.accent_bright,
                        1.05,
                    );
                    ui.label(
                        RichText::new(title)
                            .size(20.0)
                            .color(text_primary(palette))
                            .strong(),
                    );
                });
                ui.label(RichText::new(subtitle).size(12.0).color(palette.muted));
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                let menu_id = ui.make_persistent_id("router_layout_grid_menu");
                let grid_resp = icon_button(
                    ui,
                    UiIcon::LayoutGrid,
                    if self.compact_grid {
                        palette.accent_bright
                    } else {
                        palette.muted
                    },
                    palette.list_hover,
                    self.tr("Dashboard Quick Actions", "Aksi Cepat Dasbor"),
                );
                if grid_resp.clicked() {
                    ui.memory_mut(|m| m.toggle_popup(menu_id));
                }
                egui::popup_above_or_below_widget(
                    ui,
                    menu_id,
                    &grid_resp,
                    egui::AboveOrBelow::Below,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(210.0);
                        let compact_lbl = self.tr("Compact Layout", "Tata Letak Ringkas");
                        ui.checkbox(&mut self.compact_grid, compact_lbl);
                        ui.separator();
                        if ui
                            .button(self.tr("Export DB to Clipboard", "Ekspor DB ke Papan Klip"))
                            .clicked()
                        {
                            let dump = serde_json::to_string_pretty(&state.store.export_db())
                                .unwrap_or_default();
                            events.push(RouterUiEvent::CopyText(dump));
                            self.status_msg = self
                                .tr(
                                    "Copied full database JSON to clipboard",
                                    "JSON basis data lengkap disalin ke papan klip",
                                )
                                .to_string();
                            ui.close_menu();
                        }
                        if ui
                            .button(self.tr("Refresh All Stats", "Segarkan Semua Statistik"))
                            .clicked()
                        {
                            let ctx = ui.ctx().clone();
                            let cids: Vec<String> = state
                                .store
                                .list_connections()
                                .into_iter()
                                .map(|c| c.id)
                                .collect();
                            self.spawn_cli_scan(ctx.clone());
                            if !cids.is_empty() {
                                self.spawn_quota_all(ctx, port, cids);
                            }
                            self.status_msg = self
                                .tr(
                                    "Refreshing router telemetry...",
                                    "Menyegarkan telemetri router...",
                                )
                                .to_string();
                            ui.close_menu();
                        }
                        if ui
                            .button(self.tr("Open Pricing Settings", "Buka Pengaturan Harga"))
                            .clicked()
                        {
                            self.section = RouterSection::Settings;
                            self.settings_scroll_to_pricing = true;
                            ui.close_menu();
                        }
                        if ui
                            .button(self.tr("Copy Local Endpoint", "Salin Endpoint Lokal"))
                            .clicked()
                        {
                            let ep = format!("http://127.0.0.1:{port}/v1");
                            events.push(RouterUiEvent::CopyText(ep.clone()));
                            self.status_msg = format!("Copied {ep}");
                            ui.close_menu();
                        }
                    },
                );

                let lang_lbl = if self.locale_id { "ID" } else { "US" };
                let lang_btn = ui
                    .add(
                        egui::Button::new(
                            RichText::new(lang_lbl)
                                .size(11.5)
                                .color(text_primary(palette))
                                .strong(),
                        )
                        .frame(false),
                    )
                    .on_hover_text(self.tr(
                        "Switch English / Bahasa Indonesia",
                        "Ganti Bahasa Inggris / Indonesia",
                    ));
                if lang_btn.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if lang_btn.clicked() {
                    self.locale_id = !self.locale_id;
                    let code = if self.locale_id { "id" } else { "en" };
                    state.store.update_settings(json!({ "locale": code }));
                }

                if icon_button(
                    ui,
                    UiIcon::Sun,
                    palette.muted,
                    palette.list_hover,
                    self.tr("Toggle Dark / Light Theme", "Ganti Tema Gelap / Terang"),
                )
                .clicked()
                {
                    events.push(RouterUiEvent::ToggleTheme);
                }

                let pink = color_pink(palette);
                let donate_stroke = Stroke::new(1.0_f32, pink);
                let donate_fill = Color32::from_rgba_unmultiplied(pink.r(), pink.g(), pink.b(), 24);
                let d_resp = egui::Frame::none()
                    .fill(donate_fill)
                    .stroke(donate_stroke)
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (hr, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                            paint_ui_icon(
                                &ui.painter_at(hr),
                                hr.center(),
                                UiIcon::Heart,
                                pink,
                                0.85,
                            );
                            ui.label(
                                RichText::new(self.tr("Donate", "Donasi"))
                                    .size(12.0)
                                    .color(pink)
                                    .strong(),
                            );
                        });
                    })
                    .response
                    .interact(Sense::click());
                if d_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if d_resp.clicked() {
                    self.donate_open = !self.donate_open;
                }

                let settings_hdr = state.store.get_settings();
                let auth_lbl = auth_status_pill_label(&settings_hdr, self.locale_id);
                let auth_col = if settings_hdr.require_login
                    || settings_hdr
                        .extra
                        .get("authMode")
                        .and_then(|v| v.as_str())
                        .map(|m| m != "local")
                        .unwrap_or(false)
                {
                    color_green(palette)
                } else {
                    palette.muted
                };
                status_pill(ui, &auth_lbl, auth_col, palette);

                let engine_lbl = format!("Engine v{}", dardcor_router::version());
                status_pill(ui, &engine_lbl, color_blue(palette), palette);

                let in_flight_now = state.total_in_flight_count();
                let port_pill_text = if in_flight_now > 0 {
                    format!("● :{port} ({in_flight_now} live)")
                } else {
                    format!("● :{port}")
                };
                let port_pill_col = if in_flight_now > 0 {
                    color_amber(palette)
                } else {
                    color_green(palette)
                };
                status_pill(ui, &port_pill_text, port_pill_col, palette);

                let search_hint = match self.section {
                    RouterSection::Providers => {
                        self.tr("Filter providers...", "Saring penyedia...")
                    }
                    RouterSection::CliTools => self.tr("Filter CLI tools...", "Saring alat CLI..."),
                    RouterSection::Combos => self.tr("Filter combos...", "Saring combo..."),
                    _ => self.tr("Jump to provider or tab...", "Cari penyedia atau tab..."),
                };
                let search_edit = ui.add(
                    egui::TextEdit::singleline(&mut self.header_search)
                        .hint_text(search_hint)
                        .desired_width(175.0),
                );
                if search_edit.changed() {
                    match self.section {
                        RouterSection::Providers => {
                            self.provider_search = self.header_search.clone();
                        }
                        RouterSection::CliTools => {
                            self.cli_search = self.header_search.clone();
                        }
                        RouterSection::Combos => {
                            self.combo_search_filter = self.header_search.clone();
                        }
                        _ => {}
                    }
                }
                let hq = self.header_search.trim().to_ascii_lowercase();
                if search_edit.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !hq.is_empty()
                {
                    if hq.contains("end") || hq.contains("key") || hq.contains("tunnel") {
                        self.section = RouterSection::Endpoint;
                    } else if hq.contains("usage") || hq.contains("topo") || hq.contains("log") {
                        self.section = RouterSection::Usage;
                    } else if hq.contains("combo") || hq.contains("vision") {
                        self.section = RouterSection::Combos;
                    } else if hq.contains("quota") {
                        self.section = RouterSection::Quota;
                    } else if hq.contains("save") || hq.contains("rtk") || hq.contains("caveman") {
                        self.section = RouterSection::TokenSaver;
                    } else if hq.contains("cli") {
                        self.section = RouterSection::CliTools;
                    } else if hq.contains("trans") {
                        self.section = RouterSection::Translator;
                    } else if hq.contains("mitm") {
                        self.section = RouterSection::Mitm;
                    } else if let Some(prov) = state.registry.all().iter().find(|p| {
                        p.id.to_ascii_lowercase().contains(&hq)
                            || p.name.to_ascii_lowercase().contains(&hq)
                    }) {
                        self.section = RouterSection::Providers;
                        self.selected_provider = Some(prov.id.clone());
                    }
                    self.header_search.clear();
                }
            });
        });
    }

    fn render_usage(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        logos: Option<&LogoTextures>,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let lbl_ov = self.tr("Overview", "Ringkasan");
        let lbl_det = self.tr("Request Details (4-Stage)", "Detail Permintaan (4-Tahap)");
        let lbl_log = self.tr("Request Logs", "Log Permintaan");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.usage_sub_tab, UsageSubTab::Overview, lbl_ov);
            ui.selectable_value(
                &mut self.usage_sub_tab,
                UsageSubTab::RequestDetails,
                lbl_det,
            );
            ui.selectable_value(&mut self.usage_sub_tab, UsageSubTab::RequestLogs, lbl_log);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for rng in [
                    UsageRange::All,
                    UsageRange::Days360,
                    UsageRange::Days180,
                    UsageRange::Days90,
                    UsageRange::Days30,
                    UsageRange::Days7,
                    UsageRange::Hours24,
                ] {
                    ui.selectable_value(&mut self.usage_range, rng, rng.label());
                }
                ui.label(
                    RichText::new(self.tr("Period:", "Periode:"))
                        .size(11.0)
                        .color(palette.muted),
                );
            });
        });
        ui.add_space(10.0);

        match self.usage_sub_tab {
            UsageSubTab::Overview => self.render_usage_overview(ui, state, logos, palette),
            UsageSubTab::RequestDetails => {
                self.render_usage_request_details(ui, state, palette, events)
            }
            UsageSubTab::RequestLogs => self.render_usage_request_logs(ui, state, palette, events),
        }
    }

    fn render_usage_overview(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        logos: Option<&LogoTextures>,
        palette: &ThemePalette,
    ) {
        let now_ms = now_epoch_ms();
        let now_secs = now_ms / 1000;
        let since_ms = self.usage_range.since_ms(now_ms);
        let stats = state.store.get_usage_stats_for_period(since_ms);
        let reqs = stats["total_requests"].as_u64().unwrap_or(0);
        let inp = stats["prompt_tokens"].as_u64().unwrap_or(0);
        let cached = stats["cached_tokens"].as_u64().unwrap_or(0);
        let out = stats["completion_tokens"].as_u64().unwrap_or(0);
        let cost = stats["est_cost"].as_f64().unwrap_or(0.0);

        let history = state.store.get_usage_history(500);
        let max_age_kpi = self.usage_range.max_age_secs();
        let mut period_total: u64 = 0;
        let mut period_ok: u64 = 0;
        let mut period_lat_sum: u64 = 0;
        for entry in &history {
            if let Some(age) = max_age_kpi {
                if now_secs.saturating_sub(entry.timestamp) > age {
                    continue;
                }
            }
            period_total += 1;
            if entry.status < 400 {
                period_ok += 1;
            }
            period_lat_sum += entry.duration_ms;
        }
        let success_rate_pct = if period_total > 0 {
            (period_ok as f64 / period_total as f64) * 100.0
        } else {
            100.0
        };
        let avg_latency_ms = period_lat_sum.checked_div(period_total).unwrap_or(0);
        let reqs_txt = fmt_num(reqs);
        let inp_txt = fmt_num(inp);
        let cached_txt = fmt_num(cached);
        let out_txt = fmt_num(out);
        let sr_txt = format!("{success_rate_pct:.1}%");
        let sr_color = if success_rate_pct >= 95.0 {
            color_green(palette)
        } else if success_rate_pct >= 80.0 {
            color_amber(palette)
        } else {
            color_red(palette)
        };
        let lat_txt = format!("{avg_latency_ms}ms");
        let cost_txt = format!("~${cost:.2}");

        render_kpi_cards_grid(
            ui,
            7,
            &[
                (
                    self.tr("TOTAL REQUESTS", "TOTAL PERMINTAAN"),
                    &reqs_txt,
                    None,
                    text_primary(palette),
                ),
                (
                    self.tr("INPUT TOKENS", "TOKEN MASUKAN"),
                    &inp_txt,
                    None,
                    color_purple(palette),
                ),
                (
                    self.tr("CACHED TOKENS", "TOKEN CACHE"),
                    &cached_txt,
                    None,
                    color_blue(palette),
                ),
                (
                    self.tr("OUTPUT TOKENS", "TOKEN KELUARAN"),
                    &out_txt,
                    None,
                    color_green(palette),
                ),
                (
                    self.tr("SUCCESS RATE", "TINGKAT SUKSES"),
                    &sr_txt,
                    None,
                    sr_color,
                ),
                (
                    self.tr("AVG LATENCY", "RATA LATENSI"),
                    &lat_txt,
                    None,
                    color_blue(palette),
                ),
                (
                    self.tr("EST. COST", "EST. BIAYA"),
                    &cost_txt,
                    Some(self.tr("Estimated, not billing", "Estimasi, bukan tagihan")),
                    color_amber(palette),
                ),
            ],
            palette,
        );

        ui.add_space(14.0);
        let active_requests = state.active_requests_snapshot();
        let conns = state.store.list_connections();
        let total_w = ui.available_width();
        let graph_w = (total_w * 0.65).max(320.0);
        let table_w = (total_w - graph_w - 14.0).max(220.0);
        let panel_h = if self.compact_grid { 305.0 } else { 365.0 };

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;

            egui::Frame::none()
                .fill(surface_topology(palette))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::same(10.0))
                .show(ui, |ui| {
                    ui.set_width((graph_w - 20.0).max(260.0));
                    let (rect, graph_resp) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), panel_h), Sense::drag());
                    if graph_resp.dragged() {
                        self.pan += graph_resp.drag_delta();
                        self.pan.x = self.pan.x.clamp(-180.0, 180.0);
                        self.pan.y = self.pan.y.clamp(-140.0, 140.0);
                    }
                    if graph_resp.hovered() {
                        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
                        if scroll_y.abs() > 0.5 {
                            self.zoom = (self.zoom + scroll_y * 0.0018).clamp(0.65, 1.5);
                        }
                    }
                    if let Some(clicked_prov) = draw_topology_graph(
                        ui,
                        rect,
                        &conns,
                        &history,
                        &active_requests,
                        self.topology_show_all,
                        logos,
                        self.zoom,
                        self.pan,
                        palette,
                    ) {
                        self.selected_provider = Some(clicked_prov);
                        self.section = RouterSection::Providers;
                    }

                    let toggle_rect = Rect::from_min_size(
                        Pos2::new(rect.right() - 108.0, rect.top() + 8.0),
                        Vec2::new(100.0, 22.0),
                    );
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(toggle_rect), |ui| {
                        let lbl = if self.topology_show_all {
                            self.tr("Show: All", "Tampil: Semua")
                        } else {
                            self.tr("Show: Top 16", "Tampil: Top 16")
                        };
                        if ui.small_button(lbl).clicked() {
                            self.topology_show_all = !self.topology_show_all;
                        }
                    });

                    let ctrl_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + 10.0, rect.bottom() - 82.0),
                        Vec2::new(26.0, 74.0),
                    );
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(ctrl_rect), |ui| {
                        egui::Frame::none()
                            .fill(surface_card(palette))
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .rounding(Rounding::same(5.0))
                            .inner_margin(egui::Margin::same(2.0))
                            .show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    if icon_button(
                                        ui,
                                        UiIcon::Plus,
                                        text_primary(palette),
                                        palette.list_hover,
                                        self.tr("Zoom in topology", "Perbesar topologi"),
                                    )
                                    .clicked()
                                    {
                                        self.zoom = (self.zoom + 0.12).min(1.5);
                                    }
                                    if icon_button(
                                        ui,
                                        UiIcon::Minus,
                                        text_primary(palette),
                                        palette.list_hover,
                                        self.tr("Zoom out topology", "Perkecil topologi"),
                                    )
                                    .clicked()
                                    {
                                        self.zoom = (self.zoom - 0.12).max(0.65);
                                    }
                                    if icon_button(
                                        ui,
                                        UiIcon::MaximizePane,
                                        text_primary(palette),
                                        palette.list_hover,
                                        self.tr("Reset zoom and pan", "Atur ulang zoom dan geser"),
                                    )
                                    .clicked()
                                    {
                                        self.zoom = 1.0;
                                        self.pan = Vec2::ZERO;
                                    }
                                });
                            });
                    });
                });

            egui::Frame::none()
                .fill(surface_card(palette))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width((table_w - 28.0).max(200.0));
                    ui.set_min_height(panel_h - 8.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(self.tr("RECENT REQUESTS", "PERMINTAAN TERBARU"))
                                .size(11.0)
                                .color(palette.muted)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button(self.tr("All Logs", "Semua Log"))
                                .clicked()
                            {
                                self.usage_sub_tab = UsageSubTab::RequestLogs;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(self.tr("Model", "Model"))
                                .size(11.0)
                                .color(palette.muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(self.tr("When", "Waktu"))
                                    .size(11.0)
                                    .color(palette.muted),
                            );
                            ui.add_space(18.0);
                            ui.label(
                                RichText::new(self.tr("In / Out", "Masuk / Keluar"))
                                    .size(11.0)
                                    .color(palette.muted),
                            );
                        });
                    });
                    ui.separator();

                    let max_age = self.usage_range.max_age_secs();
                    let filtered: Vec<(usize, &UsageEntry)> = history
                        .iter()
                        .enumerate()
                        .rev()
                        .filter(|(_, entry)| match max_age {
                            Some(age) => now_secs.saturating_sub(entry.timestamp) <= age,
                            None => true,
                        })
                        .take(50)
                        .collect();

                    ScrollArea::vertical()
                        .id_salt("recent_reqs_tbl")
                        .max_height((panel_h - 108.0).max(180.0))
                        .show(ui, |ui| {
                            if filtered.is_empty() {
                                ui.add_space(14.0);
                                ui.label(
                                    RichText::new(self.tr(
                                        "No API requests recorded in this range. Send a message in Chat or call /v1/chat/completions to populate live metrics.",
                                        "Belum ada permintaan API dalam rentang ini. Kirim pesan atau panggil /v1/chat/completions untuk melihat metrik langsung.",
                                    ))
                                    .size(11.5)
                                    .color(palette.muted),
                                );
                            } else {
                                let sep_col = if palette.dark {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 12)
                                } else {
                                    Color32::from_rgba_unmultiplied(0, 0, 0, 14)
                                };
                                for (orig_idx, entry) in &filtered {
                                    let is_sel = self.selected_request_idx == Some(*orig_idx);
                                    let row_resp = ui
                                        .horizontal(|ui| {
                                            let dot_col = if entry.status < 400 {
                                                color_green(palette)
                                            } else {
                                                color_red(palette)
                                            };
                                            let (dr, _) = ui.allocate_exact_size(
                                                Vec2::splat(8.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(dr.center(), 2.8, dot_col);
                                            let short_m = entry
                                                .model
                                                .rsplit('/')
                                                .next()
                                                .unwrap_or(&entry.model);
                                            if ui
                                                .selectable_label(
                                                    is_sel,
                                                    RichText::new(truncate_str(short_m, 22))
                                                        .size(11.5)
                                                        .color(text_primary(palette)),
                                                )
                                                .on_hover_text(format!(
                                                    "{}/{} | HTTP {} | {}ms",
                                                    entry.provider,
                                                    entry.model,
                                                    entry.status,
                                                    entry.duration_ms
                                                ))
                                                .clicked()
                                            {
                                                self.selected_request_idx =
                                                    if is_sel { None } else { Some(*orig_idx) };
                                            }

                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(relative_time(
                                                            now_secs,
                                                            entry.timestamp,
                                                        ))
                                                        .size(10.5)
                                                        .color(palette.muted),
                                                    );
                                                    ui.add_space(6.0);
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{}↓",
                                                            fmt_num(entry.completion_tokens)
                                                        ))
                                                        .size(11.0)
                                                        .color(color_green(palette)),
                                                    );
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{}↑",
                                                            fmt_num(entry.prompt_tokens)
                                                        ))
                                                        .size(11.0)
                                                        .color(color_purple(palette)),
                                                    );
                                                },
                                            );
                                        })
                                        .response;
                                    if row_resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    let sep_y = row_resp.rect.bottom() + 1.5;
                                    ui.painter().line_segment(
                                        [
                                            Pos2::new(row_resp.rect.left(), sep_y),
                                            Pos2::new(row_resp.rect.right(), sep_y),
                                        ],
                                        Stroke::new(1.0_f32, sep_col),
                                    );
                                    ui.add_space(3.0);
                                }
                            }
                        });

                    if let Some(sel_i) = self.selected_request_idx {
                        if let Some(entry) = history.get(sel_i) {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{} | {} | HTTP {} | {}ms | {} cached",
                                        entry.provider,
                                        entry.model,
                                        entry.status,
                                        entry.duration_ms,
                                        fmt_num(entry.cached_tokens)
                                    ))
                                    .size(10.5)
                                    .color(palette.accent_bright)
                                    .monospace(),
                                );
                                if ui
                                    .small_button(self.tr("Inspect 4-Stage", "Lihat 4-Tahap"))
                                    .clicked()
                                {
                                    self.detail_search = entry.model.clone();
                                    self.usage_sub_tab = UsageSubTab::RequestDetails;
                                }
                            });
                        }
                    }
                });
        });

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(self.tr("ANALYTICS & BREAKDOWN", "ANALITIK & RINCIAN"))
                    .size(11.5)
                    .color(palette.muted)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let cost_lbl = self.tr("Cost ($)", "Biaya ($)");
                let tok_lbl = self.tr("Tokens", "Token");
                ui.selectable_value(&mut self.chart_metric, ChartMetric::Cost, cost_lbl);
                ui.selectable_value(&mut self.chart_metric, ChartMetric::Tokens, tok_lbl);
                ui.label(
                    RichText::new(self.tr("Metric:", "Metrik:"))
                        .size(11.0)
                        .color(palette.muted),
                );
            });
        });
        ui.add_space(8.0);

        let chart_data = state.store.get_usage_chart(self.usage_range.chart_days());
        let mut time_series: Vec<(String, f64, u64, u64, f64)> = Vec::new();
        if let Some(arr) = chart_data["series"].as_array() {
            for pt in arr {
                let date = pt["date"].as_str().unwrap_or("").to_string();
                let reqs_d = pt["requests"].as_u64().unwrap_or(0);
                let toks_d = pt["totalTokens"].as_u64().unwrap_or(0);
                let cost_d = pt["cost"].as_f64().unwrap_or(0.0);
                let val = match self.chart_metric {
                    ChartMetric::Tokens => toks_d as f64,
                    ChartMetric::Cost => cost_d,
                };
                time_series.push((date, val, reqs_d, toks_d, cost_d));
            }
        }

        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(10.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.tr("Usage Over Time", "Penggunaan dari Waktu ke Waktu"))
                            .size(12.5)
                            .color(text_primary(palette))
                            .strong(),
                    );
                    ui.label(
                        RichText::new(format!(
                            "({}d · {})",
                            self.usage_range.chart_days(),
                            match self.chart_metric {
                                ChartMetric::Tokens => self.tr("Total Tokens", "Total Token"),
                                ChartMetric::Cost => self.tr("Estimated Cost", "Estimasi Biaya"),
                            }
                        ))
                        .size(11.0)
                        .color(palette.muted),
                    );
                });
                ui.add_space(6.0);
                draw_time_series_chart(
                    ui,
                    &time_series,
                    self.chart_metric,
                    if self.compact_grid { 135.0 } else { 170.0 },
                    palette,
                );
            });

        ui.add_space(12.0);
        let prov_breakdown = state
            .store
            .get_provider_usage_breakdown_for_period(since_ms);
        let mut prov_bars: Vec<(String, f64, String, u64)> = Vec::new();
        if let Some(arr) = prov_breakdown["providers"].as_array() {
            for item in arr {
                let pname = item["provider"].as_str().unwrap_or("unknown").to_string();
                let toks = item["totalTokens"].as_u64().unwrap_or(0);
                let pcost = item["cost"].as_f64().unwrap_or(0.0);
                let errs = item["errors"].as_u64().unwrap_or(0);
                let (val, label) = match self.chart_metric {
                    ChartMetric::Tokens => (toks as f64, fmt_num(toks)),
                    ChartMetric::Cost => (pcost, format!("${pcost:.3}")),
                };
                prov_bars.push((pname, val, label, errs));
            }
        }
        prov_bars.sort_by(|a, b| b.1.total_cmp(&a.1));
        prov_bars.truncate(8);

        let max_age = self.usage_range.max_age_secs();
        let mut model_agg: HashMap<String, (u64, u64, u64, u64, u64, f64)> = HashMap::new();
        let mut provider_agg: HashMap<String, (u64, u64, u64, u64, u64, f64)> = HashMap::new();
        let mut account_agg: HashMap<String, (u64, u64, u64, u64, u64, f64)> = HashMap::new();
        let mut apikey_agg: HashMap<String, (u64, u64, u64, u64, u64, f64)> = HashMap::new();
        let conn_labels: HashMap<String, String> = state
            .store
            .list_connections()
            .into_iter()
            .map(|c| {
                let lbl = c.display_label().to_string();
                (c.id, lbl)
            })
            .collect();
        for entry in &history {
            if let Some(age) = max_age {
                if now_secs.saturating_sub(entry.timestamp) > age {
                    continue;
                }
            }
            let (in_r, out_r, cache_r) = default_model_pricing(&entry.provider, &entry.model);
            let non_cached = entry.prompt_tokens.saturating_sub(entry.cached_tokens);
            let c = (non_cached as f64 / 1_000_000.0) * in_r
                + (entry.cached_tokens as f64 / 1_000_000.0) * cache_r
                + (entry.completion_tokens as f64 / 1_000_000.0) * out_r;
            let is_err = u64::from(entry.status >= 400);

            let m_e = model_agg
                .entry(entry.model.clone())
                .or_insert((0, 0, 0, 0, 0, 0.0));
            m_e.0 += 1;
            m_e.1 += is_err;
            m_e.2 += entry.prompt_tokens;
            m_e.3 += entry.cached_tokens;
            m_e.4 += entry.completion_tokens;
            m_e.5 += c;

            let p_e = provider_agg
                .entry(entry.provider.clone())
                .or_insert((0, 0, 0, 0, 0, 0.0));
            p_e.0 += 1;
            p_e.1 += is_err;
            p_e.2 += entry.prompt_tokens;
            p_e.3 += entry.cached_tokens;
            p_e.4 += entry.completion_tokens;
            p_e.5 += c;

            let acc_key = entry
                .connection_id
                .as_ref()
                .and_then(|cid| conn_labels.get(cid))
                .cloned()
                .unwrap_or_else(|| entry.provider.clone());
            let a_e = account_agg.entry(acc_key).or_insert((0, 0, 0, 0, 0, 0.0));
            a_e.0 += 1;
            a_e.1 += is_err;
            a_e.2 += entry.prompt_tokens;
            a_e.3 += entry.cached_tokens;
            a_e.4 += entry.completion_tokens;
            a_e.5 += c;

            let k_e = apikey_agg
                .entry("default".to_string())
                .or_insert((0, 0, 0, 0, 0, 0.0));
            k_e.0 += 1;
            k_e.1 += is_err;
            k_e.2 += entry.prompt_tokens;
            k_e.3 += entry.cached_tokens;
            k_e.4 += entry.completion_tokens;
            k_e.5 += c;
        }

        let mut model_bars: Vec<(String, f64, String, u64)> = model_agg
            .iter()
            .map(|(m, &(_, errs, inp_t, _, out_t, c))| {
                let tot = inp_t + out_t;
                let (val, lbl) = match self.chart_metric {
                    ChartMetric::Tokens => (tot as f64, fmt_num(tot)),
                    ChartMetric::Cost => (c, format!("${c:.3}")),
                };
                (m.clone(), val, lbl, errs)
            })
            .collect();
        model_bars.sort_by(|a, b| b.1.total_cmp(&a.1));
        model_bars.truncate(8);

        responsive_two_columns(ui, |col_idx, ui| {
            if col_idx == 0 {
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::same(14.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(self.tr("Provider Comparison", "Perbandingan Penyedia"))
                                .size(12.5)
                                .color(text_primary(palette))
                                .strong(),
                        );
                        ui.add_space(6.0);
                        draw_horizontal_bar_chart(
                            ui,
                            &prov_bars,
                            color_purple(palette),
                            self.tr(
                                "No provider usage data yet.",
                                "Belum ada data penggunaan penyedia.",
                            ),
                            palette,
                        );
                    });
            } else {
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::same(14.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(self.tr("Top Models", "Model Teratas"))
                                .size(12.5)
                                .color(text_primary(palette))
                                .strong(),
                        );
                        ui.add_space(6.0);
                        draw_horizontal_bar_chart(
                            ui,
                            &model_bars,
                            color_blue(palette),
                            self.tr(
                                "No model usage data in this period.",
                                "Belum ada data model di periode ini.",
                            ),
                            palette,
                        );
                    });
            }
        });

        ui.add_space(12.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(10.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.tr("USAGE BREAKDOWN TABLE", "TABEL RINCIAN PENGGUNAAN"))
                            .size(11.0)
                            .color(palette.muted)
                            .strong(),
                    );
                    ui.add_space(10.0);
                    let by_m_lbl = self.tr("By Model", "Per Model");
                    let by_p_lbl = self.tr("By Provider", "Per Penyedia");
                    let by_a_lbl = self.tr("By Account", "Per Akun");
                    let by_k_lbl = self.tr("By API Key", "Per Kunci API");
                    ui.selectable_value(
                        &mut self.breakdown_group,
                        BreakdownGroup::ByModel,
                        by_m_lbl,
                    );
                    ui.selectable_value(
                        &mut self.breakdown_group,
                        BreakdownGroup::ByProvider,
                        by_p_lbl,
                    );
                    ui.selectable_value(
                        &mut self.breakdown_group,
                        BreakdownGroup::ByAccount,
                        by_a_lbl,
                    );
                    ui.selectable_value(
                        &mut self.breakdown_group,
                        BreakdownGroup::ByApiKey,
                        by_k_lbl,
                    );
                });
                ui.add_space(8.0);

                let mut rows: Vec<(String, u64, u64, u64, u64, u64, f64)> =
                    match self.breakdown_group {
                        BreakdownGroup::ByModel => model_agg
                            .into_iter()
                            .map(|(k, (r, e, i, ca, o, c))| (k, r, e, i, ca, o, c))
                            .collect(),
                        BreakdownGroup::ByProvider => provider_agg
                            .into_iter()
                            .map(|(k, (r, e, i, ca, o, c))| (k, r, e, i, ca, o, c))
                            .collect(),
                        BreakdownGroup::ByAccount => account_agg
                            .into_iter()
                            .map(|(k, (r, e, i, ca, o, c))| (k, r, e, i, ca, o, c))
                            .collect(),
                        BreakdownGroup::ByApiKey => apikey_agg
                            .into_iter()
                            .map(|(k, (r, e, i, ca, o, c))| (k, r, e, i, ca, o, c))
                            .collect(),
                    };
                rows.sort_by(|a, b| match self.chart_metric {
                    ChartMetric::Tokens => (b.3 + b.5).cmp(&(a.3 + a.5)),
                    ChartMetric::Cost => b.6.total_cmp(&a.6),
                });

                if rows.is_empty() {
                    ui.label(
                        RichText::new(self.tr(
                            "No usage entries in the selected period.",
                            "Tidak ada entri penggunaan pada periode yang dipilih.",
                        ))
                        .size(12.0)
                        .color(palette.muted),
                    );
                } else {
                    egui::Grid::new("usage_breakdown_grid")
                        .striped(true)
                        .num_columns(8)
                        .spacing([14.0, 6.0])
                        .show(ui, |ui| {
                            for hdr in [
                                match self.breakdown_group {
                                    BreakdownGroup::ByModel => self.tr("Model", "Model"),
                                    BreakdownGroup::ByProvider => self.tr("Provider", "Penyedia"),
                                    BreakdownGroup::ByAccount => self.tr("Account", "Akun"),
                                    BreakdownGroup::ByApiKey => self.tr("API Key", "Kunci API"),
                                },
                                self.tr("Reqs", "Permintaan"),
                                self.tr("Errors", "Galat"),
                                self.tr("Input", "Masukan"),
                                self.tr("Cached", "Cache"),
                                self.tr("Output", "Keluaran"),
                                self.tr("Total Tokens", "Total Token"),
                                self.tr("Est. Cost", "Est. Biaya"),
                            ] {
                                ui.label(
                                    RichText::new(hdr).size(11.0).color(palette.muted).strong(),
                                );
                            }
                            ui.end_row();

                            for (name, req_c, err_c, in_t, ca_t, out_t, est_c) in
                                rows.iter().take(25)
                            {
                                ui.label(
                                    RichText::new(truncate_str(name, 36))
                                        .size(11.5)
                                        .color(text_primary(palette))
                                        .monospace(),
                                );
                                ui.label(
                                    RichText::new(fmt_num(*req_c))
                                        .size(11.5)
                                        .color(text_primary(palette)),
                                );
                                ui.label(RichText::new(fmt_num(*err_c)).size(11.5).color(
                                    if *err_c > 0 {
                                        color_red(palette)
                                    } else {
                                        palette.muted
                                    },
                                ));
                                ui.label(
                                    RichText::new(fmt_num(*in_t))
                                        .size(11.5)
                                        .color(color_purple(palette)),
                                );
                                ui.label(
                                    RichText::new(fmt_num(*ca_t))
                                        .size(11.5)
                                        .color(color_blue(palette)),
                                );
                                ui.label(
                                    RichText::new(fmt_num(*out_t))
                                        .size(11.5)
                                        .color(color_green(palette)),
                                );
                                ui.label(
                                    RichText::new(fmt_num(in_t + out_t))
                                        .size(11.5)
                                        .color(text_primary(palette))
                                        .strong(),
                                );
                                ui.label(
                                    RichText::new(format!("${est_c:.4}"))
                                        .size(11.5)
                                        .color(color_amber(palette))
                                        .strong(),
                                );
                                ui.end_row();
                            }
                        });
                }
            });
    }

    fn render_usage_request_details(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let hint_pf = self.tr(
            "Filter provider (e.g. openai)",
            "Filter penyedia (mis. openai)",
        );
        let hint_ds = self.tr(
            "Search model, provider, or ID...",
            "Cari model, penyedia, atau ID...",
        );
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.detail_provider_filter)
                    .hint_text(hint_pf)
                    .desired_width(160.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.detail_search)
                    .hint_text(hint_ds)
                    .desired_width(190.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.detail_start_date)
                    .hint_text("startDate (YYYY-MM-DD)")
                    .desired_width(135.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.detail_end_date)
                    .hint_text("endDate (YYYY-MM-DD)")
                    .desired_width(135.0),
            );
            if ui
                .button(self.tr("Clear Captured Details", "Bersihkan Detail"))
                .clicked()
            {
                state.store.clear_request_details();
                self.expanded_detail_id = None;
                self.detail_page = 1;
                self.status_msg = self
                    .tr(
                        "Cleared 4-stage request traces",
                        "Jejak permintaan 4-tahap dibersihkan",
                    )
                    .to_string();
            }
        });
        ui.add_space(10.0);

        let prov_arg = if self.detail_provider_filter.trim().is_empty() {
            None
        } else {
            Some(self.detail_provider_filter.trim())
        };
        let search_arg = if self.detail_search.trim().is_empty() {
            None
        } else {
            Some(self.detail_search.trim())
        };
        let mut raw_details: Vec<RequestDetailRecord> =
            state.store.list_request_details(prov_arg, search_arg, 200);
        raw_details.reverse();
        let (details, cur_page, total_pages) = paginate_request_details(
            raw_details,
            &self.detail_start_date,
            &self.detail_end_date,
            self.detail_page,
            20,
        );
        self.detail_page = cur_page;

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Page {cur_page} / {total_pages}"))
                    .size(11.0)
                    .color(palette.muted),
            );
            if ui
                .add_enabled(cur_page > 1, egui::Button::new("Prev").small())
                .clicked()
            {
                self.detail_page = cur_page.saturating_sub(1).max(1);
            }
            if ui
                .add_enabled(cur_page < total_pages, egui::Button::new("Next").small())
                .clicked()
            {
                self.detail_page = (cur_page + 1).min(total_pages);
            }
        });
        ui.add_space(6.0);

        if details.is_empty() {
            egui::Frame::none()
                .fill(surface_card(palette))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(16.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(self.tr(
                            "No 4-stage request traces recorded yet. Ensure 'Enable 4-Stage Request Observability' is active in Settings and send a request through /v1.",
                            "Belum ada jejak permintaan 4-tahap. Pastikan Observabilitas 4-Tahap aktif di Pengaturan lalu kirim permintaan lewat /v1.",
                        ))
                        .size(12.0)
                        .color(palette.muted),
                    );
                });
            return;
        }

        let now_secs = now_epoch_secs();
        for rec in &details {
            let expanded = self.expanded_detail_id.as_deref() == Some(rec.id.as_str());
            let ok = rec.status < 400;
            let status_col = if ok {
                color_green(palette)
            } else {
                color_red(palette)
            };
            egui::Frame::none()
                .fill(surface_card(palette))
                .stroke(Stroke::new(
                    1.0_f32,
                    if expanded {
                        palette.accent
                    } else {
                        palette.border
                    },
                ))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(10.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        status_pill(ui, &format!("HTTP {}", rec.status), status_col, palette);
                        ui.label(
                            RichText::new(&rec.provider)
                                .size(12.0)
                                .color(palette.accent_bright)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(&rec.model)
                                .size(12.0)
                                .color(text_primary(palette))
                                .monospace(),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{}ms | {}in {}cache {}out",
                                rec.latency_ms,
                                fmt_num(rec.prompt_tokens),
                                fmt_num(rec.cached_tokens),
                                fmt_num(rec.completion_tokens)
                            ))
                            .size(11.0)
                            .color(palette.muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button(if expanded {
                                    self.tr("Hide Stages", "Sembunyikan")
                                } else {
                                    self.tr("Inspect 4 Stages", "Lihat 4 Tahap")
                                })
                                .clicked()
                            {
                                self.expanded_detail_id =
                                    if expanded { None } else { Some(rec.id.clone()) };
                            }
                            ui.label(
                                RichText::new(relative_time(now_secs, rec.timestamp))
                                    .size(10.5)
                                    .color(palette.muted),
                            );
                        });
                    });

                    if expanded {
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(6.0);
                        let client_req_len = rec.client_request.to_string().len();
                        let prov_req_str = rec.provider_request.to_string();
                        let prov_req_len = prov_req_str.len();
                        let has_pxpipe = prov_req_str.contains("[pxpipe:");
                        let has_rtk = prov_req_str.contains("[rtk:");
                        if has_pxpipe || has_rtk || client_req_len > prov_req_len + 256 {
                            let saved_c = client_req_len.saturating_sub(prov_req_len);
                            let badge = if has_pxpipe {
                                format!(
                                    "PXPIPE/RTK Saved ~{} chars (~{} tok)",
                                    fmt_num(saved_c as u64),
                                    fmt_num(saved_c.div_ceil(4) as u64)
                                )
                            } else {
                                format!(
                                    "RTK Compressed -{} chars (~{} tok)",
                                    fmt_num(saved_c as u64),
                                    fmt_num(saved_c.div_ceil(4) as u64)
                                )
                            };
                            ui.horizontal(|ui| {
                                status_pill(ui, &badge, color_green(palette), palette);
                            });
                            ui.add_space(4.0);
                        }

                        if let Some(thinking_text) = extract_thinking_text(&rec.provider_response)
                            .or_else(|| extract_thinking_text(&rec.client_response))
                        {
                            egui::Frame::none()
                                .fill(Color32::from_rgba_unmultiplied(245, 158, 11, 22))
                                .stroke(Stroke::new(1.0_f32, color_amber(palette)))
                                .rounding(Rounding::same(6.0))
                                .inner_margin(egui::Margin::same(8.0))
                                .show(ui, |ui| {
                                    egui::CollapsingHeader::new(
                                        RichText::new(
                                            self.tr("Thinking Process", "Proses Berpikir"),
                                        )
                                        .size(11.5)
                                        .color(color_amber(palette))
                                        .strong(),
                                    )
                                    .id_salt(("thinking_blk", &rec.id))
                                    .default_open(false)
                                    .show(ui, |ui| {
                                        let mut ro_t = thinking_text.clone();
                                        ui.add(
                                            egui::TextEdit::multiline(&mut ro_t)
                                                .code_editor()
                                                .desired_rows(5)
                                                .desired_width(f32::INFINITY)
                                                .interactive(false),
                                        );
                                    });
                                });
                            ui.add_space(6.0);
                        }
                        let stages: [(&str, &Value); 4] = [
                            (
                                self.tr("1. Client Request", "1. Permintaan Klien"),
                                &rec.client_request,
                            ),
                            (
                                self.tr("2. Provider Request", "2. Permintaan Penyedia"),
                                &rec.provider_request,
                            ),
                            (
                                self.tr("3. Provider Response", "3. Respons Penyedia"),
                                &rec.provider_response,
                            ),
                            (
                                self.tr("4. Client Response", "4. Respons Klien"),
                                &rec.client_response,
                            ),
                        ];

                        responsive_two_columns(ui, |idx, col_ui| {
                            render_stage_json_box(
                                col_ui,
                                &rec.id,
                                idx,
                                stages[idx].0,
                                stages[idx].1,
                                palette,
                                events,
                                &mut self.status_msg,
                            );
                        });
                        ui.add_space(8.0);
                        responsive_two_columns(ui, |col_idx, col_ui| {
                            let idx = col_idx + 2;
                            render_stage_json_box(
                                col_ui,
                                &rec.id,
                                idx,
                                stages[idx].0,
                                stages[idx].1,
                                palette,
                                events,
                                &mut self.status_msg,
                            );
                        });
                    }
                });
            ui.add_space(6.0);
        }
    }

    fn render_usage_request_logs(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let hint_req = self.tr(
            "Search provider, model, or HTTP code...",
            "Cari penyedia, model, atau kode HTTP...",
        );
        let lbl_all = self.tr("All", "Semua");
        let lbl_err = self.tr("Errors (4xx/5xx)", "Galat (4xx/5xx)");
        let now_secs = now_epoch_secs();
        let max_age = self.usage_range.max_age_secs();
        let history = state.store.get_usage_history(500);
        let mut trigger_export_json = false;
        let mut trigger_export_csv = false;

        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.req_log_search)
                    .hint_text(hint_req)
                    .desired_width(240.0),
            );
            ui.selectable_value(&mut self.req_log_status_filter, 0, lbl_all);
            ui.selectable_value(&mut self.req_log_status_filter, 1, "2xx OK");
            ui.selectable_value(&mut self.req_log_status_filter, 2, lbl_err);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.usage_confirm_clear_logs {
                    if ui
                        .small_button(
                            RichText::new(self.tr("Confirm Clear", "Konfirmasi Hapus"))
                                .color(color_red(palette)),
                        )
                        .clicked()
                    {
                        state.store.clear_usage_history();
                        self.usage_confirm_clear_logs = false;
                        self.notify(ToastLevel::Warning, "Cleared usage request logs");
                    }
                    if ui.small_button(self.tr("Cancel", "Batal")).clicked() {
                        self.usage_confirm_clear_logs = false;
                    }
                } else if ui
                    .small_button(self.tr("Clear Logs", "Hapus Log"))
                    .clicked()
                {
                    self.usage_confirm_clear_logs = true;
                }
                if ui
                    .small_button(self.tr("Export CSV", "Ekspor CSV"))
                    .clicked()
                {
                    trigger_export_csv = true;
                }
                if ui
                    .small_button(self.tr("Export JSON", "Ekspor JSON"))
                    .clicked()
                {
                    trigger_export_json = true;
                }
            });
        });
        ui.add_space(8.0);

        let q = self.req_log_search.trim().to_ascii_lowercase();
        let filtered: Vec<&UsageEntry> = history
            .iter()
            .rev()
            .filter(|e| match max_age {
                Some(age) => now_secs.saturating_sub(e.timestamp) <= age,
                None => true,
            })
            .filter(|e| match self.req_log_status_filter {
                1 => e.status < 400,
                2 => e.status >= 400,
                _ => true,
            })
            .filter(|e| {
                q.is_empty()
                    || e.provider.to_ascii_lowercase().contains(&q)
                    || e.model.to_ascii_lowercase().contains(&q)
                    || e.status.to_string().contains(&q)
            })
            .collect();

        if trigger_export_json {
            let text = serde_json::to_string_pretty(&filtered).unwrap_or_default();
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("dardcor-request-logs.json")
                .add_filter("JSON", &["json"])
                .save_file()
            {
                match std::fs::write(&path, &text) {
                    Ok(()) => self.notify(
                        ToastLevel::Success,
                        format!("Saved JSON logs to {}", path.display()),
                    ),
                    Err(e) => self.notify(ToastLevel::Error, format!("Save failed: {e}")),
                }
            } else {
                events.push(RouterUiEvent::CopyText(text));
                self.notify(ToastLevel::Info, "Copied request logs JSON to clipboard");
            }
        }
        if trigger_export_csv {
            let mut csv = String::from("timestamp,provider,model,status,duration_ms,prompt_tokens,cached_tokens,completion_tokens\n");
            for e in &filtered {
                csv.push_str(&format!(
                    "{},{},{},{},{},{},{},{}\n",
                    e.timestamp,
                    e.provider.replace(',', "_"),
                    e.model.replace(',', "_"),
                    e.status,
                    e.duration_ms,
                    e.prompt_tokens,
                    e.cached_tokens,
                    e.completion_tokens
                ));
            }
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("dardcor-request-logs.csv")
                .add_filter("CSV", &["csv"])
                .save_file()
            {
                match std::fs::write(&path, &csv) {
                    Ok(()) => self.notify(
                        ToastLevel::Success,
                        format!("Saved CSV logs to {}", path.display()),
                    ),
                    Err(e) => self.notify(ToastLevel::Error, format!("Save failed: {e}")),
                }
            } else {
                events.push(RouterUiEvent::CopyText(csv));
                self.notify(ToastLevel::Info, "Copied request logs CSV to clipboard");
            }
        }

        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                if filtered.is_empty() {
                    ui.label(
                        RichText::new(self.tr(
                            "No request logs matching the active filter.",
                            "Tidak ada log permintaan yang cocok dengan filter.",
                        ))
                        .size(12.0)
                        .color(palette.muted),
                    );
                } else {
                    ScrollArea::vertical()
                        .id_salt("req_logs_table_scroll")
                        .max_height(460.0)
                        .show(ui, |ui| {
                            egui::Grid::new("req_logs_grid")
                                .striped(true)
                                .num_columns(8)
                                .spacing([12.0, 5.0])
                                .show(ui, |ui| {
                                    for hdr in [
                                        self.tr("Time", "Waktu"),
                                        self.tr("Provider", "Penyedia"),
                                        self.tr("Model", "Model"),
                                        self.tr("Status", "Status"),
                                        self.tr("Latency", "Latensi"),
                                        self.tr("Input", "Masukan"),
                                        self.tr("Cached", "Cache"),
                                        self.tr("Output", "Keluaran"),
                                    ] {
                                        ui.label(
                                            RichText::new(hdr)
                                                .size(11.0)
                                                .color(palette.muted)
                                                .strong(),
                                        );
                                    }
                                    ui.end_row();

                                    for entry in filtered.iter().take(200) {
                                        let st_col = if entry.status < 400 {
                                            color_green(palette)
                                        } else {
                                            color_red(palette)
                                        };
                                        ui.label(
                                            RichText::new(format_clock_or_rel(
                                                now_secs,
                                                entry.timestamp,
                                            ))
                                            .size(11.0)
                                            .color(palette.muted)
                                            .monospace(),
                                        );
                                        ui.label(
                                            RichText::new(&entry.provider)
                                                .size(11.5)
                                                .color(palette.accent_bright),
                                        );
                                        ui.label(
                                            RichText::new(truncate_str(&entry.model, 34))
                                                .size(11.5)
                                                .color(text_primary(palette))
                                                .monospace(),
                                        );
                                        status_pill(ui, &entry.status.to_string(), st_col, palette);
                                        ui.label(
                                            RichText::new(format!("{}ms", entry.duration_ms))
                                                .size(11.0)
                                                .color(palette.muted)
                                                .monospace(),
                                        );
                                        ui.label(
                                            RichText::new(fmt_num(entry.prompt_tokens))
                                                .size(11.0)
                                                .color(color_purple(palette)),
                                        );
                                        ui.label(
                                            RichText::new(fmt_num(entry.cached_tokens))
                                                .size(11.0)
                                                .color(color_blue(palette)),
                                        );
                                        ui.label(
                                            RichText::new(fmt_num(entry.completion_tokens))
                                                .size(11.0)
                                                .color(color_green(palette)),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
                }
            });
    }

    fn render_endpoint(
        &mut self,
        ui: &mut egui::Ui,
        state: &Arc<AppState>,
        port: u16,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let base_url = format!("http://127.0.0.1:{port}/v1");
        let responses_url = format!("http://127.0.0.1:{port}/v1/responses");
        let anthropic_url = format!("http://127.0.0.1:{port}/v1/messages");
        let gemini_url = format!("http://127.0.0.1:{port}/v1beta/models");

        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr("LOCAL API GATEWAY", "GATEWAY API LOKAL"))
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(6.0);
                for (lbl, url) in [
                    (
                        self.tr("OpenAI Compatible Base URL", "URL Dasar Kompatibel OpenAI"),
                        base_url.as_str(),
                    ),
                    (
                        self.tr("OpenAI Responses Endpoint", "Endpoint OpenAI Responses"),
                        responses_url.as_str(),
                    ),
                    (
                        self.tr("Anthropic Messages Endpoint", "Endpoint Anthropic Messages"),
                        anthropic_url.as_str(),
                    ),
                    (
                        self.tr("Gemini Native Endpoint", "Endpoint Gemini Native"),
                        gemini_url.as_str(),
                    ),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(lbl).size(12.0).color(palette.muted));
                        ui.label(
                            RichText::new(url)
                                .monospace()
                                .size(12.0)
                                .color(palette.accent_bright),
                        );
                        if ui.small_button(self.tr("Copy", "Salin")).clicked() {
                            events.push(RouterUiEvent::CopyText(url.to_string()));
                            self.status_msg = format!("Copied {url}");
                        }
                    });
                    ui.add_space(4.0);
                }

                ui.add_space(6.0);
                let pinging = self.active_tasks.contains("ping");
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !pinging,
                            egui::Button::new(self.tr("Ping Local Gateway", "Ping Gateway Lokal")),
                        )
                        .clicked()
                    {
                        self.spawn_ping(ui.ctx().clone(), port);
                    }
                    if pinging {
                        ui.add(egui::Spinner::new().size(14.0).color(palette.accent_bright));
                        ui.label(
                            RichText::new(self.tr("Pinging...", "Memeriksa..."))
                                .size(11.5)
                                .color(palette.muted),
                        );
                    } else if !self.ping_result.is_empty() {
                        let ok = self.ping_result.contains("OK");
                        ui.label(
                            RichText::new(&self.ping_result)
                                .monospace()
                                .size(11.5)
                                .color(if ok {
                                    color_green(palette)
                                } else {
                                    color_red(palette)
                                }),
                        );
                    }
                });

                ui.add_space(6.0);
                let mut settings = state.store.get_settings();
                if ui
                    .checkbox(
                        &mut settings.require_api_key,
                        self.tr(
                            "Require API Key authentication for external /v1 requests",
                            "Wajibkan autentikasi Kunci API untuk permintaan /v1 eksternal",
                        ),
                    )
                    .changed()
                {
                    state
                        .store
                        .update_settings(json!({ "requireApiKey": settings.require_api_key }));
                }

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("QUICKSTART:", "MULAI CEPAT:"))
                            .size(10.5)
                            .color(palette.muted)
                            .strong(),
                    );
                    ui.selectable_value(&mut self.snippet_lang, 0, "cURL");
                    ui.selectable_value(&mut self.snippet_lang, 1, "Python");
                    ui.selectable_value(&mut self.snippet_lang, 2, "JavaScript");
                    ui.selectable_value(&mut self.snippet_lang, 3, "OpenAI SDK");
                    ui.selectable_value(&mut self.snippet_lang, 4, "Claude Code");
                    ui.selectable_value(&mut self.snippet_lang, 5, "Codex");
                    ui.selectable_value(&mut self.snippet_lang, 6, "OpenCode");
                    ui.selectable_value(&mut self.snippet_lang, 7, "Cursor");
                });
                let sample_key = state
                    .store
                    .list_api_keys()
                    .into_iter()
                    .find(|k| k.is_active)
                    .map(|k| k.key)
                    .unwrap_or_else(|| "sk-dc-local".to_string());
                let sample_model = settings
                    .default_model
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("openai/gpt-4o");
                let snippet = match self.snippet_lang {
                    1 => format!(
                        "import requests\nresp = requests.post(\n    \"{base_url}/chat/completions\",\n    headers={{\"Authorization\": \"Bearer {sample_key}\"}},\n    json={{\"model\": \"{sample_model}\", \"messages\": [{{\"role\": \"user\", \"content\": \"Hello\"}}]}}\n)\nprint(resp.json())"
                    ),
                    2 => format!(
                        "const res = await fetch(\"{base_url}/chat/completions\", {{\n  method: \"POST\",\n  headers: {{ \"Content-Type\": \"application/json\", \"Authorization\": \"Bearer {sample_key}\" }},\n  body: JSON.stringify({{ model: \"{sample_model}\", messages: [{{ role: \"user\", content: \"Hello\" }}] }})\n}});\nconsole.log(await res.json());"
                    ),
                    3 => format!(
                        "from openai import OpenAI\nclient = OpenAI(base_url=\"{base_url}\", api_key=\"{sample_key}\")\nresp = client.chat.completions.create(\n    model=\"{sample_model}\",\n    messages=[{{\"role\": \"user\", \"content\": \"Hello\"}}]\n)\nprint(resp.choices[0].message.content)"
                    ),
                    4 => format!(
                        "export ANTHROPIC_BASE_URL=\"http://127.0.0.1:{port}\"\nexport ANTHROPIC_AUTH_TOKEN=\"{sample_key}\"\nexport ANTHROPIC_MODEL=\"claude/claude-sonnet-4-6\"\nclaude"
                    ),
                    5 => format!(
                        "export OPENAI_BASE_URL=\"{base_url}\"\nexport OPENAI_API_KEY=\"{sample_key}\"\ncodex --model \"codex/gpt-5.3-codex\""
                    ),
                    6 => format!(
                        "export OPENAI_BASE_URL=\"{base_url}\"\nexport OPENAI_API_KEY=\"{sample_key}\"\nopencode"
                    ),
                    7 => format!(
                        "Cursor Settings -> Models -> OpenAI API Key:\n  Override OpenAI Base URL: {base_url}\n  API Key: {sample_key}\n  Custom Model: {sample_model}"
                    ),
                    _ => format!(
                        "curl {base_url}/chat/completions \\\n  -H \"Content-Type: application/json\" \\\n  -H \"Authorization: Bearer {sample_key}\" \\\n  -d '{{\"model\":\"{sample_model}\",\"messages\":[{{\"role\":\"user\",\"content\":\"Hello\"}}]}}'"
                    ),
                };
                egui::Frame::none()
                    .fill(surface_code(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(5.0))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.label(
                                RichText::new(&snippet)
                                    .monospace()
                                    .size(10.8)
                                    .color(text_primary(palette)),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                if ui.small_button(self.tr("Copy", "Salin")).clicked() {
                                    events.push(RouterUiEvent::CopyText(snippet.clone()));
                                    self.status_msg = self
                                        .tr("Copied quickstart snippet", "Cuplikan disalin")
                                        .to_string();
                                }
                            });
                        });
                    });
            });

        ui.add_space(12.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr("ROUTER API KEYS & ACCESS CONTROL", "KUNCI API ROUTER & KONTROL AKSES"))
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(6.0);
                let key_hint = self.tr(
                    "Key label (e.g. local-agent)",
                    "Label kunci (mis. local-agent)",
                );
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_key_name)
                            .hint_text(key_hint)
                            .desired_width(220.0),
                    );
                    if ui
                        .button(self.tr("Generate API Key", "Buat Kunci API"))
                        .clicked()
                    {
                        let name = if self.new_key_name.trim().is_empty() {
                            "dardcor-key"
                        } else {
                            self.new_key_name.trim()
                        };
                        let rec = state.store.create_api_key(name);
                        events.push(RouterUiEvent::CopyText(rec.key.clone()));
                        self.status_msg = format!("Generated and copied key: {}", rec.key);
                        self.new_key_name.clear();
                    }
                });
                ui.add_space(8.0);
                let keys = state.store.list_api_keys();
                let combos = state.store.list_combos();
                let conns = state.store.list_connections();
                if keys.is_empty() {
                    ui.label(
                        RichText::new(self.tr(
                            "No API keys created yet. Local requests work without a key unless authentication is enabled above.",
                            "Belum ada kunci API. Permintaan lokal berjalan tanpa kunci kecuali autentikasi diaktifkan.",
                        ))
                        .size(12.0)
                        .color(palette.muted),
                    );
                }
                for key in keys {
                    let is_editing = self.editing_key_access_id.as_deref() == Some(key.id.as_str());
                    let is_revealed = self.revealed_key_ids.contains(&key.id);
                    let confirming_del =
                        self.confirm_delete_key_id.as_deref() == Some(key.id.as_str());
                    let display_key = if is_revealed {
                        key.key.clone()
                    } else {
                        mask_api_key(&key.key)
                    };
                    ui.horizontal_wrapped(|ui| {
                        let st_col = if key.is_active {
                            color_green(palette)
                        } else {
                            palette.muted
                        };
                        status_pill(
                            ui,
                            if key.is_active {
                                self.tr("Active", "Aktif")
                            } else {
                                self.tr("Disabled", "Nonaktif")
                            },
                            st_col,
                            palette,
                        );
                        ui.label(RichText::new(&key.name).color(text_primary(palette)).strong());
                        ui.label(
                            RichText::new(&display_key)
                                .monospace()
                                .size(11.0)
                                .color(palette.muted),
                        );
                        if let Some(ref ts_str) = key.created_at {
                            let label_ts = ts_str
                                .parse::<u64>()
                                .map(|s| relative_time(now_epoch_secs(), s))
                                .unwrap_or_else(|_| truncate_str(ts_str, 16));
                            ui.label(
                                RichText::new(format!("({label_ts})"))
                                    .size(10.0)
                                    .color(palette.muted),
                            );
                        }
                        if key.restrict_access {
                            status_pill(
                                ui,
                                &format!("Restricted ({})", key.allowed_models.len()),
                                color_amber(palette),
                                palette,
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if confirming_del {
                                if ui
                                    .small_button(
                                        RichText::new(self.tr("Confirm", "Konfirmasi"))
                                            .color(color_red(palette)),
                                    )
                                    .clicked()
                                {
                                    if is_editing {
                                        self.editing_key_access_id = None;
                                    }
                                    self.confirm_delete_key_id = None;
                                    self.revealed_key_ids.remove(&key.id);
                                    state.store.delete_api_key(&key.id);
                                    self.notify(ToastLevel::Warning, format!("Deleted key {}", key.name));
                                }
                                if ui.small_button(self.tr("Cancel", "Batal")).clicked() {
                                    self.confirm_delete_key_id = None;
                                }
                            } else if ui.small_button(self.tr("Delete", "Hapus")).clicked() {
                                self.confirm_delete_key_id = Some(key.id.clone());
                            }
                            let toggle_lbl = if key.is_active {
                                self.tr("Disable", "Nonaktifkan")
                            } else {
                                self.tr("Enable", "Aktifkan")
                            };
                            if ui.small_button(toggle_lbl).clicked() {
                                state.store.toggle_api_key(&key.id);
                            }
                            if ui
                                .small_button(if is_editing {
                                    self.tr("Close Access", "Tutup Akses")
                                } else {
                                    self.tr("Access Rules", "Aturan Akses")
                                })
                                .clicked()
                            {
                                if is_editing {
                                    self.editing_key_access_id = None;
                                } else {
                                    self.editing_key_access_id = Some(key.id.clone());
                                    self.key_access_restrict = key.restrict_access;
                                    self.key_access_models_buf = key.allowed_models.join(", ");
                                }
                            }
                            if ui
                                .small_button(if is_revealed {
                                    self.tr("Hide", "Sembunyikan")
                                } else {
                                    self.tr("Reveal", "Lihat")
                                })
                                .clicked()
                            {
                                if is_revealed {
                                    self.revealed_key_ids.remove(&key.id);
                                } else {
                                    self.revealed_key_ids.insert(key.id.clone());
                                }
                            }
                            if ui.small_button(self.tr("Copy", "Salin")).clicked() {
                                events.push(RouterUiEvent::CopyText(key.key.clone()));
                                self.notify(ToastLevel::Success, "Copied API key");
                            }
                        });
                    });

                    if is_editing {
                        egui::Frame::none()
                            .fill(surface_code(palette))
                            .stroke(Stroke::new(1.0_f32, palette.accent))
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::same(10.0))
                            .show(ui, |ui| {
                                let restrict_lbl = self.tr(
                                    "Restrict this key to allowed models and combos only",
                                    "Batasi kunci ini hanya untuk model dan combo yang diizinkan",
                                );
                                ui.checkbox(&mut self.key_access_restrict, restrict_lbl);
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(self.tr("Allowed Patterns:", "Pola Diizinkan:"))
                                            .size(11.5)
                                            .color(palette.muted),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.key_access_models_buf)
                                            .hint_text("openai/*, anthropic/claude-sonnet-4, my-combo")
                                            .desired_width(360.0),
                                    );
                                });
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(self.tr("Quick Add:", "Tambah Cepat:"))
                                            .size(10.5)
                                            .color(palette.muted),
                                    );
                                    let mut quick_items: Vec<String> =
                                        combos.iter().map(|c| c.name.clone()).collect();
                                    for c in &conns {
                                        let pat = format!("{}/*", c.provider);
                                        if !quick_items.contains(&pat) {
                                            quick_items.push(pat);
                                        }
                                    }
                                    for pat in quick_items.iter().take(12) {
                                        if ui.small_button(format!("+ {pat}")).clicked() {
                                            append_csv_unique(&mut self.key_access_models_buf, pat);
                                        }
                                    }
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .button(self.tr("Save Access Rules", "Simpan Aturan Akses"))
                                        .clicked()
                                    {
                                        let allowed: Vec<String> = self
                                            .key_access_models_buf
                                            .split(',')
                                            .map(|s| s.trim().to_string())
                                            .filter(|s| !s.is_empty())
                                            .collect();
                                        state.store.update_api_key_access(
                                            &key.id,
                                            self.key_access_restrict,
                                            allowed,
                                        );
                                        self.status_msg = format!(
                                            "Updated access restrictions for {}",
                                            key.name
                                        );
                                        self.editing_key_access_id = None;
                                    }
                                    if ui.small_button(self.tr("Cancel", "Batal")).clicked() {
                                        self.editing_key_access_id = None;
                                    }
                                });
                            });
                    }
                    ui.separator();
                }
            });

        ui.add_space(12.0);
        let t_status = state.tunnel.get_status();
        let tunnel_busy = self.active_tasks.contains("tunnel");
        let ts_busy = self.active_tasks.contains("tailscale");

        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.tr(
                            "CLOUDFLARE TUNNEL & TAILSCALE FUNNEL",
                            "TUNNEL CLOUDFLARE & TAILSCALE FUNNEL",
                        ))
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                    );
                    if t_status.active {
                        let t_label = match t_status.tunnel_type {
                            Some(TunnelType::Cloudflare) => "Cloudflare Active",
                            Some(TunnelType::Tailscale) => "Tailscale Active",
                            None => "Active",
                        };
                        status_pill(ui, t_label, color_green(palette), palette);
                    } else {
                        status_pill(ui, self.tr("Inactive", "Tidak Aktif"), palette.muted, palette);
                    }
                });
                ui.add_space(6.0);

                let mut tun_settings = state.store.get_settings();
                if !tun_settings.require_api_key || !tun_settings.require_login {
                    egui::Frame::none()
                        .fill(Color32::from_rgba_unmultiplied(245, 158, 11, 24))
                        .stroke(Stroke::new(1.0_f32, color_amber(palette)))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(self.tr(
                                    "Security Warning: Enable both 'Require API Key' and 'Dashboard Login Password' in Settings before exposing this router through a public tunnel.",
                                    "Peringatan Keamanan: Aktifkan 'Wajibkan Kunci API' dan 'Kata Sandi Login Dasbor' sebelum membuka tunnel publik.",
                                ))
                                .size(11.2)
                                .color(color_amber(palette)),
                            );
                        });
                    ui.add_space(6.0);
                }
                if ui
                    .checkbox(
                        &mut tun_settings.tunnel_dashboard_access,
                        self.tr(
                            "Allow dashboard access via tunnel",
                            "Izinkan akses dasbor melalui tunnel",
                        ),
                    )
                    .changed()
                {
                    state.store.update_settings(json!({
                        "tunnelDashboardAccess": tun_settings.tunnel_dashboard_access
                    }));
                }
                ui.add_space(4.0);

                if t_status.active {
                    ui.horizontal(|ui| {
                        let url_display = t_status
                            .public_url
                            .as_deref()
                            .unwrap_or("Connecting to edge...");
                        ui.label(
                            RichText::new(self.tr("Public URL:", "URL Publik:"))
                                .size(12.0)
                                .color(palette.muted),
                        );
                        ui.label(
                            RichText::new(url_display)
                                .monospace()
                                .size(12.5)
                                .color(palette.accent_bright),
                        );
                        if let Some(ref pu) = t_status.public_url {
                            if ui.small_button(self.tr("Copy URL", "Salin URL")).clicked() {
                                events.push(RouterUiEvent::CopyText(pu.clone()));
                                self.status_msg = format!("Copied {pu}");
                            }
                        }
                        if let Some(pid) = t_status.pid {
                            ui.label(
                                RichText::new(format!("PID {pid}"))
                                    .size(11.0)
                                    .color(palette.muted),
                            );
                        }
                    });
                    ui.add_space(6.0);
                }

                let cf_hint = self.tr(
                    "Optional Cloudflare named tunnel token (blank = quick trycloudflare.com)",
                    "Token tunnel Cloudflare opsional (kosong = trycloudflare.com cepat)",
                );
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.tunnel_cf_token)
                            .hint_text(cf_hint)
                            .password(true)
                            .desired_width(340.0),
                    );
                    if !t_status.active {
                        if ui
                            .add_enabled(
                                !tunnel_busy,
                                egui::Button::new(self.tr(
                                    "Start Cloudflare Tunnel",
                                    "Mulai Tunnel Cloudflare",
                                )),
                            )
                            .clicked()
                        {
                            let tok = self.tunnel_cf_token.trim().to_string();
                            self.spawn_tunnel_start(
                                ui.ctx().clone(),
                                port,
                                "cloudflare",
                                if tok.is_empty() { None } else { Some(tok) },
                            );
                        }
                        if ui
                            .add_enabled(
                                !tunnel_busy,
                                egui::Button::new(self.tr(
                                    "Start Tailscale Serve",
                                    "Mulai Tailscale Serve",
                                )),
                            )
                            .clicked()
                        {
                            self.spawn_tunnel_start(ui.ctx().clone(), port, "tailscale", None);
                        }
                    } else if ui
                        .add_enabled(
                            !tunnel_busy,
                            egui::Button::new(self.tr("Stop Tunnel", "Hentikan Tunnel")),
                        )
                        .clicked()
                    {
                        self.spawn_tunnel_stop(ui.ctx().clone(), Arc::clone(state), port);
                    }
                    if ui
                        .add_enabled(
                            !ts_busy,
                            egui::Button::new(self.tr(
                                "Check Tailscale Status",
                                "Periksa Status Tailscale",
                            )),
                        )
                        .clicked()
                    {
                        self.spawn_tailscale_check(ui.ctx().clone());
                    }
                    if tunnel_busy || ts_busy {
                        ui.add(egui::Spinner::new().size(14.0).color(palette.accent_bright));
                    }
                });

                if let Some(ref ts) = self.tailscale_report {
                    ui.add_space(8.0);
                    let installed = ts["installed"].as_bool().unwrap_or(false);
                    let logged_in = ts["loggedIn"].as_bool().unwrap_or(false);
                    let backend = ts["backendState"].as_str().unwrap_or("unknown");
                    let dns = ts["dnsName"].as_str().unwrap_or("none");
                    let host = ts["hostname"].as_str().unwrap_or("unknown");
                    ui.horizontal_wrapped(|ui| {
                        status_pill(
                            ui,
                            if installed {
                                "Tailscale Installed"
                            } else {
                                "Tailscale Not Installed"
                            },
                            if installed {
                                color_green(palette)
                            } else {
                                palette.muted
                            },
                            palette,
                        );
                        status_pill(
                            ui,
                            if logged_in { "Logged In" } else { backend },
                            if logged_in {
                                color_green(palette)
                            } else {
                                color_amber(palette)
                            },
                            palette,
                        );
                        ui.label(
                            RichText::new(format!("Host: {host} | DNS: {dns}"))
                                .size(11.5)
                                .color(palette.muted)
                                .monospace(),
                        );
                    });
                }
            });
    }

    fn render_providers(
        &mut self,
        ui: &mut egui::Ui,
        state: &Arc<AppState>,
        port: u16,
        logos: Option<&LogoTextures>,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let conns = state.store.list_connections();
        let pools = state.store.list_proxy_pools();
        let mut counts: HashMap<String, (usize, usize, bool)> = HashMap::new();
        let now_secs = now_epoch_secs();
        for c in &conns {
            let entry = counts
                .entry(c.provider.to_lowercase())
                .or_insert((0, 0, false));
            entry.0 += 1;
            if c.is_active {
                entry.1 += 1;
            }
            if c.last_error.is_some() || c.rate_limited_until.is_some_and(|until| until > now_secs)
            {
                entry.2 = true;
            }
        }

        let importing = self.active_tasks.contains("auto_import");
        let batch_testing = self.active_tasks.contains("batch_test");

        let search_hint = format!(
            "{} {}...",
            self.tr("Search providers across", "Cari di antara"),
            state.registry.len()
        );
        let locale_id = self.locale_id;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.provider_search)
                    .hint_text(search_hint)
                    .desired_width(230.0),
            );
            for (flt, en, id) in [
                (ProviderFilter::All, "All", "Semua"),
                (ProviderFilter::Configured, "Configured", "Terkonfigurasi"),
                (ProviderFilter::OAuth, "OAuth", "OAuth"),
                (ProviderFilter::ApiKey, "API Key", "Kunci API"),
                (ProviderFilter::WebCookie, "Web Cookie", "Cookie Web"),
                (ProviderFilter::Free, "Free", "Gratis"),
                (
                    ProviderFilter::OpenAiCompatible,
                    "OpenAI Compatible",
                    "Kompatibel OpenAI",
                ),
                (
                    ProviderFilter::AnthropicCompatible,
                    "Anthropic Compatible",
                    "Kompatibel Anthropic",
                ),
                (ProviderFilter::LocalOllama, "Local/Ollama", "Lokal/Ollama"),
            ] {
                ui.selectable_value(&mut self.provider_filter, flt, if locale_id { id } else { en });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !batch_testing,
                        egui::Button::new(self.tr("Batch Test All", "Uji Semua")),
                    )
                    .clicked()
                {
                    self.spawn_batch_test(ui.ctx().clone(), port);
                }
                if ui
                    .add_enabled(
                        !importing,
                        egui::Button::new(self.tr(
                            "Auto-Import Local Creds",
                            "Impor Kredensial Lokal",
                        )),
                    )
                    .on_hover_text(self.tr(
                        "Scan local Codex, Claude, GitHub, AWS/Kiro, Gemini CLI, and OpenCode tokens",
                        "Pindai token lokal Codex, Claude, GitHub, AWS/Kiro, Gemini CLI, dan OpenCode",
                    ))
                    .clicked()
                {
                    self.spawn_auto_import(ui.ctx().clone(), Arc::clone(state));
                }
                if ui
                    .selectable_label(
                        self.quick_import_open,
                        self.tr("Quick Token / PAT Import", "Impor Token / PAT Cepat"),
                    )
                    .clicked()
                {
                    self.quick_import_open = !self.quick_import_open;
                }
                if ui
                    .selectable_label(
                        self.compatible_nodes_open,
                        self.tr("Compatible Nodes", "Node Kompatibel"),
                    )
                    .clicked()
                {
                    self.compatible_nodes_open = !self.compatible_nodes_open;
                }
                if importing || batch_testing {
                    ui.add(egui::Spinner::new().size(14.0).color(palette.accent_bright));
                }
            });
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(self.tr("Status:", "Status:"))
                    .size(11.0)
                    .color(palette.muted),
            );
            for (idx, en, id) in [
                (0, "All", "Semua"),
                (1, "Connected", "Terhubung"),
                (2, "Error", "Galat"),
                (3, "Disabled", "Nonaktif"),
                (4, "Unconfigured", "Belum Diatur"),
            ] {
                ui.selectable_value(
                    &mut self.provider_status_filter,
                    idx,
                    if locale_id { id } else { en },
                );
            }
        });

        if !self.batch_test_summary.is_empty() {
            ui.add_space(4.0);
            ui.label(
                RichText::new(&self.batch_test_summary)
                    .size(11.5)
                    .color(palette.accent_bright),
            );
        }
        ui.add_space(10.0);

        if self.quick_import_open {
            let targets: [(&str, &str, &str, bool); 6] = [
                ("cursor", "Cursor (Token / Cookie)", "oauth", false),
                ("gitlab", "GitLab PAT", "apikey", true),
                ("iflow", "iFlow Cookie", "cookie", false),
                ("kiro", "Kiro API Key", "apikey", true),
                ("xiaomi-mimo", "Xiaomi Mimo API Key", "apikey", true),
                ("zed", "Zed Token", "oauth", false),
            ];
            let idx = self.quick_import_provider.min(targets.len() - 1);
            let (prov_id, prov_lbl, auth_kind, is_api_key) = targets[idx];
            egui::Frame::none()
                .fill(surface_card(palette))
                .stroke(Stroke::new(1.0_f32, palette.accent_bright))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(self.tr(
                                "Quick Token / PAT / Cookie Import",
                                "Impor Cepat Token / PAT / Cookie",
                            ))
                            .size(13.0)
                            .strong()
                            .color(text_primary(palette)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Close").clicked() {
                                self.quick_import_open = false;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, (_, lbl, _, _)) in targets.iter().enumerate() {
                            ui.selectable_value(&mut self.quick_import_provider, i, *lbl);
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Name:").size(11.5).color(palette.muted));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.quick_import_name)
                                .hint_text("Optional label")
                                .desired_width(160.0),
                        );
                        ui.label(RichText::new("Credential:").size(11.5).color(palette.muted));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.quick_import_secret)
                                .password(true)
                                .hint_text(format!("Paste {prov_lbl}"))
                                .desired_width(260.0),
                        );
                        if ui.button(self.tr("Import", "Impor")).clicked() {
                            let secret = self.quick_import_secret.trim().to_string();
                            if secret.is_empty() {
                                self.notify(ToastLevel::Error, "Credential cannot be empty");
                            } else {
                                let stamp = SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map_or(0, |d| d.as_nanos());
                                let conn = dardcor_router::ProviderConnection {
                                    id: format!("{prov_id}-{stamp}"),
                                    provider: prov_id.to_string(),
                                    auth_type: auth_kind.to_string(),
                                    name: if self.quick_import_name.trim().is_empty() {
                                        Some(format!("{prov_id} (Imported)"))
                                    } else {
                                        Some(self.quick_import_name.trim().to_string())
                                    },
                                    email: None,
                                    api_key: if is_api_key {
                                        Some(secret.clone())
                                    } else {
                                        None
                                    },
                                    access_token: if !is_api_key {
                                        Some(secret.clone())
                                    } else {
                                        None
                                    },
                                    refresh_token: None,
                                    expires_at: None,
                                    priority: 1,
                                    is_active: true,
                                    provider_specific_data: if prov_id == "iflow" {
                                        Some(json!({ "cookie": secret }))
                                    } else {
                                        None
                                    },
                                    test_status: Some("imported".to_string()),
                                    last_error: None,
                                    rate_limited_until: None,
                                    created_at: None,
                                    updated_at: None,
                                    extra: HashMap::new(),
                                };
                                state.store.upsert_connection(conn);
                                self.quick_import_secret.clear();
                                self.quick_import_name.clear();
                                self.quick_import_open = false;
                                self.notify(
                                    ToastLevel::Success,
                                    format!("Imported {prov_lbl} credential"),
                                );
                            }
                        }
                    });
                });
            ui.add_space(10.0);
        }

        if self.compatible_nodes_open {
            self.render_compatible_nodes_card(ui, state, palette);
            ui.add_space(10.0);
        }

        if let Some(prov_id) = self.selected_provider.clone() {
            if let Some(info) = state.registry.get(&prov_id) {
                self.render_provider_detail_panel(
                    ui, state, info, &conns, &pools, port, logos, palette, events,
                );
                ui.add_space(10.0);
            }
        }

        let q = self.provider_search.trim().to_ascii_lowercase();
        let filtered_provs: Vec<&dardcor_router::providers::ProviderInfo> = state
            .registry
            .all()
            .iter()
            .filter(|prov| {
                let (total_c, active_c, has_err) = counts
                    .get(&prov.id.to_lowercase())
                    .copied()
                    .unwrap_or((0, 0, false));
                let cat_ok = match self.provider_filter {
                    ProviderFilter::All => true,
                    ProviderFilter::Configured => total_c > 0,
                    ProviderFilter::ApiKey => prov.category == "apikey",
                    ProviderFilter::OAuth => prov.category == "oauth",
                    ProviderFilter::WebCookie => prov.category == "webCookie",
                    ProviderFilter::Free => prov.category == "free" || prov.category == "freeTier",
                    ProviderFilter::OpenAiCompatible => {
                        prov.format == "openai" || prov.id.contains("openai-compatible")
                    }
                    ProviderFilter::AnthropicCompatible => {
                        prov.format == "claude" || prov.id.contains("anthropic-compatible")
                    }
                    ProviderFilter::LocalOllama => {
                        prov.id.contains("ollama")
                            || prov.format == "ollama"
                            || prov.no_auth
                            || prov.id.contains("lmstudio")
                            || prov.id.contains("local")
                    }
                };
                if !cat_ok {
                    return false;
                }
                let status_ok = match self.provider_status_filter {
                    1 => active_c > 0 && !has_err,
                    2 => has_err,
                    3 => total_c > 0 && active_c == 0,
                    4 => total_c == 0,
                    _ => true,
                };
                if !status_ok {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                prov.name.to_ascii_lowercase().contains(&q)
                    || prov.id.to_ascii_lowercase().contains(&q)
                    || prov
                        .aliases
                        .iter()
                        .any(|a| a.to_ascii_lowercase().contains(&q))
            })
            .collect();

        ui.label(
            RichText::new(format!(
                "{} / {} {}",
                filtered_provs.len(),
                state.registry.len(),
                self.tr("providers shown", "penyedia ditampilkan")
            ))
            .size(11.0)
            .color(palette.muted),
        );
        ui.add_space(6.0);

        let cols_n = if self.compact_grid || ui.available_width() < 760.0 {
            1
        } else if ui.available_width() > 1180.0 {
            3
        } else {
            2
        };

        for chunk in filtered_provs.chunks(cols_n) {
            ui.columns(cols_n, |cols| {
                for (i, prov) in chunk.iter().enumerate() {
                    let (total_c, active_c, has_err) = counts
                        .get(&prov.id.to_lowercase())
                        .copied()
                        .unwrap_or((0, 0, false));
                    let is_selected = self
                        .selected_provider
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(&prov.id));
                    let stroke_col = if is_selected {
                        palette.accent
                    } else if has_err {
                        color_red(palette)
                    } else {
                        palette.border
                    };
                    egui::Frame::none()
                        .fill(surface_card(palette))
                        .stroke(Stroke::new(1.0_f32, stroke_col))
                        .rounding(Rounding::same(7.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                        .show(&mut cols[i], |ui| {
                            ui.horizontal(|ui| {
                                let dot_col = if has_err {
                                    color_red(palette)
                                } else if active_c > 0 {
                                    color_green(palette)
                                } else {
                                    palette.muted
                                };
                                let (dr, _) =
                                    ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                ui.painter().circle_filled(dr.center(), 3.0, dot_col);
                                if let Some(tex) = logos.and_then(|l| l.provider_icon(&prov.id)) {
                                    ui.add(
                                        egui::Image::new(&tex)
                                            .fit_to_exact_size(Vec2::splat(18.0))
                                            .rounding(Rounding::same(3.0)),
                                    );
                                }
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&prov.name)
                                                .size(12.5)
                                                .color(text_primary(palette))
                                                .strong(),
                                        );
                                        let (auth_lbl, auth_col) =
                                            provider_auth_badge_info(&prov.category, palette);
                                        status_pill(ui, auth_lbl, auth_col, palette);
                                    });
                                    ui.label(
                                        RichText::new(format!(
                                            "{} | {} {} · {} {}",
                                            prov.id,
                                            active_c,
                                            self.tr("active", "aktif"),
                                            prov.models.len(),
                                            self.tr("models", "model")
                                        ))
                                        .size(10.5)
                                        .color(palette.muted),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button(self.tr("Configure", "Atur"))
                                            .clicked()
                                        {
                                            self.selected_provider = Some(prov.id.clone());
                                            self.editing_conn_id = None;
                                            self.confirm_delete_conn_id = None;
                                            self.model_catalog_search.clear();
                                            self.oauth_hint.clear();
                                            self.device_oauth_session = None;
                                            self.device_oauth_status.clear();
                                            if prov.id.contains("ollama")
                                                && self.new_conn_base_url.trim().is_empty()
                                            {
                                                self.new_conn_base_url =
                                                    "http://localhost:11434".to_string();
                                            }
                                        }
                                        if total_c > 0 {
                                            let is_on = active_c > 0;
                                            let tog_txt = if is_on { "ON" } else { "OFF" };
                                            let tog_col = if is_on {
                                                color_green(palette)
                                            } else {
                                                palette.muted
                                            };
                                            if ui
                                                .small_button(RichText::new(tog_txt).color(tog_col).strong())
                                                .on_hover_text(self.tr(
                                                    "Toggle all connections for this provider",
                                                    "Aktifkan/nonaktifkan semua koneksi penyedia ini",
                                                ))
                                                .clicked()
                                            {
                                                for c in conns
                                                    .iter()
                                                    .filter(|c| c.provider.eq_ignore_ascii_case(&prov.id))
                                                {
                                                    if is_on == c.is_active {
                                                        state.store.toggle_connection(&c.id);
                                                    }
                                                }
                                                self.notify(
                                                    ToastLevel::Info,
                                                    if is_on {
                                                        format!("Disabled {}", prov.name)
                                                    } else {
                                                        format!("Enabled {}", prov.name)
                                                    },
                                                );
                                            }
                                        }
                                        if has_err {
                                            status_pill(
                                                ui,
                                                self.tr("Issue", "Masalah"),
                                                color_red(palette),
                                                palette,
                                            );
                                        } else if total_c > 0 {
                                            status_pill(
                                                ui,
                                                &format!("{active_c}/{total_c}"),
                                                color_green(palette),
                                                palette,
                                            );
                                        }
                                    },
                                );
                            });
                        });
                }
            });
            ui.add_space(5.0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_provider_detail_panel(
        &mut self,
        ui: &mut egui::Ui,
        state: &Arc<AppState>,
        info: &dardcor_router::providers::ProviderInfo,
        conns: &[ProviderConnection],
        pools: &[ProxyPoolRecord],
        port: u16,
        logos: Option<&LogoTextures>,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let now_secs = now_epoch_secs();
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.5_f32, palette.accent))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(tex) = logos.and_then(|l| l.provider_icon(&info.id)) {
                        ui.add(
                            egui::Image::new(&tex)
                                .fit_to_exact_size(Vec2::splat(22.0))
                                .rounding(Rounding::same(4.0)),
                        );
                    }
                    ui.label(
                        RichText::new(&info.name)
                            .size(16.0)
                            .color(text_primary(palette))
                            .strong(),
                    );
                    status_pill(ui, &info.category, palette.accent_bright, palette);
                    ui.label(
                        RichText::new(format!(
                            "format: {} | {} models",
                            info.format,
                            info.models.len()
                        ))
                        .size(11.0)
                        .color(palette.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(self.tr("Close", "Tutup")).clicked() {
                            self.selected_provider = None;
                        }
                        let prov_conns: Vec<&ProviderConnection> = conns
                            .iter()
                            .filter(|c| c.provider.eq_ignore_ascii_case(&info.id))
                            .collect();
                        if !prov_conns.is_empty() {
                            let all_active = prov_conns.iter().all(|c| c.is_active);
                            let master_lbl = if all_active {
                                self.tr("Disable Provider", "Nonaktifkan Provider")
                            } else {
                                self.tr("Enable Provider", "Aktifkan Provider")
                            };
                            if ui.small_button(master_lbl).clicked() {
                                for c in &prov_conns {
                                    if all_active == c.is_active {
                                        state.store.toggle_connection(&c.id);
                                    }
                                }
                                self.notify(
                                    ToastLevel::Info,
                                    if all_active {
                                        format!("Disabled all connections for {}", info.name)
                                    } else {
                                        format!("Enabled all connections for {}", info.name)
                                    },
                                );
                            }
                        }
                    });
                });

                if !info.base_url.is_empty() {
                    ui.label(
                        RichText::new(format!("Base URL: {}", info.base_url))
                            .size(10.8)
                            .color(palette.muted)
                            .monospace(),
                    );
                }
                ui.add_space(8.0);

                if let Some(oauth_spec) = OAUTH_PROVIDERS.iter().find(|o| o.id == info.id) {
                    let supports_device = oauth_spec.device_code_url.is_some();
                    let dev_starting = self.active_tasks.contains("device_oauth_start");
                    let dev_polling = self.active_tasks.contains("device_oauth_poll");
                    let manual_cb_busy = self.active_tasks.contains("manual_oauth_cb");

                    egui::Frame::none()
                        .fill(surface_code(palette))
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(egui::Margin::same(10.0))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .button(self.tr(
                                        "Connect OAuth in Browser",
                                        "Hubungkan OAuth di Browser",
                                    ))
                                    .clicked()
                                {
                                    let cb =
                                        format!("http://127.0.0.1:{port}/api/oauth/callback");
                                    match state.oauth.start_flow(&info.id, &cb) {
                                        Ok((url, _)) => {
                                            open_url_in_browser(&url);
                                            self.oauth_hint = format!(
                                                "Waiting for browser callback on {cb}. Once signed in, the account saves automatically."
                                            );
                                            self.notify(
                                                ToastLevel::Info,
                                                format!("Opened OAuth login for {}", info.name),
                                            );
                                        }
                                        Err(e) => self.notify(ToastLevel::Error, e),
                                    }
                                }
                                if ui
                                    .small_button(self.tr("Copy OAuth URL", "Salin URL OAuth"))
                                    .clicked()
                                {
                                    let cb =
                                        format!("http://127.0.0.1:{port}/api/oauth/callback");
                                    match state.oauth.start_flow(&info.id, &cb) {
                                        Ok((url, _)) => {
                                            events.push(RouterUiEvent::CopyText(url.clone()));
                                            self.notify(
                                                ToastLevel::Success,
                                                format!("Copied OAuth login URL for {}", info.name),
                                            );
                                        }
                                        Err(e) => self.notify(ToastLevel::Error, e),
                                    }
                                }
                                if supports_device
                                    && ui
                                        .add_enabled(
                                            !dev_starting,
                                            egui::Button::new(self.tr(
                                                "Start Device Code Login",
                                                "Mulai Login Kode Perangkat",
                                            )),
                                        )
                                        .clicked()
                                {
                                    self.spawn_device_oauth_start(
                                        ui.ctx().clone(),
                                        port,
                                        info.id.clone(),
                                    );
                                }
                                if !self.oauth_hint.is_empty() {
                                    ui.label(
                                        RichText::new(&self.oauth_hint)
                                            .size(11.0)
                                            .color(color_blue(palette)),
                                    );
                                }
                            });

                            if let Some(sess) = self.device_oauth_session.clone() {
                                if sess["provider"].as_str() == Some(info.id.as_str()) {
                                    ui.add_space(6.0);
                                    let user_code = sess["user_code"].as_str().unwrap_or("");
                                    let verify_url = sess["verification_uri_complete"]
                                        .as_str()
                                        .or_else(|| sess["verification_uri"].as_str())
                                        .unwrap_or("");
                                    let sid = sess["session_id"].as_str().unwrap_or("").to_string();
                                    egui::Frame::none()
                                        .fill(surface_card(palette))
                                        .stroke(Stroke::new(1.0_f32, color_amber(palette)))
                                        .rounding(Rounding::same(6.0))
                                        .inner_margin(egui::Margin::same(8.0))
                                        .show(ui, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new(self.tr("Device Code:", "Kode Perangkat:"))
                                                        .size(11.5)
                                                        .color(palette.muted),
                                                );
                                                ui.label(
                                                    RichText::new(user_code)
                                                        .monospace()
                                                        .size(15.0)
                                                        .color(color_amber(palette))
                                                        .strong(),
                                                );
                                                if ui.small_button(self.tr("Copy Code", "Salin Kode")).clicked() {
                                                    events.push(RouterUiEvent::CopyText(user_code.to_string()));
                                                    self.notify(ToastLevel::Success, "Copied device code");
                                                }
                                                if !verify_url.is_empty()
                                                    && ui
                                                        .small_button(self.tr(
                                                            "Open Verification URL",
                                                            "Buka URL Verifikasi",
                                                        ))
                                                        .clicked()
                                                {
                                                    open_url_in_browser(verify_url);
                                                }
                                                if ui
                                                    .add_enabled(
                                                        !dev_polling,
                                                        egui::Button::new(self.tr(
                                                            "Poll Authorization",
                                                            "Periksa Otorisasi",
                                                        ))
                                                        .small(),
                                                    )
                                                    .clicked()
                                                {
                                                    self.spawn_device_oauth_poll(
                                                        ui.ctx().clone(),
                                                        port,
                                                        sid,
                                                    );
                                                }
                                            });
                                            if !self.device_oauth_status.is_empty() {
                                                ui.label(
                                                    RichText::new(&self.device_oauth_status)
                                                        .size(10.8)
                                                        .color(palette.muted),
                                                );
                                            }
                                        });
                                }
                            }

                            ui.add_space(6.0);
                            let cb_hint = self.tr(
                                "Manual fallback: paste full callback URL (http://127.0.0.1:.../api/oauth/callback?code=...&state=...)",
                                "Fallback manual: tempel URL callback lengkap (?code=...&state=...)",
                            );
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.manual_oauth_callback_buf)
                                        .hint_text(cb_hint)
                                        .desired_width(360.0),
                                );
                                if ui
                                    .add_enabled(
                                        !manual_cb_busy
                                            && !self.manual_oauth_callback_buf.trim().is_empty(),
                                        egui::Button::new(self.tr(
                                            "Exchange Callback URL",
                                            "Tukar URL Callback",
                                        ))
                                        .small(),
                                    )
                                    .clicked()
                                {
                                    let raw_cb = self.manual_oauth_callback_buf.trim().to_string();
                                    self.spawn_manual_oauth_callback(ui.ctx().clone(), port, raw_cb);
                                }
                            });
                        });
                    ui.add_space(8.0);
                }

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.tr("ADD CREDENTIAL:", "TAMBAH KREDENSIAL:"))
                            .size(10.5)
                            .color(palette.muted)
                            .strong(),
                    );
                    let lbl_single = self.tr("Single", "Tunggal");
                    let lbl_bulk = self.tr(
                        "Bulk Add (Multi-Line)",
                        "Tambah Massal (Banyak Baris)",
                    );
                    ui.selectable_value(&mut self.bulk_add_mode, false, lbl_single);
                    ui.selectable_value(&mut self.bulk_add_mode, true, lbl_bulk);
                });
                ui.add_space(4.0);

                if !self.bulk_add_mode {
                    let pid_lower = info.id.to_ascii_lowercase();
                    let is_ollama = pid_lower.contains("ollama") || info.format == "ollama";
                    let is_keyless = info.no_auth
                        || is_ollama
                        || info.category.eq_ignore_ascii_case("none")
                        || info.category.eq_ignore_ascii_case("local");
                    let is_azure = pid_lower == "azure" || pid_lower.starts_with("azure-");
                    let is_cloudflare =
                        pid_lower == "cloudflare" || pid_lower == "cloudflare-ai";
                    let is_vertex = pid_lower == "vertex" || pid_lower == "vertex-partner";
                    let is_bedrock = pid_lower == "bedrock" || pid_lower == "bedrock-xai";
                    let is_antigravity = pid_lower == "antigravity";

                    if is_ollama && self.new_conn_base_url.trim().is_empty() {
                        self.new_conn_base_url = "http://localhost:11434".to_string();
                    }

                    let hint_acc = self.tr("Account label", "Label akun");
                    let hint_sec = if is_keyless {
                        self.tr("API Key (optional for local)", "Kunci API (opsional untuk lokal)")
                    } else if is_bedrock {
                        self.tr("Optional Bearer Token", "Token Bearer opsional")
                    } else {
                        self.tr(
                            "API Key / Access Token / Session Cookie",
                            "Kunci API / Token Akses / Cookie Sesi",
                        )
                    };
                    let lbl_show = self.tr("Show", "Tampilkan");
                    let hint_base = if is_ollama {
                        "Ollama Host URL (http://localhost:11434)"
                    } else {
                        self.tr("Optional Base URL", "Base URL opsional")
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_conn_name)
                                .hint_text(hint_acc)
                                .desired_width(130.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_conn_secret)
                                .hint_text(hint_sec)
                                .password(!self.new_conn_show_secret)
                                .desired_width(220.0),
                        );
                        ui.checkbox(&mut self.new_conn_show_secret, lbl_show);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_conn_base_url)
                                .hint_text(hint_base)
                                .desired_width(190.0),
                        );
                        proxy_pool_selector(
                            ui,
                            "new_conn_pool_sel",
                            &mut self.new_conn_proxy_pool_id,
                            pools,
                        );
                    });

                    if is_azure {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_conn_azure_endpoint)
                                    .hint_text("Azure Endpoint (https://<res>.openai.azure.com)")
                                    .desired_width(260.0),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_conn_azure_deployment)
                                    .hint_text("Deployment Name")
                                    .desired_width(150.0),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_conn_azure_api_version)
                                    .hint_text("API Version (2024-10-21)")
                                    .desired_width(130.0),
                            );
                        });
                    } else if is_cloudflare {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Account ID:").size(11.0).color(palette.muted));
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_conn_cf_account_id)
                                    .hint_text("Cloudflare Account ID")
                                    .desired_width(240.0),
                            );
                        });
                    } else if is_vertex {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_conn_vertex_project)
                                    .hint_text("GCP Project ID")
                                    .desired_width(180.0),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_conn_vertex_region)
                                    .hint_text("Region (us-central1)")
                                    .desired_width(140.0),
                            );
                        });
                        ui.add_space(4.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.new_conn_vertex_sa_json)
                                .hint_text("Service Account JSON (optional)")
                                .desired_rows(3)
                                .desired_width(f32::INFINITY),
                        );
                    } else if is_bedrock {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_conn_aws_region)
                                    .hint_text("AWS Region (us-east-1)")
                                    .desired_width(130.0),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_conn_aws_access_key)
                                    .hint_text("AWS Access Key ID")
                                    .desired_width(185.0),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_conn_aws_secret_key)
                                    .hint_text("AWS Secret Access Key")
                                    .password(!self.new_conn_show_secret)
                                    .desired_width(205.0),
                            );
                        });
                    } else if is_antigravity {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("CloudCode Project ID:")
                                    .size(11.0)
                                    .color(palette.muted),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_conn_ag_project_id)
                                    .hint_text("Optional (auto-detect if blank)")
                                    .desired_width(240.0),
                            );
                        });
                    }

                    ui.add_space(4.0);
                    let can_save = is_keyless
                        || !self.new_conn_secret.trim().is_empty()
                        || (is_bedrock
                            && !self.new_conn_aws_access_key.trim().is_empty()
                            && !self.new_conn_aws_secret_key.trim().is_empty())
                        || (is_vertex && !self.new_conn_vertex_sa_json.trim().is_empty());

                    if ui
                        .add_enabled(
                            can_save,
                            egui::Button::new(self.tr("Save Account", "Simpan Akun")),
                        )
                        .clicked()
                    {
                        let auth_type = if is_keyless && self.new_conn_secret.trim().is_empty() {
                            "none"
                        } else {
                            auth_type_for_category(&info.category)
                        };
                        let mut spec = serde_json::Map::new();
                        let base_val = self.new_conn_base_url.trim();
                        if !base_val.is_empty() {
                            spec.insert("baseUrl".into(), json!(base_val));
                        } else if is_ollama {
                            spec.insert("baseUrl".into(), json!("http://localhost:11434"));
                        }
                        if !self.new_conn_proxy_pool_id.trim().is_empty() {
                            spec.insert(
                                "proxyPoolId".into(),
                                json!(self.new_conn_proxy_pool_id.trim()),
                            );
                        }
                        if is_azure {
                            if !self.new_conn_azure_endpoint.trim().is_empty() {
                                spec.insert(
                                    "azureEndpoint".into(),
                                    json!(self.new_conn_azure_endpoint.trim()),
                                );
                                spec.insert(
                                    "baseUrl".into(),
                                    json!(self.new_conn_azure_endpoint.trim()),
                                );
                            }
                            if !self.new_conn_azure_deployment.trim().is_empty() {
                                spec.insert(
                                    "deploymentName".into(),
                                    json!(self.new_conn_azure_deployment.trim()),
                                );
                            }
                            if !self.new_conn_azure_api_version.trim().is_empty() {
                                spec.insert(
                                    "apiVersion".into(),
                                    json!(self.new_conn_azure_api_version.trim()),
                                );
                            }
                        }
                        if is_cloudflare && !self.new_conn_cf_account_id.trim().is_empty() {
                            spec.insert(
                                "accountId".into(),
                                json!(self.new_conn_cf_account_id.trim()),
                            );
                        }
                        if is_vertex {
                            if !self.new_conn_vertex_project.trim().is_empty() {
                                spec.insert(
                                    "projectId".into(),
                                    json!(self.new_conn_vertex_project.trim()),
                                );
                            }
                            if !self.new_conn_vertex_region.trim().is_empty() {
                                spec.insert(
                                    "region".into(),
                                    json!(self.new_conn_vertex_region.trim()),
                                );
                            }
                            if !self.new_conn_vertex_sa_json.trim().is_empty() {
                                spec.insert(
                                    "serviceAccountJson".into(),
                                    json!(self.new_conn_vertex_sa_json.trim()),
                                );
                            }
                        }
                        if is_bedrock {
                            if !self.new_conn_aws_region.trim().is_empty() {
                                spec.insert(
                                    "region".into(),
                                    json!(self.new_conn_aws_region.trim()),
                                );
                            }
                            if !self.new_conn_aws_access_key.trim().is_empty() {
                                spec.insert(
                                    "awsAccessKeyId".into(),
                                    json!(self.new_conn_aws_access_key.trim()),
                                );
                            }
                            if !self.new_conn_aws_secret_key.trim().is_empty() {
                                spec.insert(
                                    "awsSecretAccessKey".into(),
                                    json!(self.new_conn_aws_secret_key.trim()),
                                );
                            }
                        }
                        if is_antigravity && !self.new_conn_ag_project_id.trim().is_empty() {
                            spec.insert(
                                "projectId".into(),
                                json!(self.new_conn_ag_project_id.trim()),
                            );
                        }
                        let conn = build_new_connection(
                            &info.id,
                            auth_type,
                            if self.new_conn_name.trim().is_empty() {
                                info.name.clone()
                            } else {
                                self.new_conn_name.trim().to_string()
                            },
                            self.new_conn_secret.trim().to_string(),
                            if spec.is_empty() {
                                None
                            } else {
                                Some(Value::Object(spec))
                            },
                        );
                        state.store.upsert_connection(conn);
                        self.notify(
                            ToastLevel::Success,
                            format!("Saved account for {}", info.name),
                        );
                        self.new_conn_name.clear();
                        self.new_conn_secret.clear();
                        self.new_conn_base_url.clear();
                        self.new_conn_proxy_pool_id.clear();
                        self.new_conn_azure_endpoint.clear();
                        self.new_conn_azure_deployment.clear();
                        self.new_conn_cf_account_id.clear();
                        self.new_conn_vertex_sa_json.clear();
                        self.new_conn_aws_access_key.clear();
                        self.new_conn_aws_secret_key.clear();
                        self.new_conn_ag_project_id.clear();
                    }
                } else {
                    let hint_bulk = self.tr(
                        "Paste one API key or cookie per line (optional prefix: Label | sk-...)",
                        "Tempel satu kunci API atau cookie per baris (opsional: Label | sk-...)",
                    );
                    ui.add(
                        egui::TextEdit::multiline(&mut self.bulk_keys_buf)
                            .hint_text(hint_bulk)
                            .desired_rows(4)
                            .desired_width(f32::INFINITY),
                    );
                    ui.horizontal(|ui| {
                        proxy_pool_selector(
                            ui,
                            "bulk_conn_pool_sel",
                            &mut self.new_conn_proxy_pool_id,
                            pools,
                        );
                        if ui
                            .button(self.tr("Import All Lines", "Impor Semua Baris"))
                            .clicked()
                            && !self.bulk_keys_buf.trim().is_empty()
                        {
                            let auth_type = auth_type_for_category(&info.category);
                            let mut added = 0usize;
                            for (idx, line) in self.bulk_keys_buf.lines().enumerate() {
                                let trimmed = line.trim();
                                if trimmed.is_empty() {
                                    continue;
                                }
                                let (label, secret) =
                                    if let Some((l, s)) = trimmed.split_once('|') {
                                        (l.trim().to_string(), s.trim().to_string())
                                    } else {
                                        (format!("{} #{}", info.name, idx + 1), trimmed.to_string())
                                    };
                                if secret.is_empty() {
                                    continue;
                                }
                                let spec = if self.new_conn_proxy_pool_id.trim().is_empty() {
                                    None
                                } else {
                                    Some(json!({ "proxyPoolId": self.new_conn_proxy_pool_id.trim() }))
                                };
                                state.store.upsert_connection(build_new_connection(
                                    &info.id, auth_type, label, secret, spec,
                                ));
                                added += 1;
                            }
                            self.status_msg =
                                format!("Bulk imported {added} account(s) for {}", info.name);
                            self.bulk_keys_buf.clear();
                        }
                    });
                }

                ui.add_space(10.0);
                let prov_conns: Vec<&ProviderConnection> = conns
                    .iter()
                    .filter(|c| c.provider.eq_ignore_ascii_case(&info.id))
                    .collect();

                ui.label(
                    RichText::new(format!(
                        "{} ({})",
                        self.tr("CONFIGURED ACCOUNTS", "AKUN TERKONFIGURASI"),
                        prov_conns.len()
                    ))
                    .size(10.5)
                    .color(palette.muted)
                    .strong(),
                );
                ui.add_space(4.0);

                if prov_conns.is_empty() {
                    ui.label(
                        RichText::new(self.tr(
                            "No accounts saved for this provider yet.",
                            "Belum ada akun tersimpan untuk penyedia ini.",
                        ))
                        .size(11.5)
                        .color(palette.muted),
                    );
                }

                for conn in prov_conns {
                    let testing_this = self
                        .active_tasks
                        .contains(&format!("test_conn:{}", conn.id));
                    let editing_this = self.editing_conn_id.as_deref() == Some(conn.id.as_str());
                    let confirming_del =
                        self.confirm_delete_conn_id.as_deref() == Some(conn.id.as_str());
                    let cooldown_rem = conn
                        .rate_limited_until
                        .filter(|&u| u > now_secs)
                        .map(|u| u - now_secs);

                    ui.horizontal_wrapped(|ui| {
                        let (st_txt, st_col) = if !conn.is_active {
                            (self.tr("Disabled", "Nonaktif"), palette.muted)
                        } else if cooldown_rem.is_some() {
                            (self.tr("Cooldown", "Jeda"), color_amber(palette))
                        } else if conn.last_error.is_some() {
                            (self.tr("Error", "Galat"), color_red(palette))
                        } else {
                            (self.tr("Active", "Aktif"), color_green(palette))
                        };
                        status_pill(ui, st_txt, st_col, palette);
                        ui.label(
                            RichText::new(conn.display_label())
                                .color(text_primary(palette))
                                .strong(),
                        );
                        ui.label(
                            RichText::new(format!("({} | P{})", conn.auth_type, conn.priority))
                                .size(11.0)
                                .color(palette.muted),
                        );
                        if let Some(pid) = conn.proxy_pool_id() {
                            let pname = pools
                                .iter()
                                .find(|p| p.id == pid)
                                .map(|p| p.name.as_str())
                                .unwrap_or(pid);
                            status_pill(
                                ui,
                                &format!("Proxy: {pname}"),
                                color_blue(palette),
                                palette,
                            );
                        }
                        if let Some(rem) = cooldown_rem {
                            ui.label(
                                RichText::new(format!("{}s left", rem))
                                    .size(10.5)
                                    .color(color_amber(palette)),
                            );
                        }
                        if let Some(outcome) = self.conn_test_results.get(&conn.id) {
                            let lbl = if outcome.ok {
                                format!("HTTP {} OK ({}ms)", outcome.status, outcome.latency_ms)
                            } else {
                                truncate_str(&outcome.message, 48)
                            };
                            ui.label(
                                RichText::new(lbl)
                                    .size(10.8)
                                    .monospace()
                                    .color(if outcome.ok {
                                        color_green(palette)
                                    } else {
                                        color_red(palette)
                                    }),
                            );
                        } else if let Some(ref err) = conn.last_error {
                            ui.label(
                                RichText::new(truncate_str(err, 48))
                                    .size(10.5)
                                    .color(color_red(palette)),
                            );
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if confirming_del {
                                if ui
                                    .small_button(self.tr("Cancel", "Batal"))
                                    .clicked()
                                {
                                    self.confirm_delete_conn_id = None;
                                }
                                if ui
                                    .add(egui::Button::new(
                                        RichText::new(self.tr("Confirm Delete", "Konfirmasi Hapus"))
                                            .size(11.0)
                                            .color(color_red(palette)),
                                    ))
                                    .clicked()
                                {
                                    state.store.delete_connection(&conn.id);
                                    self.confirm_delete_conn_id = None;
                                    if editing_this {
                                        self.editing_conn_id = None;
                                    }
                                }
                            } else if ui.small_button(self.tr("Delete", "Hapus")).clicked() {
                                self.confirm_delete_conn_id = Some(conn.id.clone());
                            }

                            if ui
                                .small_button(if conn.is_active {
                                    self.tr("Disable", "Nonaktif")
                                } else {
                                    self.tr("Enable", "Aktifkan")
                                })
                                .clicked()
                            {
                                state.store.toggle_connection(&conn.id);
                            }

                            if (conn.last_error.is_some() || cooldown_rem.is_some())
                                && ui
                                    .small_button(self.tr("Clear Cooldown", "Hapus Jeda"))
                                    .clicked()
                            {
                                state.store.clear_account_error(&conn.id);
                            }

                            if testing_this {
                                ui.add(
                                    egui::Spinner::new()
                                        .size(13.0)
                                        .color(palette.accent_bright),
                                );
                            } else if ui
                                .small_button(self.tr("Test HTTP", "Uji HTTP"))
                                .clicked()
                            {
                                self.spawn_test_connection(
                                    ui.ctx().clone(),
                                    port,
                                    conn.id.clone(),
                                );
                            }

                            if ui
                                .small_button(if editing_this {
                                    self.tr("Close Edit", "Tutup Edit")
                                } else {
                                    self.tr("Edit", "Edit")
                                })
                                .clicked()
                            {
                                if editing_this {
                                    self.editing_conn_id = None;
                                } else {
                                    self.editing_conn_id = Some(conn.id.clone());
                                    self.edit_conn_name = conn.name.clone().unwrap_or_default();
                                    self.edit_conn_key.clear();
                                    self.edit_conn_proxy_pool_id =
                                        conn.proxy_pool_id().unwrap_or("").to_string();
                                    let hdrs = conn.custom_headers();
                                    self.edit_conn_headers_json = if hdrs.is_empty() {
                                        "{}".to_string()
                                    } else {
                                        serde_json::to_string_pretty(&hdrs)
                                            .unwrap_or_else(|_| "{}".to_string())
                                    };
                                }
                            }

                            if ui
                                .small_button("P-")
                                .on_hover_text(self.tr("Higher priority", "Prioritas lebih tinggi"))
                                .clicked()
                            {
                                state.store.move_connection_priority(&conn.id, -1);
                            }
                            if ui
                                .small_button("P+")
                                .on_hover_text(self.tr("Lower priority", "Prioritas lebih rendah"))
                                .clicked()
                            {
                                state.store.move_connection_priority(&conn.id, 1);
                            }
                        });
                    });

                    if editing_this {
                        egui::Frame::none()
                            .fill(surface_code(palette))
                            .stroke(Stroke::new(1.0_f32, palette.accent))
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::same(10.0))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(self.tr("Name:", "Nama:"))
                                            .size(11.5)
                                            .color(palette.muted),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.edit_conn_name)
                                            .desired_width(150.0),
                                    );
                                    ui.label(
                                        RichText::new(self.tr("New Key:", "Kunci Baru:"))
                                            .size(11.5)
                                            .color(palette.muted),
                                    );
                                    let hint_keep_key = self.tr(
                                        "Leave blank to keep existing",
                                        "Kosongkan untuk tetap memakai lama",
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.edit_conn_key)
                                            .hint_text(hint_keep_key)
                                            .password(true)
                                            .desired_width(200.0),
                                    );
                                    ui.label(
                                        RichText::new(self.tr("Proxy Pool:", "Pool Proksi:"))
                                            .size(11.5)
                                            .color(palette.muted),
                                    );
                                    proxy_pool_selector(
                                        ui,
                                        ("edit_conn_pool", &conn.id),
                                        &mut self.edit_conn_proxy_pool_id,
                                        pools,
                                    );
                                });
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(self.tr(
                                        "Custom Headers (JSON object):",
                                        "Header Kustom (objek JSON):",
                                    ))
                                    .size(11.0)
                                    .color(palette.muted),
                                );
                                ui.add(
                                    egui::TextEdit::multiline(&mut self.edit_conn_headers_json)
                                        .code_editor()
                                        .desired_rows(2)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if ui
                                        .button(self.tr("Save Changes", "Simpan Perubahan"))
                                        .clicked()
                                    {
                                        let parsed_headers: Result<HashMap<String, String>, String> =
                                            if self.edit_conn_headers_json.trim().is_empty() {
                                                Ok(HashMap::new())
                                            } else {
                                                serde_json::from_str::<HashMap<String, String>>(
                                                    self.edit_conn_headers_json.trim(),
                                                )
                                                .map_err(|e| format!("Invalid headers JSON: {e}"))
                                            };
                                        match parsed_headers {
                                            Ok(hdrs) => {
                                                let key_opt = if self.edit_conn_key.trim().is_empty()
                                                {
                                                    None
                                                } else {
                                                    Some(self.edit_conn_key.trim().to_string())
                                                };
                                                state.store.update_connection(
                                                    &conn.id,
                                                    Some(self.edit_conn_name.trim().to_string()),
                                                    key_opt,
                                                    Some(
                                                        self.edit_conn_proxy_pool_id
                                                            .trim()
                                                            .to_string(),
                                                    ),
                                                    Some(hdrs),
                                                );
                                                self.status_msg =
                                                    "Saved connection settings".to_string();
                                                self.editing_conn_id = None;
                                            }
                                            Err(e) => self.status_msg = e,
                                        }
                                    }
                                    if ui.small_button(self.tr("Cancel", "Batal")).clicked() {
                                        self.editing_conn_id = None;
                                    }
                                });
                            });
                    }
                    ui.separator();
                }

                ui.add_space(6.0);
                let custom_models = state.store.list_custom_models(Some(&info.id));
                let total_models_cnt = info.models.len() + custom_models.len();
                egui::CollapsingHeader::new(
                    RichText::new(format!(
                        "{} ({total_models_cnt})",
                        self.tr("Model Catalog, Custom Models & Aliases", "Katalog Model, Model Kustom & Alias")
                    ))
                    .size(12.0)
                    .color(palette.accent_bright)
                    .strong(),
                )
                .id_salt(("prov_models_full", &info.id))
                .default_open(true)
                .show(ui, |ui| {
                    let hint_search_m = self.tr("Search models...", "Cari model...");
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.model_catalog_search)
                                .hint_text(hint_search_m)
                                .desired_width(210.0),
                        );
                        if ui
                            .small_button(self.tr("Enable All", "Aktifkan Semua"))
                            .clicked()
                        {
                            for m in &info.models {
                                if state.store.is_model_disabled(&info.id, &m.id) {
                                    state.store.toggle_disabled_model(&info.id, &m.id);
                                }
                            }
                            self.status_msg =
                                format!("Enabled all {} models", info.name);
                        }
                        if ui
                            .small_button(self.tr("Disable All", "Nonaktifkan Semua"))
                            .clicked()
                        {
                            for m in &info.models {
                                if !state.store.is_model_disabled(&info.id, &m.id) {
                                    state.store.toggle_disabled_model(&info.id, &m.id);
                                }
                            }
                            self.status_msg =
                                format!("Disabled all {} models", info.name);
                        }
                    });
                    ui.add_space(6.0);

                    let mq = self.model_catalog_search.trim().to_ascii_lowercase();
                    ScrollArea::vertical()
                        .id_salt(("prov_catalog_scroll", &info.id))
                        .max_height(220.0)
                        .show(ui, |ui| {
                            for m in &info.models {
                                if !mq.is_empty()
                                    && !m.id.to_ascii_lowercase().contains(&mq)
                                    && !m.name.to_ascii_lowercase().contains(&mq)
                                {
                                    continue;
                                }
                                let mut enabled = !state.store.is_model_disabled(&info.id, &m.id);
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut enabled, "").changed() {
                                        state.store.toggle_disabled_model(&info.id, &m.id);
                                    }
                                    ui.label(
                                        RichText::new(&m.id)
                                            .monospace()
                                            .size(11.2)
                                            .color(if enabled {
                                                text_primary(palette)
                                            } else {
                                                palette.muted
                                            }),
                                    );
                                    if m.vision {
                                        status_pill(ui, "Vision", color_blue(palette), palette);
                                    }
                                    if m.reasoning {
                                        status_pill(ui, "Reasoning", color_purple(palette), palette);
                                    }
                                    if let Some(ctx_len) = m.context_length {
                                        ui.label(
                                            RichText::new(format!("{}k ctx", ctx_len / 1000))
                                                .size(10.0)
                                                .color(palette.muted),
                                        );
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let full_id = format!("{}/{}", info.id, m.id);
                                            if ui.small_button(self.tr("Copy", "Salin")).clicked() {
                                                events.push(RouterUiEvent::CopyText(full_id.clone()));
                                                self.notify(ToastLevel::Success, format!("Copied {full_id}"));
                                            }
                                            let pinging_m = self
                                                .active_tasks
                                                .contains(&format!("model_ping:{full_id}"));
                                            if ui
                                                .add_enabled(
                                                    !pinging_m,
                                                    egui::Button::new(if pinging_m {
                                                        "..."
                                                    } else {
                                                        self.tr("Test Ping", "Uji Ping")
                                                    })
                                                    .small(),
                                                )
                                                .clicked()
                                            {
                                                self.spawn_model_ping(
                                                    ui.ctx().clone(),
                                                    port,
                                                    full_id.clone(),
                                                );
                                            }
                                            if let Some((ok, ms, detail)) =
                                                self.model_ping_results.get(&full_id)
                                            {
                                                status_pill(
                                                    ui,
                                                    &format!(
                                                        "{} {}ms",
                                                        if *ok { "OK" } else { "ERR" },
                                                        ms
                                                    ),
                                                    if *ok {
                                                        color_green(palette)
                                                    } else {
                                                        color_red(palette)
                                                    },
                                                    palette,
                                                );
                                                if !detail.is_empty() && !*ok {
                                                    ui.label(
                                                        RichText::new(truncate_str(detail, 24))
                                                            .size(10.0)
                                                            .color(color_red(palette)),
                                                    );
                                                }
                                            }
                                        },
                                    );
                                });
                            }

                            for cm in &custom_models {
                                let mid = cm["id"].as_str().unwrap_or("");
                                if mid.is_empty() {
                                    continue;
                                }
                                if !mq.is_empty() && !mid.to_ascii_lowercase().contains(&mq) {
                                    continue;
                                }
                                ui.horizontal(|ui| {
                                    status_pill(ui, "Custom", color_amber(palette), palette);
                                    ui.label(
                                        RichText::new(mid)
                                            .monospace()
                                            .size(11.2)
                                            .color(text_primary(palette)),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button(self.tr("Remove", "Hapus"))
                                                .clicked()
                                            {
                                                state.store.remove_custom_model(&info.id, mid);
                                            }
                                            let full_id = format!("{}/{}", info.id, mid);
                                            if ui.small_button(self.tr("Copy", "Salin")).clicked() {
                                                events.push(RouterUiEvent::CopyText(full_id.clone()));
                                                self.status_msg = format!("Copied {full_id}");
                                            }
                                        },
                                    );
                                });
                            }
                        });

                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(self.tr("Add Custom Model:", "Tambah Model Kustom:"))
                                .size(11.0)
                                .color(palette.muted),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.custom_model_id_buf)
                                .hint_text("model-id")
                                .desired_width(170.0),
                        );
                        let hint_disp_name = self.tr("Display name (optional)", "Nama tampil (opsional)");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.custom_model_name_buf)
                                .hint_text(hint_disp_name)
                                .desired_width(160.0),
                        );
                        if ui
                            .small_button(self.tr("Add Model", "Tambah Model"))
                            .clicked()
                            && !self.custom_model_id_buf.trim().is_empty()
                        {
                            state.store.add_custom_model(
                                &info.id,
                                self.custom_model_id_buf.trim(),
                                self.custom_model_name_buf.trim(),
                            );
                            self.status_msg = format!(
                                "Added custom model {}/{}",
                                info.id,
                                self.custom_model_id_buf.trim()
                            );
                            self.custom_model_id_buf.clear();
                            self.custom_model_name_buf.clear();
                        }
                    });

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(self.tr("Model Alias:", "Alias Model:"))
                                .size(11.0)
                                .color(palette.muted),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.alias_from_buf)
                                .hint_text("alias (e.g. fast)")
                                .desired_width(130.0),
                        );
                        ui.label(RichText::new("->").color(palette.accent_bright));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.alias_to_buf)
                                .hint_text(format!("{}/model-id", info.id))
                                .desired_width(210.0),
                        );
                        if ui
                            .small_button(self.tr("Save Alias", "Simpan Alias"))
                            .clicked()
                            && !self.alias_from_buf.trim().is_empty()
                            && !self.alias_to_buf.trim().is_empty()
                        {
                            let target = if self.alias_to_buf.contains('/') {
                                self.alias_to_buf.trim().to_string()
                            } else {
                                format!("{}/{}", info.id, self.alias_to_buf.trim())
                            };
                            state
                                .store
                                .set_model_alias(self.alias_from_buf.trim(), &target);
                            self.status_msg =
                                format!("Saved alias {} -> {target}", self.alias_from_buf.trim());
                            self.alias_from_buf.clear();
                            self.alias_to_buf.clear();
                        }
                    });

                    let aliases = state.store.get_aliases();
                    let mut matching_aliases: Vec<(String, String)> = aliases
                        .model_aliases
                        .into_iter()
                        .filter(|(_, target)| {
                            target
                                .to_ascii_lowercase()
                                .starts_with(&format!("{}/", info.id.to_ascii_lowercase()))
                        })
                        .collect();
                    matching_aliases.sort_by(|a, b| a.0.cmp(&b.0));
                    if !matching_aliases.is_empty() {
                        ui.add_space(4.0);
                        for (alias_k, target_v) in matching_aliases {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{alias_k} -> {target_v}"))
                                        .monospace()
                                        .size(11.0)
                                        .color(palette.accent_bright),
                                );
                                if ui.small_button(self.tr("Delete", "Hapus")).clicked() {
                                    state.store.delete_model_alias(&alias_k);
                                }
                            });
                        }
                    }
                });
            });
    }

    fn render_compatible_nodes_card(
        &mut self,
        ui: &mut egui::Ui,
        state: &Arc<AppState>,
        palette: &ThemePalette,
    ) {
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr(
                        "OPENAI & ANTHROPIC COMPATIBLE CUSTOM NODES",
                        "NODE KUSTOM KOMPATIBEL OPENAI & ANTHROPIC",
                    ))
                    .size(11.0)
                    .color(palette.muted)
                    .strong(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    egui::ComboBox::from_id_salt("node_type_sel")
                        .selected_text(if self.new_node_type == "anthropic-compatible" {
                            "Anthropic-Compatible"
                        } else {
                            "OpenAI-Compatible"
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.new_node_type,
                                "openai-compatible".to_string(),
                                "OpenAI-Compatible",
                            );
                            ui.selectable_value(
                                &mut self.new_node_type,
                                "anthropic-compatible".to_string(),
                                "Anthropic-Compatible",
                            );
                        });
                    let hint_node_n = self.tr("Node Name (e.g. Local vLLM)", "Nama Node");
                    let hint_node_p = self.tr("Prefix (e.g. vllm)", "Prefiks (mis. vllm)");
                    let hint_node_k = self.tr("Optional API Key", "Kunci API opsional");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_node_name)
                            .hint_text(hint_node_n)
                            .desired_width(145.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_node_prefix)
                            .hint_text(hint_node_p)
                            .desired_width(105.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_node_url)
                            .hint_text("https://host/v1")
                            .desired_width(205.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_node_api_key)
                            .hint_text(hint_node_k)
                            .password(true)
                            .desired_width(140.0),
                    );
                    let btn_lbl = if self.editing_node_id.is_some() {
                        self.tr("Update Node", "Perbarui Node")
                    } else {
                        self.tr("Add Node", "Tambah Node")
                    };
                    if ui.button(btn_lbl).clicked()
                        && !self.new_node_name.trim().is_empty()
                        && !self.new_node_url.trim().is_empty()
                    {
                        let api_type = if self.new_node_type == "anthropic-compatible" {
                            "messages"
                        } else {
                            self.new_node_api_type.as_str()
                        };
                        let prefix = if self.new_node_prefix.trim().is_empty() {
                            None
                        } else {
                            Some(self.new_node_prefix.trim().to_string())
                        };
                        let saved = state.store.upsert_node(ProviderNode {
                            id: self.editing_node_id.clone().unwrap_or_default(),
                            node_type: self.new_node_type.clone(),
                            name: self.new_node_name.trim().to_string(),
                            prefix,
                            base_url: Some(self.new_node_url.trim().to_string()),
                            api_type: Some(api_type.to_string()),
                            models: Vec::new(),
                            extra: HashMap::new(),
                        });
                        if !self.new_node_api_key.trim().is_empty() {
                            state.store.upsert_connection(build_new_connection(
                                &saved.id,
                                "apikey",
                                saved.name.clone(),
                                self.new_node_api_key.trim().to_string(),
                                saved.base_url.as_ref().map(|u| json!({ "baseUrl": u })),
                            ));
                        }
                        self.status_msg = format!("Saved compatible node {}", saved.name);
                        self.editing_node_id = None;
                        self.new_node_name.clear();
                        self.new_node_prefix.clear();
                        self.new_node_url.clear();
                        self.new_node_api_key.clear();
                    }
                    if self.editing_node_id.is_some()
                        && ui.small_button(self.tr("Cancel", "Batal")).clicked()
                    {
                        self.editing_node_id = None;
                        self.new_node_name.clear();
                        self.new_node_prefix.clear();
                        self.new_node_url.clear();
                        self.new_node_api_key.clear();
                    }
                });
                ui.add_space(8.0);
                let nodes = state.store.list_nodes();
                if nodes.is_empty() {
                    ui.label(
                        RichText::new(self.tr(
                            "No custom OpenAI or Anthropic compatible nodes configured.",
                            "Belum ada node kustom kompatibel OpenAI atau Anthropic.",
                        ))
                        .size(11.5)
                        .color(palette.muted),
                    );
                }
                for node in nodes {
                    ui.horizontal(|ui| {
                        let is_ant = node.node_type.contains("anthropic");
                        status_pill(
                            ui,
                            if is_ant { "Anthropic" } else { "OpenAI" },
                            if is_ant {
                                color_amber(palette)
                            } else {
                                color_blue(palette)
                            },
                            palette,
                        );
                        ui.label(
                            RichText::new(&node.name)
                                .color(text_primary(palette))
                                .strong(),
                        );
                        if let Some(ref pfx) = node.prefix {
                            ui.label(
                                RichText::new(format!("({pfx}/*)"))
                                    .monospace()
                                    .size(11.0)
                                    .color(palette.accent_bright),
                            );
                        }
                        ui.label(
                            RichText::new(node.base_url.as_deref().unwrap_or(""))
                                .monospace()
                                .size(11.0)
                                .color(palette.muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(self.tr("Delete", "Hapus")).clicked() {
                                state.store.delete_node(&node.id);
                            }
                            if ui.small_button(self.tr("Edit", "Edit")).clicked() {
                                self.editing_node_id = Some(node.id.clone());
                                self.new_node_type = node.node_type.clone();
                                self.new_node_name = node.name.clone();
                                self.new_node_prefix = node.prefix.clone().unwrap_or_default();
                                self.new_node_url = node.base_url.clone().unwrap_or_default();
                                self.new_node_api_key.clear();
                            }
                        });
                    });
                    ui.separator();
                }
            });
    }

    fn render_combos(
        &mut self,
        ui: &mut egui::Ui,
        state: &Arc<AppState>,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if self.editing_combo_id.is_some() {
                            self.tr("EDIT MODEL COMBO", "EDIT COMBO MODEL")
                        } else {
                            self.tr("COMBO BUILDER", "PEMBUAT COMBO MODEL")
                        })
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                    );
                    if self.editing_combo_id.is_some() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button(self.tr("Cancel Edit", "Batal Edit")).clicked() {
                                self.editing_combo_id = None;
                                self.new_combo_name.clear();
                                self.combo_draft_models.clear();
                                self.combo_judge_model.clear();
                                self.combo_strategy = "fallback".to_string();
                                self.combo_name_error.clear();
                            }
                        });
                    } else {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let presets = dardcor_router::combos::builtin_combo_presets();
                            let sel_title = presets
                                .get(self.combo_preset_selected)
                                .and_then(|p| p["title"].as_str())
                                .unwrap_or("Coding Smart Chain")
                                .to_string();
                            if ui
                                .small_button(self.tr("Apply Preset", "Terapkan Preset"))
                                .clicked()
                            {
                                if let Some(preset) = presets.get(self.combo_preset_selected) {
                                    self.new_combo_name = preset["name"]
                                        .as_str()
                                        .unwrap_or("preset-combo")
                                        .to_string();
                                    self.combo_strategy = preset["strategy"]
                                        .as_str()
                                        .unwrap_or("fallback")
                                        .to_string();
                                    self.combo_draft_models = preset["models"]
                                        .as_array()
                                        .map(|arr| {
                                            arr.iter()
                                                .filter_map(|v| v.as_str().map(str::to_owned))
                                                .collect()
                                        })
                                        .unwrap_or_default();
                                    self.combo_name_error.clear();
                                    self.notify(
                                        ToastLevel::Info,
                                        format!("Loaded preset '{sel_title}'"),
                                    );
                                }
                            }
                            egui::ComboBox::from_id_salt("combo_preset_picker")
                                .selected_text(&sel_title)
                                .show_ui(ui, |ui| {
                                    for (idx, preset) in presets.iter().enumerate() {
                                        let title =
                                            preset["title"].as_str().unwrap_or("Preset");
                                        ui.selectable_value(
                                            &mut self.combo_preset_selected,
                                            idx,
                                            title,
                                        );
                                    }
                                });
                        });
                    }
                });
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("Combo Name:", "Nama Combo:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.new_combo_name)
                                .hint_text("e.g. smart-coding")
                                .desired_width(185.0),
                        )
                        .changed()
                    {
                        let trimmed = self.new_combo_name.trim();
                        if trimmed.is_empty() || is_valid_combo_name(trimmed) {
                            self.combo_name_error.clear();
                        } else {
                            self.combo_name_error = self
                                .tr(
                                    "Allowed characters: letters, numbers, _, ., -",
                                    "Karakter diizinkan: huruf, angka, _, ., -",
                                )
                                .to_string();
                        }
                    }
                    ui.label(
                        RichText::new(self.tr("Strategy:", "Strategi:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    for (strat, lbl) in [
                        ("fallback", self.tr("Fallback", "Fallback")),
                        ("round-robin", self.tr("Round Robin", "Round Robin")),
                        ("fusion", self.tr("Fusion", "Fusi")),
                    ] {
                        if ui
                            .selectable_label(self.combo_strategy == strat, lbl)
                            .clicked()
                        {
                            self.combo_strategy = strat.to_string();
                        }
                    }
                });

                if self.combo_strategy == "fusion" {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(self.tr("Judge Model:", "Model Juri:"))
                                .size(11.5)
                                .color(color_purple(palette)),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.combo_judge_model)
                                .hint_text("e.g. anthropic/claude-sonnet-4-6")
                                .desired_width(280.0),
                        );
                    });
                }

                ui.add_space(8.0);
                let hint_m_search = self.tr(
                    "Search registry models to add...",
                    "Cari model registri untuk ditambah...",
                );
                let hint_m_manual = self.tr(
                    "Or type provider/model directly",
                    "Atau ketik provider/model langsung",
                );
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.combo_model_search)
                            .hint_text(hint_m_search)
                            .desired_width(230.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.combo_manual_model)
                            .hint_text(hint_m_manual)
                            .desired_width(210.0),
                    );
                    if ui.small_button(self.tr("+ Add", "+ Tambah")).clicked()
                        && !self.combo_manual_model.trim().is_empty()
                    {
                        self.combo_draft_models
                            .push(self.combo_manual_model.trim().to_string());
                        self.combo_manual_model.clear();
                    }
                });

                let mq = self.combo_model_search.trim().to_ascii_lowercase();
                if !mq.is_empty() {
                    let mut matches: Vec<String> = Vec::new();
                    for p in state.registry.all() {
                        for m in &p.models {
                            let full = format!("{}/{}", p.id, m.id);
                            if full.to_ascii_lowercase().contains(&mq) {
                                matches.push(full);
                                if matches.len() >= 18 {
                                    break;
                                }
                            }
                        }
                        if matches.len() >= 18 {
                            break;
                        }
                    }
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for cand in matches {
                            if ui.small_button(format!("+ {cand}")).clicked() {
                                self.combo_draft_models.push(cand);
                            }
                        }
                    });
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!(
                        "{} ({})",
                        self.tr("ORDERED ROUTE CHAIN", "URUTAN RUTE MODEL"),
                        self.combo_draft_models.len()
                    ))
                    .size(10.5)
                    .color(palette.muted)
                    .strong(),
                );
                ui.add_space(4.0);

                if self.combo_draft_models.is_empty() {
                    ui.label(
                        RichText::new(self.tr(
                            "Add at least one model above to build the route chain.",
                            "Tambahkan minimal satu model di atas untuk menyusun rantai rute.",
                        ))
                        .size(11.5)
                        .color(palette.muted),
                    );
                } else {
                    let mut swap_action: Option<(usize, usize)> = None;
                    let mut remove_idx: Option<usize> = None;
                    let len = self.combo_draft_models.len();
                    for (idx, model_str) in self.combo_draft_models.iter().enumerate() {
                        ui.horizontal(|ui| {
                            status_pill(
                                ui,
                                &format!("#{}", idx + 1),
                                palette.accent_bright,
                                palette,
                            );
                            ui.label(
                                RichText::new(model_str)
                                    .monospace()
                                    .size(11.5)
                                    .color(text_primary(palette)),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("x").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                    if idx + 1 < len && ui.small_button("v").clicked() {
                                        swap_action = Some((idx, idx + 1));
                                    }
                                    if idx > 0 && ui.small_button("^").clicked() {
                                        swap_action = Some((idx, idx - 1));
                                    }
                                },
                            );
                        });
                    }
                    if let Some((a, b)) = swap_action {
                        self.combo_draft_models.swap(a, b);
                    }
                    if let Some(r) = remove_idx {
                        self.combo_draft_models.remove(r);
                    }
                }

                ui.add_space(8.0);
                if !self.combo_name_error.is_empty() {
                    ui.label(
                        RichText::new(&self.combo_name_error)
                            .size(11.0)
                            .color(color_red(palette)),
                    );
                    ui.add_space(4.0);
                }
                let save_lbl = if self.editing_combo_id.is_some() {
                    self.tr("Update Combo", "Perbarui Combo")
                } else {
                    self.tr("Save Combo", "Simpan Combo")
                };
                if ui.button(save_lbl).clicked() {
                    let cname = self.new_combo_name.trim().to_string();
                    if !is_valid_combo_name(&cname) {
                        self.combo_name_error = self
                            .tr(
                                "Combo name must match [a-zA-Z0-9_.-]+",
                                "Nama combo harus cocok dengan [a-zA-Z0-9_.-]+",
                            )
                            .to_string();
                    } else if self.combo_draft_models.is_empty() {
                        self.notify(
                            ToastLevel::Warning,
                            "Add at least one model to the combo chain",
                        );
                    } else {
                        let mut models_val: Vec<Value> = self
                            .combo_draft_models
                            .iter()
                            .map(|m| json!(m))
                            .collect();
                        if self.combo_strategy == "fusion"
                            && !self.combo_judge_model.trim().is_empty()
                        {
                            models_val.push(json!({
                                "model": self.combo_judge_model.trim(),
                                "role": "judge"
                            }));
                        }
                        if let Some(ref cid) = self.editing_combo_id {
                            state.store.update_combo(
                                cid,
                                Some(cname.clone()),
                                Some(self.combo_strategy.clone()),
                                Some(models_val),
                            );
                            self.notify(ToastLevel::Success, format!("Updated combo {cname}"));
                        } else {
                            state.store.upsert_combo(ComboRecord {
                                id: String::new(),
                                name: cname.clone(),
                                kind: Some(self.combo_strategy.clone()),
                                models: models_val,
                                created_at: None,
                                updated_at: None,
                            });
                            self.notify(ToastLevel::Success, format!("Saved combo {cname}"));
                        }
                        self.editing_combo_id = None;
                        self.new_combo_name.clear();
                        self.combo_draft_models.clear();
                        self.combo_judge_model.clear();
                        self.combo_name_error.clear();
                        self.combo_strategy = "fallback".to_string();
                    }
                }

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                let cq = self.combo_search_filter.trim().to_ascii_lowercase();
                let combos: Vec<ComboRecord> = state
                    .store
                    .list_combos()
                    .into_iter()
                    .filter(|c| {
                        cq.is_empty()
                            || c.name.to_ascii_lowercase().contains(&cq)
                            || c.model_strings()
                                .iter()
                                .any(|m| m.to_ascii_lowercase().contains(&cq))
                    })
                    .collect();
                if combos.is_empty() {
                    ui.label(
                        RichText::new(self.tr(
                            "No combos configured yet. Create a combo above or apply a preset to route across multiple models automatically.",
                            "Belum ada combo. Buat combo di atas atau terapkan preset untuk merutekan lintas beberapa model secara otomatis.",
                        ))
                        .size(12.0)
                        .color(palette.muted),
                    );
                }
                for combo in combos {
                    let strat = combo.strategy().to_string();
                    let member_models: Vec<String> = combo
                        .models
                        .iter()
                        .filter(|v| {
                            v.get("role")
                                .and_then(|r| r.as_str())
                                .map(|r| !r.eq_ignore_ascii_case("judge"))
                                .unwrap_or(true)
                        })
                        .filter_map(|v| {
                            v.as_str()
                                .or_else(|| v.get("model").and_then(|m| m.as_str()))
                                .map(str::to_owned)
                        })
                        .collect();
                    let judge_opt = if strat == "fusion" {
                        combo.judge_model()
                    } else {
                        None
                    };
                    let mut has_vision = false;
                    let mut has_reasoning = false;
                    for m_ref in &member_models {
                        let lower = m_ref.to_ascii_lowercase();
                        if lower.contains("gpt-4o")
                            || lower.contains("gpt-5")
                            || lower.contains("claude")
                            || lower.contains("gemini")
                            || lower.contains("vision")
                        {
                            has_vision = true;
                        }
                        if lower.contains("o1")
                            || lower.contains("o3")
                            || lower.contains("opus")
                            || lower.contains("reasoner")
                            || lower.contains("r1")
                            || lower.contains("thinking")
                        {
                            has_reasoning = true;
                        }
                    }
                    let confirming_del =
                        self.confirm_delete_combo_id.as_deref() == Some(combo.id.as_str());

                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(&combo.name)
                                .color(text_primary(palette))
                                .strong(),
                        );
                        let mut cur_strat = strat.clone();
                        egui::ComboBox::from_id_salt(("combo_strat_inline", &combo.id))
                            .width(96.0)
                            .selected_text(&cur_strat)
                            .show_ui(ui, |ui| {
                                for s_opt in ["fallback", "round-robin", "fusion"] {
                                    if ui
                                        .selectable_value(&mut cur_strat, s_opt.to_string(), s_opt)
                                        .clicked()
                                        && s_opt != strat
                                    {
                                        state.store.update_combo(
                                            &combo.id,
                                            None,
                                            Some(s_opt.to_string()),
                                            None,
                                        );
                                    }
                                }
                            });
                        if has_vision {
                            status_pill(ui, "Vision", color_blue(palette), palette);
                        }
                        status_pill(ui, "Tools", color_green(palette), palette);
                        if has_reasoning {
                            status_pill(ui, "Reasoning", color_purple(palette), palette);
                        }
                        ui.horizontal_wrapped(|ui| {
                            let mut row_swap: Option<(usize, isize)> = None;
                            let m_len = member_models.len();
                            for (m_idx, m_name) in member_models.iter().enumerate() {
                                if m_idx > 0 {
                                    ui.label(
                                        RichText::new("->")
                                            .monospace()
                                            .size(11.0)
                                            .color(palette.muted),
                                    );
                                }
                                ui.label(
                                    RichText::new(m_name)
                                        .monospace()
                                        .size(11.2)
                                        .color(palette.accent_bright),
                                );
                                if m_idx > 0
                                    && ui
                                        .small_button("^")
                                        .on_hover_text(self.tr("Move earlier", "Geser ke atas"))
                                        .clicked()
                                {
                                    row_swap = Some((m_idx, -1));
                                }
                                if m_idx + 1 < m_len
                                    && ui
                                        .small_button("v")
                                        .on_hover_text(self.tr("Move later", "Geser ke bawah"))
                                        .clicked()
                                {
                                    row_swap = Some((m_idx, 1));
                                }
                            }
                            if let Some((idx, delta)) = row_swap {
                                let mut reordered = member_models.clone();
                                if reorder_combo_member(&mut reordered, idx, delta) {
                                    let mut new_models: Vec<Value> =
                                        reordered.iter().map(|m| json!(m)).collect();
                                    if let Some(ref j) = judge_opt {
                                        new_models.push(json!({ "model": j, "role": "judge" }));
                                    }
                                    state.store.update_combo(
                                        &combo.id,
                                        None,
                                        None,
                                        Some(new_models),
                                    );
                                }
                            }
                        });
                        if cur_strat == "fusion" {
                            let cur_j = judge_opt
                                .clone()
                                .unwrap_or_else(|| member_models.first().cloned().unwrap_or_default());
                            let mut picked_j = cur_j.clone();
                            egui::ComboBox::from_id_salt(("combo_judge_inline", &combo.id))
                                .width(150.0)
                                .selected_text(format!("Judge: {}", truncate_str(&picked_j, 18)))
                                .show_ui(ui, |ui| {
                                    for cand in &member_models {
                                        if ui
                                            .selectable_value(&mut picked_j, cand.clone(), cand)
                                            .clicked()
                                            && cand != &cur_j
                                        {
                                            let mut new_models: Vec<Value> = member_models
                                                .iter()
                                                .map(|m| json!(m))
                                                .collect();
                                            new_models
                                                .push(json!({ "model": cand, "role": "judge" }));
                                            state.store.update_combo(
                                                &combo.id,
                                                None,
                                                None,
                                                Some(new_models),
                                            );
                                        }
                                    }
                                });
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if confirming_del {
                                if ui
                                    .small_button(
                                        RichText::new(self.tr("Confirm", "Konfirmasi"))
                                            .color(color_red(palette)),
                                    )
                                    .clicked()
                                {
                                    state.store.delete_combo(&combo.id);
                                    self.confirm_delete_combo_id = None;
                                    self.notify(
                                        ToastLevel::Warning,
                                        format!("Deleted combo {}", combo.name),
                                    );
                                }
                                if ui.small_button(self.tr("Cancel", "Batal")).clicked() {
                                    self.confirm_delete_combo_id = None;
                                }
                            } else if ui.small_button(self.tr("Delete", "Hapus")).clicked() {
                                self.confirm_delete_combo_id = Some(combo.id.clone());
                            }
                            if ui.small_button(self.tr("Edit", "Edit")).clicked() {
                                self.editing_combo_id = Some(combo.id.clone());
                                self.new_combo_name = combo.name.clone();
                                self.combo_strategy = strat.clone();
                                self.combo_draft_models = member_models.clone();
                                self.combo_judge_model = judge_opt.clone().unwrap_or_default();
                                self.combo_name_error.clear();
                            }
                            if ui
                                .small_button(self.tr("Copy Name", "Salin Nama"))
                                .clicked()
                            {
                                events.push(RouterUiEvent::CopyText(combo.name.clone()));
                                self.notify(
                                    ToastLevel::Success,
                                    format!("Copied combo name {}", combo.name),
                                );
                            }
                        });
                    });
                    ui.separator();
                }
            });

        ui.add_space(12.0);
        let mut settings = state.store.get_settings();
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr(
                        "VISION & AUDIO CAPACITY ADAPTER",
                        "ADAPTOR KAPASITAS VISI & AUDIO",
                    ))
                    .size(11.0)
                    .color(palette.muted)
                    .strong(),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(self.tr(
                        "Automatically fall back to vision or audio capable models when requests contain image or audio parts routed to text-only models.",
                        "Otomatis beralih ke model berkemampuan visi atau audio saat permintaan berisi gambar atau audio ke model teks saja.",
                    ))
                    .size(11.5)
                    .color(palette.muted),
                );
                ui.add_space(8.0);

                responsive_two_columns(ui, |col_idx, ui| {
                    if col_idx == 0 {
                        ui.group(|ui| {
                        if ui
                            .checkbox(
                                &mut settings.vision_adapter_enabled,
                                self.tr("Enable Vision Fallback Adapter", "Aktifkan Adaptor Visi"),
                            )
                            .changed()
                        {
                            state.store.update_settings(json!({
                                "visionAdapterEnabled": settings.vision_adapter_enabled
                            }));
                        }
                        let mut vision_rr = settings
                            .extra
                            .get("visionRoundRobin")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        if ui
                            .checkbox(
                                &mut vision_rr,
                                self.tr("Round-Robin across Vision fallbacks", "Round-Robin pada fallback Visi"),
                            )
                            .changed()
                        {
                            state.store.update_settings(json!({ "visionRoundRobin": vision_rr }));
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.vision_model_input)
                                    .hint_text("e.g. openai/gpt-4o")
                                    .desired_width(180.0),
                            );
                            if ui.small_button(self.tr("+ Add", "+ Tambah")).clicked()
                                && !self.vision_model_input.trim().is_empty()
                            {
                                let m = self.vision_model_input.trim().to_string();
                                if !settings.vision_fallback_models.contains(&m) {
                                    settings.vision_fallback_models.push(m);
                                    state.store.update_settings(json!({
                                        "visionFallbackModels": settings.vision_fallback_models
                                    }));
                                }
                                self.vision_model_input.clear();
                            }
                        });
                        ui.add_space(4.0);
                        let mut v_changed = false;
                        let vlen = settings.vision_fallback_models.len();
                        let mut v_swap = None;
                        let mut v_rem = None;
                        for (i, vm) in settings.vision_fallback_models.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{}. {vm}", i + 1))
                                        .monospace()
                                        .size(11.0)
                                        .color(text_primary(palette)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("x").clicked() {
                                            v_rem = Some(i);
                                        }
                                        if i + 1 < vlen && ui.small_button("v").clicked() {
                                            v_swap = Some((i, i + 1));
                                        }
                                        if i > 0 && ui.small_button("^").clicked() {
                                            v_swap = Some((i, i - 1));
                                        }
                                    },
                                );
                            });
                        }
                        if let Some((a, b)) = v_swap {
                            settings.vision_fallback_models.swap(a, b);
                            v_changed = true;
                        }
                        if let Some(r) = v_rem {
                            settings.vision_fallback_models.remove(r);
                            v_changed = true;
                        }
                        if v_changed {
                            state.store.update_settings(json!({
                                "visionFallbackModels": settings.vision_fallback_models
                            }));
                        }
                    });
                    } else {
                        ui.group(|ui| {
                        if ui
                            .checkbox(
                                &mut settings.audio_adapter_enabled,
                                self.tr("Enable Audio Fallback Adapter", "Aktifkan Adaptor Audio"),
                            )
                            .changed()
                        {
                            state.store.update_settings(json!({
                                "audioAdapterEnabled": settings.audio_adapter_enabled
                            }));
                        }
                        let mut audio_rr = settings
                            .extra
                            .get("audioRoundRobin")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        if ui
                            .checkbox(
                                &mut audio_rr,
                                self.tr("Round-Robin across Audio fallbacks", "Round-Robin pada fallback Audio"),
                            )
                            .changed()
                        {
                            state.store.update_settings(json!({ "audioRoundRobin": audio_rr }));
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.audio_model_input)
                                    .hint_text("e.g. openai/gpt-4o-audio-preview")
                                    .desired_width(180.0),
                            );
                            if ui.small_button(self.tr("+ Add", "+ Tambah")).clicked()
                                && !self.audio_model_input.trim().is_empty()
                            {
                                let m = self.audio_model_input.trim().to_string();
                                if !settings.audio_fallback_models.contains(&m) {
                                    settings.audio_fallback_models.push(m);
                                    state.store.update_settings(json!({
                                        "audioFallbackModels": settings.audio_fallback_models
                                    }));
                                }
                                self.audio_model_input.clear();
                            }
                        });
                        ui.add_space(4.0);
                        let mut a_changed = false;
                        let alen = settings.audio_fallback_models.len();
                        let mut a_swap = None;
                        let mut a_rem = None;
                        for (i, am) in settings.audio_fallback_models.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{}. {am}", i + 1))
                                        .monospace()
                                        .size(11.0)
                                        .color(text_primary(palette)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("x").clicked() {
                                            a_rem = Some(i);
                                        }
                                        if i + 1 < alen && ui.small_button("v").clicked() {
                                            a_swap = Some((i, i + 1));
                                        }
                                        if i > 0 && ui.small_button("^").clicked() {
                                            a_swap = Some((i, i - 1));
                                        }
                                    },
                                );
                            });
                        }
                        if let Some((a, b)) = a_swap {
                            settings.audio_fallback_models.swap(a, b);
                            a_changed = true;
                        }
                        if let Some(r) = a_rem {
                            settings.audio_fallback_models.remove(r);
                            a_changed = true;
                        }
                        if a_changed {
                            state.store.update_settings(json!({
                                "audioFallbackModels": settings.audio_fallback_models
                            }));
                        }
                    });
                    }
                });
            });
    }

    fn render_quota(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        port: u16,
        logos: Option<&LogoTextures>,
        palette: &ThemePalette,
    ) {
        let conns = state.store.list_connections();
        let history = state.store.get_usage_history(500);
        let now_secs = now_epoch_secs();
        let refreshing_all = self.active_tasks.contains("quota_all");

        if self.quota_auto_refresh && !conns.is_empty() {
            let now_inst = Instant::now();
            let due = self
                .quota_next_refresh_at
                .map(|t| now_inst >= t)
                .unwrap_or(true);
            if due && !refreshing_all {
                let ids: Vec<String> = conns.iter().map(|c| c.id.clone()).collect();
                self.spawn_quota_all(ui.ctx().clone(), port, ids);
                self.quota_next_refresh_at = Some(now_inst + Duration::from_secs(60));
            }
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(self.tr("QUOTA TRACKER", "PELACAK KUOTA"))
                    .size(16.0)
                    .color(text_primary(palette))
                    .strong(),
            );
            ui.add_space(10.0);
            let btn_lbl = if refreshing_all {
                self.tr("Refreshing...", "Menyegarkan...")
            } else {
                self.tr("Refresh All Live", "Segarkan Semua")
            };
            if ui
                .add_enabled(
                    !refreshing_all && !conns.is_empty(),
                    egui::Button::new(btn_lbl),
                )
                .clicked()
            {
                let ids: Vec<String> = conns.iter().map(|c| c.id.clone()).collect();
                self.spawn_quota_all(ui.ctx().clone(), port, ids);
                if self.quota_auto_refresh {
                    self.quota_next_refresh_at = Some(Instant::now() + Duration::from_secs(60));
                }
            }
            let auto_lbl = if self.quota_auto_refresh {
                let rem = self
                    .quota_next_refresh_at
                    .map(|t| t.saturating_duration_since(Instant::now()).as_secs())
                    .unwrap_or(60);
                format!("Auto-Refresh ({rem}s)")
            } else {
                self.tr("Auto-Refresh (60s)", "Segarkan Otomatis (60d)")
                    .to_string()
            };
            if ui
                .checkbox(&mut self.quota_auto_refresh, auto_lbl)
                .changed()
            {
                self.quota_next_refresh_at = if self.quota_auto_refresh {
                    Some(Instant::now() + Duration::from_secs(60))
                } else {
                    None
                };
            }
            ui.separator();
            ui.label(
                RichText::new(self.tr("Sort:", "Urut:"))
                    .size(11.5)
                    .color(palette.muted),
            );
            let lbl_name = self.tr("Name", "Nama");
            let lbl_rem = self.tr("Remaining", "Tersisa");
            let lbl_stat = self.tr("Status", "Status");
            let lbl_cmp = self.tr("Compact", "Ringkas");
            ui.selectable_value(&mut self.quota_sort, QuotaSort::Name, lbl_name);
            ui.selectable_value(&mut self.quota_sort, QuotaSort::Remaining, lbl_rem);
            ui.selectable_value(&mut self.quota_sort, QuotaSort::Errors, lbl_stat);
            ui.checkbox(&mut self.quota_compact, lbl_cmp);
        });

        ui.add_space(6.0);
        let mut unique_provs: Vec<String> = conns
            .iter()
            .map(|c| c.provider.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        unique_provs.sort();
        let quota_search_hint = self.tr(
            "Search account or provider...",
            "Cari akun atau penyedia...",
        );
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.quota_search)
                    .hint_text(quota_search_hint)
                    .desired_width(210.0),
            );
            let prov_sel_text = if self.quota_provider_filter.is_empty() {
                self.tr("All Providers", "Semua Penyedia").to_string()
            } else {
                self.quota_provider_filter.clone()
            };
            let all_provs_lbl = self.tr("All Providers", "Semua Penyedia").to_string();
            egui::ComboBox::from_id_salt("quota_provider_filter_cb")
                .selected_text(&prov_sel_text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.quota_provider_filter,
                        String::new(),
                        &all_provs_lbl,
                    );
                    for p in &unique_provs {
                        ui.selectable_value(&mut self.quota_provider_filter, p.clone(), p);
                    }
                });
            for (idx, lbl) in [
                (0, self.tr("All", "Semua")),
                (1, self.tr("Active", "Aktif")),
                (2, self.tr("Depleted", "Habis")),
                (3, self.tr("Error", "Galat")),
            ] {
                ui.selectable_value(&mut self.quota_status_filter, idx, lbl);
            }
        });

        ui.add_space(10.0);
        let total_conns = conns.len() as u64;
        let active_conns = conns.iter().filter(|c| c.is_active).count() as u64;
        let cooldown_conns = conns
            .iter()
            .filter(|c| c.rate_limited_until.is_some_and(|u| u > now_secs))
            .count() as u64;
        let error_conns = conns
            .iter()
            .filter(|c| {
                c.last_error
                    .as_deref()
                    .is_some_and(|e| !e.trim().is_empty())
            })
            .count() as u64;

        let total_conns_s = fmt_num(total_conns);
        let active_conns_s = fmt_num(active_conns);
        let cooldown_conns_s = fmt_num(cooldown_conns);
        let error_conns_s = fmt_num(error_conns);
        render_kpi_cards_grid(
            ui,
            4,
            &[
                (
                    self.tr("ACCOUNTS", "AKUN"),
                    &total_conns_s,
                    None,
                    text_primary(palette),
                ),
                (
                    self.tr("ACTIVE", "AKTIF"),
                    &active_conns_s,
                    None,
                    color_green(palette),
                ),
                (
                    self.tr("IN COOLDOWN", "DALAM JEDA"),
                    &cooldown_conns_s,
                    None,
                    color_amber(palette),
                ),
                (
                    self.tr("ERRORS", "GALAT"),
                    &error_conns_s,
                    None,
                    color_red(palette),
                ),
            ],
            palette,
        );

        if let Some(cid) = self.auto_ping_conn_id.clone() {
            let mut open = true;
            egui::Window::new("Auto-Ping Schedule")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.set_min_width(340.0);
                    ui.label(
                        RichText::new(format!("Connection: {cid}"))
                            .size(11.5)
                            .color(palette.muted)
                            .monospace(),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Interval (seconds):");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.auto_ping_interval_buf)
                                .desired_width(90.0),
                        );
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Save Schedule").clicked() {
                            let secs = self
                                .auto_ping_interval_buf
                                .trim()
                                .parse::<u64>()
                                .unwrap_or(300)
                                .max(30);
                            self.auto_ping_schedules.insert(cid.clone(), secs);
                            state.store.update_settings(json!({
                                "autoPingSchedules": self.auto_ping_schedules
                            }));
                            self.notify(
                                ToastLevel::Success,
                                format!("Auto-ping set to {secs}s for {cid}"),
                            );
                            self.auto_ping_conn_id = None;
                        }
                        if ui.button("Disable").clicked() {
                            self.auto_ping_schedules.remove(&cid);
                            state.store.update_settings(json!({
                                "autoPingSchedules": self.auto_ping_schedules
                            }));
                            self.notify(ToastLevel::Info, format!("Auto-ping disabled for {cid}"));
                            self.auto_ping_conn_id = None;
                        }
                    });
                });
            if !open {
                self.auto_ping_conn_id = None;
            }
        }

        ui.add_space(12.0);
        if conns.is_empty() {
            egui::Frame::none()
                .fill(surface_card(palette))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(Rounding::same(10.0))
                .inner_margin(egui::Margin::same(18.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(self.tr(
                            "No provider accounts configured yet. Add an OAuth or API Key connection in Providers to monitor real-time quota and rate-limit resets.",
                            "Belum ada akun penyedia terkonfigurasi. Tambahkan koneksi OAuth atau API Key di Penyedia untuk memantau kuota dan jeda batas permintaan.",
                        ))
                        .size(12.5)
                        .color(palette.muted),
                    );
                    ui.add_space(8.0);
                    if ui
                        .button(self.tr("Go to Providers", "Buka Penyedia"))
                        .clicked()
                    {
                        self.section = RouterSection::Providers;
                    }
                });
            return;
        }

        let mut prov_usage: HashMap<String, (u64, u64)> = HashMap::new();
        for entry in &history {
            let e = prov_usage.entry(entry.provider.clone()).or_insert((0, 0));
            e.0 += 1;
            e.1 += entry.total_tokens;
        }

        let qq = self.quota_search.trim().to_ascii_lowercase();
        let mut sorted: Vec<ProviderConnection> = conns
            .into_iter()
            .filter(|c| {
                if !self.quota_provider_filter.is_empty()
                    && !c.provider.eq_ignore_ascii_case(&self.quota_provider_filter)
                {
                    return false;
                }
                if !qq.is_empty()
                    && !c.provider.to_ascii_lowercase().contains(&qq)
                    && !c.display_label().to_ascii_lowercase().contains(&qq)
                {
                    return false;
                }
                let pct = quota_remaining_pct(self.quota_reports.get(&c.id));
                let has_err = c
                    .last_error
                    .as_deref()
                    .is_some_and(|e| !e.trim().is_empty())
                    || c.rate_limited_until.is_some_and(|u| u > now_secs)
                    || self
                        .quota_reports
                        .get(&c.id)
                        .and_then(|r| r["remoteError"].as_str())
                        .is_some();
                match self.quota_status_filter {
                    1 => c.is_active && !has_err,
                    2 => {
                        pct.is_some_and(|p| p <= 10.0)
                            || c.rate_limited_until.is_some_and(|u| u > now_secs)
                    }
                    3 => has_err,
                    _ => true,
                }
            })
            .collect();
        match self.quota_sort {
            QuotaSort::Name => {
                sorted.sort_by(|a, b| {
                    a.provider
                        .cmp(&b.provider)
                        .then_with(|| a.display_label().cmp(b.display_label()))
                });
            }
            QuotaSort::Remaining => {
                sorted.sort_by(|a, b| {
                    let ra = quota_remaining_pct(self.quota_reports.get(&a.id)).unwrap_or(-1.0);
                    let rb = quota_remaining_pct(self.quota_reports.get(&b.id)).unwrap_or(-1.0);
                    rb.total_cmp(&ra)
                });
            }
            QuotaSort::Errors => {
                sorted.sort_by_key(|c| {
                    if c.rate_limited_until.is_some_and(|u| u > now_secs) {
                        0
                    } else if c.last_error.as_deref().is_some_and(|e| !e.is_empty()) {
                        1
                    } else if !c.is_active {
                        2
                    } else {
                        3
                    }
                });
            }
        }

        for conn in &sorted {
            let report = self.quota_reports.get(&conn.id).cloned();
            let loading_one = self.active_tasks.contains(&format!("quota:{}", conn.id));
            let cooldown_rem = conn
                .rate_limited_until
                .filter(|&u| u > now_secs)
                .map(|u| u - now_secs);
            let (local_reqs, local_toks) =
                prov_usage.get(&conn.provider).copied().unwrap_or((0, 0));
            let pad = if self.quota_compact { 9.0 } else { 14.0 };

            egui::Frame::none()
                .fill(surface_card(palette))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(pad))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(tex) = logos.and_then(|l| l.provider_icon(&conn.provider)) {
                            ui.add(
                                egui::Image::new(&tex)
                                    .fit_to_exact_size(Vec2::splat(20.0))
                                    .rounding(Rounding::same(4.0)),
                            );
                        }
                        ui.label(
                            RichText::new(conn.display_label())
                                .size(13.0)
                                .color(text_primary(palette))
                                .strong(),
                        );
                        ui.label(
                            RichText::new(format!("({})", conn.provider))
                                .size(11.5)
                                .color(palette.muted)
                                .monospace(),
                        );
                        status_pill(ui, &conn.auth_type, color_blue(palette), palette);
                        let (st_txt, st_col) = if let Some(sec) = cooldown_rem {
                            (format!("Cooldown {sec}s"), color_amber(palette))
                        } else if !conn.is_active {
                            (
                                self.tr("Disabled", "Nonaktif").to_string(),
                                palette.muted,
                            )
                        } else if conn.last_error.as_deref().is_some_and(|e| !e.is_empty()) {
                            (
                                self.tr("Error", "Galat").to_string(),
                                color_red(palette),
                            )
                        } else {
                            (
                                self.tr("Healthy", "Sehat").to_string(),
                                color_green(palette),
                            )
                        };
                        status_pill(ui, &st_txt, st_col, palette);

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button(self.tr("Manage", "Kelola"))
                                .clicked()
                            {
                                self.selected_provider = Some(conn.provider.clone());
                                self.section = RouterSection::Providers;
                            }
                            let sched_lbl = if let Some(s) = self.auto_ping_schedules.get(&conn.id) {
                                format!("Auto-Ping ({s}s)")
                            } else {
                                "Auto-Ping".to_string()
                            };
                            if ui.small_button(sched_lbl).clicked() {
                                self.auto_ping_interval_buf = self
                                    .auto_ping_schedules
                                    .get(&conn.id)
                                    .copied()
                                    .unwrap_or(300)
                                    .to_string();
                                self.auto_ping_conn_id = Some(conn.id.clone());
                            }
                            if ui
                                .small_button(self.tr("Reset Codex Credits", "Reset Kredit Codex"))
                                .clicked()
                            {
                                state.store.clear_account_error(&conn.id);
                                let cid = conn.id.clone();
                                std::thread::spawn(move || {
                                    let url = format!("http://127.0.0.1:{port}/api/usage/{cid}/codex-reset-credits");
                                    let _ = local_http_post_json(&url, &json!({}), None, 5);
                                });
                                self.notify(
                                    ToastLevel::Success,
                                    format!("Codex credits reset for {}", conn.display_label()),
                                );
                            }
                            if ui
                                .small_button(self.tr("Reset Claude Usage", "Reset Penggunaan Claude"))
                                .clicked()
                            {
                                state.store.clear_account_error(&conn.id);
                                let cid = conn.id.clone();
                                std::thread::spawn(move || {
                                    let url = format!("http://127.0.0.1:{port}/api/usage/{cid}/claude-reset");
                                    let _ = local_http_post_json(&url, &json!({}), None, 5);
                                });
                                self.notify(
                                    ToastLevel::Success,
                                    format!("Claude usage reset for {}", conn.display_label()),
                                );
                            }
                            let r_lbl = if loading_one {
                                self.tr("Checking...", "Memeriksa...")
                            } else {
                                self.tr("Refresh", "Segarkan")
                            };
                            if ui
                                .add_enabled(!loading_one, egui::Button::new(r_lbl).small())
                                .clicked()
                            {
                                self.spawn_quota_single(
                                    ui.ctx().clone(),
                                    port,
                                    conn.id.clone(),
                                );
                            }
                        });
                    });

                    ui.add_space(6.0);
                    let windows_arr = report
                        .as_ref()
                        .and_then(|r| r["quota"]["windows"].as_array())
                        .cloned()
                        .unwrap_or_default();

                    if !windows_arr.is_empty() {
                        for win in &windows_arr {
                            let w_lbl = win["label"].as_str().unwrap_or("Quota");
                            let w_pct = win["percentRemaining"].as_f64().unwrap_or(0.0);
                            let w_reset = win["resetsAt"]
                                .as_str()
                                .map(format_reset_countdown)
                                .unwrap_or_default();
                            let frac = (w_pct / 100.0).clamp(0.0, 1.0) as f32;
                            let bar_col = if frac > 0.45 {
                                color_green(palette)
                            } else if frac > 0.15 {
                                color_amber(palette)
                            } else {
                                color_red(palette)
                            };
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(w_lbl)
                                        .size(10.8)
                                        .color(text_primary(palette))
                                        .monospace(),
                                );
                                ui.label(
                                    RichText::new(format!("{w_pct:.0}%"))
                                        .size(10.8)
                                        .color(bar_col)
                                        .strong(),
                                );
                                if !w_reset.is_empty() {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(&w_reset)
                                                    .size(10.2)
                                                    .color(palette.muted),
                                            );
                                        },
                                    );
                                }
                            });
                            let bar_h = 7.0;
                            let (bar_rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width().max(120.0), bar_h),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(
                                bar_rect,
                                Rounding::same(3.5),
                                surface_code(palette),
                            );
                            let fill_rect = Rect::from_min_size(
                                bar_rect.min,
                                Vec2::new((bar_rect.width() * frac).max(2.0), bar_h),
                            );
                            ui.painter()
                                .rect_filled(fill_rect, Rounding::same(3.5), bar_col);
                            ui.add_space(4.0);
                        }
                    } else if let Some(pct) = quota_remaining_pct(report.as_ref()) {
                        let frac = (pct / 100.0).clamp(0.0, 1.0) as f32;
                        let bar_col = if frac > 0.45 {
                            color_green(palette)
                        } else if frac > 0.15 {
                            color_amber(palette)
                        } else {
                            color_red(palette)
                        };
                        let bar_h = 8.0;
                        let (bar_rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width().max(120.0), bar_h),
                            Sense::hover(),
                        );
                        ui.painter()
                            .rect_filled(bar_rect, Rounding::same(4.0), surface_code(palette));
                        let fill_rect = Rect::from_min_size(
                            bar_rect.min,
                            Vec2::new((bar_rect.width() * frac).max(2.0), bar_h),
                        );
                        ui.painter()
                            .rect_filled(fill_rect, Rounding::same(4.0), bar_col);
                        ui.add_space(4.0);
                    }

                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{}: {} reqs · {} tokens",
                                self.tr("Local Usage", "Penggunaan Lokal"),
                                fmt_num(local_reqs),
                                fmt_num(local_toks)
                            ))
                            .size(11.0)
                            .color(palette.muted),
                        );
                        if let Some(ref rep) = report {
                            if let Some(rem) = rep["quota"]["remaining"].as_f64() {
                                let lim = rep["quota"]["limit"].as_f64().unwrap_or(0.0);
                                let unit = rep["quota"]["unit"].as_str().unwrap_or("");
                                ui.label(
                                    RichText::new(format!(
                                        "| {}: {:.2} / {:.2} {}",
                                        self.tr("Live Quota", "Kuota Langsung"),
                                        rem,
                                        lim,
                                        unit
                                    ))
                                    .size(11.0)
                                    .color(color_green(palette))
                                    .strong(),
                                );
                                if let Some(rs) = rep["quota"]["resetsAt"].as_str() {
                                    let cd = format_reset_countdown(rs);
                                    if !cd.is_empty() {
                                        ui.label(
                                            RichText::new(format!("| {cd}"))
                                                .size(11.0)
                                                .color(color_blue(palette)),
                                        );
                                    }
                                }
                            } else if let Some(msg) = rep["remoteError"]
                                .as_str()
                                .or_else(|| rep["message"].as_str())
                            {
                                ui.label(
                                    RichText::new(format!("| {}", truncate_str(msg, 72)))
                                        .size(11.0)
                                        .color(color_amber(palette)),
                                );
                            }
                        } else if let Some(err) = conn.last_error.as_deref().filter(|s| !s.is_empty())
                        {
                            ui.label(
                                RichText::new(format!("| {}", truncate_str(err, 72)))
                                    .size(11.0)
                                    .color(color_red(palette)),
                            );
                        }
                    });
                });
            ui.add_space(6.0);
        }
    }

    fn render_token_saver(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        port: u16,
        palette: &ThemePalette,
    ) {
        let mut settings = state.store.get_settings();
        let history = state.store.get_usage_history(500);
        let rtk_snap = state.rtk_stats.snapshot();
        let mut total_prompt = 0_u64;
        let mut total_cached = 0_u64;
        let mut saved_usd = 0.0_f64;
        for entry in &history {
            total_prompt += entry.prompt_tokens;
            total_cached += entry.cached_tokens;
            if entry.cached_tokens > 0 {
                let (in_r, _, cache_r) = default_model_pricing(&entry.provider, &entry.model);
                let delta = (in_r - cache_r).max(0.0);
                saved_usd += (entry.cached_tokens as f64 / 1_000_000.0) * delta;
            }
        }
        let cache_hit_pct = if total_prompt > 0 {
            (total_cached as f64 / total_prompt as f64) * 100.0
        } else {
            0.0
        };

        ui.label(
            RichText::new(self.tr(
                "TOKEN SAVER & RTK COMPRESSION",
                "PENGHEMAT TOKEN & KOMPRESI RTK",
            ))
            .size(16.0)
            .color(text_primary(palette))
            .strong(),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(self.tr(
                "Reduce input and output token consumption with prompt caching, Caveman/Wenyan output mode, Ponytail context trimming, PXPIPE, Headroom, and 7 RTK tool-output filters.",
                "Kurangi konsumsi token masukan dan keluaran dengan cache prompt, mode Caveman/Wenyan, Ponytail, PXPIPE, Headroom, dan 7 filter keluaran alat RTK.",
            ))
            .size(12.0)
            .color(palette.muted),
        );
        ui.add_space(12.0);

        let cached_s = fmt_num(total_cached);
        let hit_sub = format!("{cache_hit_pct:.1}% hit rate");
        let saved_tok_s = fmt_num(rtk_snap.tokens_saved);
        let chars_sub = format!(
            "{} chars ({:.1}%)",
            fmt_num(rtk_snap.chars_saved),
            rtk_snap.savings_ratio_pct
        );
        let comp_px_s = format!(
            "{} / {}",
            fmt_num(rtk_snap.compressed_calls),
            fmt_num(rtk_snap.pxpipe_intercepted)
        );
        let headroom_sub = format!("Headroom: {} calls", rtk_snap.headroom_calls);
        let saved_usd_s = format!("${saved_usd:.4}");
        let filters_sub = format!(
            "{}/{} RTK filters",
            settings.rtk_filters.len(),
            ALL_RTK_FILTERS.len()
        );
        render_kpi_cards_grid(
            ui,
            4,
            &[
                (
                    self.tr("CACHED TOKENS", "TOKEN CACHE"),
                    &cached_s,
                    Some(&hit_sub),
                    color_blue(palette),
                ),
                (
                    self.tr("RTK/PXPIPE TOKENS SAVED", "TOKEN DIHEMAT RTK/PXPIPE"),
                    &saved_tok_s,
                    Some(&chars_sub),
                    color_green(palette),
                ),
                (
                    self.tr("COMPRESSED / PXPIPE", "TERKOMPRESI / PXPIPE"),
                    &comp_px_s,
                    Some(&headroom_sub),
                    color_purple(palette),
                ),
                (
                    self.tr("EST. CACHE SAVINGS", "EST. PENGHEMATAN"),
                    &saved_usd_s,
                    Some(&filters_sub),
                    color_amber(palette),
                ),
            ],
            palette,
        );

        ui.add_space(12.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(10.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr("CORE OPTIMIZATIONS", "OPTIMASI INTI"))
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(6.0);
                if ui
                    .checkbox(
                        &mut settings.token_saver_enabled,
                        self.tr(
                            "Enable Token Saver Pipeline (compact whitespace & redundant metadata)",
                            "Aktifkan Pipeline Penghemat Token (kompresi spasi & metadata berlebih)",
                        ),
                    )
                    .changed()
                {
                    state.store.update_settings(json!({
                        "tokenSaverEnabled": settings.token_saver_enabled
                    }));
                }
                if ui
                    .checkbox(
                        &mut settings.prompt_cache_enabled,
                        self.tr(
                            "Enable Prompt Caching (inject ephemeral cache breakpoints on supported providers)",
                            "Aktifkan Cache Prompt (sisipkan titik cache pada penyedia yang mendukung)",
                        ),
                    )
                    .changed()
                {
                    state.store.update_settings(json!({
                        "promptCacheEnabled": settings.prompt_cache_enabled
                    }));
                }
                if ui
                    .checkbox(
                        &mut settings.identity_sanitizer_enabled,
                        self.tr(
                            "Enable Dardcor Identity Sanitizer (normalize client headers and system prompts)",
                            "Aktifkan Pembersih Identitas Dardcor (normalisasi header klien dan prompt sistem)",
                        ),
                    )
                    .changed()
                {
                    state.store.update_settings(json!({
                        "identitySanitizerEnabled": settings.identity_sanitizer_enabled
                    }));
                }
            });

        ui.add_space(12.0);
        responsive_two_columns(ui, |col_idx, ui| {
            if col_idx == 0 {
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::same(14.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(self.tr("CAVEMAN OUTPUT MODE", "MODE KELUARAN CAVEMAN"))
                                .size(11.0)
                                .color(palette.muted)
                                .strong(),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(self.tr(
                                "Compress assistant verbosity while keeping technical precision.",
                                "Padatkan keluaran asisten tanpa mengurangi akurasi teknis.",
                            ))
                            .size(11.5)
                            .color(palette.muted),
                        );
                        ui.add_space(8.0);
                        let mut caveman_changed = false;
                        ui.horizontal_wrapped(|ui| {
                            for (val, lbl) in [
                                ("off", self.tr("Off", "Mati")),
                                ("lite", "Lite"),
                                ("full", "Full"),
                                ("ultra", "Ultra"),
                                ("wenyan-lite", "Wenyan Lite"),
                                ("wenyan", "Wenyan"),
                                ("wenyan-ultra", "Wenyan Ultra"),
                            ] {
                                let active = settings.caveman_mode.eq_ignore_ascii_case(val);
                                if ui.selectable_label(active, lbl).clicked() && !active {
                                    settings.caveman_mode = val.to_string();
                                    caveman_changed = true;
                                }
                            }
                        });
                        if caveman_changed {
                            state.store.update_settings(json!({
                                "cavemanMode": settings.caveman_mode
                            }));
                            self.status_msg =
                                format!("Caveman mode set to {}", settings.caveman_mode);
                        }
                    });
            } else {
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::same(14.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(self.tr("PONYTAIL CONTEXT TRIM", "PEMANGKASAN PONYTAIL"))
                            .size(11.0)
                            .color(palette.muted)
                            .strong(),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(self.tr(
                            "Prune stale middle conversation turns while preserving system & recent context.",
                            "Pangkas riwayat percakapan lama sambil menjaga prompt sistem dan konteks terbaru.",
                        ))
                        .size(11.5)
                        .color(palette.muted),
                    );
                    ui.add_space(8.0);
                    let mut pony_changed = false;
                    ui.horizontal_wrapped(|ui| {
                        for (val, lbl) in [
                            ("off", self.tr("Off", "Mati")),
                            ("light", self.tr("Light", "Ringan")),
                            ("balanced", self.tr("Balanced", "Seimbang")),
                            ("aggressive", self.tr("Aggressive", "Agresif")),
                        ] {
                            let active = settings.ponytail_mode.eq_ignore_ascii_case(val);
                            if ui.selectable_label(active, lbl).clicked() && !active {
                                settings.ponytail_mode = val.to_string();
                                pony_changed = true;
                            }
                        }
                    });
                    if pony_changed {
                        state.store.update_settings(json!({
                            "ponytailMode": settings.ponytail_mode
                        }));
                        self.status_msg = format!("Ponytail mode set to {}", settings.ponytail_mode);
                    }
                });
            }
        });

        ui.add_space(12.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(10.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            self.tr("RTK TOOL-OUTPUT FILTERS", "FILTER KELUARAN ALAT RTK"),
                        )
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(self.tr("Disable All", "Nonaktifkan Semua"))
                            .clicked()
                        {
                            settings.rtk_filters.clear();
                            state.store.update_settings(json!({ "rtkFilters": [] }));
                        }
                        if ui
                            .small_button(self.tr("Enable All", "Aktifkan Semua"))
                            .clicked()
                        {
                            settings.rtk_filters = ALL_RTK_FILTERS
                                .iter()
                                .map(|(id, _, _)| (*id).to_string())
                                .collect();
                            state.store.update_settings(json!({
                                "rtkFilters": settings.rtk_filters
                            }));
                        }
                    });
                });
                ui.add_space(8.0);

                let mut filters_changed = false;
                for (fid, title, desc) in ALL_RTK_FILTERS {
                    let mut enabled = settings.rtk_filters.iter().any(|x| x == fid);
                    ui.horizontal(|ui| {
                        if ui
                            .checkbox(&mut enabled, RichText::new(*title).strong())
                            .changed()
                        {
                            if enabled {
                                settings.rtk_filters.push((*fid).to_string());
                            } else {
                                settings.rtk_filters.retain(|x| x != fid);
                            }
                            filters_changed = true;
                        }
                        ui.label(
                            RichText::new(format!("({fid})"))
                                .size(10.5)
                                .color(palette.accent_bright)
                                .monospace(),
                        );
                        ui.label(RichText::new(*desc).size(11.5).color(palette.muted));
                    });
                    ui.add_space(3.0);
                }
                if filters_changed {
                    state.store.update_settings(json!({
                        "rtkFilters": settings.rtk_filters
                    }));
                }
            });

        ui.add_space(12.0);
        responsive_two_columns(ui, |col_idx, ui| {
            if col_idx == 0 {
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::same(14.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                self.tr("HEADROOM SMART CONTEXT", "KONTEKS CERDAS HEADROOM"),
                            )
                            .size(11.0)
                            .color(palette.muted)
                            .strong(),
                        );
                        ui.add_space(4.0);
                        let mut hr_enabled = settings
                            .extra
                            .get("headroomEnabled")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        if ui
                            .checkbox(
                                &mut hr_enabled,
                                self.tr(
                                    "Enable Headroom sidecar compression",
                                    "Aktifkan kompresi sidecar Headroom",
                                ),
                            )
                            .changed()
                        {
                            state.store.update_settings(json!({
                                "headroomEnabled": hr_enabled,
                                "headroomUrl": self.headroom_url_buf.trim()
                            }));
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("URL:").size(11.5).color(palette.muted));
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.headroom_url_buf)
                                        .desired_width(150.0),
                                )
                                .lost_focus()
                            {
                                state.store.update_settings(json!({
                                    "headroomUrl": self.headroom_url_buf.trim()
                                }));
                            }
                            ui.label(RichText::new("Timeout ms:").size(11.0).color(palette.muted));
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.headroom_timeout_buf)
                                        .desired_width(58.0),
                                )
                                .lost_focus()
                            {
                                let ms = self
                                    .headroom_timeout_buf
                                    .trim()
                                    .parse::<u64>()
                                    .unwrap_or(3000);
                                state.store.update_settings(json!({
                                    "headroomTimeoutMs": ms
                                }));
                            }
                            let testing_hr = self.active_tasks.contains("headroom_test");
                            if ui
                                .add_enabled(
                                    !testing_hr,
                                    egui::Button::new(if testing_hr {
                                        self.tr("Testing...", "Menguji...")
                                    } else {
                                        self.tr("Test Connection", "Uji Koneksi")
                                    })
                                    .small(),
                                )
                                .clicked()
                            {
                                let ms = self
                                    .headroom_timeout_buf
                                    .trim()
                                    .parse::<u64>()
                                    .unwrap_or(3000);
                                self.spawn_headroom_test(
                                    ui.ctx().clone(),
                                    port,
                                    self.headroom_url_buf.trim().to_string(),
                                    ms,
                                );
                            }
                        });
                        ui.add_space(4.0);
                        let mut hr_code_aware = settings
                            .extra
                            .get("headroomCodeAware")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(true);
                        let mut hr_kompress = settings
                            .extra
                            .get("headroomKompress")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        ui.horizontal_wrapped(|ui| {
                            if ui.checkbox(&mut hr_code_aware, "codeAware").changed() {
                                state
                                    .store
                                    .update_settings(json!({ "headroomCodeAware": hr_code_aware }));
                            }
                            if ui.checkbox(&mut hr_kompress, "kompress").changed() {
                                state
                                    .store
                                    .update_settings(json!({ "headroomKompress": hr_kompress }));
                            }
                        });
                        if let Some(ref res) = self.headroom_test_result {
                            let ok = res["reachable"].as_bool().unwrap_or(false);
                            let msg = if ok {
                                format!("Connected ({}ms)", res["latencyMs"].as_u64().unwrap_or(0))
                            } else {
                                format!(
                                    "Unreachable: {}",
                                    truncate_str(res["error"].as_str().unwrap_or("offline"), 42)
                                )
                            };
                            status_pill(
                                ui,
                                &msg,
                                if ok {
                                    color_green(palette)
                                } else {
                                    color_amber(palette)
                                },
                                palette,
                            );
                        }
                    });
            } else {
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::same(14.0))
                    .show(ui, |ui| {
                        let mut px_enabled = settings
                            .extra
                            .get("pxpipeEnabled")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    self.tr("PXPIPE LARGE-TOOL PIPE", "PIPA ALAT BESAR PXPIPE"),
                                )
                                .size(11.0)
                                .color(palette.muted)
                                .strong(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let badge = format_pxpipe_health_badge(
                                        px_enabled,
                                        rtk_snap.pxpipe_intercepted,
                                    );
                                    status_pill(
                                        ui,
                                        &badge,
                                        if px_enabled {
                                            color_green(palette)
                                        } else {
                                            color_amber(palette)
                                        },
                                        palette,
                                    );
                                },
                            );
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "Intercepted: {}  |  Saved ~{} tok ({:.1}%)",
                                fmt_num(rtk_snap.pxpipe_intercepted),
                                fmt_num(rtk_snap.tokens_saved),
                                rtk_snap.savings_ratio_pct
                            ))
                            .size(11.0)
                            .color(palette.muted),
                        );
                        ui.add_space(4.0);
                        if ui
                            .checkbox(
                                &mut px_enabled,
                                self.tr(
                                    "Enable PXPIPE large-payload offload",
                                    "Aktifkan pemangkasan muatan besar PXPIPE",
                                ),
                            )
                            .changed()
                        {
                            let min_chars: u64 =
                                self.pxpipe_min_buf.trim().parse().unwrap_or(25000);
                            state.store.update_settings(json!({
                                "pxpipeEnabled": px_enabled,
                                "pxpipeMinChars": min_chars
                            }));
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Min Chars:").size(11.5).color(palette.muted));
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut self.pxpipe_min_buf)
                                        .desired_width(82.0),
                                )
                                .lost_focus()
                            {
                                let min_chars: u64 =
                                    self.pxpipe_min_buf.trim().parse().unwrap_or(25000);
                                state
                                    .store
                                    .update_settings(json!({ "pxpipeMinChars": min_chars }));
                            }
                            for (lbl, val) in [
                                ("4K", 4000_u64),
                                ("10K", 10000),
                                ("25K", 25000),
                                ("50K", 50000),
                            ] {
                                if ui.small_button(lbl).clicked() {
                                    self.pxpipe_min_buf = val.to_string();
                                    state
                                        .store
                                        .update_settings(json!({ "pxpipeMinChars": val }));
                                }
                            }
                        });
                        ui.add_space(4.0);
                        let logs_btn = if self.pxpipe_logs_expanded {
                            self.tr("Hide PXPIPE/RTK Logs", "Sembunyikan Log PXPIPE/RTK")
                        } else {
                            self.tr("Show PXPIPE/RTK Logs", "Tampilkan Log PXPIPE/RTK")
                        };
                        if ui.small_button(logs_btn).clicked() {
                            self.pxpipe_logs_expanded = !self.pxpipe_logs_expanded;
                        }
                        if self.pxpipe_logs_expanded {
                            let all_logs = state.store.get_console_logs(50);
                            let px_logs = filter_pxpipe_logs(&all_logs);
                            ui.add_space(4.0);
                            egui::Frame::none()
                                .fill(palette.editor)
                                .rounding(Rounding::same(5.0))
                                .inner_margin(egui::Margin::same(6.0))
                                .show(ui, |ui| {
                                    if px_logs.is_empty() {
                                        ui.label(
                                            RichText::new("No PXPIPE / RTK optimization logs yet.")
                                                .size(10.5)
                                                .color(palette.muted),
                                        );
                                    } else {
                                        ScrollArea::vertical()
                                            .id_salt("pxpipe_logs_scroll")
                                            .max_height(100.0)
                                            .show(ui, |ui| {
                                                for entry in px_logs.iter().take(20) {
                                                    ui.label(
                                                        RichText::new(&entry.message)
                                                            .monospace()
                                                            .size(10.0)
                                                            .color(palette.text),
                                                    );
                                                }
                                            });
                                    }
                                });
                        }
                    });
            }
        });
    }

    fn render_cli_tools(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        port: u16,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        if !self.cli_tools_loaded && !self.active_tasks.contains("cli_scan") {
            self.spawn_cli_scan(ui.ctx().clone());
        }
        let scanning = self.active_tasks.contains("cli_scan");
        let tunnel_status = state.tunnel.get_status();
        let tunnel_url = tunnel_status.public_url.clone();
        let active_base_url = if self.cli_use_tunnel {
            tunnel_url
                .as_deref()
                .map(|u| format!("{}/v1", u.trim_end_matches('/')))
                .unwrap_or_else(|| format!("http://127.0.0.1:{port}/v1"))
        } else {
            format!("http://127.0.0.1:{port}/v1")
        };
        let all_keys = state.store.list_api_keys();
        let active_api_key = if !self.cli_selected_key_id.is_empty() {
            all_keys
                .iter()
                .find(|k| k.id == self.cli_selected_key_id)
                .map(|k| k.key.clone())
        } else {
            None
        }
        .or_else(|| all_keys.iter().find(|k| k.is_active).map(|k| k.key.clone()))
        .unwrap_or_else(|| "sk-dardcor-local".to_string());

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(self.tr("CLI TOOLS INTEGRATION", "INTEGRASI ALAT CLI"))
                    .size(16.0)
                    .color(text_primary(palette))
                    .strong(),
            );
            ui.add_space(10.0);
            let scan_lbl = if scanning {
                self.tr("Scanning...", "Memindai...")
            } else {
                self.tr("Rescan Installed", "Pindai Ulang")
            };
            if ui
                .add_enabled(!scanning, egui::Button::new(scan_lbl))
                .clicked()
            {
                self.spawn_cli_scan(ui.ctx().clone());
            }
            if ui
                .button(self.tr("Copy Base URL", "Salin URL Dasar"))
                .clicked()
            {
                events.push(RouterUiEvent::CopyText(active_base_url.clone()));
                self.status_msg = format!("Copied {active_base_url}");
            }
            if ui
                .selectable_label(
                    self.mcp_registry_open,
                    self.tr(
                        "MCP Marketplace / Cowork Registry",
                        "Pasar MCP / Registri Cowork",
                    ),
                )
                .clicked()
            {
                self.mcp_registry_open = !self.mcp_registry_open;
            }
        });

        if self.mcp_registry_open {
            let mut open = self.mcp_registry_open;
            egui::Window::new("MCP Marketplace / Cowork Registry")
                .collapsible(false)
                .resizable(true)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.set_min_width(520.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.mcp_registry_search)
                                .hint_text("Filter MCP servers...")
                                .desired_width(240.0),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Close").clicked() {
                                self.mcp_registry_open = false;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    let q = self.mcp_registry_search.trim().to_ascii_lowercase();
                    let servers = [
                        (
                            "filesystem",
                            "Filesystem MCP",
                            "Core",
                            "Read, write, and search local workspace files.",
                            "npx -y @modelcontextprotocol/server-filesystem .",
                        ),
                        (
                            "github",
                            "GitHub MCP",
                            "DevOps",
                            "Manage repositories, issues, and pull requests.",
                            "npx -y @modelcontextprotocol/server-github",
                        ),
                        (
                            "postgres",
                            "PostgreSQL MCP",
                            "Database",
                            "Schema inspection and SQL query execution.",
                            "npx -y @modelcontextprotocol/server-postgres",
                        ),
                        (
                            "playwright",
                            "Playwright MCP",
                            "Browser",
                            "Browser automation and DOM inspection.",
                            "npx -y @playwright/mcp@latest",
                        ),
                        (
                            "context7",
                            "Context7 Docs MCP",
                            "Knowledge",
                            "Up-to-date library documentation lookup.",
                            "npx -y @upstash/context7-mcp",
                        ),
                        (
                            "sequential-thinking",
                            "Sequential Thinking MCP",
                            "Reasoning",
                            "Structured multi-step problem decomposition.",
                            "npx -y @modelcontextprotocol/server-sequential-thinking",
                        ),
                    ];
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for (id, name, cat, desc, cmd) in servers {
                                if !q.is_empty()
                                    && !id.contains(&q)
                                    && !name.to_ascii_lowercase().contains(&q)
                                    && !cat.to_ascii_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                ui.horizontal_wrapped(|ui| {
                                    status_pill(ui, cat, color_purple(palette), palette);
                                    ui.label(
                                        RichText::new(name).strong().color(text_primary(palette)),
                                    );
                                    ui.label(RichText::new(desc).size(11.5).color(palette.muted));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("Copy Cmd").clicked() {
                                                events
                                                    .push(RouterUiEvent::CopyText(cmd.to_string()));
                                                self.notify(
                                                    ToastLevel::Success,
                                                    format!("Copied {name} command"),
                                                );
                                            }
                                        },
                                    );
                                });
                                ui.add_space(4.0);
                            }
                        });
                });
            if !open {
                self.mcp_registry_open = false;
            }
        }

        ui.add_space(8.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("Target Model:", "Model Target:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cli_model_override)
                            .desired_width(210.0)
                            .hint_text("openai/gpt-4o"),
                    );
                    let lbl_use_tun = self.tr("Use Public Tunnel URL", "Gunakan URL Tunnel Publik");
                    ui.checkbox(&mut self.cli_use_tunnel, lbl_use_tun);
                    ui.label(
                        RichText::new(&active_base_url)
                            .size(11.0)
                            .color(palette.accent_bright)
                            .monospace(),
                    );
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Codex Profile:")
                            .size(11.5)
                            .color(palette.muted),
                    );
                    let prev_codex = self.cli_codex_profile.clone();
                    egui::ComboBox::from_id_salt("cli_codex_profile_cb")
                        .selected_text(&self.cli_codex_profile)
                        .show_ui(ui, |ui| {
                            for p in ["default", "fast-mini", "deep-reasoning", "review-only"] {
                                ui.selectable_value(&mut self.cli_codex_profile, p.to_string(), p);
                            }
                        });
                    if self.cli_codex_profile != prev_codex {
                        state
                            .store
                            .update_settings(json!({ "codexProfile": self.cli_codex_profile }));
                        self.notify(
                            ToastLevel::Success,
                            format!("Codex profile: {}", self.cli_codex_profile),
                        );
                    }
                    ui.separator();
                    ui.label(
                        RichText::new("Hermes Profile:")
                            .size(11.5)
                            .color(palette.muted),
                    );
                    let prev_hermes = self.cli_hermes_profile.clone();
                    egui::ComboBox::from_id_salt("cli_hermes_profile_cb")
                        .selected_text(&self.cli_hermes_profile)
                        .show_ui(ui, |ui| {
                            for p in ["default", "researcher", "coder", "autonomous"] {
                                ui.selectable_value(&mut self.cli_hermes_profile, p.to_string(), p);
                            }
                        });
                    if self.cli_hermes_profile != prev_hermes {
                        state
                            .store
                            .update_settings(json!({ "hermesProfile": self.cli_hermes_profile }));
                        self.notify(
                            ToastLevel::Success,
                            format!("Hermes profile: {}", self.cli_hermes_profile),
                        );
                    }
                });
                ui.add_space(6.0);
                let hint_cli_s = self.tr("Filter 26 CLI tools...", "Saring 26 alat CLI...");
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.cli_search)
                            .hint_text(hint_cli_s)
                            .desired_width(220.0),
                    );
                    for (idx, lbl) in [
                        (0, self.tr("All", "Semua")),
                        (1, self.tr("Installed", "Terpasang")),
                        (2, self.tr("Configured", "Terkonfigurasi")),
                        (3, self.tr("Auto-Config", "Konfig Otomatis")),
                    ] {
                        ui.selectable_value(&mut self.cli_status_filter, idx, lbl);
                    }
                    let installed_cnt = self.cli_tools_cache.iter().filter(|t| t.installed).count();
                    let configured_cnt =
                        self.cli_tools_cache.iter().filter(|t| t.configured).count();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        status_pill(
                            ui,
                            &format!("{configured_cnt} configured"),
                            color_purple(palette),
                            palette,
                        );
                        status_pill(
                            ui,
                            &format!("{installed_cnt} installed"),
                            color_green(palette),
                            palette,
                        );
                        status_pill(
                            ui,
                            &format!("{} total", self.cli_tools_cache.len()),
                            color_blue(palette),
                            palette,
                        );
                    });
                });
            });

        ui.add_space(10.0);
        if self.cli_tools_cache.is_empty() {
            ui.label(
                RichText::new(if scanning {
                    self.tr(
                        "Detecting local CLI binaries...",
                        "Mendeteksi biner CLI lokal...",
                    )
                } else {
                    self.tr("No CLI tools loaded.", "Belum ada alat CLI dimuat.")
                })
                .size(12.0)
                .color(palette.muted),
            );
            return;
        }

        let q = self.cli_search.trim().to_lowercase();
        let filtered: Vec<CliToolInfo> = self
            .cli_tools_cache
            .iter()
            .filter(|t| {
                let match_q = q.is_empty()
                    || t.name.to_lowercase().contains(&q)
                    || t.id.to_lowercase().contains(&q)
                    || t.binary.to_lowercase().contains(&q);
                let match_f = match self.cli_status_filter {
                    1 => t.installed,
                    2 => t.configured,
                    3 => t.supports_auto_config,
                    _ => true,
                };
                match_q && match_f
            })
            .cloned()
            .collect();

        let mut trigger_rescan = false;
        for tool in &filtered {
            let is_expanded = self.expanded_cli_tool_id.as_deref() == Some(tool.id.as_str());
            let tid_lower = tool.id.to_ascii_lowercase();
            let is_claude = tid_lower.contains("claude");
            let is_codex = tid_lower.contains("codex");

            egui::Frame::none()
                .fill(surface_card(palette))
                .stroke(Stroke::new(
                    1.0_f32,
                    if is_expanded {
                        palette.accent
                    } else {
                        palette.border
                    },
                ))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(&tool.name)
                                .size(13.0)
                                .color(text_primary(palette))
                                .strong(),
                        );
                        ui.label(
                            RichText::new(format!("({})", tool.binary))
                                .size(11.0)
                                .color(palette.muted)
                                .monospace(),
                        );
                        status_pill(
                            ui,
                            if tool.installed {
                                self.tr("Installed", "Terpasang")
                            } else {
                                self.tr("Not Found", "Tidak Ada")
                            },
                            if tool.installed {
                                color_green(palette)
                            } else {
                                palette.muted
                            },
                            palette,
                        );
                        if tool.configured {
                            status_pill(
                                ui,
                                self.tr("Configured", "Terkonfigurasi"),
                                color_purple(palette),
                                palette,
                            );
                        }
                        status_pill(
                            ui,
                            &tool.config_type.to_uppercase(),
                            color_blue(palette),
                            palette,
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button(if is_expanded {
                                    self.tr("Hide Details", "Tutup Detail")
                                } else {
                                    self.tr("Details", "Detail")
                                })
                                .clicked()
                            {
                                self.expanded_cli_tool_id = if is_expanded {
                                    None
                                } else {
                                    Some(tool.id.clone())
                                };
                            }
                            let snippet = if is_claude {
                                format!(
                                    "ANTHROPIC_BASE_URL=http://127.0.0.1:{port}\nANTHROPIC_AUTH_TOKEN={active_api_key}\nANTHROPIC_DEFAULT_OPUS_MODEL={}\nANTHROPIC_DEFAULT_SONNET_MODEL={}\nANTHROPIC_DEFAULT_HAIKU_MODEL={}",
                                    self.cli_claude_opus_buf,
                                    self.cli_claude_sonnet_buf,
                                    self.cli_claude_haiku_buf
                                )
                            } else if is_codex {
                                format!(
                                    "OPENAI_BASE_URL={active_base_url}\nOPENAI_API_KEY={active_api_key}\nCODEX_MODEL={}",
                                    self.cli_codex_model_buf
                                )
                            } else {
                                format!(
                                    "OPENAI_BASE_URL={active_base_url}\nOPENAI_API_KEY={active_api_key}\nMODEL={}",
                                    self.cli_model_override
                                )
                            };
                            if ui
                                .small_button(self.tr("Copy Env", "Salin Env"))
                                .clicked()
                            {
                                events.push(RouterUiEvent::CopyText(snippet));
                                self.notify(
                                    ToastLevel::Success,
                                    format!("Copied env snippet for {}", tool.name),
                                );
                            }
                            if tool.supports_auto_config {
                                if tool.configured
                                    && ui.small_button(self.tr("Reset", "Reset")).clicked()
                                {
                                    match reset_cli_tool_config(&tool.id) {
                                        Ok(_) => {
                                            self.notify(
                                                ToastLevel::Info,
                                                format!("Reset {}", tool.name),
                                            );
                                            trigger_rescan = true;
                                        }
                                        Err(e) => {
                                            self.notify(
                                                ToastLevel::Error,
                                                format!("Reset failed: {e}"),
                                            );
                                        }
                                    }
                                }
                                if ui
                                    .small_button(self.tr("Apply Config", "Terapkan Konfig"))
                                    .clicked()
                                {
                                    let chosen_model = if is_claude {
                                        self.cli_claude_sonnet_buf.as_str()
                                    } else if is_codex {
                                        self.cli_codex_model_buf.as_str()
                                    } else {
                                        self.cli_model_override.as_str()
                                    };
                                    match apply_cli_tool_config(
                                        &tool.id,
                                        &active_base_url,
                                        &active_api_key,
                                        chosen_model,
                                    ) {
                                        Ok(_) => {
                                            self.notify(
                                                ToastLevel::Success,
                                                format!("Configured {} -> {}", tool.name, active_base_url),
                                            );
                                            trigger_rescan = true;
                                        }
                                        Err(e) => {
                                            self.notify(
                                                ToastLevel::Error,
                                                format!("Apply failed: {e}"),
                                            );
                                        }
                                    }
                                }
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("Config: {}", tool.config_path))
                                .size(10.5)
                                .color(palette.muted)
                                .monospace(),
                        );
                        if let Some(ref b) = tool.active_base_url {
                            ui.label(
                                RichText::new(format!("| Base: {b}"))
                                    .size(10.5)
                                    .color(palette.accent_bright)
                                    .monospace(),
                            );
                        }
                        if let Some(ref m) = tool.active_model {
                            ui.label(
                                RichText::new(format!("| Model: {m}"))
                                    .size(10.5)
                                    .color(color_green(palette))
                                    .monospace(),
                            );
                        }
                    });

                    if is_expanded {
                        ui.add_space(8.0);
                        egui::Frame::none()
                            .fill(surface_code(palette))
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::same(10.0))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(self.tr("API Key:", "Kunci API:"))
                                            .size(11.0)
                                            .color(palette.muted),
                                    );
                                    let sel_key_lbl = all_keys
                                        .iter()
                                        .find(|k| k.id == self.cli_selected_key_id)
                                        .map(|k| k.name.as_str())
                                        .unwrap_or("Auto (first active)");
                                    egui::ComboBox::from_id_salt(("cli_key_sel", &tool.id))
                                        .selected_text(sel_key_lbl)
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut self.cli_selected_key_id,
                                                String::new(),
                                                "Auto (first active)",
                                            );
                                            for k in &all_keys {
                                                ui.selectable_value(
                                                    &mut self.cli_selected_key_id,
                                                    k.id.clone(),
                                                    format!("{} ({})", k.name, mask_api_key(&k.key)),
                                                );
                                            }
                                        });
                                    ui.separator();
                                    ui.label(
                                        RichText::new(self.tr("Endpoint:", "Endpoint:"))
                                            .size(11.0)
                                            .color(palette.muted),
                                    );
                                    ui.selectable_value(
                                        &mut self.cli_use_tunnel,
                                        false,
                                        format!("Local (:{port})"),
                                    );
                                    let pub_tun_lbl =
                                        self.tr("Public Tunnel", "Tunnel Publik").to_string();
                                    ui.selectable_value(
                                        &mut self.cli_use_tunnel,
                                        true,
                                        &pub_tun_lbl,
                                    );
                                });

                                if is_claude {
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Claude Code Tier Mapping (Opus / Sonnet / Haiku):")
                                            .size(11.0)
                                            .color(palette.accent_bright)
                                            .strong(),
                                    );
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new("Opus:").size(10.8).color(palette.muted));
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.cli_claude_opus_buf)
                                                .desired_width(175.0),
                                        );
                                        ui.label(RichText::new("Sonnet:").size(10.8).color(palette.muted));
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.cli_claude_sonnet_buf)
                                                .desired_width(175.0),
                                        );
                                        ui.label(RichText::new("Haiku:").size(10.8).color(palette.muted));
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.cli_claude_haiku_buf)
                                                .desired_width(175.0),
                                        );
                                    });
                                } else if is_codex {
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("Codex Default Model:")
                                                .size(11.0)
                                                .color(palette.accent_bright),
                                        );
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.cli_codex_model_buf)
                                                .desired_width(220.0),
                                        );
                                    });
                                }

                                if !tool.supports_auto_config {
                                    ui.add_space(6.0);
                                    let guide = format!(
                                        "Manual Setup Guide for {}:\n1. Open {} settings -> Custom OpenAI Provider / Model Endpoints.\n2. Set Base URL to: {}\n3. Set API Key to: {}\n4. Set Model ID to: {}",
                                        tool.name,
                                        tool.name,
                                        active_base_url,
                                        mask_api_key(&active_api_key),
                                        self.cli_model_override
                                    );
                                    ui.label(
                                        RichText::new(&guide)
                                            .monospace()
                                            .size(10.8)
                                            .color(text_primary(palette)),
                                    );
                                    if ui
                                        .small_button(self.tr("Copy Setup Guide", "Salin Panduan"))
                                        .clicked()
                                    {
                                        let full_guide = guide
                                            .replace(&mask_api_key(&active_api_key), &active_api_key);
                                        events.push(RouterUiEvent::CopyText(full_guide));
                                        self.notify(ToastLevel::Success, "Copied manual setup guide");
                                    }
                                }
                            });
                    }
                });
            ui.add_space(6.0);
        }

        if trigger_rescan {
            self.spawn_cli_scan(ui.ctx().clone());
        }
    }

    fn render_translator(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        port: u16,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let sending = self.active_tasks.contains("translator_send");
        let formats = [
            WireFormat::OpenAiChat,
            WireFormat::AnthropicMessages,
            WireFormat::Gemini,
            WireFormat::OpenAiResponses,
            WireFormat::Ollama,
        ];

        let lbl_req_p = self.tr("Request Payload", "Muatan Permintaan");
        let lbl_resp_p = self.tr("Response Payload", "Muatan Respons");
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(self.tr("PROTOCOL TRANSLATOR", "PENERJEMAH PROTOKOL"))
                    .size(16.0)
                    .color(text_primary(palette))
                    .strong(),
            );
            ui.add_space(10.0);
            ui.selectable_value(&mut self.translator_direction_response, false, lbl_req_p);
            ui.selectable_value(&mut self.translator_direction_response, true, lbl_resp_p);
        });

        ui.add_space(8.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("From:", "Dari:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    egui::ComboBox::from_id_salt("tr_from_fmt")
                        .selected_text(wire_format_label(self.translator_from))
                        .show_ui(ui, |ui| {
                            for f in formats {
                                ui.selectable_value(
                                    &mut self.translator_from,
                                    f,
                                    wire_format_label(f),
                                );
                            }
                        });
                    if ui.small_button("<->").clicked() {
                        std::mem::swap(&mut self.translator_from, &mut self.translator_to);
                    }
                    ui.label(
                        RichText::new(self.tr("To:", "Ke:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    egui::ComboBox::from_id_salt("tr_to_fmt")
                        .selected_text(wire_format_label(self.translator_to))
                        .show_ui(ui, |ui| {
                            for f in formats {
                                ui.selectable_value(
                                    &mut self.translator_to,
                                    f,
                                    wire_format_label(f),
                                );
                            }
                        });
                    ui.separator();
                    ui.label(
                        RichText::new(self.tr("Model:", "Model:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.translator_model)
                            .desired_width(175.0),
                    );
                    ui.checkbox(&mut self.translator_stream, "Stream");
                });

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(self.tr("Translate Now", "Terjemahkan"))
                        .clicked()
                    {
                        match serde_json::from_str::<Value>(&self.translator_input) {
                            Ok(val) => {
                                let out = if self.translator_direction_response {
                                    ProtocolTranslator::translate_response(
                                        self.translator_from,
                                        self.translator_to,
                                        &val,
                                        &self.translator_model,
                                    )
                                } else {
                                    ProtocolTranslator::translate_request(
                                        self.translator_from,
                                        self.translator_to,
                                        &val,
                                        &self.translator_model,
                                        self.translator_stream,
                                    )
                                };
                                self.translator_output = serde_json::to_string_pretty(&out)
                                    .unwrap_or_else(|_| out.to_string());
                                self.status_msg = format!(
                                    "Translated {} -> {}",
                                    wire_format_label(self.translator_from),
                                    wire_format_label(self.translator_to)
                                );
                            }
                            Err(e) => {
                                self.translator_output = format!("JSON parse error: {e}");
                            }
                        }
                    }

                    let send_lbl = if sending {
                        self.tr("Sending...", "Mengirim...")
                    } else {
                        self.tr("Send Live to Gateway", "Kirim Langsung ke Gateway")
                    };
                    if ui
                        .add_enabled(
                            !sending && !self.translator_direction_response,
                            egui::Button::new(send_lbl),
                        )
                        .clicked()
                    {
                        match serde_json::from_str::<Value>(&self.translator_input) {
                            Ok(val) => {
                                self.spawn_translator_send(
                                    ui.ctx().clone(),
                                    port,
                                    self.translator_from,
                                    self.translator_model.clone(),
                                    val,
                                );
                            }
                            Err(e) => {
                                self.translator_live_reply = format!("JSON parse error: {e}");
                            }
                        }
                    }

                    if ui
                        .button(self.tr("Copy Output", "Salin Keluaran"))
                        .clicked()
                        && !self.translator_output.is_empty()
                    {
                        events.push(RouterUiEvent::CopyText(self.translator_output.clone()));
                        self.notify(ToastLevel::Success, "Copied translated JSON");
                    }

                    if ui.small_button(self.tr("Format JSON", "Format JSON")).clicked() {
                        match serde_json::from_str::<Value>(&self.translator_input) {
                            Ok(val) => {
                                self.translator_input = serde_json::to_string_pretty(&val)
                                    .unwrap_or_else(|_| self.translator_input.clone());
                                self.notify(ToastLevel::Success, "Formatted JSON payload");
                            }
                            Err(e) => {
                                self.notify(ToastLevel::Error, format!("Invalid JSON: {e}"));
                            }
                        }
                    }

                    if ui.small_button(self.tr("Save State", "Simpan")).clicked() {
                        state.store.save_translator_state(json!({
                            "from": wire_format_api_name(self.translator_from),
                            "to": wire_format_api_name(self.translator_to),
                            "model": self.translator_model,
                            "stream": self.translator_stream,
                            "responseMode": self.translator_direction_response,
                            "input": self.translator_input
                        }));
                        self.notify(ToastLevel::Success, "Saved translator playground state");
                    }
                    if ui.small_button(self.tr("Load Saved", "Muat")).clicked() {
                        let saved = state.store.get_translator_state();
                        if let Some(inp) = saved.get("input").and_then(|v| v.as_str()) {
                            self.translator_input = inp.to_string();
                        }
                        if let Some(m) = saved.get("model").and_then(|v| v.as_str()) {
                            self.translator_model = m.to_string();
                        }
                        if let Some(s) = saved.get("stream").and_then(|v| v.as_bool()) {
                            self.translator_stream = s;
                        }
                        if let Some(rm) = saved.get("responseMode").and_then(|v| v.as_bool()) {
                            self.translator_direction_response = rm;
                        }
                        self.notify(ToastLevel::Info, "Loaded saved translator state");
                    }

                    ui.separator();
                    ui.label(
                        RichText::new(self.tr("Sample:", "Contoh:"))
                            .size(11.0)
                            .color(palette.muted),
                    );
                    if ui.small_button("OpenAI").clicked() {
                        self.translator_from = WireFormat::OpenAiChat;
                        self.translator_direction_response = false;
                        self.translator_input = serde_json::to_string_pretty(&json!({
                            "model": self.translator_model,
                            "messages": [
                                {"role": "system", "content": "Be concise."},
                                {"role": "user", "content": "Explain Rust ownership in one sentence."}
                            ]
                        }))
                        .unwrap_or_default();
                    }
                    if ui.small_button("OpenAI Responses").clicked() {
                        self.translator_from = WireFormat::OpenAiResponses;
                        self.translator_direction_response = false;
                        self.translator_input = serde_json::to_string_pretty(&json!({
                            "model": "gpt-5.3-codex",
                            "instructions": "Be concise.",
                            "input": [
                                {"role": "user", "content": [{"type": "input_text", "text": "Hello from OpenAI Responses API."}]}
                            ]
                        }))
                        .unwrap_or_default();
                    }
                    if ui.small_button("Anthropic").clicked() {
                        self.translator_from = WireFormat::AnthropicMessages;
                        self.translator_direction_response = false;
                        self.translator_input = serde_json::to_string_pretty(&json!({
                            "model": "claude-sonnet-4-6",
                            "max_tokens": 256,
                            "system": "Be concise.",
                            "messages": [{"role": "user", "content": "Hello from Anthropic wire format."}]
                        }))
                        .unwrap_or_default();
                    }
                    if ui.small_button("Gemini").clicked() {
                        self.translator_from = WireFormat::Gemini;
                        self.translator_direction_response = false;
                        self.translator_input = serde_json::to_string_pretty(&json!({
                            "contents": [{"role": "user", "parts": [{"text": "Hello from Gemini format."}]}]
                        }))
                        .unwrap_or_default();
                    }
                    if ui.small_button("Ollama").clicked() {
                        self.translator_from = WireFormat::Ollama;
                        self.translator_direction_response = false;
                        self.translator_input = serde_json::to_string_pretty(&json!({
                            "model": "qwen2.5-coder:7b",
                            "stream": false,
                            "messages": [{"role": "user", "content": "Hello from local Ollama wire format."}]
                        }))
                        .unwrap_or_default();
                    }
                });
            });

        ui.add_space(10.0);
        responsive_two_columns(ui, |col_idx, ui| {
            if col_idx == 0 {
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "INPUT ({})",
                                wire_format_label(self.translator_from)
                            ))
                            .size(11.0)
                            .color(palette.muted)
                            .strong(),
                        );
                        ui.add_space(4.0);
                        ScrollArea::vertical()
                            .id_salt("translator_in_scroll")
                            .max_height(260.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut self.translator_input)
                                        .code_editor()
                                        .desired_rows(14)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                    });
            } else {
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "OUTPUT ({})",
                                wire_format_label(self.translator_to)
                            ))
                            .size(11.0)
                            .color(palette.muted)
                            .strong(),
                        );
                        ui.add_space(4.0);
                        ScrollArea::vertical()
                            .id_salt("translator_out_scroll")
                            .max_height(260.0)
                            .show(ui, |ui| {
                                let mut ro = if self.translator_output.is_empty() {
                                    self.tr(
                                        "Click 'Translate Now' to convert payload.",
                                        "Klik 'Terjemahkan' untuk mengonversi muatan.",
                                    )
                                    .to_string()
                                } else {
                                    self.translator_output.clone()
                                };
                                ui.add(
                                    egui::TextEdit::multiline(&mut ro)
                                        .code_editor()
                                        .desired_rows(14)
                                        .desired_width(f32::INFINITY)
                                        .interactive(false),
                                );
                            });
                    });
            }
        });

        if !self.translator_live_reply.is_empty() {
            ui.add_space(10.0);
            egui::Frame::none()
                .fill(surface_card(palette))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(self.tr("LIVE GATEWAY RESPONSE", "RESPONS GATEWAY LANGSUNG"))
                            .size(11.0)
                            .color(palette.accent_bright)
                            .strong(),
                    );
                    ui.add_space(4.0);
                    ScrollArea::vertical()
                        .id_salt("translator_live_scroll")
                        .max_height(180.0)
                        .show(ui, |ui| {
                            let mut live_ro = self.translator_live_reply.clone();
                            ui.add(
                                egui::TextEdit::multiline(&mut live_ro)
                                    .code_editor()
                                    .desired_rows(8)
                                    .desired_width(f32::INFINITY)
                                    .interactive(false),
                            );
                        });
                });
        }
    }

    fn render_media_providers(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        port: u16,
        logos: Option<&LogoTextures>,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let kinds = [
            (MediaKind::Embedding, "Embeddings", "Embedding"),
            (MediaKind::Image, "Images", "Gambar"),
            (MediaKind::Video, "Videos", "Video"),
            (MediaKind::Tts, "Text to Speech", "Teks ke Suara"),
            (MediaKind::Stt, "Speech to Text", "Suara ke Teks"),
            (MediaKind::WebSearch, "Web Search & Fetch", "Pencarian Web"),
            (MediaKind::SystemOne, "SystemOne", "SystemOne"),
        ];

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(self.tr("MEDIA & SPECIALTY ENDPOINTS", "ENDPOINT MEDIA & KHUSUS"))
                    .size(16.0)
                    .color(text_primary(palette))
                    .strong(),
            );
        });
        ui.add_space(6.0);
        let locale_id = self.locale_id;
        ui.horizontal_wrapped(|ui| {
            for (k, en, id) in kinds {
                ui.selectable_value(&mut self.media_kind, k, if locale_id { id } else { en });
            }
        });

        let endpoint_path = match self.media_kind {
            MediaKind::Embedding => "/v1/embeddings",
            MediaKind::Image => "/v1/images/generations",
            MediaKind::Video => "/v1/videos/generations",
            MediaKind::Tts => "/v1/audio/speech",
            MediaKind::Stt => "/v1/audio/transcriptions",
            MediaKind::WebSearch => {
                if self.media_web_use_fetch {
                    "/v1/web/fetch"
                } else {
                    "/v1/search"
                }
            }
            MediaKind::SystemOne => "/v1/systemone",
        };

        if self.media_try_last_kind != Some(self.media_kind) {
            self.media_try_last_kind = Some(self.media_kind);
            self.media_try_payload =
                default_media_payload(self.media_kind, self.media_web_use_fetch);
            self.media_try_response.clear();
        }

        let full_url = format!("http://127.0.0.1:{port}{endpoint_path}");
        ui.add_space(10.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    status_pill(ui, "POST", color_green(palette), palette);
                    ui.label(
                        RichText::new(&full_url)
                            .size(12.5)
                            .color(palette.accent_bright)
                            .monospace()
                            .strong(),
                    );
                    let use_fetch_lbl = self.tr("Use /v1/web/fetch", "Gunakan /v1/web/fetch");
                    if self.media_kind == MediaKind::WebSearch
                        && ui
                            .checkbox(&mut self.media_web_use_fetch, use_fetch_lbl)
                            .changed()
                    {
                        self.media_try_payload =
                            default_media_payload(self.media_kind, self.media_web_use_fetch);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(self.tr("Copy curl", "Salin curl"))
                            .clicked()
                        {
                            let compact = self.media_try_payload.replace('\n', " ");
                            let curl = format!(
                                "curl -X POST {full_url} -H \"Content-Type: application/json\" -d '{compact}'"
                            );
                            events.push(RouterUiEvent::CopyText(curl));
                            self.status_msg = format!("Copied curl for {endpoint_path}");
                        }
                        if ui
                            .small_button(self.tr("Copy URL", "Salin URL"))
                            .clicked()
                        {
                            events.push(RouterUiEvent::CopyText(full_url.clone()));
                            self.status_msg = format!("Copied {full_url}");
                        }
                    });
                });
            });

        ui.add_space(10.0);
        let conns = state.store.list_connections();
        let all_providers = state.registry.all();
        let matching_provs: Vec<_> = all_providers
            .iter()
            .filter(|p| provider_matches_media_kind(p, self.media_kind))
            .collect();

        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} ({})",
                        self.tr("SUPPORTED PROVIDERS", "PENYEDIA YANG DIDUKUNG"),
                        matching_provs.len()
                    ))
                    .size(11.0)
                    .color(palette.muted)
                    .strong(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    for prov in matching_provs.iter().take(24) {
                        let cfg_cnt = conns
                            .iter()
                            .filter(|c| c.provider.eq_ignore_ascii_case(&prov.id) && c.is_active)
                            .count();
                        let card_fill = if cfg_cnt > 0 {
                            palette.selection
                        } else {
                            surface_code(palette)
                        };
                        let resp = egui::Frame::none()
                            .fill(card_fill)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if let Some(tex) = logos.and_then(|l| l.provider_icon(&prov.id))
                                    {
                                        ui.add(
                                            egui::Image::new(&tex)
                                                .fit_to_exact_size(Vec2::splat(16.0))
                                                .rounding(Rounding::same(3.0)),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(&prov.name)
                                            .size(11.5)
                                            .color(text_primary(palette)),
                                    );
                                    if cfg_cnt > 0 {
                                        status_pill(
                                            ui,
                                            &format!("{cfg_cnt}"),
                                            color_green(palette),
                                            palette,
                                        );
                                    }
                                });
                            })
                            .response
                            .interact(Sense::click());
                        if resp.clicked() {
                            self.selected_provider = Some(prov.id.clone());
                            self.section = RouterSection::Providers;
                        }
                    }
                });
            });

        ui.add_space(10.0);
        let busy = self.active_tasks.contains("media_try");
        let active_key = state
            .store
            .list_api_keys()
            .into_iter()
            .find(|k| k.is_active)
            .map(|k| k.key);

        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.tr("TRY IT LIVE", "UJI LANGSUNG"))
                            .size(11.0)
                            .color(palette.muted)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let run_lbl = if busy {
                            self.tr("Sending...", "Mengirim...")
                        } else {
                            self.tr("Send Request", "Kirim Permintaan")
                        };
                        if ui.add_enabled(!busy, egui::Button::new(run_lbl)).clicked() {
                            match serde_json::from_str::<Value>(&self.media_try_payload) {
                                Ok(val) => {
                                    self.spawn_media_try_it(
                                        ui.ctx().clone(),
                                        port,
                                        endpoint_path.to_string(),
                                        val,
                                        active_key.clone(),
                                    );
                                }
                                Err(e) => {
                                    self.media_try_response = format!("Invalid JSON payload: {e}");
                                }
                            }
                        }
                    });
                });
                ui.add_space(6.0);
                responsive_two_columns(ui, |col_idx, ui| {
                    if col_idx == 0 {
                        ScrollArea::vertical()
                            .id_salt("media_req_scroll")
                            .max_height(190.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut self.media_try_payload)
                                        .code_editor()
                                        .desired_rows(9)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                    } else {
                        ScrollArea::vertical()
                            .id_salt("media_resp_scroll")
                            .max_height(190.0)
                            .show(ui, |ui| {
                                let mut resp_ro = if self.media_try_response.is_empty() {
                                    self.tr(
                                        "Response JSON will appear here.",
                                        "Respons JSON akan tampil di sini.",
                                    )
                                    .to_string()
                                } else {
                                    self.media_try_response.clone()
                                };
                                ui.add(
                                    egui::TextEdit::multiline(&mut resp_ro)
                                        .code_editor()
                                        .desired_rows(9)
                                        .desired_width(f32::INFINITY)
                                        .interactive(false),
                                );
                            });
                    }
                });
            });
    }

    fn render_proxy_pools(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        port: u16,
        palette: &ThemePalette,
    ) {
        let pools = state.store.list_proxy_pools();
        let conns = state.store.list_connections();

        let bulk_testing = self.active_tasks.contains("proxy_bulk_test");
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(self.tr("OUTBOUND PROXY POOLS", "KOLAM PROXY KELUAR"))
                    .size(16.0)
                    .color(text_primary(palette))
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        !bulk_testing && !pools.is_empty(),
                        egui::Button::new(if bulk_testing {
                            self.tr("Checking All...", "Memeriksa Semua...")
                        } else {
                            self.tr("Bulk Health Check All", "Uji Kesehatan Semua")
                        }),
                    )
                    .clicked()
                {
                    let ids: Vec<String> = pools.iter().map(|p| p.id.clone()).collect();
                    self.spawn_proxy_pool_bulk_test(ui.ctx().clone(), port, ids);
                }
                if ui
                    .button(self.tr("Cloud Relay Deploy", "Deploy Relay Cloud"))
                    .clicked()
                {
                    self.proxy_deploy_open = true;
                }
                if ui.button(self.tr("Batch Import", "Impor Massal")).clicked() {
                    self.proxy_batch_import_open = true;
                }
            });
        });

        if self.proxy_batch_import_open {
            let mut open = self.proxy_batch_import_open;
            egui::Window::new("Batch Import Proxy Pools")
                .collapsible(false)
                .resizable(true)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.set_min_width(440.0);
                    ui.label("Paste proxy URLs (one per line, optional Name|URL):");
                    ui.add(
                        egui::TextEdit::multiline(&mut self.proxy_batch_buf)
                            .desired_rows(5)
                            .desired_width(420.0),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Import All").clicked() {
                            let parsed = parse_proxy_batch_lines(&self.proxy_batch_buf);
                            let count = parsed.len();
                            for (name, url) in parsed {
                                state.store.upsert_proxy_pool(ProxyPoolRecord {
                                    id: String::new(),
                                    name,
                                    url,
                                    is_active: true,
                                    test_status: None,
                                    created_at: None,
                                    no_proxy: None,
                                    strict_proxy: false,
                                });
                            }
                            self.proxy_batch_buf.clear();
                            self.proxy_batch_import_open = false;
                            self.notify(
                                ToastLevel::Success,
                                format!("Imported {count} proxy pool(s)"),
                            );
                        }
                        if ui.button("Cancel").clicked() {
                            self.proxy_batch_import_open = false;
                        }
                    });
                });
            if !open {
                self.proxy_batch_import_open = false;
            }
        }

        if self.proxy_deploy_open {
            let mut open = self.proxy_deploy_open;
            egui::Window::new("Cloud Relay Deploy")
                .collapsible(false)
                .resizable(true)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.set_min_width(480.0);
                    let platforms = ["cloudflare", "deno", "netlify", "vercel"];
                    ui.horizontal(|ui| {
                        for (idx, p) in platforms.iter().enumerate() {
                            ui.selectable_value(&mut self.proxy_deploy_platform, idx, *p);
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Upstream URL:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.proxy_deploy_upstream)
                                .desired_width(280.0),
                        );
                        if ui.button("Generate").clicked() {
                            let plat = platforms[self.proxy_deploy_platform.min(3)];
                            let up = self.proxy_deploy_upstream.trim();
                            self.proxy_deploy_output = match plat {
                                "cloudflare" => format!(
                                    "export default {{\n  async fetch(req) {{\n    const u = new URL(req.url);\n    return fetch(\"{up}\" + u.pathname + u.search, req);\n  }}\n}};"
                                ),
                                "deno" => format!(
                                    "Deno.serve((req) => {{\n  const u = new URL(req.url);\n  return fetch(\"{up}\" + u.pathname + u.search, req);\n}});"
                                ),
                                "netlify" => format!(
                                    "export default async (req) => {{\n  const u = new URL(req.url);\n  return fetch(\"{up}\" + u.pathname + u.search, req);\n}};"
                                ),
                                _ => format!(
                                    "export const config = {{ runtime: \"edge\" }};\nexport default (req) => {{\n  const u = new URL(req.url);\n  return fetch(\"{up}\" + u.pathname + u.search, req);\n}};"
                                ),
                            };
                        }
                    });
                    if !self.proxy_deploy_output.is_empty() {
                        ui.add_space(6.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.proxy_deploy_output)
                                .code_editor()
                                .desired_rows(6)
                                .desired_width(460.0),
                        );
                    }
                });
            if !open {
                self.proxy_deploy_open = false;
            }
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(self.tr(
                "Create reusable HTTP, HTTPS, or SOCKS5 proxy pools and bind them per provider connection.",
                "Buat kolam proxy HTTP, HTTPS, atau SOCKS5 yang dapat dipasang ke setiap koneksi penyedia.",
            ))
            .size(12.0)
            .color(palette.muted),
        );
        ui.add_space(10.0);

        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                let heading = if self.editing_pool_id.is_some() {
                    self.tr("EDIT PROXY POOL", "UBAH KOLAM PROXY")
                } else {
                    self.tr("ADD PROXY POOL", "TAMBAH KOLAM PROXY")
                };
                ui.label(
                    RichText::new(heading)
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(6.0);
                let pool_name_hint = self.tr("Pool name (e.g. Corp US)", "Nama kolam");
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_pool_name)
                            .hint_text(pool_name_hint)
                            .desired_width(170.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_pool_url)
                            .hint_text("http://user:pass@proxy.example.com:8080 or socks5://...")
                            .desired_width(310.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_pool_no_proxy)
                            .hint_text("NO_PROXY (optional)")
                            .desired_width(150.0),
                    );
                    let strict_lbl = self.tr("Strict Proxy", "Proxy Ketat");
                    ui.checkbox(&mut self.new_pool_strict, strict_lbl);
                    let save_lbl = if self.editing_pool_id.is_some() {
                        self.tr("Update Pool", "Perbarui Kolam")
                    } else {
                        self.tr("Create Pool", "Buat Kolam")
                    };
                    if ui.button(save_lbl).clicked() {
                        let name = self.new_pool_name.trim().to_string();
                        let url = self.new_pool_url.trim().to_string();
                        let no_proxy_opt = {
                            let s = self.new_pool_no_proxy.trim();
                            if s.is_empty() {
                                None
                            } else {
                                Some(s.to_string())
                            }
                        };
                        if !name.is_empty() && !url.is_empty() {
                            if let Some(ref edit_id) = self.editing_pool_id.clone() {
                                state.store.update_proxy_pool(
                                    edit_id,
                                    Some(name.clone()),
                                    Some(url),
                                    None,
                                    None,
                                );
                                state.store.update_proxy_pool_options(
                                    edit_id,
                                    Some(no_proxy_opt),
                                    Some(self.new_pool_strict),
                                );
                                self.notify(
                                    ToastLevel::Success,
                                    format!("Updated proxy pool {name}"),
                                );
                                self.editing_pool_id = None;
                            } else {
                                state.store.upsert_proxy_pool(ProxyPoolRecord {
                                    id: String::new(),
                                    name: name.clone(),
                                    url,
                                    is_active: true,
                                    test_status: None,
                                    created_at: None,
                                    no_proxy: no_proxy_opt,
                                    strict_proxy: self.new_pool_strict,
                                });
                                self.notify(
                                    ToastLevel::Success,
                                    format!("Created proxy pool {name}"),
                                );
                            }
                            self.new_pool_name.clear();
                            self.new_pool_url.clear();
                            self.new_pool_no_proxy.clear();
                            self.new_pool_strict = false;
                        } else {
                            self.notify(
                                ToastLevel::Warning,
                                self.tr(
                                    "Name and Proxy URL are required",
                                    "Nama dan URL Proxy wajib diisi",
                                ),
                            );
                        }
                    }
                    if self.editing_pool_id.is_some()
                        && ui.button(self.tr("Cancel", "Batal")).clicked()
                    {
                        self.editing_pool_id = None;
                        self.new_pool_name.clear();
                        self.new_pool_url.clear();
                        self.new_pool_no_proxy.clear();
                        self.new_pool_strict = false;
                    }
                });
            });

        ui.add_space(10.0);
        if !pools.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Select All").clicked() {
                    for p in &pools {
                        self.selected_proxy_pool_ids.insert(p.id.clone());
                    }
                }
                if ui.small_button("Clear Selection").clicked() {
                    self.selected_proxy_pool_ids.clear();
                }
                let sel_count = self.selected_proxy_pool_ids.len();
                if ui
                    .add_enabled(sel_count > 0, egui::Button::new("Enable Selected").small())
                    .clicked()
                {
                    for p in &pools {
                        if self.selected_proxy_pool_ids.contains(&p.id) && !p.is_active {
                            state.store.toggle_proxy_pool(&p.id);
                        }
                    }
                }
                if ui
                    .add_enabled(sel_count > 0, egui::Button::new("Disable Selected").small())
                    .clicked()
                {
                    for p in &pools {
                        if self.selected_proxy_pool_ids.contains(&p.id) && p.is_active {
                            state.store.toggle_proxy_pool(&p.id);
                        }
                    }
                }
                if ui
                    .add_enabled(sel_count > 0, egui::Button::new("Delete Selected").small())
                    .clicked()
                {
                    let ids: Vec<String> = self.selected_proxy_pool_ids.drain().collect();
                    for id in ids {
                        state.store.delete_proxy_pool(&id);
                    }
                }
            });
            ui.add_space(6.0);
        }
        if pools.is_empty() {
            egui::Frame::none()
                .fill(surface_card(palette))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(16.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(self.tr(
                            "No proxy pools configured. Direct outbound connections are used unless Global Outbound Proxy is enabled in Settings.",
                            "Belum ada kolam proxy. Koneksi keluar langsung digunakan kecuali Proxy Keluar Global diaktifkan di Pengaturan.",
                        ))
                        .size(12.0)
                        .color(palette.muted),
                    );
                });
            return;
        }

        for pool in &pools {
            let bound_cnt = conns
                .iter()
                .filter(|c| c.proxy_pool_id() == Some(pool.id.as_str()))
                .count();
            let testing = self.active_tasks.contains(&format!("proxy:{}", pool.id));
            let outcome = self.pool_test_results.get(&pool.id).cloned();

            egui::Frame::none()
                .fill(surface_card(palette))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(12.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let mut is_sel = self.selected_proxy_pool_ids.contains(&pool.id);
                        if ui.checkbox(&mut is_sel, "").changed() {
                            if is_sel {
                                self.selected_proxy_pool_ids.insert(pool.id.clone());
                            } else {
                                self.selected_proxy_pool_ids.remove(&pool.id);
                            }
                        }
                        ui.label(
                            RichText::new(&pool.name)
                                .size(13.0)
                                .color(text_primary(palette))
                                .strong(),
                        );
                        status_pill(
                            ui,
                            if pool.is_active {
                                self.tr("Active", "Aktif")
                            } else {
                                self.tr("Inactive", "Nonaktif")
                            },
                            if pool.is_active {
                                color_green(palette)
                            } else {
                                palette.muted
                            },
                            palette,
                        );
                        status_pill(
                            ui,
                            &format!("{bound_cnt} bound"),
                            color_blue(palette),
                            palette,
                        );
                        if pool.strict_proxy {
                            status_pill(ui, "Strict", color_amber(palette), palette);
                        }
                        if let Some(res) = outcome {
                            let (txt, col) = if res.ok {
                                (
                                    format!("HTTP {} ({}ms)", res.status, res.latency_ms),
                                    color_green(palette),
                                )
                            } else {
                                (
                                    truncate_str(res.error.as_deref().unwrap_or("Failed"), 40),
                                    color_red(palette),
                                )
                            };
                            status_pill(ui, &txt, col, palette);
                        }

                        let confirming_del =
                            self.confirm_delete_pool_id.as_deref() == Some(pool.id.as_str());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if confirming_del {
                                if ui
                                    .small_button(
                                        RichText::new(self.tr("Confirm", "Konfirmasi"))
                                            .color(color_red(palette)),
                                    )
                                    .clicked()
                                {
                                    state.store.delete_proxy_pool(&pool.id);
                                    self.confirm_delete_pool_id = None;
                                    self.notify(
                                        ToastLevel::Warning,
                                        format!("Deleted proxy pool {}", pool.name),
                                    );
                                }
                                if ui.small_button(self.tr("Cancel", "Batal")).clicked() {
                                    self.confirm_delete_pool_id = None;
                                }
                            } else if ui.small_button(self.tr("Delete", "Hapus")).clicked() {
                                self.confirm_delete_pool_id = Some(pool.id.clone());
                            }
                            if ui.small_button(self.tr("Edit", "Ubah")).clicked() {
                                self.editing_pool_id = Some(pool.id.clone());
                                self.new_pool_name = pool.name.clone();
                                self.new_pool_url = pool.url.clone();
                                self.new_pool_no_proxy = pool.no_proxy.clone().unwrap_or_default();
                                self.new_pool_strict = pool.strict_proxy;
                            }
                            if ui
                                .small_button(if pool.is_active {
                                    self.tr("Disable", "Nonaktifkan")
                                } else {
                                    self.tr("Enable", "Aktifkan")
                                })
                                .clicked()
                            {
                                state.store.toggle_proxy_pool(&pool.id);
                            }
                            let t_lbl = if testing {
                                self.tr("Testing...", "Menguji...")
                            } else {
                                self.tr("Test", "Uji")
                            };
                            if ui
                                .add_enabled(!testing, egui::Button::new(t_lbl).small())
                                .clicked()
                            {
                                self.spawn_proxy_pool_test(ui.ctx().clone(), port, pool.id.clone());
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(&pool.url)
                                .size(11.0)
                                .color(palette.muted)
                                .monospace(),
                        );
                        if let Some(ref np) = pool.no_proxy {
                            ui.label(
                                RichText::new(format!("| NO_PROXY: {np}"))
                                    .size(10.8)
                                    .color(palette.accent_bright)
                                    .monospace(),
                            );
                        }
                    });
                });
            ui.add_space(6.0);
        }
    }

    fn render_skills(
        &mut self,
        ui: &mut egui::Ui,
        port: u16,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let base_url = format!("http://127.0.0.1:{port}");
        ui.label(
            RichText::new(self.tr(
                "AGENT SKILLS & GATEWAY PLAYBOOKS",
                "KEAHLIAN AGEN & PANDUAN GATEWAY",
            ))
            .size(16.0)
            .color(text_primary(palette))
            .strong(),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(self.tr(
                "Copy ready-to-use agent instructions for every Dardcor Router endpoint or inspect installed local SKILL.md files.",
                "Salin instruksi agen siap pakai untuk setiap endpoint Dardcor Router atau periksa berkas SKILL.md lokal.",
            ))
            .size(12.0)
            .color(palette.muted),
        );
        ui.add_space(10.0);

        responsive_two_columns(ui, |col_idx, col| {
            let stacked = should_stack_two_columns(col.available_width());
            for (i, (title, endpoint, desc, prompt_tpl)) in BUILTIN_ROUTER_SKILLS.iter().enumerate()
            {
                if !stacked && i % 2 != col_idx {
                    continue;
                }
                if stacked && col_idx == 1 {
                    continue;
                }
                let prompt = prompt_tpl.replace("{base}", &base_url);
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(12.0))
                    .show(col, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(*title)
                                    .size(12.5)
                                    .color(text_primary(palette))
                                    .strong(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    status_pill(ui, endpoint, color_purple(palette), palette);
                                },
                            );
                        });
                        ui.add_space(4.0);
                        ui.label(RichText::new(*desc).size(11.5).color(palette.muted));
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .small_button(self.tr("Copy Skill Prompt", "Salin Prompt Keahlian"))
                                .clicked()
                            {
                                events.push(RouterUiEvent::CopyText(prompt.clone()));
                                self.status_msg = format!("Copied skill prompt for {title}");
                            }
                            if ui
                                .small_button(self.tr("Copy Endpoint", "Salin Endpoint"))
                                .clicked()
                            {
                                let path_only =
                                    endpoint.split_whitespace().nth(1).unwrap_or(endpoint);
                                events.push(RouterUiEvent::CopyText(format!(
                                    "{base_url}{path_only}"
                                )));
                                self.status_msg = format!("Copied {base_url}{path_only}");
                            }
                        });
                    });
                col.add_space(8.0);
            }
        });

        ui.add_space(10.0);
        let local_skills = discover_local_skills();
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} ({})",
                        self.tr("LOCAL WORKSPACE & USER SKILLS", "KEAHLIAN LOKAL & PENGGUNA"),
                        local_skills.len()
                    ))
                    .size(11.0)
                    .color(palette.muted)
                    .strong(),
                );
                ui.add_space(6.0);
                if local_skills.is_empty() {
                    ui.label(
                        RichText::new(self.tr(
                            "No local SKILL.md folders detected in ~/.dardcor-code/skills or ~/.gemini/config/skills.",
                            "Tidak ada folder SKILL.md lokal terdeteksi di ~/.dardcor-code/skills atau ~/.gemini/config/skills.",
                        ))
                        .size(11.5)
                        .color(palette.muted),
                    );
                } else {
                    ui.horizontal_wrapped(|ui| {
                        for (name, path) in &local_skills {
                            let active = self
                                .selected_local_skill
                                .as_ref()
                                .is_some_and(|(n, _)| n == name);
                            if ui.selectable_label(active, name).clicked() {
                                let content = std::fs::read_to_string(path).unwrap_or_default();
                                self.selected_local_skill = Some((name.clone(), content));
                            }
                        }
                    });
                    if let Some((name, content)) = self.selected_local_skill.clone() {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&name)
                                    .size(12.0)
                                    .color(palette.accent_bright)
                                    .strong(),
                            );
                            if ui
                                .small_button(self.tr("Copy SKILL.md", "Salin SKILL.md"))
                                .clicked()
                            {
                                events.push(RouterUiEvent::CopyText(content.clone()));
                                self.status_msg = format!("Copied local skill {name}");
                            }
                        });
                        ScrollArea::vertical()
                            .id_salt("local_skill_preview")
                            .max_height(180.0)
                            .show(ui, |ui| {
                                let mut ro = content.clone();
                                ui.add(
                                    egui::TextEdit::multiline(&mut ro)
                                        .code_editor()
                                        .desired_rows(8)
                                        .desired_width(f32::INFINITY)
                                        .interactive(false),
                                );
                            });
                    }
                }
            });
    }

    fn render_console_log(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let now_secs = now_epoch_secs();
        let all_logs = state.store.get_console_logs(400);

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(self.tr("CONSOLE LOG", "LOG KONSOL"))
                    .size(16.0)
                    .color(text_primary(palette))
                    .strong(),
            );
            ui.add_space(8.0);
            for lvl in ["ALL", "INFO", "WARN", "ERROR", "DEBUG"] {
                let active = self.log_level_filter.eq_ignore_ascii_case(lvl);
                if ui.selectable_label(active, lvl).clicked() {
                    self.log_level_filter = lvl.to_string();
                }
            }
            let log_hint = self.tr("Filter log lines...", "Saring baris log...");
            let auto_scroll_lbl = self.tr("Auto-scroll", "Gulir otomatis");
            ui.add(
                egui::TextEdit::singleline(&mut self.log_search)
                    .hint_text(log_hint)
                    .desired_width(180.0),
            );
            ui.checkbox(&mut self.log_auto_scroll, auto_scroll_lbl);
        });

        let q = self.log_search.trim().to_lowercase();
        let filtered: Vec<_> = all_logs
            .iter()
            .filter(|e| {
                let lvl_ok = self.log_level_filter == "ALL"
                    || e.level.eq_ignore_ascii_case(&self.log_level_filter);
                let q_ok = q.is_empty() || e.message.to_lowercase().contains(&q);
                lvl_ok && q_ok
            })
            .collect();

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} / {} {}",
                    filtered.len(),
                    all_logs.len(),
                    self.tr("entries", "entri")
                ))
                .size(11.0)
                .color(palette.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(self.tr("Clear Logs", "Bersihkan Log"))
                    .clicked()
                {
                    state.store.clear_console_logs();
                    self.status_msg = "Cleared console logs".to_string();
                }
                if ui
                    .small_button(self.tr("Copy Visible", "Salin Tampil"))
                    .clicked()
                {
                    let joined: String = filtered
                        .iter()
                        .map(|e| format!("[{}] {}", e.level, e.message))
                        .collect::<Vec<_>>()
                        .join("\n");
                    events.push(RouterUiEvent::CopyText(joined));
                    self.status_msg = format!("Copied {} log line(s)", filtered.len());
                }
            });
        });

        ui.add_space(6.0);
        egui::Frame::none()
            .fill(surface_code(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(10.0))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("router_console_scroll")
                    .stick_to_bottom(self.log_auto_scroll)
                    .max_height(460.0)
                    .show(ui, |ui| {
                        if filtered.is_empty() {
                            ui.label(
                                RichText::new(self.tr(
                                    "No log entries recorded yet.",
                                    "Belum ada entri log tercatat.",
                                ))
                                .size(11.5)
                                .color(palette.muted),
                            );
                        } else {
                            for entry in &filtered {
                                let lvl_col = match entry.level.to_uppercase().as_str() {
                                    "ERROR" | "ERR" => color_red(palette),
                                    "WARN" | "WARNING" => color_amber(palette),
                                    "DEBUG" => palette.muted,
                                    _ => color_green(palette),
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(format_clock_or_rel(
                                            now_secs,
                                            entry.timestamp,
                                        ))
                                        .size(10.5)
                                        .color(palette.muted)
                                        .monospace(),
                                    );
                                    ui.label(
                                        RichText::new(format!("[{:5}]", entry.level))
                                            .size(10.5)
                                            .color(lvl_col)
                                            .monospace()
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new(&entry.message)
                                            .size(11.0)
                                            .color(text_primary(palette))
                                            .monospace(),
                                    );
                                });
                            }
                        }
                    });
            });
    }

    fn render_mitm(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        port: u16,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let is_running = self.mitm_proxy.is_active();
        let bound_addr = self
            .mitm_counters
            .bound_addr
            .lock()
            .ok()
            .and_then(|g| g.clone());
        let total = self.mitm_counters.total.load(Ordering::Relaxed);
        let intercepted = self.mitm_counters.intercepted.load(Ordering::Relaxed);
        let tunneled = self.mitm_counters.tunneled.load(Ordering::Relaxed);
        let starting = self.active_tasks.contains("mitm_start");

        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(self.tr("MITM INTERCEPT PROXY", "PROXY INTERSEPSI MITM"))
                    .size(16.0)
                    .color(text_primary(palette))
                    .strong(),
            );
            status_pill(
                ui,
                if is_running {
                    self.tr("Running", "Berjalan")
                } else {
                    self.tr("Stopped", "Berhenti")
                },
                if is_running {
                    color_green(palette)
                } else {
                    palette.muted
                },
                palette,
            );
        });
        ui.add_space(4.0);
        ui.label(
            RichText::new(self.tr(
                "Intercept outbound LLM traffic from desktop apps and redirect matched API hosts into the local Dardcor Router gateway.",
                "Intersepsi trafik LLM keluar dari aplikasi desktop dan alihkan host API yang cocok ke gateway Dardcor Router lokal.",
            ))
            .size(12.0)
            .color(palette.muted),
        );
        ui.add_space(6.0);
        egui::Frame::none()
            .fill(Color32::from_rgba_unmultiplied(245, 158, 11, 22))
            .stroke(Stroke::new(1.0_f32, color_amber(palette)))
            .rounding(Rounding::same(6.0))
            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr(
                        "Notice: Local TLS/MITM interception is intended for personal debugging and authorized local routing only. Review third-party provider Terms of Service before intercepting desktop clients.",
                        "Pemberitahuan: Intersepsi TLS/MITM lokal hanya untuk debugging pribadi dan routing lokal resmi. Tinjau Ketentuan Layanan penyedia sebelum mengintersepsi klien desktop.",
                    ))
                    .size(11.2)
                    .color(color_amber(palette)),
                );
            });
        ui.add_space(10.0);

        let tot_s = fmt_num(total);
        let int_s = fmt_num(intercepted);
        let tun_s = fmt_num(tunneled);
        render_kpi_cards_grid(
            ui,
            3,
            &[
                (
                    self.tr("TOTAL REQUESTS", "TOTAL PERMINTAAN"),
                    &tot_s,
                    None,
                    text_primary(palette),
                ),
                (
                    self.tr("INTERCEPTED -> ROUTER", "DIINTERSEPSI -> ROUTER"),
                    &int_s,
                    None,
                    color_purple(palette),
                ),
                (
                    self.tr("DIRECT TUNNELED", "TUNNEL LANGSUNG"),
                    &tun_s,
                    None,
                    color_blue(palette),
                ),
            ],
            palette,
        );

        ui.add_space(10.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("Bind Port:", "Port Bind:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    ui.add_enabled(
                        !is_running,
                        egui::TextEdit::singleline(&mut self.mitm_bind_port_buf)
                            .desired_width(72.0),
                    );
                    ui.label(
                        RichText::new(format!("-> 127.0.0.1:{port}"))
                            .size(11.5)
                            .color(palette.accent_bright)
                            .monospace(),
                    );
                    if is_running {
                        if ui.button(self.tr("Stop MITM", "Hentikan MITM")).clicked() {
                            self.stop_mitm_server();
                            self.status_msg = "MITM proxy stopped".to_string();
                        }
                    } else if ui
                        .add_enabled(
                            !starting,
                            egui::Button::new(self.tr("Start MITM Proxy", "Jalankan Proxy MITM")),
                        )
                        .clicked()
                    {
                        self.start_mitm_server(ui.ctx().clone(), port);
                    }
                    let addr_display = bound_addr
                        .clone()
                        .unwrap_or_else(|| format!("127.0.0.1:{}", self.mitm_bind_port_buf));
                    if ui
                        .small_button(self.tr("Copy HTTP_PROXY", "Salin HTTP_PROXY"))
                        .clicked()
                    {
                        events.push(RouterUiEvent::CopyText(format!(
                            "HTTP_PROXY=http://{addr_display}\nHTTPS_PROXY=http://{addr_display}"
                        )));
                        self.status_msg = format!("Copied proxy env for http://{addr_display}");
                    }
                });
            });

        ui.add_space(10.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr("LOCAL ROOT CA CERTIFICATE", "SERTIFIKAT ROOT CA LOKAL"))
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(6.0);
                let ca_dir = default_data_dir().join("mitm");
                let ca_cert_path = ca_dir.join("dardcor-ca.crt");
                let exists = ca_cert_path.exists();
                ui.horizontal_wrapped(|ui| {
                    status_pill(
                        ui,
                        if exists {
                            self.tr("Generated", "Tersedia")
                        } else {
                            self.tr("Not Generated", "Belum Dibuat")
                        },
                        if exists {
                            color_green(palette)
                        } else {
                            color_amber(palette)
                        },
                        palette,
                    );
                    if ui
                        .button(self.tr("Generate & Save CA", "Buat & Simpan CA"))
                        .clicked()
                    {
                        let cert = CaManager::generate_self_signed("Dardcor Code Local CA");
                        match CaManager::save_to_dir(&cert, &ca_dir) {
                            Ok(()) => {
                                self.ca_status =
                                    format!("Saved CA to {}", ca_cert_path.display());
                                self.status_msg = self.ca_status.clone();
                            }
                            Err(e) => {
                                self.ca_status = format!("CA save failed: {e}");
                                self.status_msg = self.ca_status.clone();
                            }
                        }
                    }
                    if exists
                        && ui
                            .small_button(self.tr("Export CA .crt", "Ekspor CA .crt"))
                            .clicked()
                    {
                        if let Some(dest) = rfd::FileDialog::new()
                            .set_file_name("dardcor-ca.crt")
                            .add_filter("X.509 Certificate", &["crt", "pem"])
                            .save_file()
                        {
                            match std::fs::copy(&ca_cert_path, &dest) {
                                Ok(_) => {
                                    self.ca_status = format!("Exported CA to {}", dest.display());
                                    self.notify(ToastLevel::Success, self.ca_status.clone());
                                }
                                Err(e) => {
                                    self.ca_status = format!("Export failed: {e}");
                                    self.notify(ToastLevel::Error, self.ca_status.clone());
                                }
                            }
                        }
                    }
                    if exists
                        && ui
                            .small_button(self.tr(
                                "Install Root CA (Windows)",
                                "Pasang Root CA (Windows)",
                            ))
                            .clicked()
                    {
                        #[cfg(target_os = "windows")]
                        {
                            match Command::new("certutil")
                                .args(["-user", "-addstore", "Root"])
                                .arg(&ca_cert_path)
                                .output()
                            {
                                Ok(out) if out.status.success() => {
                                    self.ca_status =
                                        "Installed Dardcor Root CA into CurrentUser\\Root trust store"
                                            .to_string();
                                    self.notify(ToastLevel::Success, self.ca_status.clone());
                                }
                                Ok(out) => {
                                    let msg = String::from_utf8_lossy(&out.stderr);
                                    let stdout_msg = String::from_utf8_lossy(&out.stdout);
                                    let detail = if msg.trim().is_empty() {
                                        stdout_msg.trim()
                                    } else {
                                        msg.trim()
                                    };
                                    self.ca_status = format!("certutil error: {detail}");
                                    self.notify(ToastLevel::Error, self.ca_status.clone());
                                }
                                Err(e) => {
                                    self.ca_status = format!("Failed to invoke certutil: {e}");
                                    self.notify(ToastLevel::Error, self.ca_status.clone());
                                }
                            }
                        }
                        #[cfg(not(target_os = "windows"))]
                        {
                            self.ca_status = format!(
                                "Import {} into your OS trust store manually",
                                ca_cert_path.display()
                            );
                            self.notify(ToastLevel::Info, self.ca_status.clone());
                        }
                    }
                    if exists
                        && ui
                            .small_button(self.tr("Copy CA Path", "Salin Path CA"))
                            .clicked()
                    {
                        events.push(RouterUiEvent::CopyText(
                            ca_cert_path.to_string_lossy().to_string(),
                        ));
                        self.notify(ToastLevel::Success, "Copied CA certificate path");
                    }
                });
                if !self.ca_status.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&self.ca_status)
                            .size(11.0)
                            .color(palette.muted)
                            .monospace(),
                    );
                }
            });

        ui.add_space(10.0);
        responsive_two_columns(ui, |col_idx, ui| {
            if col_idx == 0 {
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(self.tr("INTERCEPTED HOSTS", "HOST YANG DIINTERSEPSI"))
                                .size(11.0)
                                .color(palette.muted)
                                .strong(),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.mitm_new_host_buf)
                                    .hint_text("api.example.com")
                                    .desired_width(180.0),
                            );
                            if ui.small_button(self.tr("+ Add", "+ Tambah")).clicked()
                                && !self.mitm_new_host_buf.trim().is_empty()
                            {
                                self.mitm_proxy
                                    .add_intercepted_host(self.mitm_new_host_buf.trim());
                                self.mitm_new_host_buf.clear();
                            }
                        });
                        ui.add_space(6.0);
                        let hosts = self.mitm_proxy.list_intercepted_hosts();
                        let mut remove_host = None;
                        for h in &hosts {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(h)
                                        .size(11.5)
                                        .color(text_primary(palette))
                                        .monospace(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("x").clicked() {
                                            remove_host = Some(h.clone());
                                        }
                                    },
                                );
                            });
                        }
                        if let Some(rh) = remove_host {
                            self.mitm_proxy.remove_intercepted_host(&rh);
                        }
                    });
            } else {
                egui::Frame::none()
                    .fill(surface_card(palette))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                self.tr("MODEL ALIAS REWRITES", "PENULISAN ULANG ALIAS MODEL"),
                            )
                            .size(11.0)
                            .color(palette.muted)
                            .strong(),
                        );
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.mitm_alias_from_buf)
                                    .hint_text("gpt-4o")
                                    .desired_width(110.0),
                            );
                            ui.label("->");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.mitm_alias_to_buf)
                                    .hint_text("anthropic/claude-sonnet-4-6")
                                    .desired_width(155.0),
                            );
                            if ui.small_button(self.tr("Add", "Tambah")).clicked() {
                                let from = self.mitm_alias_from_buf.trim().to_string();
                                let to = self.mitm_alias_to_buf.trim().to_string();
                                if !from.is_empty() && !to.is_empty() {
                                    state.store.set_model_alias(&from, &to);
                                    let _ = state.store.import_db(json!({
                                        "mitmAlias": { from: to }
                                    }));
                                    self.mitm_alias_from_buf.clear();
                                    self.mitm_alias_to_buf.clear();
                                    self.status_msg = "Added MITM model rewrite".to_string();
                                }
                            }
                        });
                        ui.add_space(6.0);
                        let aliases = state.store.get_aliases();
                        if aliases.model_aliases.is_empty() {
                            ui.label(
                                RichText::new(
                                    self.tr(
                                        "No model rewrites configured.",
                                        "Belum ada alias model.",
                                    ),
                                )
                                .size(11.5)
                                .color(palette.muted),
                            );
                        } else {
                            let mut del_key = None;
                            for (k, v) in &aliases.model_aliases {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{k} -> {v}"))
                                            .size(11.0)
                                            .color(text_primary(palette))
                                            .monospace(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button("x").clicked() {
                                                del_key = Some(k.clone());
                                            }
                                        },
                                    );
                                });
                            }
                            if let Some(dk) = del_key {
                                state.store.delete_model_alias(&dk);
                            }
                        }
                    });
            }
        });
    }

    fn render_settings(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        port: u16,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let mut settings = state.store.get_settings();
        let testing_proxy = self.active_tasks.contains("global_proxy");

        ui.label(
            RichText::new(self.tr("ROUTER SETTINGS", "PENGATURAN ROUTER"))
                .size(16.0)
                .color(text_primary(palette))
                .strong(),
        );
        ui.add_space(10.0);

        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr("GENERAL & INTERFACE", "UMUM & ANTARMUKA"))
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("Language:", "Bahasa:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    if ui.selectable_label(!self.locale_id, "English").clicked() && self.locale_id {
                        self.locale_id = false;
                        state.store.update_settings(json!({ "locale": "en" }));
                    }
                    if ui.selectable_label(self.locale_id, "Bahasa Indonesia").clicked()
                        && !self.locale_id
                    {
                        self.locale_id = true;
                        state.store.update_settings(json!({ "locale": "id" }));
                    }
                    ui.separator();
                    if ui
                        .button(self.tr("Switch Light / Dark Theme", "Ganti Tema Terang / Gelap"))
                        .clicked()
                    {
                        events.push(RouterUiEvent::ToggleTheme);
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("Default Model:", "Model Bawaan:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_default_model_buf)
                            .hint_text("openai/gpt-4o")
                            .desired_width(240.0),
                    );
                    if ui.button(self.tr("Save", "Simpan")).clicked() {
                        let dm = self.settings_default_model_buf.trim().to_string();
                        state.store.update_settings(json!({
                            "defaultModel": if dm.is_empty() { Value::Null } else { Value::String(dm.clone()) }
                        }));
                        self.status_msg = "Saved default model".to_string();
                    }
                });
                ui.add_space(6.0);
                if ui
                    .checkbox(
                        &mut settings.enable_translator,
                        self.tr("Show Protocol Translator in Sidebar", "Tampilkan Penerjemah Protokol di Sidebar"),
                    )
                    .changed()
                {
                    state.store.update_settings(json!({
                        "enableTranslator": settings.enable_translator
                    }));
                }
                if ui
                    .checkbox(
                        &mut settings.enable_observability,
                        self.tr(
                            "Enable 4-Stage Request Detail Observability",
                            "Aktifkan Observabilitas Detail Permintaan 4-Tahap",
                        ),
                    )
                    .changed()
                {
                    state.store.update_settings(json!({
                        "enableObservability": settings.enable_observability
                    }));
                }
            });

        ui.add_space(10.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(
                        self.tr("ROUTING & FAILOVER POLICY", "KEBIJAKAN ROUTING & FAILOVER"),
                    )
                    .size(11.0)
                    .color(palette.muted)
                    .strong(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("Account Strategy:", "Strategi Akun:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    for strat in ["fill-first", "round-robin", "p2c", "least-used"] {
                        let active = settings.fallback_strategy == strat;
                        if ui.selectable_label(active, strat).clicked() && !active {
                            settings.fallback_strategy = strat.to_string();
                            state
                                .store
                                .update_settings(json!({ "fallbackStrategy": strat }));
                        }
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(self.tr("Sticky Limit:", "Batas Sticky:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    if ui
                        .add(
                            egui::DragValue::new(&mut settings.sticky_round_robin_limit)
                                .range(1..=50),
                        )
                        .changed()
                    {
                        state.store.update_settings(json!({
                            "stickyRoundRobinLimit": settings.sticky_round_robin_limit
                        }));
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("Default Combo Strategy:", "Strategi Combo Bawaan:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    for strat in ["fallback", "round-robin", "fusion"] {
                        let active = settings.combo_strategy == strat;
                        if ui.selectable_label(active, strat).clicked() && !active {
                            settings.combo_strategy = strat.to_string();
                            state
                                .store
                                .update_settings(json!({ "comboStrategy": strat }));
                        }
                    }
                    ui.separator();
                    ui.label(
                        RichText::new(self.tr("Combo Sticky:", "Sticky Combo:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    if ui
                        .add(egui::DragValue::new(&mut settings.combo_sticky_limit).range(1..=50))
                        .changed()
                    {
                        state.store.update_settings(json!({
                            "comboStickyLimit": settings.combo_sticky_limit
                        }));
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("Request Timeout (ms):", "Batas Waktu (ms):"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_timeout_ms_buf)
                            .desired_width(78.0),
                    );
                    ui.label(
                        RichText::new(self.tr("Max Retries:", "Maks Ulang:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_max_retries_buf)
                            .desired_width(48.0),
                    );
                    ui.label(
                        RichText::new(self.tr("Cooldown (s):", "Jeda (d):"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_cooldown_secs_buf)
                            .desired_width(54.0),
                    );
                    if ui
                        .small_button(self.tr("Apply Tuning", "Terapkan"))
                        .clicked()
                    {
                        let timeout_ms = self
                            .settings_timeout_ms_buf
                            .trim()
                            .parse::<u64>()
                            .unwrap_or(300_000)
                            .clamp(5_000, 600_000);
                        let max_retries = self
                            .settings_max_retries_buf
                            .trim()
                            .parse::<u64>()
                            .unwrap_or(2)
                            .clamp(0, 10);
                        let cooldown_secs = self
                            .settings_cooldown_secs_buf
                            .trim()
                            .parse::<u64>()
                            .unwrap_or(60)
                            .clamp(5, 3600);
                        self.settings_timeout_ms_buf = timeout_ms.to_string();
                        self.settings_max_retries_buf = max_retries.to_string();
                        self.settings_cooldown_secs_buf = cooldown_secs.to_string();
                        state.store.update_settings(json!({
                            "requestTimeoutMs": timeout_ms,
                            "maxRetries": max_retries,
                            "cooldownSeconds": cooldown_secs
                        }));
                        self.notify(ToastLevel::Success, "Saved request timeout & retry tuning");
                    }
                });
            });

        ui.add_space(10.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr("GLOBAL OUTBOUND PROXY", "PROXY KELUAR GLOBAL"))
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(6.0);
                if ui
                    .checkbox(
                        &mut settings.outbound_proxy_enabled,
                        self.tr("Enable Global Outbound Proxy", "Aktifkan Proxy Keluar Global"),
                    )
                    .changed()
                {
                    state.store.update_settings(json!({
                        "outboundProxyEnabled": settings.outbound_proxy_enabled
                    }));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_outbound_url_buf)
                            .hint_text("http://127.0.0.1:7890 or socks5://127.0.0.1:1080")
                            .desired_width(280.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_outbound_no_proxy_buf)
                            .hint_text("localhost,127.0.0.1")
                            .desired_width(180.0),
                    );
                    if ui.button(self.tr("Save Proxy", "Simpan Proxy")).clicked() {
                        let u = self.settings_outbound_url_buf.trim().to_string();
                        let np = self.settings_outbound_no_proxy_buf.trim().to_string();
                        state.store.update_settings(json!({
                            "outboundProxyUrl": if u.is_empty() { Value::Null } else { Value::String(u) },
                            "outboundNoProxy": if np.is_empty() { Value::Null } else { Value::String(np) }
                        }));
                        self.status_msg = "Saved global outbound proxy settings".to_string();
                    }
                    let t_lbl = if testing_proxy {
                        self.tr("Testing...", "Menguji...")
                    } else {
                        self.tr("Test Proxy", "Uji Proxy")
                    };
                    if ui
                        .add_enabled(
                            !testing_proxy && !self.settings_outbound_url_buf.trim().is_empty(),
                            egui::Button::new(t_lbl),
                        )
                        .clicked()
                    {
                        self.spawn_global_proxy_test(
                            ui.ctx().clone(),
                            port,
                            self.settings_outbound_url_buf.trim().to_string(),
                        );
                    }
                });
                if let Some(ref res) = self.settings_global_proxy_test {
                    ui.add_space(4.0);
                    let (msg, col) = if res.ok {
                        (
                            format!("Reachable: HTTP {} ({}ms)", res.status, res.latency_ms),
                            color_green(palette),
                        )
                    } else {
                        (
                            format!(
                                "Failed: {}",
                                res.error.as_deref().unwrap_or("unreachable")
                            ),
                            color_red(palette),
                        )
                    };
                    status_pill(ui, &msg, col, palette);
                }
            });

        ui.add_space(10.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr("SECURITY & ACCESS CONTROL", "KEAMANAN & KONTROL AKSES"))
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(6.0);
                if ui
                    .checkbox(
                        &mut settings.require_api_key,
                        self.tr(
                            "Require Router API Key on /v1/* endpoints",
                            "Wajibkan Kunci API Router pada endpoint /v1/*",
                        ),
                    )
                    .changed()
                {
                    state.store.update_settings(json!({
                        "requireApiKey": settings.require_api_key
                    }));
                }
                if ui
                    .checkbox(
                        &mut settings.require_login,
                        self.tr(
                            "Require Password Login for Web Dashboard",
                            "Wajibkan Login Kata Sandi untuk Dasbor Web",
                        ),
                    )
                    .changed()
                {
                    state.store.update_settings(json!({
                        "requireLogin": settings.require_login
                    }));
                }
                if ui
                    .checkbox(
                        &mut settings.tunnel_dashboard_access,
                        self.tr(
                            "Allow Dashboard Access over Public Tunnel",
                            "Izinkan Akses Dasbor Melalui Tunnel Publik",
                        ),
                    )
                    .changed()
                {
                    state.store.update_settings(json!({
                        "tunnelDashboardAccess": settings.tunnel_dashboard_access
                    }));
                }
                ui.add_space(6.0);
                let pw_hint = self.tr("New password", "Kata sandi baru");
                let pw_confirm_hint = self.tr("Confirm password", "Konfirmasi sandi");
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_pw_new)
                            .password(true)
                            .hint_text(pw_hint)
                            .desired_width(160.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings_pw_confirm)
                            .password(true)
                            .hint_text(pw_confirm_hint)
                            .desired_width(160.0),
                    );
                    if ui
                        .button(self.tr("Set Password", "Atur Kata Sandi"))
                        .clicked()
                    {
                        if self.settings_pw_new.len() < 4 {
                            self.status_msg = self
                                .tr("Password must be at least 4 characters", "Kata sandi minimal 4 karakter")
                                .to_string();
                        } else if self.settings_pw_new != self.settings_pw_confirm {
                            self.status_msg = self
                                .tr("Passwords do not match", "Kata sandi tidak cocok")
                                .to_string();
                        } else {
                            let hashed = hash_password(&self.settings_pw_new);
                            state.store.update_settings(json!({
                                "passwordHash": hashed,
                                "requireLogin": true
                            }));
                            self.settings_pw_new.clear();
                            self.settings_pw_confirm.clear();
                            self.status_msg = "Updated dashboard password".to_string();
                        }
                    }
                });
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(
                    RichText::new(self.tr("ENTERPRISE SSO (OIDC / SAML)", "SSO PERUSAHAAN (OIDC / SAML)"))
                        .size(10.5)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Auth Mode:").size(11.5).color(palette.muted));
                    egui::ComboBox::from_id_salt("settings_auth_mode_combo")
                        .width(100.0)
                        .selected_text(&self.settings_auth_mode_buf)
                        .show_ui(ui, |ui| {
                            for mode in ["local", "password", "oidc", "saml"] {
                                ui.selectable_value(
                                    &mut self.settings_auth_mode_buf,
                                    mode.to_string(),
                                    mode,
                                );
                            }
                        });
                    ui.selectable_value(&mut self.settings_sso_tab, 0, "OIDC");
                    ui.selectable_value(&mut self.settings_sso_tab, 1, "SAML");
                });
                ui.add_space(4.0);
                if self.settings_sso_tab == 0 {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings_oidc_issuer_buf)
                                .hint_text("OIDC Issuer URL (https://...)")
                                .desired_width(220.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings_oidc_client_id_buf)
                                .hint_text("OIDC Client ID")
                                .desired_width(150.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings_oidc_secret_buf)
                                .password(true)
                                .hint_text("Client Secret")
                                .desired_width(130.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings_oidc_redirect_buf)
                                .hint_text("Redirect URI")
                                .desired_width(190.0),
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button(self.tr("Save OIDC", "Simpan OIDC")).clicked() {
                            let am = self.settings_auth_mode_buf.trim().to_string();
                            let oidc = self.settings_oidc_issuer_buf.trim().to_string();
                            let cid = self.settings_oidc_client_id_buf.trim().to_string();
                            let sec = self.settings_oidc_secret_buf.trim().to_string();
                            let redir = self.settings_oidc_redirect_buf.trim().to_string();
                            state.store.update_settings(json!({
                                "authMode": am,
                                "ssoType": "oidc",
                                "oidcIssuer": if oidc.is_empty() { Value::Null } else { Value::String(oidc) },
                                "oidcClientId": if cid.is_empty() { Value::Null } else { Value::String(cid) },
                                "oidcClientSecret": if sec.is_empty() { Value::Null } else { Value::String(sec) },
                                "oidcRedirectUri": if redir.is_empty() { Value::Null } else { Value::String(redir) }
                            }));
                            self.notify(ToastLevel::Success, "Saved OIDC configuration");
                        }
                        if ui.button(self.tr("Test OIDC", "Uji OIDC")).clicked() {
                            match validate_oidc_config(
                                &self.settings_oidc_issuer_buf,
                                &self.settings_oidc_client_id_buf,
                            ) {
                                Ok(()) => {
                                    self.settings_sso_test_msg = "OIDC configuration is valid".to_string();
                                    self.notify(ToastLevel::Success, "OIDC configuration is valid");
                                }
                                Err(e) => {
                                    self.settings_sso_test_msg = e.clone();
                                    self.notify(ToastLevel::Error, e);
                                }
                            }
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings_saml_entry_buf)
                                .hint_text("SAML Entry Point URL (https://...)")
                                .desired_width(220.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings_saml_issuer_buf)
                                .hint_text("SAML Issuer / Entity ID")
                                .desired_width(170.0),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.settings_saml_cert_buf)
                                .hint_text("IdP X.509 Cert (PEM)")
                                .desired_width(200.0),
                        );
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.button(self.tr("Save SAML", "Simpan SAML")).clicked() {
                            let am = self.settings_auth_mode_buf.trim().to_string();
                            let saml = self.settings_saml_entry_buf.trim().to_string();
                            let iss = self.settings_saml_issuer_buf.trim().to_string();
                            let cert = self.settings_saml_cert_buf.trim().to_string();
                            state.store.update_settings(json!({
                                "authMode": am,
                                "ssoType": "saml",
                                "samlEntryPoint": if saml.is_empty() { Value::Null } else { Value::String(saml) },
                                "samlIssuer": if iss.is_empty() { Value::Null } else { Value::String(iss) },
                                "samlCert": if cert.is_empty() { Value::Null } else { Value::String(cert) }
                            }));
                            self.notify(ToastLevel::Success, "Saved SAML configuration");
                        }
                        if ui.button(self.tr("Test SAML", "Uji SAML")).clicked() {
                            match validate_saml_config(
                                &self.settings_saml_entry_buf,
                                &self.settings_saml_issuer_buf,
                                &self.settings_saml_cert_buf,
                            ) {
                                Ok(()) => {
                                    self.settings_sso_test_msg = "SAML configuration is valid".to_string();
                                    self.notify(ToastLevel::Success, "SAML configuration is valid");
                                }
                                Err(e) => {
                                    self.settings_sso_test_msg = e.clone();
                                    self.notify(ToastLevel::Error, e);
                                }
                            }
                        }
                    });
                }
                if !self.settings_sso_test_msg.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&self.settings_sso_test_msg)
                            .size(11.0)
                            .color(palette.accent_bright),
                    );
                }
            });

        ui.add_space(10.0);
        if self.settings_scroll_to_pricing {
            ui.scroll_to_cursor(Some(egui::Align::TOP));
            self.settings_scroll_to_pricing = false;
        }
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr(
                        "MODEL PRICING ($ PER 1M TOKENS)",
                        "HARGA MODEL ($ PER 1J TOKEN)",
                    ))
                    .size(11.0)
                    .color(palette.muted)
                    .strong(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pricing_model_buf)
                            .hint_text("model id (e.g. gpt-4o)")
                            .desired_width(170.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pricing_in_buf)
                            .hint_text("Input")
                            .desired_width(64.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pricing_out_buf)
                            .hint_text("Output")
                            .desired_width(64.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pricing_cached_buf)
                            .hint_text("Cached")
                            .desired_width(64.0),
                    );
                    if ui.button(self.tr("Save Rate", "Simpan Tarif")).clicked() {
                        let m = self.pricing_model_buf.trim().to_string();
                        let inp: f64 = self.pricing_in_buf.trim().parse().unwrap_or(0.0);
                        let out: f64 = self.pricing_out_buf.trim().parse().unwrap_or(0.0);
                        let cac: f64 = self.pricing_cached_buf.trim().parse().unwrap_or(0.0);
                        if !m.is_empty() {
                            state.store.update_pricing(&m, inp, out, cac);
                            self.status_msg = format!("Updated pricing for {m}");
                            self.pricing_model_buf.clear();
                        }
                    }
                    let pricing_hint = self.tr("Filter pricing...", "Saring harga...");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.pricing_search)
                            .hint_text(pricing_hint)
                            .desired_width(150.0),
                    );
                    if self.settings_confirm_reset_pricing {
                        if ui
                            .small_button(
                                RichText::new(self.tr("Confirm Reset", "Konfirmasi Reset"))
                                    .color(color_red(palette)),
                            )
                            .clicked()
                        {
                            state.store.reset_pricing();
                            self.settings_confirm_reset_pricing = false;
                            self.notify(ToastLevel::Warning, "Reset custom pricing to defaults");
                        }
                        if ui.small_button(self.tr("Cancel", "Batal")).clicked() {
                            self.settings_confirm_reset_pricing = false;
                        }
                    } else if ui
                        .small_button(self.tr("Reset Defaults", "Reset Bawaan"))
                        .clicked()
                    {
                        self.settings_confirm_reset_pricing = true;
                    }
                });
                ui.add_space(6.0);
                let pricing_val = state.store.get_pricing();
                let custom_keys: HashSet<String> = pricing_val["custom"]
                    .as_object()
                    .map(|o| o.keys().cloned().collect())
                    .unwrap_or_default();
                let pq = self.pricing_search.trim().to_lowercase();
                if let Some(obj) = pricing_val["pricing"].as_object() {
                    let mut entries: Vec<(&String, &Value)> = obj
                        .iter()
                        .filter(|(k, _)| pq.is_empty() || k.to_lowercase().contains(&pq))
                        .collect();
                    entries.sort_by(|a, b| a.0.cmp(b.0));
                    let mut delete_pricing_key: Option<String> = None;
                    egui::Grid::new("settings_pricing_grid")
                        .striped(true)
                        .num_columns(5)
                        .spacing([14.0, 5.0])
                        .show(ui, |ui| {
                            for hdr in [
                                "Model",
                                "Input / 1M",
                                "Output / 1M",
                                "Cached / 1M",
                                "Actions",
                            ] {
                                ui.label(
                                    RichText::new(hdr).size(11.0).color(palette.muted).strong(),
                                );
                            }
                            ui.end_row();
                            for (model, val) in entries.iter().take(28) {
                                let in_v = val["input"].as_f64().unwrap_or(0.0);
                                let out_v = val["output"].as_f64().unwrap_or(0.0);
                                let cac_v = val["cached"].as_f64().unwrap_or(0.0);
                                let is_custom = custom_keys.contains(model.as_str());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(model.as_str())
                                            .size(11.0)
                                            .color(text_primary(palette))
                                            .monospace(),
                                    );
                                    if is_custom {
                                        status_pill(ui, "Custom", color_amber(palette), palette);
                                    }
                                });
                                ui.label(
                                    RichText::new(format!("${in_v:.3}"))
                                        .size(11.0)
                                        .color(color_purple(palette)),
                                );
                                ui.label(
                                    RichText::new(format!("${out_v:.3}"))
                                        .size(11.0)
                                        .color(color_green(palette)),
                                );
                                ui.label(
                                    RichText::new(format!("${cac_v:.3}"))
                                        .size(11.0)
                                        .color(color_blue(palette)),
                                );
                                ui.horizontal(|ui| {
                                    if ui.small_button(self.tr("Edit", "Ubah")).clicked() {
                                        self.pricing_model_buf = (*model).clone();
                                        self.pricing_in_buf = format!("{in_v}");
                                        self.pricing_out_buf = format!("{out_v}");
                                        self.pricing_cached_buf = format!("{cac_v}");
                                    }
                                    if is_custom
                                        && ui.small_button(self.tr("Delete", "Hapus")).clicked()
                                    {
                                        delete_pricing_key = Some((*model).clone());
                                    }
                                });
                                ui.end_row();
                            }
                        });
                    if let Some(dk) = delete_pricing_key {
                        state.store.delete_pricing(&dk);
                        self.notify(ToastLevel::Info, format!("Removed custom rate for {dk}"));
                    }
                }
            });

        ui.add_space(10.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr(
                        "DATABASE BACKUP & RESTORE",
                        "CADANGAN & PEMULIHAN BASIS DATA",
                    ))
                    .size(11.0)
                    .color(palette.muted)
                    .strong(),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Data Dir: {}", default_data_dir().display()))
                        .size(11.0)
                        .color(palette.muted)
                        .monospace(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(self.tr("Save to File", "Simpan ke Berkas"))
                        .clicked()
                    {
                        let exported = serde_json::to_string_pretty(&state.store.export_db())
                            .unwrap_or_default();
                        self.import_json_buf = exported.clone();
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("dardcor-router-backup.json")
                            .add_filter("JSON Backup", &["json"])
                            .save_file()
                        {
                            match std::fs::write(&path, &exported) {
                                Ok(()) => self.notify(
                                    ToastLevel::Success,
                                    format!("Saved backup to {}", path.display()),
                                ),
                                Err(e) => {
                                    self.notify(ToastLevel::Error, format!("Save failed: {e}"))
                                }
                            }
                        }
                    }
                    if ui
                        .button(self.tr("Load from File", "Muat dari Berkas"))
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("JSON Backup", &["json"])
                            .pick_file()
                        {
                            match std::fs::read_to_string(&path) {
                                Ok(raw) => {
                                    self.import_json_buf = raw.clone();
                                    match serde_json::from_str::<Value>(&raw) {
                                        Ok(val) => match state.store.import_db(val) {
                                            Ok(()) => {
                                                self.settings_synced = false;
                                                self.notify(
                                                    ToastLevel::Success,
                                                    format!(
                                                        "Restored backup from {}",
                                                        path.display()
                                                    ),
                                                );
                                            }
                                            Err(e) => self.notify(
                                                ToastLevel::Error,
                                                format!("Import failed: {e}"),
                                            ),
                                        },
                                        Err(e) => self.notify(
                                            ToastLevel::Error,
                                            format!("Invalid backup JSON: {e}"),
                                        ),
                                    }
                                }
                                Err(e) => {
                                    self.notify(ToastLevel::Error, format!("Read failed: {e}"))
                                }
                            }
                        }
                    }
                    if ui
                        .button(self.tr("Export DB JSON", "Ekspor JSON DB"))
                        .clicked()
                    {
                        let exported = serde_json::to_string_pretty(&state.store.export_db())
                            .unwrap_or_default();
                        self.import_json_buf = exported.clone();
                        events.push(RouterUiEvent::CopyText(exported));
                        self.notify(ToastLevel::Success, "Exported and copied database JSON");
                    }
                    if ui
                        .button(self.tr("Import DB JSON", "Impor JSON DB"))
                        .clicked()
                    {
                        match serde_json::from_str::<Value>(&self.import_json_buf) {
                            Ok(val) => match state.store.import_db(val) {
                                Ok(()) => {
                                    self.settings_synced = false;
                                    self.notify(ToastLevel::Success, "Imported database JSON");
                                }
                                Err(e) => {
                                    self.notify(ToastLevel::Error, format!("Import failed: {e}"));
                                }
                            },
                            Err(e) => {
                                self.notify(ToastLevel::Error, format!("Invalid JSON: {e}"));
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                ScrollArea::vertical()
                    .id_salt("settings_db_json_scroll")
                    .max_height(140.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.import_json_buf)
                                .code_editor()
                                .desired_rows(6)
                                .desired_width(f32::INFINITY)
                                .hint_text("{ \"settings\": ... }"),
                        );
                    });
            });

        ui.add_space(10.0);
        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr("SERVER LIFECYCLE", "SIKLUS HIDUP SERVER"))
                        .size(11.0)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(self.tr("Restart Router", "Mulai Ulang Router"))
                        .clicked()
                    {
                        self.server_action_confirm = Some("restart".to_string());
                    }
                    if ui
                        .button(
                            RichText::new(self.tr("Shutdown Router", "Matikan Router"))
                                .color(color_red(palette)),
                        )
                        .clicked()
                    {
                        self.server_action_confirm = Some("shutdown".to_string());
                    }
                });
            });

        if let Some(action) = self.server_action_confirm.clone() {
            let mut open = true;
            let title = if action == "shutdown" {
                self.tr("Confirm Router Shutdown", "Konfirmasi Matikan Router")
            } else {
                self.tr("Confirm Router Restart", "Konfirmasi Mulai Ulang Router")
            };
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label(
                        RichText::new(if action == "shutdown" {
                            self.tr(
                                "Are you sure you want to stop the local router gateway?",
                                "Apakah Anda yakin ingin menghentikan gateway router lokal?",
                            )
                        } else {
                            self.tr(
                                "Reload router configuration and restart active gateway services?",
                                "Muat ulang konfigurasi router dan mulai ulang layanan gateway aktif?",
                            )
                        })
                        .size(12.5)
                        .color(text_primary(palette)),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui
                            .button(
                                RichText::new(self.tr("Confirm", "Konfirmasi"))
                                    .color(if action == "shutdown" {
                                        color_red(palette)
                                    } else {
                                        palette.accent_bright
                                    })
                                    .strong(),
                            )
                            .clicked()
                        {
                            if action == "shutdown" {
                                self.stop_mitm_server();
                                self.notify(ToastLevel::Warning, "Router shutdown requested");
                            } else {
                                self.settings_synced = false;
                                self.notify(ToastLevel::Info, "Router restart requested");
                            }
                            self.server_action_confirm = None;
                        }
                        if ui.button(self.tr("Cancel", "Batal")).clicked() {
                            self.server_action_confirm = None;
                        }
                    });
                });
            if !open {
                self.server_action_confirm = None;
            }
        }
    }

    fn render_basic_chat(
        &mut self,
        ui: &mut egui::Ui,
        state: &Arc<AppState>,
        port: u16,
        palette: &ThemePalette,
        events: &mut Vec<RouterUiEvent>,
    ) {
        let mut model_choices: Vec<String> = Vec::new();
        for combo in state.store.list_combos() {
            model_choices.push(combo.name);
        }
        for conn in state.store.list_connections() {
            if conn.is_active {
                for m in &state
                    .registry
                    .get(&conn.provider)
                    .map(|p| &p.models)
                    .cloned()
                    .unwrap_or_default()
                {
                    let full = format!("{}/{}", conn.provider, m.id);
                    if !model_choices.contains(&full) {
                        model_choices.push(full);
                    }
                    if model_choices.len() >= 32 {
                        break;
                    }
                }
            }
            if model_choices.len() >= 32 {
                break;
            }
        }
        if self.basic_chat_model.trim().is_empty() {
            self.basic_chat_model = model_choices
                .first()
                .cloned()
                .unwrap_or_else(|| "openai/gpt-4o".to_string());
        }

        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(self.tr("Model:", "Model:"))
                            .size(11.5)
                            .color(palette.muted),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.basic_chat_model)
                            .hint_text("provider/model or combo")
                            .desired_width(220.0),
                    );
                    if !model_choices.is_empty() {
                        egui::ComboBox::from_id_salt("basic_chat_model_pick")
                            .selected_text(self.tr("Pick Model", "Pilih Model"))
                            .show_ui(ui, |ui| {
                                for m in &model_choices {
                                    ui.selectable_value(&mut self.basic_chat_model, m.clone(), m);
                                }
                            });
                    }
                    if ui
                        .small_button(self.tr("Clear Chat", "Bersihkan"))
                        .clicked()
                    {
                        self.basic_chat_messages.clear();
                        self.basic_chat_error.clear();
                    }
                });
            });

        ui.add_space(8.0);
        if !self.basic_chat_error.is_empty() {
            ui.label(
                RichText::new(&self.basic_chat_error)
                    .size(11.5)
                    .color(color_red(palette)),
            );
            ui.add_space(4.0);
        }

        egui::Frame::none()
            .fill(surface_card(palette))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(8.0))
            .inner_margin(egui::Margin::same(12.0))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("router_basic_chat_msgs")
                    .max_height(320.0)
                    .show(ui, |ui| {
                        if self.basic_chat_messages.is_empty() {
                            ui.label(
                                RichText::new(self.tr(
                                    "Send a prompt below to test live routing through Dardcor Router.",
                                    "Kirim pesan di bawah untuk menguji rute langsung melalui Dardcor Router.",
                                ))
                                .size(12.0)
                                .color(palette.muted),
                            );
                        } else {
                            for (role, content) in &self.basic_chat_messages {
                                let is_user = role == "user";
                                egui::Frame::none()
                                    .fill(if is_user {
                                        palette.list_active
                                    } else {
                                        palette.elevated
                                    })
                                    .stroke(Stroke::new(1.0_f32, palette.border))
                                    .rounding(Rounding::same(6.0))
                                    .inner_margin(egui::Margin::same(10.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(if is_user {
                                                    "You"
                                                } else {
                                                    "Assistant"
                                                })
                                                .size(11.0)
                                                .strong()
                                                .color(palette.accent_bright),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("Copy").clicked() {
                                                        events.push(RouterUiEvent::CopyText(
                                                            content.clone(),
                                                        ));
                                                    }
                                                },
                                            );
                                        });
                                        ui.add_space(3.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(content)
                                                    .size(12.0)
                                                    .color(text_primary(palette)),
                                            )
                                            .selectable(true),
                                        );
                                    });
                                ui.add_space(6.0);
                            }
                        }
                    });
                ui.add_space(8.0);
                let busy = self.active_tasks.contains("basic_chat");
                let mut submit = false;
                let hint = self.tr("Message Dardcor Router...", "Kirim pesan ke Dardcor Router...");
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.basic_chat_input)
                            .hint_text(hint)
                            .desired_width((ui.available_width() - 90.0).max(160.0)),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    if ui
                        .add_enabled(
                            !busy && !self.basic_chat_input.trim().is_empty(),
                            egui::Button::new(if busy { "Sending..." } else { "Send" }),
                        )
                        .clicked()
                    {
                        submit = true;
                    }
                });
                if submit && !busy {
                    let prompt = std::mem::take(&mut self.basic_chat_input).trim().to_string();
                    if !prompt.is_empty() {
                        self.basic_chat_messages.push(("user".to_string(), prompt));
                        let model = self.basic_chat_model.trim().to_string();
                        let api_key = state
                            .store
                            .list_api_keys()
                            .into_iter()
                            .next()
                            .map(|k| k.key)
                            .unwrap_or_default();
                        let payload_msgs: Vec<Value> = self
                            .basic_chat_messages
                            .iter()
                            .map(|(r, c)| json!({ "role": r, "content": c }))
                            .collect();
                        let body = json!({
                            "model": model,
                            "messages": payload_msgs,
                            "stream": false
                        });
                        let tx = self.tx.clone();
                        let ctx = ui.ctx().clone();
                        self.active_tasks.insert("basic_chat".to_string());
                        std::thread::spawn(move || {
                            let url = format!("http://127.0.0.1:{port}/v1/chat/completions");
                            let bearer = (!api_key.trim().is_empty()).then_some(api_key.as_str());
                            let out = local_http_post_json(&url, &body, bearer, 60).and_then(
                                |(status, raw)| {
                                    if status >= 400 {
                                        return Err(format!("HTTP {status}: {raw}"));
                                    }
                                    let v = serde_json::from_str::<Value>(&raw)
                                        .unwrap_or_else(|_| Value::String(raw.clone()));
                                    Ok(v["choices"][0]["message"]["content"]
                                        .as_str()
                                        .or_else(|| v["content"][0]["text"].as_str())
                                        .unwrap_or_else(|| v.as_str().unwrap_or(&raw))
                                        .to_string())
                                },
                            );
                            let _ = tx.send(AsyncTaskResult::BasicChatReply(out));
                            ctx.request_repaint();
                        });
                    }
                }
            });
    }
}

fn quota_remaining_pct(report: Option<&Value>) -> Option<f64> {
    let rep = report?;
    if let Some(pct) = rep["quota"]["percentRemaining"].as_f64() {
        return Some(pct);
    }
    let rem = rep["quota"]["remaining"].as_f64()?;
    let lim = rep["quota"]["limit"].as_f64()?;
    if lim > 0.0 {
        Some((rem / lim) * 100.0)
    } else {
        None
    }
}

fn default_media_payload(kind: MediaKind, web_fetch: bool) -> String {
    let val = match kind {
        MediaKind::Embedding => json!({
            "model": "openai/text-embedding-3-small",
            "input": "Dardcor Code pure Rust router gateway"
        }),
        MediaKind::Image => json!({
            "model": "openai/gpt-image-1",
            "prompt": "Minimalist geometric purple crystal icon on dark obsidian background",
            "size": "1024x1024"
        }),
        MediaKind::Video => json!({
            "model": "openai/sora-2",
            "prompt": "Smooth camera pan over futuristic neon developer desk",
            "duration": 5
        }),
        MediaKind::Tts => json!({
            "model": "openai/tts-1",
            "voice": "alloy",
            "input": "Welcome to Dardcor Code Router."
        }),
        MediaKind::Stt => json!({
            "model": "openai/whisper-1",
            "file": "sample.wav",
            "language": "en"
        }),
        MediaKind::WebSearch => {
            if web_fetch {
                json!({
                    "url": "https://www.rust-lang.org/",
                    "max_chars": 4000
                })
            } else {
                json!({
                    "query": "Rust egui desktop performance",
                    "max_results": 5
                })
            }
        }
        MediaKind::SystemOne => json!({
            "model": "openai/gpt-4o",
            "action": "status",
            "input": "Verify SystemOne endpoint"
        }),
    };
    serde_json::to_string_pretty(&val).unwrap_or_default()
}

fn provider_matches_media_kind(
    prov: &dardcor_router::providers::ProviderInfo,
    kind: MediaKind,
) -> bool {
    let id = prov.id.to_lowercase();
    let cat = prov.category.to_lowercase();
    match kind {
        MediaKind::Embedding => {
            id.contains("openai")
                || id.contains("cohere")
                || id.contains("voyage")
                || id.contains("jina")
                || id.contains("mistral")
                || id.contains("gemini")
                || id.contains("ollama")
                || cat.contains("embed")
        }
        MediaKind::Image => {
            id.contains("openai")
                || id.contains("flux")
                || id.contains("bfl")
                || id.contains("together")
                || id.contains("fireworks")
                || id.contains("fal")
                || id.contains("replicate")
                || id.contains("stability")
                || id.contains("ideogram")
                || id.contains("antigravity")
                || cat.contains("image")
        }
        MediaKind::Video => {
            id.contains("openai")
                || id.contains("runway")
                || id.contains("kling")
                || id.contains("luma")
                || id.contains("minimax")
                || id.contains("fal")
                || id.contains("replicate")
                || cat.contains("video")
        }
        MediaKind::Tts => {
            id.contains("openai")
                || id.contains("eleven")
                || id.contains("deepgram")
                || id.contains("cartesia")
                || id.contains("playht")
                || id.contains("fish")
                || cat.contains("audio")
                || cat.contains("speech")
        }
        MediaKind::Stt => {
            id.contains("openai")
                || id.contains("groq")
                || id.contains("deepgram")
                || id.contains("assembly")
                || id.contains("fireworks")
                || id.contains("gladia")
                || cat.contains("audio")
        }
        MediaKind::WebSearch => {
            id.contains("brave")
                || id.contains("tavily")
                || id.contains("exa")
                || id.contains("perplexity")
                || id.contains("serper")
                || id.contains("firecrawl")
                || id.contains("jina")
                || cat.contains("search")
        }
        MediaKind::SystemOne => {
            id.contains("openai")
                || id.contains("anthropic")
                || id.contains("claude")
                || id.contains("gemini")
                || id.contains("deepseek")
                || id.contains("openrouter")
        }
    }
}

fn discover_local_skills() -> Vec<(String, std::path::PathBuf)> {
    let mut found = Vec::new();
    let mut roots = Vec::new();
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let h = std::path::PathBuf::from(home);
        roots.push(h.join(".dardcor-code").join("skills"));
        roots.push(h.join(".gemini").join("config").join("skills"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.join(".dardcor-code").join("skills"));
    }

    let mut seen = HashSet::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let skill_file = p.join("SKILL.md");
                if skill_file.is_file() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if seen.insert(name.clone()) {
                        found.push((name, skill_file));
                    }
                }
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

fn wire_format_api_name(fmt: WireFormat) -> &'static str {
    match fmt {
        WireFormat::OpenAiChat => "openai",
        WireFormat::AnthropicMessages => "claude",
        WireFormat::Gemini => "gemini",
        WireFormat::OpenAiResponses => "openai-responses",
        WireFormat::Ollama => "ollama",
    }
}

fn wire_format_label(fmt: WireFormat) -> &'static str {
    match fmt {
        WireFormat::OpenAiChat => "OpenAI Chat",
        WireFormat::AnthropicMessages => "Anthropic Messages",
        WireFormat::Gemini => "Google Gemini",
        WireFormat::OpenAiResponses => "OpenAI Responses",
        WireFormat::Ollama => "Ollama Chat",
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn append_csv_unique(buf: &mut String, item: &str) {
    let trimmed = item.trim();
    if trimmed.is_empty() {
        return;
    }
    let existing: Vec<String> = buf
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if existing.iter().any(|x| x.eq_ignore_ascii_case(trimmed)) {
        return;
    }
    if !buf.trim().is_empty() {
        buf.push_str(", ");
    }
    buf.push_str(trimmed);
}

fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

fn local_http_get(url: &str, timeout_secs: u64) -> Result<(u16, String), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout_secs))
        .build();
    match agent.get(url).call() {
        Ok(resp) => {
            let status = resp.status();
            let body = resp.into_string().unwrap_or_default();
            Ok((status, body))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Ok((code, body))
        }
        Err(e) => Err(e.to_string()),
    }
}

fn local_http_post_json(
    url: &str,
    payload: &Value,
    api_key: Option<&str>,
    timeout_secs: u64,
) -> Result<(u16, String), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout_secs))
        .build();
    let mut req = agent.post(url);
    if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    match req.send_json(payload.clone()) {
        Ok(resp) => {
            let status = resp.status();
            let body = resp.into_string().unwrap_or_default();
            Ok((status, body))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Ok((code, body))
        }
        Err(e) => Err(e.to_string()),
    }
}

fn parse_proxy_test_response(res: Result<(u16, String), String>) -> ProxyTestOutcome {
    match res {
        Ok((code, body)) => {
            if let Ok(v) = serde_json::from_str::<Value>(&body) {
                ProxyTestOutcome {
                    ok: v["ok"]
                        .as_bool()
                        .or_else(|| v["success"].as_bool())
                        .unwrap_or(code < 400),
                    status: v["status"].as_u64().unwrap_or(u64::from(code)) as u16,
                    latency_ms: v["latencyMs"].as_u64().unwrap_or(0),
                    error: v["error"]
                        .as_str()
                        .or_else(|| v["message"].as_str())
                        .map(str::to_string),
                }
            } else {
                ProxyTestOutcome {
                    ok: code < 400,
                    status: code,
                    latency_ms: 0,
                    error: if code >= 400 { Some(body) } else { None },
                }
            }
        }
        Err(e) => ProxyTestOutcome {
            ok: false,
            status: 0,
            latency_ms: 0,
            error: Some(e),
        },
    }
}

fn handle_mitm_tcp_conn(
    mut client: TcpStream,
    proxy: Arc<MitmProxy>,
    total: Arc<AtomicU64>,
    intercepted: Arc<AtomicU64>,
    tunneled: Arc<AtomicU64>,
) {
    let _ = client.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = client.set_write_timeout(Some(Duration::from_secs(10)));
    total.fetch_add(1, Ordering::Relaxed);

    let mut req_buf = Vec::with_capacity(4096);
    let mut chunk = [0_u8; 2048];
    let header_end = loop {
        match client.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                req_buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = req_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
                if req_buf.len() > 65_536 {
                    return;
                }
            }
            Err(_) => return,
        }
    };

    let head = String::from_utf8_lossy(&req_buf[..header_end]);
    let first_line = head.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");
    let version = parts.next().unwrap_or("HTTP/1.1");

    let host = head
        .lines()
        .skip(1)
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.eq_ignore_ascii_case("host") {
                Some(v.trim().to_string())
            } else {
                None
            }
        })
        .unwrap_or_else(|| target.to_string());

    if method.eq_ignore_ascii_case("CONNECT") {
        let dest = if target.contains(':') {
            target.to_string()
        } else {
            format!("{target}:443")
        };
        if proxy.should_intercept(&dest) {
            intercepted.fetch_add(1, Ordering::Relaxed);
        } else {
            tunneled.fetch_add(1, Ordering::Relaxed);
        }
        if let Ok(upstream) = TcpStream::connect(&dest) {
            let _ = client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n");
            let Ok(mut c_read) = client.try_clone() else {
                return;
            };
            let Ok(mut u_write) = upstream.try_clone() else {
                return;
            };
            let mut u_read = upstream;
            let mut c_write = client;
            let t1 = std::thread::spawn(move || {
                let _ = std::io::copy(&mut c_read, &mut u_write);
            });
            let _ = std::io::copy(&mut u_read, &mut c_write);
            let _ = t1.join();
        } else {
            let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n");
        }
        return;
    }

    let is_intercepted = proxy.should_intercept(&host);
    let upstream_addr = if is_intercepted {
        intercepted.fetch_add(1, Ordering::Relaxed);
        format!("127.0.0.1:{}", proxy.router_target_port())
    } else {
        tunneled.fetch_add(1, Ordering::Relaxed);
        if host.contains(':') {
            host.clone()
        } else {
            format!("{host}:80")
        }
    };

    let Ok(mut upstream) = TcpStream::connect(&upstream_addr) else {
        let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n");
        return;
    };
    let _ = upstream.set_read_timeout(Some(Duration::from_secs(30)));

    let rel_path = if let Some(rest) = target
        .strip_prefix("http://")
        .or_else(|| target.strip_prefix("https://"))
    {
        rest.find('/').map(|i| &rest[i..]).unwrap_or("/")
    } else {
        target
    };
    let mut forwarded = format!("{method} {rel_path} {version}\r\n");
    for line in head.lines().skip(1) {
        if line.is_empty() {
            break;
        }
        if !line.to_lowercase().starts_with("proxy-connection:") {
            forwarded.push_str(line);
            forwarded.push_str("\r\n");
        }
    }
    forwarded.push_str("\r\n");
    if upstream.write_all(forwarded.as_bytes()).is_err() {
        return;
    }
    if req_buf.len() > header_end && upstream.write_all(&req_buf[header_end..]).is_err() {
        return;
    }
    let _ = std::io::copy(&mut upstream, &mut client);
}

fn surface_sidebar(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(9, 9, 11)
    } else {
        p.sidebar
    }
}

fn surface_canvas(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(9, 9, 11)
    } else {
        p.editor
    }
}

fn surface_card(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(18, 17, 24)
    } else {
        p.panel
    }
}

fn surface_topology(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(12, 11, 18)
    } else {
        Color32::from_rgb(
            p.editor.r().saturating_sub(6),
            p.editor.g().saturating_sub(6),
            p.editor.b().saturating_sub(4),
        )
    }
}

fn surface_code(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(24, 22, 34)
    } else {
        p.elevated
    }
}

fn text_primary(p: &ThemePalette) -> Color32 {
    p.text
}

fn readable_on(bg: Color32, preferred: Color32) -> Color32 {
    if contrast_ratio(preferred, bg) >= 4.5 {
        return preferred;
    }
    let white = Color32::WHITE;
    let black = Color32::from_rgb(15, 15, 20);
    if contrast_ratio(white, bg) >= contrast_ratio(black, bg) {
        white
    } else {
        black
    }
}

fn color_purple(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(174, 138, 255)
    } else {
        Color32::from_rgb(106, 56, 208)
    }
}

fn color_blue(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(96, 175, 255)
    } else {
        Color32::from_rgb(24, 100, 198)
    }
}

fn color_green(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(74, 214, 138)
    } else {
        Color32::from_rgb(20, 132, 74)
    }
}

fn color_amber(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(245, 184, 76)
    } else {
        Color32::from_rgb(168, 102, 12)
    }
}

fn color_red(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(244, 104, 104)
    } else {
        Color32::from_rgb(186, 36, 36)
    }
}

fn color_pink(p: &ThemePalette) -> Color32 {
    if p.dark {
        Color32::from_rgb(244, 114, 182)
    } else {
        Color32::from_rgb(184, 34, 108)
    }
}

fn status_pill(ui: &mut egui::Ui, text: &str, color: Color32, palette: &ThemePalette) {
    let fill = Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        if palette.dark { 34 } else { 28 },
    );
    let fg = if palette.dark {
        color
    } else {
        readable_on(surface_card(palette), color)
    };
    egui::Frame::none()
        .fill(fill)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 100),
        ))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).color(fg).strong());
        });
}

fn nav_item(
    ui: &mut egui::Ui,
    icon: UiIcon,
    label: &str,
    active: bool,
    trailing: Option<UiIcon>,
    palette: &ThemePalette,
) -> bool {
    let desired = Vec2::new(ui.available_width().max(120.0), 30.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let active_accent = if palette.dark {
        Color32::from_rgb(168, 85, 247)
    } else {
        Color32::from_rgb(126, 34, 206)
    };
    let bg = if active {
        Color32::from_rgba_unmultiplied(
            active_accent.r(),
            active_accent.g(),
            active_accent.b(),
            if palette.dark { 36 } else { 26 },
        )
    } else if resp.hovered() {
        palette.list_hover
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, Rounding::same(8.0), bg);
    }
    if active {
        let bar = Rect::from_min_size(
            Pos2::new(rect.left(), rect.top() + 5.0),
            Vec2::new(3.0, rect.height() - 10.0),
        );
        ui.painter()
            .rect_filled(bar, Rounding::same(2.0), active_accent);
    }

    let fg = if active {
        active_accent
    } else if resp.hovered() {
        text_primary(palette)
    } else {
        palette.muted
    };
    let ic_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.center().y - 7.5),
        Vec2::splat(15.0),
    );
    paint_ui_icon(
        ui.painter(),
        ic_rect.center(),
        icon,
        if active { active_accent } else { fg },
        1.0,
    );

    let text_pos = Pos2::new(rect.left() + 32.0, rect.center().y);
    ui.painter().text(
        text_pos,
        Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        fg,
    );

    if let Some(tr_ic) = trailing {
        let tr_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 20.0, rect.center().y - 6.0),
            Vec2::splat(12.0),
        );
        paint_ui_icon(ui.painter(), tr_rect.center(), tr_ic, palette.muted, 0.8);
    }

    resp.clicked()
}

fn kpi_card(
    ui: &mut egui::Ui,
    title: &str,
    value: &str,
    subtitle: Option<&str>,
    accent: Color32,
    palette: &ThemePalette,
) {
    egui::Frame::none()
        .fill(surface_card(palette))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .rounding(Rounding::same(10.0))
        .inner_margin(egui::Margin::symmetric(14.0, 11.0))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(title)
                    .size(10.0)
                    .color(palette.muted)
                    .strong(),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(value).size(20.0).color(accent).strong());
            if let Some(sub) = subtitle {
                ui.add_space(2.0);
                ui.label(RichText::new(sub).size(10.0).color(palette.muted));
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn draw_topology_graph(
    ui: &mut egui::Ui,
    rect: Rect,
    conns: &[ProviderConnection],
    history: &[UsageEntry],
    active_requests: &HashMap<String, usize>,
    show_all: bool,
    logos: Option<&LogoTextures>,
    zoom: f32,
    pan: Vec2,
    palette: &ThemePalette,
) -> Option<String> {
    let painter = ui.painter_at(rect);
    let dot_col = if palette.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 16)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 18)
    };
    let step = (20.0 * zoom).clamp(12.0, 32.0);
    let start_x = rect.left() + (pan.x.rem_euclid(step));
    let start_y = rect.top() + (pan.y.rem_euclid(step));
    let mut x = start_x;
    while x < rect.right() {
        let mut y = start_y;
        while y < rect.bottom() {
            painter.circle_filled(Pos2::new(x, y), 1.0, dot_col);
            y += step;
        }
        x += step;
    }

    let center = rect.center() + pan;
    let hub_w = 156.0 * zoom;
    let hub_h = 48.0 * zoom;
    let hub_rect = Rect::from_center_size(center, Vec2::new(hub_w, hub_h));

    let mut prov_map: HashMap<String, (usize, u64, bool, u64, usize)> = HashMap::new();
    for c in conns {
        if c.is_active {
            let e = prov_map
                .entry(c.provider.clone())
                .or_insert((0, 0, false, 0, 0));
            e.0 += 1;
            if c.last_error.is_some() {
                e.2 = true;
            }
        }
    }
    for (p, &cnt) in active_requests {
        if cnt > 0 {
            let key = prov_map
                .keys()
                .find(|k| k.eq_ignore_ascii_case(p))
                .cloned()
                .unwrap_or_else(|| p.clone());
            let e = prov_map.entry(key).or_insert((1, 0, false, 0, 0));
            e.4 += cnt;
        }
    }
    let last_prov = history
        .last()
        .map(|h| h.provider.clone())
        .unwrap_or_default();
    let now_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for h in history {
        if let Some(e) = prov_map.get_mut(&h.provider) {
            e.1 += 1;
            e.3 = e.3.max(h.timestamp);
        }
    }
    let mut active_provs: Vec<(String, usize, u64, bool, u64, usize)> = prov_map
        .into_iter()
        .map(|(p, (cnt, reqs, has_err, last_ts, inflight))| {
            (p, cnt, reqs, has_err, last_ts, inflight)
        })
        .collect();
    active_provs.sort_by(|a, b| {
        b.5.cmp(&a.5)
            .then_with(|| b.4.cmp(&a.4))
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.0.cmp(&b.0))
    });
    if !show_all && active_provs.len() > 16 {
        let live_or_recent: usize = active_provs
            .iter()
            .filter(|p| p.5 > 0 || (p.4 > 0 && now_s.saturating_sub(p.4) <= 15))
            .count();
        active_provs.truncate(16.max(live_or_recent));
    }

    let accent = palette.accent_bright;
    let t = ui.input(|i| i.time) as f32;
    let pulse_t = (t * 0.72).fract();
    let ping_phase = (t * 1.15).fract();
    if !active_provs.is_empty() {
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

    let mut clicked_provider = None;
    let ptr_pos = ui.input(|i| i.pointer.interact_pos());
    let clicked_now = ui.input(|i| i.pointer.primary_clicked());

    let total_in_flight: usize = active_requests.values().copied().sum();
    let active_recent_cnt: usize = active_provs
        .iter()
        .filter(|(_, _, _, _, ts, inflight)| {
            *inflight > 0 || (*ts > 0 && now_s.saturating_sub(*ts) <= 15)
        })
        .count();

    if active_provs.is_empty() {
        let placeholder_center = Pos2::new(center.x, center.y - 110.0 * zoom);
        let placeholder_rect =
            Rect::from_center_size(placeholder_center, Vec2::new(152.0 * zoom, 40.0 * zoom));
        draw_bezier_pipe(
            &painter,
            Pos2::new(hub_rect.center().x, hub_rect.top()),
            Pos2::new(placeholder_rect.center().x, placeholder_rect.bottom()),
            Color32::from_rgba_unmultiplied(
                palette.muted.r(),
                palette.muted.g(),
                palette.muted.b(),
                90,
            ),
            palette.muted,
            pulse_t,
            t,
            false,
        );
        painter.rect_filled(placeholder_rect, Rounding::same(8.0), surface_card(palette));
        painter.rect_stroke(
            placeholder_rect,
            Rounding::same(8.0),
            Stroke::new(1.0_f32, palette.border),
        );
        painter.text(
            placeholder_rect.center(),
            Align2::CENTER_CENTER,
            "Add Provider ->",
            egui::FontId::proportional((11.5 * zoom).clamp(9.0, 14.0)),
            palette.muted,
        );
    } else {
        let count = active_provs.len();
        let base_rx =
            ((rect.width() * 0.34).max(200.0) * zoom).min((rect.width() * 0.43).max(160.0));
        let base_ry =
            ((rect.height() * 0.34).max(115.0) * zoom).min((rect.height() * 0.41).max(95.0));
        let node_w = (if count > 12 { 126.0 } else { 150.0 }) * zoom;
        let node_h = (if count > 12 { 32.0 } else { 40.0 }) * zoom;
        let reg = dardcor_router::providers::ProviderRegistry::global();

        for (idx, (prov_id, _acc_cnt, _req_cnt, has_err, last_ts, inflight)) in
            active_provs.iter().enumerate()
        {
            let (rx, ry, ring_idx, ring_len) = if count > 16 {
                let inner_max = 12;
                if idx < inner_max {
                    (base_rx * 0.72, base_ry * 0.72, idx, inner_max)
                } else {
                    (
                        base_rx * 1.06,
                        base_ry * 1.06,
                        idx - inner_max,
                        count - inner_max,
                    )
                }
            } else {
                (base_rx, base_ry, idx, count)
            };
            let angle = if ring_len == 1 {
                -std::f32::consts::FRAC_PI_2
            } else {
                -std::f32::consts::FRAC_PI_2
                    + (2.0 * std::f32::consts::PI * ring_idx as f32) / ring_len as f32
            };
            let cx = center.x + rx * angle.cos();
            let cy = center.y + ry * angle.sin();
            let nr = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(node_w, node_h));

            let is_live = *inflight > 0 || (*last_ts > 0 && now_s.saturating_sub(*last_ts) <= 15);
            let is_recent_warm = *last_ts > 0 && now_s.saturating_sub(*last_ts) <= 90;
            let is_last = prov_id == &last_prov;
            let dx = cx - center.x;
            let dy = cy - center.y;
            let (src_pt, dst_pt) = if dy.abs() * 1.35 > dx.abs() {
                if dy < 0.0 {
                    (
                        Pos2::new(hub_rect.center().x, hub_rect.top()),
                        Pos2::new(nr.center().x, nr.bottom()),
                    )
                } else {
                    (
                        Pos2::new(hub_rect.center().x, hub_rect.bottom()),
                        Pos2::new(nr.center().x, nr.top()),
                    )
                }
            } else if dx >= 0.0 {
                (
                    Pos2::new(hub_rect.right(), hub_rect.center().y),
                    Pos2::new(nr.left(), nr.center().y),
                )
            } else {
                (
                    Pos2::new(hub_rect.left(), hub_rect.center().y),
                    Pos2::new(nr.right(), nr.center().y),
                )
            };

            let (line_col, pulse_col, electric) = if *has_err && !is_live {
                (
                    Color32::from_rgb(239, 68, 68),
                    Color32::from_rgb(252, 165, 165),
                    false,
                )
            } else if is_live {
                (
                    Color32::from_rgb(34, 211, 238),
                    Color32::from_rgb(253, 224, 71),
                    true,
                )
            } else if is_recent_warm || is_last {
                (
                    Color32::from_rgb(245, 158, 11),
                    Color32::from_rgb(253, 224, 71),
                    false,
                )
            } else {
                (
                    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 120),
                    accent,
                    false,
                )
            };

            let local_pulse = (pulse_t + idx as f32 * 0.13).fract();
            draw_bezier_pipe(
                &painter,
                src_pt,
                dst_pt,
                line_col,
                pulse_col,
                local_pulse,
                t + idx as f32 * 0.7,
                electric,
            );

            let hovered = ptr_pos.is_some_and(|p| nr.contains(p) && rect.contains(p));
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if clicked_now {
                    clicked_provider = Some(prov_id.clone());
                }
            }

            if is_live {
                let ping_expand = 3.0 + ping_phase * 14.0 * zoom;
                let ping_alpha = ((1.0 - ping_phase) * 145.0).clamp(0.0, 255.0) as u8;
                painter.rect_stroke(
                    nr.expand(ping_expand),
                    Rounding::same(10.0),
                    Stroke::new(
                        2.0_f32,
                        Color32::from_rgba_unmultiplied(34, 211, 238, ping_alpha),
                    ),
                );
            }

            let node_border = if hovered || is_live {
                line_col
            } else {
                palette.border
            };
            painter.rect_filled(
                nr,
                Rounding::same(8.0),
                if hovered {
                    palette.list_hover
                } else {
                    surface_card(palette)
                },
            );
            painter.rect_stroke(
                nr,
                Rounding::same(8.0),
                Stroke::new(
                    if hovered || is_live { 1.8_f32 } else { 1.0_f32 },
                    node_border,
                ),
            );

            let icon_sz = (20.0 * zoom).clamp(13.0, 26.0);
            let icon_rect = Rect::from_min_size(
                Pos2::new(nr.left() + 8.0 * zoom, nr.center().y - icon_sz * 0.5),
                Vec2::splat(icon_sz),
            );
            if let Some(tex) = logos.and_then(|l| l.provider_icon(prov_id)) {
                painter.image(
                    tex.id(),
                    icon_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                painter.rect_filled(icon_rect, Rounding::same(4.0), palette.elevated);
                let abbr: String = prov_id.chars().take(2).collect::<String>().to_uppercase();
                painter.text(
                    icon_rect.center(),
                    Align2::CENTER_CENTER,
                    abbr,
                    egui::FontId::proportional((9.5 * zoom).clamp(8.0, 12.0)),
                    accent,
                );
            }

            let disp_name = reg.get(prov_id).map(|p| p.name.as_str()).unwrap_or(prov_id);
            let max_chars = if count > 12 { 11 } else { 14 };
            painter.text(
                Pos2::new(icon_rect.right() + 7.0 * zoom, nr.center().y),
                Align2::LEFT_CENTER,
                truncate_str(disp_name, max_chars),
                egui::FontId::proportional((11.5 * zoom).clamp(8.5, 14.0)),
                text_primary(palette),
            );

            let dot_col = if *has_err && !is_live {
                color_red(palette)
            } else if is_live {
                Color32::from_rgb(34, 211, 238)
            } else {
                color_green(palette)
            };
            painter.circle_filled(
                Pos2::new(nr.right() - 10.0 * zoom, nr.center().y),
                if is_live { 3.6 * zoom } else { 2.8 * zoom },
                dot_col,
            );
            if *inflight > 0 {
                let badge_pos = Pos2::new(nr.right() - 4.0 * zoom, nr.top() - 2.0 * zoom);
                painter.circle_filled(badge_pos, 7.5 * zoom, Color32::from_rgb(253, 224, 71));
                painter.text(
                    badge_pos,
                    Align2::CENTER_CENTER,
                    inflight.to_string(),
                    egui::FontId::proportional((9.0 * zoom).clamp(7.5, 11.0)),
                    Color32::from_rgb(15, 23, 42),
                );
            }
        }
    }

    let powering = total_in_flight > 0 || active_recent_cnt > 0;
    let hub_border = if powering {
        Color32::from_rgb(253, 224, 71)
    } else {
        accent
    };
    if powering {
        let hub_pulse = 4.0 + ping_phase * 16.0 * zoom;
        let hub_alpha = ((1.0 - ping_phase) * 140.0).clamp(0.0, 255.0) as u8;
        painter.rect_stroke(
            hub_rect.expand(hub_pulse),
            Rounding::same(14.0),
            Stroke::new(
                2.2_f32,
                Color32::from_rgba_unmultiplied(253, 224, 71, hub_alpha),
            ),
        );
    }
    let glow_alpha = if powering {
        (52.0 + 28.0 * (t * 6.0).sin()) as u8
    } else {
        40
    };
    let glow =
        Color32::from_rgba_unmultiplied(hub_border.r(), hub_border.g(), hub_border.b(), glow_alpha);
    painter.rect_filled(hub_rect.expand(6.0), Rounding::same(14.0), glow);
    painter.rect_filled(hub_rect, Rounding::same(10.0), surface_card(palette));
    painter.rect_stroke(
        hub_rect,
        Rounding::same(10.0),
        Stroke::new(1.9_f32, hub_border),
    );

    if let Some(tex) = logos {
        let icon_sz = (22.0 * zoom).clamp(14.0, 28.0);
        let ir = Rect::from_min_size(
            Pos2::new(
                hub_rect.left() + 10.0 * zoom,
                hub_rect.center().y - icon_sz * 0.5,
            ),
            Vec2::splat(icon_sz),
        );
        painter.image(
            tex.small_icon.id(),
            ir,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    let tx = hub_rect.left() + 38.0 * zoom;
    painter.text(
        Pos2::new(tx, hub_rect.center().y - 6.5 * zoom),
        Align2::LEFT_CENTER,
        "Dardcor Router",
        egui::FontId::proportional((12.0 * zoom).clamp(9.5, 15.0)),
        if powering {
            Color32::from_rgb(253, 224, 71)
        } else {
            text_primary(palette)
        },
    );
    let hub_sub = if total_in_flight > 0 {
        format!("{} active", total_in_flight)
    } else {
        format!("{} ready", conns.iter().filter(|c| c.is_active).count())
    };
    painter.text(
        Pos2::new(tx, hub_rect.center().y + 8.0 * zoom),
        Align2::LEFT_CENTER,
        hub_sub,
        egui::FontId::proportional((10.0 * zoom).clamp(8.5, 12.5)),
        if total_in_flight > 0 {
            Color32::from_rgb(253, 224, 71)
        } else {
            color_green(palette)
        },
    );

    if powering {
        let active_n = total_in_flight.max(active_recent_cnt);
        let badge_rect = Rect::from_center_size(
            Pos2::new(hub_rect.center().x, hub_rect.top() - 10.0 * zoom),
            Vec2::new(64.0 * zoom, 16.0 * zoom),
        );
        painter.rect_filled(
            badge_rect,
            Rounding::same(8.0),
            Color32::from_rgb(253, 224, 71),
        );
        painter.text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            format!("{active_n} active"),
            egui::FontId::proportional((9.5 * zoom).clamp(8.0, 11.5)),
            Color32::from_rgb(15, 23, 42),
        );
    }

    clicked_provider
}

#[allow(clippy::too_many_arguments)]
fn draw_bezier_pipe(
    painter: &egui::Painter,
    start: Pos2,
    end: Pos2,
    line_col: Color32,
    pulse_col: Color32,
    pulse_t: f32,
    anim_time: f32,
    electric: bool,
) {
    let dx = (end.x - start.x) * 0.45;
    let dy = (end.y - start.y) * 0.45;
    let (c1, c2) = if dy.abs() > dx.abs() {
        (
            Pos2::new(start.x, start.y + dy),
            Pos2::new(end.x, end.y - dy),
        )
    } else {
        (
            Pos2::new(start.x + dx, start.y),
            Pos2::new(end.x - dx, end.y),
        )
    };
    let segs = 24;
    let mut prev = start;
    let flicker = 0.72 + 0.28 * (anim_time * 18.0).sin().abs();
    let halo_alpha = (95.0 * flicker) as u8;
    let dash_shift = (anim_time * 14.0) as usize;

    for i in 1..=segs {
        let t = i as f32 / segs as f32;
        let pt = cubic_bezier(start, c1, c2, end, t);
        if electric {
            painter.line_segment(
                [prev, pt],
                Stroke::new(
                    7.5_f32,
                    Color32::from_rgba_unmultiplied(34, 211, 238, halo_alpha),
                ),
            );
            if !(i + dash_shift).is_multiple_of(3) {
                painter.line_segment(
                    [prev, pt],
                    Stroke::new(3.8_f32, Color32::from_rgba_unmultiplied(74, 222, 128, 220)),
                );
            }
            painter.line_segment(
                [prev, pt],
                Stroke::new(1.8_f32, Color32::from_rgb(248, 250, 252)),
            );
        } else {
            painter.line_segment([prev, pt], Stroke::new(1.5_f32, line_col));
        }
        prev = pt;
    }

    if electric {
        let orb1 = cubic_bezier(start, c1, c2, end, pulse_t.clamp(0.0, 1.0));
        let orb2 = cubic_bezier(start, c1, c2, end, (pulse_t + 0.333).fract());
        let orb3 = cubic_bezier(start, c1, c2, end, (pulse_t + 0.666).fract());
        painter.circle_filled(orb1, 4.4, Color32::from_rgb(253, 224, 71));
        painter.circle_filled(orb2, 3.6, Color32::from_rgb(103, 232, 249));
        painter.circle_filled(orb3, 3.0, Color32::WHITE);
    } else {
        let p_pos = cubic_bezier(start, c1, c2, end, pulse_t.clamp(0.0, 1.0));
        painter.circle_filled(p_pos, 2.8, pulse_col);
    }
}

fn cubic_bezier(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;
    Pos2::new(
        uuu * p0.x + 3.0 * uu * t * p1.x + 3.0 * u * tt * p2.x + ttt * p3.x,
        uuu * p0.y + 3.0 * uu * t * p1.y + 3.0 * u * tt * p2.y + ttt * p3.y,
    )
}

fn draw_time_series_chart(
    ui: &mut egui::Ui,
    series: &[(String, f64, u64, u64, f64)],
    metric: ChartMetric,
    height: f32,
    palette: &ThemePalette,
) {
    let width = ui.available_width().max(200.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(rect);

    if series.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No time-series usage data yet.",
            egui::FontId::proportional(12.0),
            palette.muted,
        );
        return;
    }

    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 48.0, rect.top() + 10.0),
        Pos2::new(rect.right() - 12.0, rect.bottom() - 22.0),
    );
    let max_val = series.iter().map(|s| s.1).fold(0.0_f64, f64::max).max(1.0);
    let grid_col = if palette.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 16)
    } else {
        Color32::from_rgba_unmultiplied(0, 0, 0, 16)
    };

    for step in 0..=3 {
        let frac = step as f32 / 3.0;
        let y = plot.bottom() - frac * plot.height();
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0_f32, grid_col),
        );
        let tick_v = max_val * frac as f64;
        let lbl = match metric {
            ChartMetric::Tokens => fmt_num(tick_v as u64),
            ChartMetric::Cost => format!("${tick_v:.2}"),
        };
        painter.text(
            Pos2::new(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            lbl,
            egui::FontId::proportional(10.0),
            palette.muted,
        );
    }

    let n = series.len();
    let accent = match metric {
        ChartMetric::Tokens => color_purple(palette),
        ChartMetric::Cost => color_amber(palette),
    };
    let mut pts = Vec::with_capacity(n);
    for (i, (_, val, _, _, _)) in series.iter().enumerate() {
        let x = if n == 1 {
            plot.center().x
        } else {
            plot.left() + (i as f32 / (n - 1) as f32) * plot.width()
        };
        let y = plot.bottom() - ((*val / max_val) as f32).clamp(0.0, 1.0) * plot.height();
        pts.push(Pos2::new(x, y));
    }

    let area_fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36);
    for pair in pts.windows(2) {
        let quad = vec![
            pair[0],
            pair[1],
            Pos2::new(pair[1].x, plot.bottom()),
            Pos2::new(pair[0].x, plot.bottom()),
        ];
        painter.add(egui::Shape::convex_polygon(quad, area_fill, Stroke::NONE));
    }
    for pair in pts.windows(2) {
        painter.line_segment([pair[0], pair[1]], Stroke::new(2.0_f32, accent));
    }
    for pt in &pts {
        painter.circle_filled(*pt, 2.6, accent);
    }

    if let Some((first_d, _, _, _, _)) = series.first() {
        painter.text(
            Pos2::new(plot.left(), rect.bottom() - 8.0),
            Align2::LEFT_CENTER,
            first_d,
            egui::FontId::proportional(10.0),
            palette.muted,
        );
    }
    if n > 1 {
        if let Some((last_d, _, _, _, _)) = series.last() {
            painter.text(
                Pos2::new(plot.right(), rect.bottom() - 8.0),
                Align2::RIGHT_CENTER,
                last_d,
                egui::FontId::proportional(10.0),
                palette.muted,
            );
        }
    }

    if let Some(hover_pos) = resp.hover_pos() {
        if plot.contains(hover_pos) {
            let nearest = pts
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    (a.x - hover_pos.x)
                        .abs()
                        .total_cmp(&(b.x - hover_pos.x).abs())
                })
                .map(|(idx, _)| idx);
            if let Some(idx) = nearest {
                let pt = pts[idx];
                let (ref date, _, reqs, toks, cost) = series[idx];
                painter.circle_stroke(pt, 5.0, Stroke::new(1.5_f32, text_primary(palette)));
                resp.on_hover_text(format!(
                    "{date}\nRequests: {}\nTokens: {}\nEst. Cost: ${cost:.4}",
                    fmt_num(reqs),
                    fmt_num(toks)
                ));
            }
        }
    }
}

fn draw_horizontal_bar_chart(
    ui: &mut egui::Ui,
    items: &[(String, f64, String, u64)],
    bar_color: Color32,
    empty_msg: &str,
    palette: &ThemePalette,
) {
    if items.is_empty() {
        ui.label(RichText::new(empty_msg).size(11.5).color(palette.muted));
        return;
    }
    let max_v = items.iter().map(|x| x.1).fold(0.0_f64, f64::max).max(1.0);

    for (name, val, label, errs) in items {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(truncate_str(name, 24))
                    .size(11.0)
                    .color(text_primary(palette))
                    .monospace(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(label).size(11.0).color(bar_color).strong());
                if *errs > 0 {
                    ui.label(
                        RichText::new(format!("({errs} err)"))
                            .size(10.0)
                            .color(color_red(palette)),
                    );
                }
            });
        });
        let frac = (*val / max_v).clamp(0.0, 1.0) as f32;
        let (bar_rect, _) = ui.allocate_exact_size(
            Vec2::new(ui.available_width().max(80.0), 6.0),
            Sense::hover(),
        );
        ui.painter()
            .rect_filled(bar_rect, Rounding::same(3.0), surface_code(palette));
        let fill_rect = Rect::from_min_size(
            bar_rect.min,
            Vec2::new((bar_rect.width() * frac).max(2.0), 6.0),
        );
        ui.painter()
            .rect_filled(fill_rect, Rounding::same(3.0), bar_color);
        ui.add_space(5.0);
    }
}

fn mask_api_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() <= 10 {
        return "••••••••".to_string();
    }
    let prefix: String = chars.iter().take(6).collect();
    let suffix: String = chars
        .iter()
        .rev()
        .take(4)
        .copied()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{prefix}...{suffix}")
}

fn extract_thinking_text(val: &Value) -> Option<String> {
    if let Some(rc) = val
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| {
            m.get("reasoning_content")
                .or_else(|| m.get("thinking"))
                .or_else(|| m.get("reasoning"))
        })
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
    {
        return Some(rc.to_string());
    }
    if let Some(arr) = val.get("content").and_then(|c| c.as_array()) {
        let blocks: Vec<&str> = arr
            .iter()
            .filter(|b| b.get("type").and_then(|t| t.as_str()) == Some("thinking"))
            .filter_map(|b| {
                b.get("thinking")
                    .or_else(|| b.get("text"))
                    .and_then(|s| s.as_str())
            })
            .collect();
        if !blocks.is_empty() {
            return Some(blocks.join("\n\n"));
        }
    }
    None
}

fn format_reset_countdown(resets_at: &str) -> String {
    let trimmed = resets_at.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let now = now_epoch_secs();
    let target_secs = if let Ok(n) = trimmed.parse::<u64>() {
        if n > 10_000_000_000 {
            n / 1000
        } else if n < 1_000_000_000 {
            now + n
        } else {
            n
        }
    } else if let Some(ts) = parse_iso8601_utc_secs(trimmed) {
        ts
    } else {
        return format!("Resets {trimmed}");
    };
    if target_secs <= now {
        return "Resetting soon".to_string();
    }
    let diff = target_secs - now;
    let days = diff / 86_400;
    let hours = (diff % 86_400) / 3600;
    let mins = (diff % 3600) / 60;
    if days > 0 {
        format!("Resets in {days}d {hours}h")
    } else if hours > 0 {
        format!("Resets in {hours}h {mins}m")
    } else {
        format!("Resets in {mins}m")
    }
}

fn parse_iso8601_utc_secs(s: &str) -> Option<u64> {
    let clean = s.trim().trim_end_matches('Z');
    let (date_part, time_part) = clean.split_once('T').unwrap_or((clean, "00:00:00"));
    let mut d_it = date_part.split('-');
    let year: i64 = d_it.next()?.parse().ok()?;
    let month: u32 = d_it.next()?.parse().ok()?;
    let day: u32 = d_it.next()?.parse().ok()?;
    let time_clean = time_part.split('.').next().unwrap_or(time_part);
    let time_clean = time_clean.split('+').next().unwrap_or(time_clean);
    let mut t_it = time_clean.split(':');
    let hour: u64 = t_it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let min: u64 = t_it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let sec: u64 = t_it.next().and_then(|v| v.parse().ok()).unwrap_or(0);

    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + (day as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days_since_epoch = era * 146097 + doe as i64 - 719468;
    if days_since_epoch < 0 {
        return None;
    }
    Some(days_since_epoch as u64 * 86_400 + hour * 3600 + min * 60 + sec)
}

fn is_valid_combo_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

fn fmt_num(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2}B", n as f64 / 1_000_000_000.0)
    } else if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 10_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

fn relative_time(now_secs: u64, ts: u64) -> String {
    let diff = now_secs.saturating_sub(ts);
    if diff < 5 {
        "now".to_string()
    } else if diff < 60 {
        format!("{diff}s ago")
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86_400)
    }
}

fn format_clock_or_rel(now_secs: u64, ts: u64) -> String {
    if ts == 0 {
        return "--:--:--".to_string();
    }
    let day_secs = ts % 86_400;
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    let s = day_secs % 60;
    if now_secs.saturating_sub(ts) < 86_400 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        relative_time(now_secs, ts)
    }
}

#[allow(clippy::too_many_arguments)]
fn render_stage_json_box(
    ui: &mut egui::Ui,
    rec_id: &str,
    stage_idx: usize,
    title: &str,
    payload: &Value,
    palette: &ThemePalette,
    events: &mut Vec<RouterUiEvent>,
    status_msg: &mut String,
) {
    let formatted = serde_json::to_string_pretty(payload).unwrap_or_else(|_| payload.to_string());
    egui::Frame::none()
        .fill(surface_code(palette))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::same(8.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(title)
                        .size(11.0)
                        .color(palette.accent_bright)
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Copy").clicked() {
                        events.push(RouterUiEvent::CopyText(formatted.clone()));
                        *status_msg = format!("Copied {title}");
                    }
                });
            });
            ui.add_space(4.0);
            ScrollArea::vertical()
                .id_salt(("stage_box", rec_id, stage_idx))
                .max_height(150.0)
                .show(ui, |ui| {
                    let mut ro = formatted.clone();
                    ui.add(
                        egui::TextEdit::multiline(&mut ro)
                            .code_editor()
                            .desired_rows(6)
                            .desired_width(f32::INFINITY)
                            .interactive(false),
                    );
                });
        });
}

fn proxy_pool_selector<I: std::hash::Hash>(
    ui: &mut egui::Ui,
    id_salt: I,
    selected_pool_id: &mut String,
    pools: &[ProxyPoolRecord],
) {
    let selected_label = if selected_pool_id.trim().is_empty() {
        "Direct (No Proxy)".to_string()
    } else {
        pools
            .iter()
            .find(|p| p.id == *selected_pool_id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| selected_pool_id.clone())
    };
    egui::ComboBox::from_id_salt(id_salt)
        .selected_text(selected_label)
        .show_ui(ui, |ui| {
            ui.selectable_value(selected_pool_id, String::new(), "Direct (No Proxy)");
            for pool in pools {
                ui.selectable_value(selected_pool_id, pool.id.clone(), &pool.name);
            }
        });
}

fn auth_type_for_category(category: &str) -> &'static str {
    let lower = category.to_lowercase();
    if lower.contains("oauth") {
        "oauth"
    } else if lower.contains("cookie") || lower.contains("web") {
        "web-cookie"
    } else {
        "apikey"
    }
}

fn build_new_connection(
    provider: &str,
    auth_type: &str,
    name: String,
    secret: String,
    provider_specific_data: Option<Value>,
) -> ProviderConnection {
    let (api_key, access_token) = if auth_type == "oauth" || auth_type == "web-cookie" {
        (None, Some(secret))
    } else {
        (Some(secret), None)
    };
    ProviderConnection {
        id: String::new(),
        provider: provider.to_string(),
        auth_type: auth_type.to_string(),
        name: Some(name),
        email: None,
        api_key,
        access_token,
        refresh_token: None,
        expires_at: None,
        priority: 1,
        is_active: true,
        provider_specific_data,
        test_status: None,
        last_error: None,
        rate_limited_until: None,
        created_at: None,
        updated_at: None,
        extra: HashMap::new(),
    }
}

pub(crate) fn adaptive_kpi_columns(width: f32, max_cols: usize) -> usize {
    if max_cols <= 1 {
        return 1;
    }
    if max_cols >= 7 {
        if width >= 1060.0 {
            max_cols
        } else if width >= 680.0 {
            4
        } else if width >= 400.0 {
            2
        } else {
            1
        }
    } else if max_cols == 4 {
        if width >= 760.0 {
            4
        } else if width >= 420.0 {
            2
        } else {
            1
        }
    } else if max_cols == 3 {
        if width >= 620.0 {
            3
        } else if width >= 380.0 {
            2
        } else {
            1
        }
    } else if width >= 640.0 {
        max_cols
    } else {
        1
    }
}

fn render_kpi_cards_grid(
    ui: &mut egui::Ui,
    max_cols: usize,
    items: &[(&str, &str, Option<&str>, Color32)],
    palette: &ThemePalette,
) {
    let cols_n = adaptive_kpi_columns(ui.available_width(), max_cols).max(1);
    for (row_idx, chunk) in items.chunks(cols_n).enumerate() {
        if row_idx > 0 {
            ui.add_space(8.0);
        }
        ui.columns(chunk.len(), |cols| {
            for (i, (title, value, sub, accent)) in chunk.iter().enumerate() {
                kpi_card(&mut cols[i], title, value, *sub, *accent, palette);
            }
        });
    }
}

pub(crate) fn should_collapse_sidebar(width: f32) -> bool {
    width < 760.0
}

pub(crate) fn should_stack_two_columns(width: f32) -> bool {
    width < 640.0
}

fn responsive_two_columns(ui: &mut egui::Ui, mut render_col: impl FnMut(usize, &mut egui::Ui)) {
    if should_stack_two_columns(ui.available_width()) {
        render_col(0, ui);
        ui.add_space(8.0);
        render_col(1, ui);
    } else {
        ui.columns(2, |cols| {
            render_col(0, &mut cols[0]);
            render_col(1, &mut cols[1]);
        });
    }
}

pub(crate) fn auth_status_pill_label(
    settings: &dardcor_router::RouterSettings,
    locale_id: bool,
) -> String {
    let mode = settings
        .extra
        .get("authMode")
        .and_then(|v| v.as_str())
        .unwrap_or("local");
    if mode.eq_ignore_ascii_case("oidc") {
        "Auth: OIDC".to_string()
    } else if mode.eq_ignore_ascii_case("saml") {
        "Auth: SAML".to_string()
    } else if settings.require_login {
        if locale_id {
            "Auth: Terproteksi".to_string()
        } else {
            "Auth: Authenticated".to_string()
        }
    } else if locale_id {
        "Auth: Lokal".to_string()
    } else {
        "Auth: Local".to_string()
    }
}

pub(crate) fn reorder_combo_member(models: &mut [String], idx: usize, delta: isize) -> bool {
    let target = idx as isize + delta;
    if idx >= models.len() || target < 0 || (target as usize) >= models.len() {
        return false;
    }
    models.swap(idx, target as usize);
    true
}

pub(crate) fn provider_auth_badge_info(
    category: &str,
    palette: &ThemePalette,
) -> (&'static str, Color32) {
    let c = category.to_ascii_lowercase();
    if c.contains("free") {
        ("Free", color_green(palette))
    } else if c.contains("oauth") {
        ("OAuth", color_blue(palette))
    } else if c.contains("web") || c.contains("cookie") {
        ("Web/Cookie", color_amber(palette))
    } else {
        ("API Key", color_purple(palette))
    }
}

pub(crate) fn parse_proxy_batch_lines(raw: &str) -> Vec<(String, String)> {
    raw.lines()
        .enumerate()
        .filter_map(|(idx, line)| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            if let Some((name, url)) = trimmed.split_once('|') {
                let n = name.trim();
                let u = url.trim();
                if u.is_empty() {
                    None
                } else {
                    Some((
                        if n.is_empty() {
                            format!("Imported #{}", idx + 1)
                        } else {
                            n.to_string()
                        },
                        u.to_string(),
                    ))
                }
            } else {
                Some((format!("Imported #{}", idx + 1), trimmed.to_string()))
            }
        })
        .collect()
}

fn days_from_civil_utc(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m_adj = i64::from(m) + if m > 2 { -3 } else { 9 };
    let doy = (153 * m_adj + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_date_bound_utc(raw: &str, end_of_day: bool) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let dp = s.get(0..10)?;
    let b = dp.as_bytes();
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    let y: i64 = dp.get(0..4)?.parse().ok()?;
    let m: u32 = dp.get(5..7)?.parse().ok()?;
    let d: u32 = dp.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let days = days_from_civil_utc(y, m, d);
    if days < 0 {
        return None;
    }
    let base = (days as u64) * 86400;
    Some(if end_of_day { base + 86399 } else { base })
}

pub(crate) fn paginate_request_details(
    details: Vec<RequestDetailRecord>,
    start_date: &str,
    end_date: &str,
    page: usize,
    per_page: usize,
) -> (Vec<RequestDetailRecord>, usize, usize) {
    let start_ts = parse_date_bound_utc(start_date, false);
    let end_ts = parse_date_bound_utc(end_date, true);
    let filtered: Vec<RequestDetailRecord> = details
        .into_iter()
        .filter(|r| {
            if let Some(s) = start_ts {
                if r.timestamp < s {
                    return false;
                }
            }
            if let Some(e) = end_ts {
                if r.timestamp > e {
                    return false;
                }
            }
            true
        })
        .collect();
    let limit = per_page.max(1);
    let total = filtered.len();
    let total_pages = if total == 0 { 1 } else { total.div_ceil(limit) };
    let cur_page = page.clamp(1, total_pages);
    let offset = (cur_page - 1) * limit;
    let items = filtered.into_iter().skip(offset).take(limit).collect();
    (items, cur_page, total_pages)
}

pub(crate) fn filter_pxpipe_logs(logs: &[ConsoleLogEntry]) -> Vec<&ConsoleLogEntry> {
    logs.iter()
        .filter(|entry| {
            let low = entry.message.to_ascii_lowercase();
            low.contains("pxpipe") || low.contains("rtk") || low.contains("headroom")
        })
        .collect()
}

pub(crate) fn format_pxpipe_health_badge(enabled: bool, intercepted: u64) -> String {
    if enabled {
        format!("Active ({intercepted} intercepted)")
    } else {
        "Standby".to_string()
    }
}

pub(crate) fn validate_oidc_config(issuer: &str, client_id: &str) -> Result<(), String> {
    let iss = issuer.trim();
    if iss.is_empty() || (!iss.starts_with("https://") && !iss.starts_with("http://")) {
        return Err("OIDC Issuer URL must start with http:// or https://".to_string());
    }
    if client_id.trim().is_empty() {
        return Err("OIDC Client ID is required".to_string());
    }
    Ok(())
}

pub(crate) fn validate_saml_config(
    entry_point: &str,
    issuer: &str,
    cert: &str,
) -> Result<(), String> {
    let ep = entry_point.trim();
    if ep.is_empty() || (!ep.starts_with("https://") && !ep.starts_with("http://")) {
        return Err("SAML Entry Point URL must start with http:// or https://".to_string());
    }
    if issuer.trim().is_empty() {
        return Err("SAML Issuer / Entity ID is required".to_string());
    }
    if cert.trim().is_empty() {
        return Err("SAML IdP X.509 Certificate is required".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn router_view_lands_on_endpoint_matching_v1_0_0() {
        let view = RouterViewState::new();
        assert_eq!(view.section, RouterSection::Endpoint);
        assert!(view.header_search.is_empty());
    }

    #[test]
    fn router_view_adaptive_columns_scales_across_widths() {
        assert_eq!(adaptive_kpi_columns(320.0, 7), 1);
        assert_eq!(adaptive_kpi_columns(480.0, 7), 2);
        assert_eq!(adaptive_kpi_columns(760.0, 7), 4);
        assert_eq!(adaptive_kpi_columns(1280.0, 7), 7);
        assert_eq!(adaptive_kpi_columns(480.0, 4), 2);
        assert_eq!(adaptive_kpi_columns(840.0, 4), 4);
        assert_eq!(adaptive_kpi_columns(500.0, 2), 1);
        assert_eq!(adaptive_kpi_columns(900.0, 2), 2);

        let router = AppState::in_memory();
        let mut view = RouterViewState::new();
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let pal = ThemePalette::dardcor_default();
        for sec in [
            RouterSection::Usage,
            RouterSection::Providers,
            RouterSection::TokenSaver,
            RouterSection::Mitm,
        ] {
            view.section = sec;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::SidePanel::left("narrow_router_test")
                    .exact_width(420.0)
                    .show(ctx, |ui| {
                        let _ = view.render(ui, &router, 25128, None, &pal);
                    });
            });
        }
    }

    #[test]
    fn router_view_responsive_sidebar_drawer_and_columns() {
        let mut view = RouterViewState::new();
        assert!(!view.sidebar_drawer_open);
        assert!(should_collapse_sidebar(759.0));
        assert!(!should_collapse_sidebar(760.0));
        assert!(should_stack_two_columns(639.0));
        assert!(!should_stack_two_columns(640.0));

        let router = AppState::in_memory();
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let pal = ThemePalette::dardcor_default();
        for drawer_open in [false, true] {
            view.sidebar_drawer_open = drawer_open;
            view.section = RouterSection::Settings;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::SidePanel::left("narrow_drawer_test")
                    .exact_width(500.0)
                    .show(ctx, |ui| {
                        let _ = view.render(ui, &router, 25128, None, &pal);
                    });
            });
        }
    }

    #[test]
    fn router_view_auth_engine_pills_and_sso_settings() {
        let mut view = RouterViewState::new();
        assert_eq!(view.settings_auth_mode_buf, "local");
        assert!(view.settings_oidc_issuer_buf.is_empty());
        assert!(view.settings_saml_entry_buf.is_empty());
        assert!(view.server_action_confirm.is_none());

        let router = AppState::in_memory();
        let mut settings = router.store.get_settings();
        assert_eq!(auth_status_pill_label(&settings, false), "Auth: Local");
        settings.require_login = true;
        assert_eq!(
            auth_status_pill_label(&settings, false),
            "Auth: Authenticated"
        );
        settings.extra.insert("authMode".to_string(), json!("oidc"));
        assert_eq!(auth_status_pill_label(&settings, false), "Auth: OIDC");

        view.section = RouterSection::Settings;
        view.server_action_confirm = Some("restart".to_string());
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let pal = ThemePalette::dardcor_default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = view.render(ui, &router, 25128, None, &pal);
            });
        });
    }

    #[test]
    fn router_view_combo_inline_reorder_and_strategy() {
        let mut models = vec!["openai/gpt-4o".to_string(), "claude/sonnet".to_string()];
        assert!(reorder_combo_member(&mut models, 0, 1));
        assert_eq!(models, vec!["claude/sonnet", "openai/gpt-4o"]);
        assert!(!reorder_combo_member(&mut models, 0, -1));
        assert!(!reorder_combo_member(&mut models, 1, 1));
    }

    #[test]
    fn router_view_v1_0_0_parity_quota_providers_and_cli_tools() {
        let mut view = RouterViewState::new();
        assert!(!view.quick_import_open);
        assert!(!view.mcp_registry_open);
        assert_eq!(view.cli_codex_profile, "default");
        assert_eq!(view.cli_hermes_profile, "default");

        let router = AppState::in_memory();
        view.quick_import_open = true;
        view.mcp_registry_open = true;
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let pal = ThemePalette::dardcor_default();
        for sec in [
            RouterSection::Quota,
            RouterSection::Providers,
            RouterSection::CliTools,
        ] {
            view.section = sec;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = view.render(ui, &router, 25128, None, &pal);
                });
            });
        }
    }

    #[test]
    fn router_view_provider_auth_badges_and_colors() {
        let pal = ThemePalette::dardcor_default();
        let (l_free, c_free) = provider_auth_badge_info("free", &pal);
        let (l_oauth, c_oauth) = provider_auth_badge_info("oauth", &pal);
        let (l_key, c_key) = provider_auth_badge_info("apikey", &pal);
        let (l_web, c_web) = provider_auth_badge_info("web-cookie", &pal);

        assert_eq!(l_free, "Free");
        assert_eq!(l_oauth, "OAuth");
        assert_eq!(l_key, "API Key");
        assert_eq!(l_web, "Web/Cookie");
        assert_ne!(c_free, c_oauth);
        assert_ne!(c_oauth, c_key);
        assert_ne!(c_key, c_web);
    }

    #[test]
    fn router_view_usage_breakdown_account_apikey_and_details_pagination() {
        let mut view = RouterViewState::new();
        view.breakdown_group = BreakdownGroup::ByAccount;
        assert_eq!(view.breakdown_group, BreakdownGroup::ByAccount);
        view.breakdown_group = BreakdownGroup::ByApiKey;
        assert_eq!(view.breakdown_group, BreakdownGroup::ByApiKey);

        let make_rec = |id: &str, ts: u64| RequestDetailRecord {
            id: id.to_string(),
            timestamp: ts,
            provider: "openai".to_string(),
            model: "gpt-4o".to_string(),
            status: 200,
            latency_ms: 10,
            prompt_tokens: 5,
            completion_tokens: 5,
            cached_tokens: 0,
            client_request: json!({}),
            provider_request: json!({}),
            provider_response: json!({}),
            client_response: json!({}),
        };
        let recs = vec![
            make_rec("a", 1767225600),
            make_rec("b", 1767657600),
            make_rec("c", 1767744000),
        ];
        let (page1, cur1, total_p) =
            paginate_request_details(recs.clone(), "2026-01-05", "2026-01-10", 1, 1);
        assert_eq!(cur1, 1);
        assert_eq!(total_p, 2);
        assert_eq!(page1.len(), 1);
        let (page2, cur2, _) = paginate_request_details(recs, "2026-01-05", "2026-01-10", 2, 1);
        assert_eq!(cur2, 2);
        assert_eq!(page2.len(), 1);
        assert_ne!(page1[0].id, page2[0].id);
    }

    #[test]
    fn router_view_proxy_pools_batch_import_deploy_and_multiselect() {
        let parsed =
            parse_proxy_batch_lines("http://127.0.0.1:7890\nUS East|socks5://1.2.3.4:1080\n");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].1, "http://127.0.0.1:7890");
        assert_eq!(parsed[1].0, "US East");
        assert_eq!(parsed[1].1, "socks5://1.2.3.4:1080");

        let mut view = RouterViewState::new();
        view.proxy_batch_import_open = true;
        view.proxy_deploy_open = true;
        view.selected_proxy_pool_ids.insert("pool-1".to_string());
        view.section = RouterSection::ProxyPools;
        let router = AppState::in_memory();
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let pal = ThemePalette::dardcor_default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = view.render(ui, &router, 25128, None, &pal);
            });
        });
    }

    #[test]
    fn router_view_settings_oidc_saml_tabs_and_validation() {
        assert!(validate_oidc_config("", "cid").is_err());
        assert!(validate_oidc_config("https://sso.example.com", "cid").is_ok());
        assert!(validate_saml_config("ftp://bad", "urn:x", "cert").is_err());
        assert!(validate_saml_config("https://idp.example.com/sso", "urn:x", "MIICERT").is_ok());

        let mut view = RouterViewState::new();
        view.settings_sso_tab = 1;
        view.section = RouterSection::Settings;
        let router = AppState::in_memory();
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let pal = ThemePalette::dardcor_default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = view.render(ui, &router, 25128, None, &pal);
            });
        });
    }

    #[test]
    fn router_view_quota_auto_ping_schedule_and_mcp_modal() {
        let mut view = RouterViewState::new();
        view.auto_ping_conn_id = Some("conn-1".to_string());
        view.auto_ping_interval_buf = "300".to_string();
        view.mcp_registry_open = true;
        let router = AppState::in_memory();
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let pal = ThemePalette::dardcor_default();
        for sec in [RouterSection::Quota, RouterSection::CliTools] {
            view.section = sec;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = view.render(ui, &router, 25128, None, &pal);
                });
            });
        }
    }

    #[test]
    fn router_view_token_saver_pxpipe_stats_presets_and_logs() {
        let logs = vec![
            dardcor_router::store::ConsoleLogEntry {
                timestamp: 1,
                level: "info".to_string(),
                message: "Server started".to_string(),
            },
            dardcor_router::store::ConsoleLogEntry {
                timestamp: 2,
                level: "info".to_string(),
                message: "[pxpipe:applied] Compressed tool payload by 68%".to_string(),
            },
            dardcor_router::store::ConsoleLogEntry {
                timestamp: 3,
                level: "info".to_string(),
                message: "RTK filter stripped build noise".to_string(),
            },
        ];
        let filtered = filter_pxpipe_logs(&logs);
        assert_eq!(filtered.len(), 2);
        assert!(filtered[0].message.contains("pxpipe"));
        assert!(filtered[1].message.contains("RTK"));
        assert_eq!(
            format_pxpipe_health_badge(true, 42),
            "Active (42 intercepted)"
        );
        assert_eq!(format_pxpipe_health_badge(false, 0), "Standby");

        let mut view = RouterViewState::new();
        view.section = RouterSection::TokenSaver;
        view.pxpipe_logs_expanded = true;
        let router = AppState::in_memory();
        router
            .store
            .push_log("info", "[pxpipe:applied] Saved 12000 chars".to_string());
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let pal = ThemePalette::dardcor_default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = view.render(ui, &router, 25128, None, &pal);
            });
        });
    }

    #[test]
    fn router_view_basic_chat_renders_and_holds_messages() {
        let mut view = RouterViewState::new();
        view.section = RouterSection::BasicChat;
        view.basic_chat_model = "openai/gpt-4o".to_string();
        view.basic_chat_messages
            .push(("user".to_string(), "hi".to_string()));
        view.basic_chat_messages
            .push(("assistant".to_string(), "hello from router".to_string()));
        let router = AppState::in_memory();
        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let pal = ThemePalette::dardcor_default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = view.render(ui, &router, 25128, None, &pal);
            });
        });
        assert_eq!(view.basic_chat_messages.len(), 2);
    }
}
