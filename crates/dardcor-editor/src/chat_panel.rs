/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{
    acp_agents::{detect_agents, AgentDef, DetectedAgent, BUILTIN_AGENT_ID},
    acp_client::{
        config_options_from_result, current_model_from_new_result, models_from_new_result,
        session_id_from_result,
        AcpClientHandle, AcpConfigOption, AcpEvent, AcpModelOption,
    },
    icons::{icon_button, paint_ui_icon, ui_icon_glyph, LogoTextures, UiIcon},
    scm::draw_indeterminate_progress_bar,
    theme::{codicon_font, ThemePalette},
};
use dardcor_agent_engine::{
    CodeBlockProcessor, ContextCompactor, ContextPacker, PromptFile, PromptFileParser, RuleItem,
    RuleLoader, SnapshotTracker,
};
use dardcor_tools::{TodoItem, TodoStatus};
use eframe::egui::{
    self, text::LayoutJob, Color32, FontId, Key, Modifiers, Pos2, RichText, Rounding, ScrollArea,
    Sense, Stroke, TextFormat, Vec2,
};
use egui_extras::syntax_highlighting::{highlight, CodeTheme};
use ignore::WalkBuilder;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, Receiver, Sender},
    Arc,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BUILTIN_SLASH_COMMANDS: &[(&str, &str)] = &[
    ("/explain", "Explain active file or selected code"),
    ("/fix", "Diagnose and fix bugs or compiler errors"),
    ("/review", "Review workspace changes for issues and risks"),
    ("/tests", "Generate unit tests for active code"),
    ("/refactor", "Refactor code for clarity and performance"),
    ("/plan", "Switch to Plan mode and draft step-by-step plan"),
    ("/compact", "Compact older turns to free context window"),
    ("/clear", "Archive current chat and start fresh"),
    ("/new", "Archive current chat and start a new session"),
    ("/newNotebook", "Create a new Jupyter notebook (.ipynb)"),
    ("/semanticSearch", "Run semantic search across the workspace"),
    ("/setupTests", "Set up testing framework and initial tests"),
    ("/error", "Diagnose and fix current compiler/workspace errors"),
    ("/search", "Search across workspace files and symbols"),
    ("/init", "Initialize workspace instructions (DARDCOR.md / .dardcorrules)"),
    ("/pr-comments", "Review diff and draft or address PR comments"),
    ("/security-review", "Perform a security audit of workspace and changes"),
    ("/simplify", "Simplify and clean up recent code changes"),
    ("/agents", "List available .agent.md agents and subagents"),
    ("/hooks", "Inspect or configure workspace hooks"),
    ("/memory", "Inspect or update persistent project memory"),
];

const DEFAULT_CONTEXT_WINDOW: usize = 128_000;

static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChatMode {
    Agent,
    Ask,
    Edit,
    Plan,
}

impl ChatMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Agent => "Agent",
            Self::Ask => "Ask",
            Self::Edit => "Edit",
            Self::Plan => "Plan",
        }
    }

    #[allow(dead_code)]
    pub fn next(self) -> Self {
        match self {
            Self::Agent => Self::Ask,
            Self::Ask => Self::Edit,
            Self::Edit => Self::Plan,
            Self::Plan => Self::Agent,
        }
    }

    pub fn placeholder(self) -> &'static str {
        match self {
            Self::Agent => "Describe what to build or fix (@ to mention, / for commands)",
            Self::Ask => "Ask a question about your codebase (@ to mention, / for commands)",
            Self::Edit => "Describe code changes to apply (@ to mention, / for commands)",
            Self::Plan => "Describe a feature to plan step by step (@ to mention)",
        }
    }

    pub fn is_read_only(self) -> bool {
        matches!(self, Self::Ask | Self::Plan)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PermissionMode {
    Default,
    AutoApproveEdits,
    FullAuto,
}

impl PermissionMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default permissions",
            Self::AutoApproveEdits => "Auto-approve edits",
            Self::FullAuto => "Full Auto",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Default => "Ask approval before editing files, deleting files, or running commands",
            Self::AutoApproveEdits => "Auto-approve file edits; ask before deletions, commands, or web fetch",
            Self::FullAuto => "Auto-approve all safe workspace tools (dangerous commands remain blocked)",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ContextChip {
    Selection,
    Problems,
    Git,
    Terminal,
    Workspace,
}

impl ContextChip {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Selection => "@selection",
            Self::Problems => "@problems",
            Self::Git => "@git",
            Self::Terminal => "@terminal",
            Self::Workspace => "@workspace",
        }
    }
}

#[derive(Clone, Default)]
pub struct EditorContextSnapshot {
    pub selection_text: Option<String>,
    pub problems_summary: Option<String>,
    pub terminal_output: Option<String>,
    pub git_summary: Option<String>,
}

#[derive(Clone)]
pub struct FileCheckpointEntry {
    pub abs_path: PathBuf,
    pub rel_path: String,
    pub existed_before: bool,
    pub original_content: Option<String>,
    pub current_content: Option<String>,
    pub added_lines: usize,
    pub removed_lines: usize,
}

pub enum ChatExtraAction {
    ApplyCode {
        code: String,
        file_path: Option<String>,
    },
    RunTerminalCommand(String),
    OpenFile(PathBuf),
    OpenDiff {
        title: String,
        diff_body: String,
    },
    OpenPlanDocument {
        title: String,
        markdown: String,
    },
    StatusMessage(String),
}

#[derive(Clone)]
pub enum ChatPart {
    Thinking {
        text: String,
        duration_ms: Option<u64>,
    },
    ToolCall(usize),
    Markdown(String),
}

#[derive(Clone)]
pub struct ToolRunCard {
    pub name: String,
    pub args_preview: String,
    pub args_full: String,
    pub finished: bool,
    pub ok: bool,
    pub summary: String,
    pub started_at_ms: u64,
    pub elapsed_ms: Option<u64>,
    pub file_path: Option<String>,
    pub added_lines: usize,
    pub removed_lines: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MessageFeedback {
    Up,
    Down,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ModelCapabilities {
    pub vision: bool,
    pub tools: bool,
    pub reasoning: bool,
}

#[derive(Clone)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    pub tools: Vec<ToolRunCard>,
    pub thinking: String,
    pub thinking_duration_ms: Option<u64>,
    pub parts: Vec<ChatPart>,
    pub mode_tag: String,
    pub handoffs: Vec<String>,
    pub feedback: Option<MessageFeedback>,
}

#[derive(Clone)]
pub struct ArchivedSession {
    pub id: String,
    pub title: String,
    pub updated_at_ms: u64,
    pub messages: Vec<ChatMessage>,
}

pub enum ChatEvent {
    CloseSidebar,
    ToggleMaximize,
    OpenAgentsPage,
    InsertCode(String),
    CopyText(String),
    PickContextFile,
    RefreshWorkspace,
}

pub struct ChatRenderCtx<'a> {
    pub workspace_root: &'a Path,
    pub active_file_info: Option<(PathBuf, String)>,
    pub logos: Option<&'a LogoTextures>,
    pub palette: &'a ThemePalette,
}

/// A pending fs/* request from the ACP agent, forwarded to the UI so the
/// workbench can answer from editor buffers (falling back to confined disk).
pub type AcpPreloadMessage = (String, Vec<AcpModelOption>, Option<String>, Option<String>, Vec<(String, String)>, Option<String>);

type AcpPreloadOutcome = (
    Vec<AcpModelOption>,
    Option<String>,
    Option<String>,
    Vec<(String, String)>,
    Option<String>,
);

#[derive(Clone, Debug)]
pub struct AcpFsWork {
    pub id: u64,
    pub method: String,
    pub path: PathBuf,
    pub content: Option<String>,
    pub line: Option<u64>,
    pub limit: Option<u64>,
}

/// A pending terminal/* request from the ACP agent, executed by the workbench.
#[derive(Clone, Debug)]
pub struct AcpTerminalWork {
    pub id: u64,
    pub method: String,
    pub params: Value,
}

/// Last ACP session per (agent, cwd), reused via session/load after a restart.
#[derive(Clone, Debug)]
pub struct AcpLastSession {
    pub agent_id: String,
    pub cwd: PathBuf,
    pub session_id: String,
}

#[derive(Clone, Debug, Default)]
struct AcpPermissionInfo {
    tool_title: String,
    tool_kind: String,
    /// (optionId, kind) pairs, e.g. ("opt-1", "allow_once").
    options: Vec<(String, String)>,
}

#[derive(Clone)]
struct TurnFileSnapshot {
    abs_path: PathBuf,
    #[allow(dead_code)]
    rel_path: String,
    existed_before: bool,
    original_content: Option<String>,
}

#[derive(Clone)]
struct TurnCheckpoint {
    assistant_msg_idx: usize,
    files: Vec<TurnFileSnapshot>,
}

#[derive(Clone)]
struct WorkspacePromptCommand {
    command: String,
    description: String,
    prompt: PromptFile,
}

struct ContextBreakdown {
    system_and_rules: usize,
    active_and_chips: usize,
    messages: usize,
    tools: usize,
    draft_prompt: usize,
}

impl ContextBreakdown {
    fn total(&self) -> usize {
        self.system_and_rules
            + self.active_and_chips
            + self.messages
            + self.tools
            + self.draft_prompt
    }
}

fn acp_text_from_value(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|i| acp_text_from_value(Some(i)))
            .collect::<Vec<_>>()
            .join(""),
        Some(obj) => {
            if let Some(t) = obj.get("text").and_then(|t| t.as_str()) {
                t.to_string()
            } else if let Some(c) = obj.get("content") {
                acp_text_from_value(Some(c))
            } else {
                String::new()
            }
        }
        None => String::new(),
    }
}

fn acp_error_text(v: &Value) -> String {
    v.get("message")
        .and_then(|m| m.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| v.to_string())
}

pub struct ChatState {
    pub session_id: String,
    pub thread_title: String,
    pub messages: Vec<ChatMessage>,
    pub history_sessions: Vec<ArchivedSession>,
    pub show_history: bool,
    pub history_search: String,
    pub maximized: bool,
    pub focus_input: bool,
    pub prompt: String,
    pub model: String,
    pub selected_agent_id: String,
    pub agent_search: String,
    pub detected_agents: Vec<DetectedAgent>,
    // External ACP agent driver state. `acp_phase`: 0 idle, 1 waiting for
    // initialize, 2 waiting for session/new, 3 ready. While an ACP turn is
    // in flight `stream_rx` holds a dummy receiver (sender kept in
    // `acp_stream_tx`) so every existing "is streaming" check (progress bar,
    // stop button, live message) keeps working unchanged.
    acp_client: Option<AcpClientHandle>,
    acp_session_id: Option<String>,
    acp_phase: u8,
    acp_init_request_id: u64,
    acp_new_request_id: u64,
    acp_prompt_request_id: u64,
    acp_pending_prompt: Option<String>,
    acp_models: Vec<AcpModelOption>,
    acp_models_cache: HashMap<String, Vec<AcpModelOption>>,
    acp_current_models: HashMap<String, String>,
    acp_preload_requested: HashSet<String>,
    acp_preload_rx: Option<mpsc::Receiver<AcpPreloadMessage>>,
    acp_preload_kicked: bool,
    acp_model_cache_dirty: bool,
    acp_effort_option_ids: HashMap<String, String>,
    acp_permissions: VecDeque<(u64, AcpPermissionInfo)>,
    acp_fs_pending: VecDeque<AcpFsWork>,
    acp_terminal_pending: VecDeque<AcpTerminalWork>,
    acp_current_model: Option<String>,
    acp_config_options: Vec<AcpConfigOption>,
    acp_effort_option_id: Option<String>,
    acp_effort_options: Vec<(String, String)>,
    acp_effort_value: Option<String>,
    acp_effort_request_id: u64,
    acp_effort_prev: Option<String>,
    acp_effort_defaults: HashMap<String, String>,
    acp_effort_options_cache: HashMap<String, Vec<(String, String)>>,
    acp_effort_current_cache: HashMap<String, String>,
    acp_pending_effort: Option<(String, String)>,
    acp_pending_model: Option<(String, String)>,
    models_favorites_only: bool,
    pinned_models: HashSet<String>,
    favorite_models: HashSet<String>,
    pinned_providers: HashSet<String>,
    collapsed_groups: HashSet<String>,
    acp_model_request_id: u64,
    acp_model_fallback_tried: bool,
    acp_new_is_load: bool,
    acp_last_session: Option<AcpLastSession>,
    acp_exit_notice_shown: bool,
    acp_cwd: PathBuf,
    acp_commands: Vec<(String, String)>,
    acp_agent_id: String,
    acp_stream_tx: Option<Sender<()>>,
    acp_tool_index: HashMap<String, usize>,
    pub mode: ChatMode,
    pub permission_mode: PermissionMode,
    pub target_env: String,
    pub include_active_file: bool,
    pub include_selection: bool,
    pub attached_files: Vec<PathBuf>,
    pub attached_images: Vec<PathBuf>,
    pub context_chips: Vec<ContextChip>,
    pub todo_items: Vec<TodoItem>,
    pub todo_expanded: bool,
    pub edited_files_expanded: bool,
    confirm_undo_all: bool,
    popup_selected_idx: usize,
    editing_user_msg_idx: Option<usize>,
    editing_user_msg_text: String,
    renaming_history_id: Option<String>,
    renaming_history_title: String,
    thinking_started_at: Option<Instant>,
    auto_collapsed_thoughts: HashSet<(usize, usize)>,
    edited_files: Vec<FileCheckpointEntry>,
    turn_checkpoints: Vec<TurnCheckpoint>,
    snapshot_tracker: SnapshotTracker,
    session_auto_approved: bool,
    editor_context: EditorContextSnapshot,
    inline_notice: Option<String>,
    extra_actions: Vec<ChatExtraAction>,
    cached_rules_root: Option<PathBuf>,
    cached_rules_prompt: String,
    cached_rules_count: usize,
    cached_prompts_root: Option<PathBuf>,
    cached_prompts: Vec<WorkspacePromptCommand>,
    cached_files_root: Option<PathBuf>,
    cached_files: Vec<PathBuf>,
    pending_handoffs: Vec<String>,
    sessions_dir_override: Option<PathBuf>,
    stream_rx: Option<Receiver<()>>,
    cancel_flag: Option<Arc<AtomicBool>>,
    pub pending_workspace_refresh: bool,
    pub voice_listening: bool,
    pub model_info_cache: HashMap<String, ModelCapabilities>,
    feed_at_bottom: bool,
    scroll_to_bottom_requested: bool,
    pub last_error_banner: Option<String>,
    pub actual_prompt_tokens: Option<usize>,
    pub actual_completion_tokens: Option<usize>,
    active_chip_preview: Option<ContextChip>,
}

impl ChatState {
    pub fn new() -> Self {
        let default_model = String::new();
        let detected = detect_agents();
        let default_agent_id = detected
            .iter()
            .find(|a| a.installed())
            .map(|a| a.def.id.clone())
            .unwrap_or_else(|| BUILTIN_AGENT_ID.to_string());
        let model_prefs = load_model_prefs();
        let disk_model_cache = load_acp_model_disk_cache();
        let default_cached_models = disk_model_cache
            .models
            .get(&default_agent_id)
            .cloned()
            .unwrap_or_default();
        let default_cached_current_model = disk_model_cache
            .current_models
            .get(&default_agent_id)
            .cloned();
        let default_cached_effort_option_id = disk_model_cache
            .effort_option_ids
            .get(&default_agent_id)
            .cloned();
        let default_cached_effort_options = disk_model_cache
            .effort_options
            .get(&default_agent_id)
            .cloned()
            .unwrap_or_default();
        let default_cached_effort_value = disk_model_cache
            .effort_current
            .get(&default_agent_id)
            .cloned();
        let AcpDiskModelCache {
            models: acp_models_cache,
            current_models: acp_current_models,
            effort_defaults: acp_effort_defaults,
            effort_options: acp_effort_options_cache,
            effort_current: acp_effort_current_cache,
            effort_option_ids: acp_effort_option_ids,
        } = disk_model_cache;
        let loaded_history = default_sessions_dir()
            .map(|d| load_sessions_from_dir(&d))
            .unwrap_or_default();
        Self {
            session_id: generate_session_id(),
            thread_title: "NEW CHAT".to_string(),
            messages: Vec::new(),
            history_sessions: loaded_history,
            show_history: false,
            history_search: String::new(),
            maximized: false,
            focus_input: false,
            prompt: String::new(),
            model: default_model,
            selected_agent_id: default_agent_id,
            agent_search: String::new(),
            detected_agents: detected,
            acp_client: None,
            acp_session_id: None,
            acp_phase: 0,
            acp_init_request_id: 0,
            acp_new_request_id: 0,
            acp_prompt_request_id: 0,
            acp_pending_prompt: None,
            acp_models: default_cached_models,
            acp_models_cache,
            acp_current_models,
            acp_preload_requested: HashSet::new(),
            acp_preload_rx: None,
            acp_preload_kicked: false,
            acp_model_cache_dirty: false,
            acp_effort_option_ids,
            acp_permissions: VecDeque::new(),
            acp_fs_pending: VecDeque::new(),
            acp_terminal_pending: VecDeque::new(),
            acp_current_model: default_cached_current_model,
            acp_config_options: Vec::new(),
            acp_effort_option_id: default_cached_effort_option_id,
            acp_effort_options: default_cached_effort_options,
            acp_effort_value: default_cached_effort_value,
            acp_effort_request_id: 0,
            acp_effort_prev: None,
            acp_effort_defaults,
            acp_effort_options_cache,
            acp_effort_current_cache,
            acp_pending_effort: None,
            acp_pending_model: None,
            models_favorites_only: false,
            pinned_models: model_prefs.pinned_models,
            favorite_models: model_prefs.favorite_models,
            pinned_providers: model_prefs.pinned_providers,
            collapsed_groups: model_prefs.collapsed_groups,
            acp_model_request_id: 0,
            acp_model_fallback_tried: false,
            acp_new_is_load: false,
            acp_last_session: None,
            acp_exit_notice_shown: false,
            acp_cwd: PathBuf::new(),
            acp_commands: Vec::new(),
            acp_agent_id: String::new(),
            acp_stream_tx: None,
            acp_tool_index: HashMap::new(),
            mode: ChatMode::Agent,
            permission_mode: PermissionMode::Default,
            target_env: "Local".to_string(),
            include_active_file: true,
            include_selection: true,
            attached_files: Vec::new(),
            attached_images: Vec::new(),
            context_chips: Vec::new(),
            todo_items: Vec::new(),
            todo_expanded: true,
            edited_files_expanded: false,
            confirm_undo_all: false,
            popup_selected_idx: 0,
            editing_user_msg_idx: None,
            editing_user_msg_text: String::new(),
            renaming_history_id: None,
            renaming_history_title: String::new(),
            thinking_started_at: None,
            auto_collapsed_thoughts: HashSet::new(),
            edited_files: Vec::new(),
            turn_checkpoints: Vec::new(),
            snapshot_tracker: SnapshotTracker::new(),
            session_auto_approved: false,
            editor_context: EditorContextSnapshot::default(),
            inline_notice: None,
            extra_actions: Vec::new(),
            cached_rules_root: None,
            cached_rules_prompt: String::new(),
            cached_rules_count: 0,
            cached_prompts_root: None,
            cached_prompts: Vec::new(),
            cached_files_root: None,
            cached_files: Vec::new(),
            pending_handoffs: Vec::new(),
            sessions_dir_override: None,
            stream_rx: None,
            cancel_flag: None,
            pending_workspace_refresh: false,
            voice_listening: false,
            model_info_cache: HashMap::new(),
            feed_at_bottom: true,
            scroll_to_bottom_requested: false,
            last_error_banner: None,
            actual_prompt_tokens: None,
            actual_completion_tokens: None,
            active_chip_preview: None,
        }
    }

    pub fn refresh_detected_agents(&mut self) {
        self.detected_agents = detect_agents();
    }

    pub fn selected_agent(&self) -> Option<&DetectedAgent> {
        if self.selected_agent_id == BUILTIN_AGENT_ID {
            return None;
        }
        self.detected_agents
            .iter()
            .find(|a| a.def.id == self.selected_agent_id)
    }

    pub fn selected_agent_label(&self) -> String {
        match self.selected_agent() {
            Some(agent) => agent.def.name.clone(),
            None => "Built-in".to_string(),
        }
    }

    pub fn take_extra_actions(&mut self) -> Vec<ChatExtraAction> {
        std::mem::take(&mut self.extra_actions)
    }

    pub fn fork_chat_from(&mut self, msg_idx: usize) -> bool {
        if msg_idx >= self.messages.len() {
            return false;
        }
        let forked_msgs: Vec<ChatMessage> = self.messages[..=msg_idx].to_vec();
        if !self.messages.is_empty() {
            let archived = ArchivedSession {
                id: self.session_id.clone(),
                title: self.thread_title.clone(),
                updated_at_ms: now_epoch_ms(),
                messages: std::mem::take(&mut self.messages),
            };
            self.history_sessions.retain(|s| s.id != archived.id);
            self.history_sessions.insert(0, archived);
        }
        self.session_id = generate_session_id();
        if !self.thread_title.starts_with("Fork: ") {
            self.thread_title = format!("Fork: {}", self.thread_title);
        }
        self.messages = forked_msgs;
        self.stream_rx = None;
        self.cancel_flag = None;
        self.acp_reset_client();
        self.turn_checkpoints.clear();
        self.edited_files.clear();
        self.inline_notice = Some("Forked chat from selected message.".to_string());
        self.persist_current_session();
        true
    }

    pub fn toggle_voice_input(&mut self) {
        if self.voice_listening {
            self.voice_listening = false;
            self.inline_notice = Some("Voice dictation stopped.".to_string());
            return;
        }
        let ws_available = std::net::TcpStream::connect_timeout(
            &"127.0.0.1:8765".parse().unwrap(),
            Duration::from_millis(60),
        )
        .is_ok();
        if ws_available {
            self.voice_listening = true;
            self.inline_notice = Some("Voice dictation listening...".to_string());
        } else {
            self.voice_listening = false;
            let msg = "Voice dictation unavailable: local voice service not connected.";
            self.inline_notice = Some(msg.to_string());
            self.extra_actions
                .push(ChatExtraAction::StatusMessage(msg.to_string()));
        }
    }

    #[allow(dead_code)]
    pub fn populate_model_info_from_json(&mut self, val: &Value) {
        let Some(arr) = val.get("data").and_then(|v| v.as_array()) else {
            return;
        };
        for item in arr {
            let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let caps_obj = item.get("capabilities").unwrap_or(item);
            let caps = ModelCapabilities {
                vision: caps_obj
                    .get("vision")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                tools: caps_obj
                    .get("tools")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                reasoning: caps_obj
                    .get("reasoning")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            };
            self.model_info_cache.insert(id.to_string(), caps);
        }
    }

    pub fn set_editor_context(&mut self, ctx: EditorContextSnapshot) {
        self.editor_context = ctx;
    }

    pub fn keep_file_checkpoint(&mut self, path: &Path) -> bool {
        if let Some(pos) = self.edited_files.iter().position(|e| e.abs_path == path) {
            let entry = self.edited_files.remove(pos);
            self.inline_notice = Some(format!("Kept changes in {}", entry.rel_path));
            self.confirm_undo_all = false;
            true
        } else {
            false
        }
    }

    pub fn keep_all_checkpoints(&mut self) -> usize {
        let count = self.edited_files.len();
        self.edited_files.clear();
        self.snapshot_tracker.clear();
        self.confirm_undo_all = false;
        if count > 0 {
            self.inline_notice = Some(format!("Kept changes in {count} file(s)"));
        }
        count
    }

    pub fn restore_file_checkpoint(&mut self, path: &Path) -> Result<(), String> {
        let Some(pos) = self.edited_files.iter().position(|e| e.abs_path == path) else {
            return Err("No checkpoint recorded for file".to_string());
        };
        let entry = self.edited_files[pos].clone();
        if entry.existed_before {
            if let Some(orig) = entry.original_content {
                if let Some(parent) = entry.abs_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&entry.abs_path, orig).map_err(|e| e.to_string())?;
            }
        } else if entry.abs_path.exists() {
            std::fs::remove_file(&entry.abs_path).map_err(|e| e.to_string())?;
        }
        self.edited_files.remove(pos);
        self.confirm_undo_all = false;
        self.pending_workspace_refresh = true;
        self.inline_notice = Some(format!("Restored checkpoint for {}", entry.rel_path));
        self.extra_actions.push(ChatExtraAction::StatusMessage(format!(
            "Restored {}",
            entry.rel_path
        )));
        Ok(())
    }

    pub fn restore_all_checkpoints(&mut self) -> usize {
        let paths: Vec<PathBuf> = self.edited_files.iter().map(|e| e.abs_path.clone()).collect();
        let mut restored = 0usize;
        for p in paths {
            if self.restore_file_checkpoint(&p).is_ok() {
                restored += 1;
            }
        }
        self.confirm_undo_all = false;
        if restored > 0 {
            self.snapshot_tracker.clear();
            self.inline_notice = Some(format!("Restored {restored} file checkpoint(s)"));
        }
        restored
    }

    fn restore_turn_checkpoint(&mut self, assistant_msg_idx: usize) -> usize {
        let Some(pos) = self
            .turn_checkpoints
            .iter()
            .position(|tc| tc.assistant_msg_idx == assistant_msg_idx)
        else {
            return 0;
        };
        let cp = self.turn_checkpoints[pos].clone();
        let mut restored = 0usize;
        for f in &cp.files {
            if f.existed_before {
                if let Some(ref orig) = f.original_content {
                    if let Some(parent) = f.abs_path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if std::fs::write(&f.abs_path, orig).is_ok() {
                        restored += 1;
                    }
                }
            } else if f.abs_path.exists() && std::fs::remove_file(&f.abs_path).is_ok() {
                restored += 1;
            }
            self.edited_files.retain(|e| e.abs_path != f.abs_path);
        }
        self.turn_checkpoints.remove(pos);
        if restored > 0 {
            self.pending_workspace_refresh = true;
            let msg = format!("Restored turn checkpoint ({restored} file(s))");
            self.inline_notice = Some(msg.clone());
            self.extra_actions.push(ChatExtraAction::StatusMessage(msg));
        }
        restored
    }

    fn estimated_context_breakdown(&self, active_file_len: usize) -> ContextBreakdown {
        let system_and_rules = 350 + ContextPacker::estimate_tokens(&self.cached_rules_prompt);
        let mut active_and_chips = 0usize;
        if self.include_active_file && active_file_len > 0 {
            active_and_chips += active_file_len.min(6000).div_ceil(4);
        }
        if self.include_selection {
            if let Some(ref sel) = self.editor_context.selection_text {
                active_and_chips += ContextPacker::estimate_tokens(sel);
            }
        }
        for path in &self.attached_files {
            if let Ok(meta) = std::fs::metadata(path) {
                let bytes = (meta.len() as usize).min(24_000);
                active_and_chips += bytes.div_ceil(4).max(16);
            } else {
                active_and_chips += 64;
            }
        }
        active_and_chips += self.attached_images.len() * 256;
        for chip in &self.context_chips {
            let chip_toks = match chip {
                ContextChip::Selection => self
                    .editor_context
                    .selection_text
                    .as_deref()
                    .map(ContextPacker::estimate_tokens)
                    .unwrap_or(32),
                ContextChip::Problems => self
                    .editor_context
                    .problems_summary
                    .as_deref()
                    .map(ContextPacker::estimate_tokens)
                    .unwrap_or(64),
                ContextChip::Git => self
                    .editor_context
                    .git_summary
                    .as_deref()
                    .map(ContextPacker::estimate_tokens)
                    .unwrap_or(64),
                ContextChip::Terminal => self
                    .editor_context
                    .terminal_output
                    .as_deref()
                    .map(ContextPacker::estimate_tokens)
                    .unwrap_or(64),
                ContextChip::Workspace => 180,
            };
            active_and_chips += chip_toks.max(32);
        }
        let mut messages = 0usize;
        let mut tools = 0usize;
        for m in &self.messages {
            messages += ContextPacker::estimate_tokens(&m.content);
            messages += ContextPacker::estimate_tokens(&m.thinking);
            for t in &m.tools {
                tools += ContextPacker::estimate_tokens(&t.args_full);
                tools += ContextPacker::estimate_tokens(&t.summary);
            }
        }
        let draft_prompt = ContextPacker::estimate_tokens(&self.prompt);
        ContextBreakdown {
            system_and_rules,
            active_and_chips,
            messages,
            tools,
            draft_prompt,
        }
    }

    pub fn estimated_context_tokens(&self, active_file_len: usize) -> usize {
        self.estimated_context_breakdown(active_file_len).total()
    }

    pub fn compact_conversation(&mut self) -> String {
        if self.messages.len() <= 4 {
            let msg = "Conversation is already compact (4 or fewer messages).".to_string();
            self.inline_notice = Some(msg.clone());
            return msg;
        }
        let before_tokens = self.estimated_context_tokens(0);
        let split_at = self.messages.len() - 4;
        let older: Vec<ChatMessage> = self.messages.drain(..split_at).collect();
        let mut digest = String::from("[Compacted conversation summary]\n");
        for m in &older {
            let clipped = ContextCompactor::truncate_tool_output(&m.content, Some(220), Some(4));
            let single = clipped.text.replace('\n', " ");
            digest.push_str(&format!("- {}: {}\n", m.role, single.trim()));
            if !m.tools.is_empty() {
                let tool_names: Vec<&str> = m.tools.iter().map(|t| t.name.as_str()).collect();
                digest.push_str(&format!("  tools: {}\n", tool_names.join(", ")));
            }
        }
        let compacted = ContextCompactor::truncate_tool_output(&digest, Some(2400), Some(60));
        self.messages.insert(
            0,
            ChatMessage {
                role: "assistant".to_string(),
                content: compacted.text.clone(),
                tools: Vec::new(),
                thinking: String::new(),
                thinking_duration_ms: None,
                parts: vec![ChatPart::Markdown(compacted.text)],
                mode_tag: "Compact".to_string(),
                handoffs: Vec::new(),
                feedback: None,
            },
        );
        self.turn_checkpoints.clear();
        let after_tokens = self.estimated_context_tokens(0);
        self.persist_current_session();
        let msg = format!(
            "Compacted {} older messages ({} -> {} est. tokens).",
            older.len(),
            format_tokens_short(before_tokens),
            format_tokens_short(after_tokens)
        );
        self.inline_notice = Some(msg.clone());
        msg
    }

    pub fn stop_streaming(&mut self) {
        if let Some(flag) = self.cancel_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        // ACP path has no worker thread/cancel flag to signal: reject any
        // pending permission and ask the agent itself to cancel the prompt.
        while let Some((req_id, info)) = self.acp_permissions.pop_front() {
            let reject_id = info
                .options
                .iter()
                .find(|(_, kind)| kind.starts_with("reject"))
                .map(|(option_id, _)| option_id.clone());
            if let Some(client) = self.acp_client.as_mut() {
                client.respond_permission(req_id, reject_id.as_deref());
            }
        }
        if let Some(session_id) = self.acp_session_id.clone() {
            if let Some(client) = self.acp_client.as_mut() {
                client.cancel(&session_id);
            }
        }
        self.acp_pending_prompt = None;
        self.acp_stream_tx = None;
        self.finalize_active_thinking();
        self.stream_rx = None;
        if let Some(last) = self.messages.last_mut() {
            if last.role == "assistant"
                && last.content.trim().is_empty()
                && last.tools.is_empty()
                && last.thinking.trim().is_empty()
            {
                last.content = "Generation stopped by user.".to_string();
                last.parts.push(ChatPart::Markdown(last.content.clone()));
            }
        }
    }

    fn finalize_active_thinking(&mut self) {
        if let Some(started) = self.thinking_started_at.take() {
            let ms = started.elapsed().as_millis() as u64;
            if let Some(last) = self.messages.last_mut() {
                if last.role == "assistant" {
                    let prev = last.thinking_duration_ms.unwrap_or(0);
                    last.thinking_duration_ms = Some(prev.saturating_add(ms));
                    if let Some(ChatPart::Thinking { duration_ms, .. }) = last
                        .parts
                        .iter_mut()
                        .rev()
                        .find(|p| matches!(p, ChatPart::Thinking { duration_ms: None, .. }))
                    {
                        *duration_ms = Some(ms);
                    }
                }
            }
        }
    }

    pub fn poll(&mut self) -> Option<String> {
        self.poll_acp();
        None
    }

    /// Shut the ACP child down and forget all session/driver state. Does not
    /// touch `stream_rx`; callers that were streaming also call
    /// `acp_end_streaming`.
    fn acp_reset_client(&mut self) {
        if let (Some(session_id), agent_id) = (self.acp_session_id.clone(), self.acp_agent_id.clone()) {
            if !agent_id.is_empty() {
                self.acp_last_session = Some(AcpLastSession {
                    agent_id,
                    cwd: self.acp_cwd.clone(),
                    session_id,
                });
            }
        }
        if let Some(mut client) = self.acp_client.take() {
            client.shutdown();
        }
        self.acp_session_id = None;
        self.acp_phase = 0;
        self.acp_init_request_id = 0;
        self.acp_new_request_id = 0;
        self.acp_prompt_request_id = 0;
        self.acp_pending_prompt = None;
        self.acp_permissions.clear();
        self.acp_fs_pending.clear();
        self.acp_terminal_pending.clear();
        self.acp_model_request_id = 0;
        self.acp_new_is_load = false;
        self.acp_commands.clear();
        self.acp_agent_id.clear();
        self.acp_tool_index.clear();
        self.acp_exit_notice_shown = false;
        self.acp_stream_tx = None;
    }

    /// End an ACP turn exactly like the router stream's Done/Disconnected
    /// handling in `poll` does.
    fn acp_end_streaming(&mut self) {
        self.finalize_active_thinking();
        self.stream_rx = None;
        self.acp_stream_tx = None;
        self.cancel_flag = None;
        self.acp_prompt_request_id = 0;
        self.persist_current_session();
    }

    fn acp_pop_placeholder(&mut self) {
        let is_empty_placeholder = matches!(
            self.messages.last(),
            Some(m) if m.role == "assistant"
                && m.content.is_empty()
                && m.tools.is_empty()
                && m.thinking.is_empty()
        );
        if is_empty_placeholder {
            self.messages.pop();
        }
    }

    /// Append an `agent_message_chunk` exactly like `ChatStreamEvent::Delta`.
    fn acp_append_text(&mut self, chunk: &str) {
        if self.stream_rx.is_none() || chunk.is_empty() {
            return;
        }
        self.finalize_active_thinking();
        if let Some(last) = self.messages.last_mut() {
            if last.role == "assistant" {
                last.content.push_str(chunk);
                match last.parts.last_mut() {
                    Some(ChatPart::Markdown(s)) => s.push_str(chunk),
                    _ => last.parts.push(ChatPart::Markdown(chunk.to_string())),
                }
            }
        }
    }

    /// Append an `agent_thought_chunk` exactly like `ThinkingDelta`.
    fn acp_append_thinking(&mut self, chunk: &str) {
        if self.stream_rx.is_none() || chunk.is_empty() {
            return;
        }
        if self.thinking_started_at.is_none() {
            self.thinking_started_at = Some(Instant::now());
        }
        if let Some(last) = self.messages.last_mut() {
            if last.role == "assistant" {
                last.thinking.push_str(chunk);
                match last.parts.last_mut() {
                    Some(ChatPart::Thinking {
                        text,
                        duration_ms: None,
                    }) => text.push_str(chunk),
                    _ => last.parts.push(ChatPart::Thinking {
                        text: chunk.to_string(),
                        duration_ms: None,
                    }),
                }
            }
        }
    }

    fn acp_handle_tool_update(&mut self, update: &Value, is_update: bool) {
        if self.stream_rx.is_none() {
            return;
        }
        let tool_call_id = update
            .get("toolCallId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let title = update
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let kind = update
            .get("kind")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let status = update
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let raw_input = update.get("rawInput").map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        });
        let file_path = update
            .get("locations")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|loc| loc.get("path"))
            .and_then(|p| p.as_str())
            .map(|s| s.to_string());
        let content_text = acp_text_from_value(update.get("content"));

        if is_update {
            let Some(idx) = self.acp_tool_index.get(&tool_call_id).copied() else {
                return;
            };
            if let Some(last) = self.messages.last_mut() {
                if last.role == "assistant" {
                    if let Some(card) = last.tools.get_mut(idx) {
                        if !title.is_empty() {
                            card.args_preview = title;
                        }
                        if let Some(raw) = raw_input {
                            card.args_full = raw;
                        }
                        if card.file_path.is_none() {
                            card.file_path = file_path;
                        }
                        match status.as_str() {
                            "completed" => {
                                card.finished = true;
                                card.ok = true;
                                if !content_text.is_empty() {
                                    card.summary = content_text;
                                } else {
                                    card.summary = "Completed".to_string();
                                }
                            }
                            "failed" => {
                                card.finished = true;
                                card.ok = false;
                                if !content_text.is_empty() {
                                    card.summary = content_text;
                                } else {
                                    card.summary = "Failed".to_string();
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            return;
        }

        self.finalize_active_thinking();
        let name = if !kind.is_empty() {
            kind
        } else if !title.is_empty() {
            title.clone()
        } else {
            "tool".to_string()
        };
        let finished = matches!(status.as_str(), "completed" | "failed");
        let summary = match status.as_str() {
            "completed" => {
                if content_text.is_empty() {
                    "Completed".to_string()
                } else {
                    content_text
                }
            }
            "failed" => {
                if content_text.is_empty() {
                    "Failed".to_string()
                } else {
                    content_text
                }
            }
            _ => "Running...".to_string(),
        };
        if let Some(last) = self.messages.last_mut() {
            if last.role == "assistant" {
                let idx = last.tools.len();
                last.tools.push(ToolRunCard {
                    args_preview: if title.is_empty() {
                        name.clone()
                    } else {
                        title
                    },
                    args_full: raw_input.unwrap_or_else(|| "{}".to_string()),
                    name,
                    finished,
                    ok: status != "failed",
                    summary,
                    started_at_ms: now_epoch_ms(),
                    elapsed_ms: None,
                    file_path,
                    added_lines: 0,
                    removed_lines: 0,
                });
                last.parts.push(ChatPart::ToolCall(idx));
                if !tool_call_id.is_empty() {
                    self.acp_tool_index.insert(tool_call_id, idx);
                }
            }
        }
    }

    fn acp_handle_update(&mut self, params: &Value) {
        let Some(update) = params.get("update") else {
            return;
        };
        let update_kind = update
            .get("sessionUpdate")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        match update_kind {
            "agent_message_chunk" => {
                let text = acp_text_from_value(update.get("content"));
                self.acp_append_text(&text);
            }
            "agent_thought_chunk" => {
                let text = acp_text_from_value(update.get("content"));
                self.acp_append_thinking(&text);
            }
            "tool_call" => self.acp_handle_tool_update(update, false),
            "tool_call_update" => self.acp_handle_tool_update(update, true),
            "plan" => {
                if let Some(entries) = update.get("entries").and_then(|v| v.as_array()) {
                    self.todo_items = entries
                        .iter()
                        .enumerate()
                        .map(|(i, entry)| {
                            let status =
                                entry.get("status").and_then(|v| v.as_str()).unwrap_or("");
                            TodoItem {
                                id: format!("plan-{i}"),
                                step: entry
                                    .get("content")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                status: match status {
                                    "in_progress" => TodoStatus::InProgress,
                                    "completed" => TodoStatus::Completed,
                                    "cancelled" | "canceled" => TodoStatus::Cancelled,
                                    _ => TodoStatus::NotStarted,
                                },
                                explanation: None,
                            }
                        })
                        .collect();
                }
            }
            "available_commands_update" => {
                if let Some(commands) =
                    update.get("availableCommands").and_then(|v| v.as_array())
                {
                    self.acp_commands = commands
                        .iter()
                        .filter_map(|c| {
                            let name = c.get("name").and_then(|v| v.as_str())?;
                            Some((
                                name.to_string(),
                                c.get("description")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                            ))
                        })
                        .collect();
                }
            }
            "config_option_update" => {
                let models = models_from_new_result(update);
                if !models.is_empty() {
                    self.acp_models_cache
                        .insert(self.acp_agent_id.clone(), models.clone());
                    self.acp_models = models;
                    self.acp_model_cache_dirty = true;
                }
                if let Some(current) = current_model_from_new_result(update) {
                    self.acp_current_models
                        .insert(self.acp_agent_id.clone(), current.clone());
                    self.acp_current_model = Some(current);
                    self.acp_model_cache_dirty = true;
                }
                self.acp_sync_config_options(update);
            }
            // usage_update / user_message_chunk and anything unknown:
            // intentionally not shown raw in the chat.
            _ => {}
        }
    }

    /// Drain pending ACP events. Called at the top of `poll`, which the
    /// workbench already calls every frame, so no new repaint loop is needed
    /// (the streaming progress bar also requests repaints while `stream_rx`
    /// is Some).
    fn acp_show_cached_models(&mut self, agent_id: &str) {
        if let Some(models) = self.acp_models_cache.get(agent_id) {
            self.acp_models = models.clone();
        }
        if let Some(current) = self.acp_current_models.get(agent_id) {
            self.acp_current_model = Some(current.clone());
        }
    }

    /// Fetch model lists for installed agents in the background (once per
    /// agent per run) so the picker can show every agent's models without
    /// spawning them one by one. Results land in the per-agent cache and
    /// are never unloaded.
    pub fn start_acp_model_preload(&mut self, workspace_root: &Path) -> bool {
        if self.acp_preload_rx.is_some() {
            return true;
        }
        let active_agent = self.acp_agent_id.clone();
        let already_running = self.acp_client.is_some();
        let mut targets: Vec<(String, AgentDef, PathBuf)> = self
            .detected_agents
            .iter()
            .filter(|a| a.installed())
            .filter(|a| !self.acp_preload_requested.contains(&a.def.id))
            .filter(|a| !(already_running && active_agent == a.def.id))
            .filter_map(|a| {
                a.binary_path
                    .clone()
                    .map(|b| (a.def.id.clone(), a.def.clone(), b))
            })
            .collect();
        let selected_agent_id = self.selected_agent_id.clone();
        targets.sort_by_key(|(id, _, _)| id != &selected_agent_id);
        if targets.is_empty() {
            return false;
        }
        for (id, _, _) in &targets {
            self.acp_preload_requested.insert(id.clone());
        }
        let (tx, rx) = mpsc::channel();
        self.acp_preload_rx = Some(rx);
        self.acp_preload_kicked = true;
        let cwd = workspace_root.to_path_buf();
        std::thread::spawn(move || acp_preload_worker(targets, cwd, tx));
        true
    }

    /// Start the one-per-run background preload when the chat surface first
    /// needs models. Disk-cached models are usable immediately while this
    /// refreshes them in parallel.
    #[allow(dead_code)] // Workbench excludes the kick under cfg(test).
    pub fn kick_acp_model_preload(&mut self, workspace_root: &Path) {
        if self.acp_preload_kicked {
            return;
        }
        let _ = self.start_acp_model_preload(workspace_root);
    }

    /// Spawn the ACP session for the currently selected agent if needed
    /// (initialize handshake; session/new completes asynchronously in
    /// poll_acp). Returns false with an inline notice when no usable agent
    /// is selected or spawning fails.
    pub fn ensure_acp_session(&mut self, workspace_root: &Path) -> bool {
        let Some(agent) = self.selected_agent().cloned() else {
            self.inline_notice =
                Some("Pilih agent ACP lewat pemilih Agent untuk mulai chat.".to_string());
            return false;
        };
        let Some(binary) = agent.binary_path.clone() else {
            self.inline_notice = Some(format!(
                "Binary agent {} ({}) tidak ditemukan di PATH. {}",
                agent.def.name, agent.def.command, agent.def.install_hint
            ));
            return false;
        };
        if self.acp_client.is_some()
            && (self.acp_agent_id != agent.def.id
                || !self
                    .acp_client
                    .as_ref()
                    .map(|c| c.is_alive())
                    .unwrap_or(false))
        {
            self.acp_reset_client();
        }
        if self.acp_client.is_some() {
            self.acp_show_cached_models(&agent.def.id);
            return true;
        }
        let cwd = workspace_root.to_path_buf();
        match AcpClientHandle::spawn_with_client_forwarding(&agent.def, &binary, &cwd) {
            Ok(client) => {
                let init_id = client.send_initialize();
                self.acp_client = Some(client);
                self.acp_agent_id = agent.def.id.clone();
                self.acp_cwd = cwd;
                self.acp_init_request_id = init_id;
                self.acp_phase = 1;
                self.acp_show_cached_models(&agent.def.id);
                true
            }
            Err(e) => {
                self.inline_notice =
                    Some(format!("Gagal menjalankan agent {}: {e}", agent.def.name));
                false
            }
        }
    }

    fn dispatch_acp_prompt(&mut self, rctx: &ChatRenderCtx<'_>) {
        let text = self
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content.clone())
            .unwrap_or_default();
        self.thinking_started_at = Some(Instant::now());
        let (tx, rx) = mpsc::channel::<()>();
        self.acp_stream_tx = Some(tx);
        self.stream_rx = Some(rx);
        self.cancel_flag = Some(Arc::new(AtomicBool::new(false)));
        self.acp_exit_notice_shown = false;
        if !self.ensure_acp_session(rctx.workspace_root) {
            self.acp_pop_placeholder();
            self.acp_end_streaming();
            return;
        }
        if self.acp_phase >= 3 {
            if let (Some(client), Some(session_id)) =
                (self.acp_client.as_mut(), self.acp_session_id.clone())
            {
                let prompt_id = client.prompt(&session_id, &text);
                self.acp_prompt_request_id = prompt_id;
            } else {
                self.acp_pending_prompt = Some(text);
            }
        } else {
            self.acp_pending_prompt = Some(text);
        }
    }

    fn poll_acp(&mut self) {
        let mut preload_drained: Vec<AcpPreloadMessage> = Vec::new();
        let mut preload_disconnected = false;
        if let Some(rx) = self.acp_preload_rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(msg) => preload_drained.push(msg),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        preload_disconnected = true;
                        break;
                    }
                }
            }
        }
        if preload_disconnected {
            self.acp_preload_rx = None;
        }
        for (agent_id, models, current, effort_id, effort_options, effort_current) in
            preload_drained
        {
            let is_active = agent_id == self.acp_agent_id;
            if !models.is_empty() {
                self.acp_models_cache.insert(agent_id.clone(), models);
                self.acp_model_cache_dirty = true;
                if is_active {
                    self.acp_show_cached_models(&agent_id);
                }
            }
            if let Some(cur) = current {
                self.acp_current_models.insert(agent_id.clone(), cur);
                self.acp_model_cache_dirty = true;
                if is_active {
                    self.acp_show_cached_models(&agent_id);
                }
            }
            if let Some(eid) = &effort_id {
                self.acp_effort_option_ids
                    .insert(agent_id.clone(), eid.clone());
                self.acp_model_cache_dirty = true;
            }
            if !effort_options.is_empty() {
                self.acp_effort_options_cache
                    .insert(agent_id.clone(), effort_options.clone());
                self.acp_model_cache_dirty = true;
                if is_active {
                    if let Some(eid) = effort_id.clone() {
                        self.acp_effort_option_id = Some(eid);
                    }
                    self.acp_effort_options = effort_options;
                }
            }
            if let Some(cur) = effort_current.clone() {
                self.acp_effort_defaults
                    .entry(agent_id.clone())
                    .or_insert_with(|| cur.clone());
                self.acp_effort_current_cache
                    .insert(agent_id.clone(), cur.clone());
                self.acp_model_cache_dirty = true;
                if is_active && self.acp_effort_request_id == 0 {
                    self.acp_effort_value = Some(cur);
                }
            }
        }
        self.flush_acp_model_cache_if_dirty();
        if self.acp_client.is_none() {
            return;
        }
        let events = match self.acp_client.as_mut() {
            Some(client) => client.poll_events(),
            None => return,
        };
        for event in events {
            match event {
                AcpEvent::Response { id, result, error } => {
                    let is_init = self.acp_init_request_id != 0 && id == self.acp_init_request_id;
                    let is_new = self.acp_new_request_id != 0 && id == self.acp_new_request_id;
                    let is_prompt =
                        self.acp_prompt_request_id != 0 && id == self.acp_prompt_request_id;
                    if let Some(err) = error {
                        if self.acp_model_request_id != 0 && id == self.acp_model_request_id {
                            if !self.acp_model_fallback_tried {
                                self.acp_model_fallback_tried = true;
                                if let (Some(client), Some(sid), Some(mid)) = (
                                    self.acp_client.as_mut(),
                                    self.acp_session_id.clone(),
                                    self.acp_current_model.clone(),
                                ) {
                                    let nid = client.request(
                                        "session/set_config_option",
                                        json!({"sessionId": sid, "configId": "model", "value": mid}),
                                    );
                                    self.acp_model_request_id = nid;
                                }
                            } else {
                                self.inline_notice = Some(format!(
                                    "Gagal mengganti model: {}",
                                    acp_error_text(&err)
                                ));
                                self.acp_model_request_id = 0;
                            }
                        } else if self.acp_effort_request_id != 0
                            && id == self.acp_effort_request_id
                        {
                            self.inline_notice = Some(format!(
                                "Gagal mengganti effort: {}",
                                acp_error_text(&err)
                            ));
                            if let Some(prev) = self.acp_effort_prev.take() {
                                self.acp_effort_value = Some(prev);
                            }
                            self.acp_effort_request_id = 0;
                        } else if is_new && self.acp_new_is_load {
                            // Stale saved session: fall back to a fresh session.
                            self.acp_new_is_load = false;
                            let cwd = self.acp_cwd.clone();
                            let nid = match self.acp_client.as_mut() {
                                Some(client) => client.new_session(&cwd),
                                None => 0,
                            };
                            self.acp_new_request_id = nid;
                        } else if is_init || is_new {
                            self.inline_notice =
                                Some(format!("Agent ACP error: {}", acp_error_text(&err)));
                            self.acp_reset_client();
                            self.acp_end_streaming();
                        } else if is_prompt {
                            self.inline_notice =
                                Some(format!("Agent ACP error: {}", acp_error_text(&err)));
                            // Session stays usable (phase remains 3).
                            self.acp_end_streaming();
                        }
                        continue;
                    }
                    let result = result.unwrap_or(Value::Null);
                    if is_init {
                        let cwd = self.acp_cwd.clone();
                        let last_session_id = match &self.acp_last_session {
                            Some(last)
                                if last.agent_id == self.acp_agent_id && last.cwd == cwd =>
                            {
                                Some(last.session_id.clone())
                            }
                            _ => None,
                        };
                        let new_id = match self.acp_client.as_mut() {
                            Some(client) => {
                                client.send_initialized();
                                match &last_session_id {
                                    Some(sid) => client.load_session(sid, &cwd),
                                    None => client.new_session(&cwd),
                                }
                            }
                            None => 0,
                        };
                        self.acp_new_is_load = last_session_id.is_some();
                        self.acp_new_request_id = new_id;
                        self.acp_phase = 2;
                    } else if is_new {
                        let fresh_models = models_from_new_result(&result);
                        if !fresh_models.is_empty() {
                            self.acp_models_cache
                                .insert(self.acp_agent_id.clone(), fresh_models.clone());
                        }
                        self.acp_models = fresh_models;
                        self.acp_current_model = current_model_from_new_result(&result);
                        self.acp_sync_config_options(&result);
                        if let Some((pending_agent, pending_value)) =
                            self.acp_pending_effort.take()
                        {
                            if pending_agent == self.acp_agent_id {
                                self.apply_acp_effort(pending_value);
                            }
                        }
                        if let Some(cur) = &self.acp_current_model {
                            self.acp_current_models
                                .insert(self.acp_agent_id.clone(), cur.clone());
                        }
                        if !self.acp_models.is_empty() || self.acp_current_model.is_some() {
                            self.acp_model_cache_dirty = true;
                        }
                        match session_id_from_result(&result) {
                            Some(session_id) => {
                                self.acp_session_id = Some(session_id.clone());
                                self.acp_phase = 3;
                                self.acp_last_session = Some(AcpLastSession {
                                    agent_id: self.acp_agent_id.clone(),
                                    cwd: self.acp_cwd.clone(),
                                    session_id: session_id.clone(),
                                });
                                self.acp_new_is_load = false;
                                self.acp_new_request_id = 0;
                                if let Some((pending_agent, pending_model)) =
                                    self.acp_pending_model.take()
                                {
                                    if pending_agent == self.acp_agent_id {
                                        self.apply_acp_model_selection(pending_model);
                                    }
                                }
                                if let Some(text) = self.acp_pending_prompt.take() {
                                    let prompt_id = match self.acp_client.as_mut() {
                                        Some(client) => client.prompt(&session_id, &text),
                                        None => 0,
                                    };
                                    self.acp_prompt_request_id = prompt_id;
                                }
                            }
                            None => {
                                self.inline_notice = Some(
                                    "Agent ACP error: respons session/new tidak berisi sessionId."
                                        .to_string(),
                                );
                                self.acp_reset_client();
                                self.acp_end_streaming();
                            }
                        }
                    } else if self.acp_model_request_id != 0 && id == self.acp_model_request_id {
                        self.acp_model_request_id = 0;
                    } else if self.acp_effort_request_id != 0
                        && id == self.acp_effort_request_id
                    {
                        self.acp_effort_request_id = 0;
                        self.acp_effort_prev = None;
                    } else if is_prompt {
                        self.acp_end_streaming();
                    }
                }
                AcpEvent::Notification { method, params } => {
                    if method == "session/update" {
                        self.acp_handle_update(&params);
                    }
                }
                AcpEvent::Request { id, method, params } => {
                    if method == "session/request_permission" {
                        let tool_call = params.get("toolCall");
                        let tool_title = tool_call
                            .and_then(|tc| tc.get("title"))
                            .and_then(|v| v.as_str())
                            .or_else(|| {
                                tool_call
                                    .and_then(|tc| tc.get("kind"))
                                    .and_then(|v| v.as_str())
                            })
                            .unwrap_or("tool")
                            .to_string();
                        let tool_kind = tool_call
                            .and_then(|tc| tc.get("kind"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let options = params
                            .get("options")
                            .and_then(|v| v.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|o| {
                                        let option_id = o
                                            .get("optionId")
                                            .and_then(|v| v.as_str())
                                            .or_else(|| o.get("id").and_then(|v| v.as_str()))?;
                                        let kind =
                                            o.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                                        Some((option_id.to_string(), kind.to_string()))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        self.acp_permissions
                            .push_back((id, AcpPermissionInfo { tool_title, tool_kind, options }));
                    } else if method == "fs/read_text_file" || method == "fs/write_text_file" {
                        self.acp_fs_pending.push_back(AcpFsWork {
                            id,
                            method: method.clone(),
                            path: PathBuf::from(
                                params.get("path").and_then(|v| v.as_str()).unwrap_or(""),
                            ),
                            content: params
                                .get("content")
                                .and_then(|v| v.as_str())
                                .map(str::to_string),
                            line: params.get("line").and_then(|v| v.as_u64()),
                            limit: params.get("limit").and_then(|v| v.as_u64()),
                        });
                    } else if method.starts_with("terminal/") {
                        self.acp_terminal_pending.push_back(AcpTerminalWork {
                            id,
                            method: method.clone(),
                            params: params.clone(),
                        });
                    } else if let Some(client) = self.acp_client.as_mut() {
                        // Anything else reaching the UI must not leave the
                        // agent hanging.
                        client.respond_error(id, -32601, "Unsupported request in Dardcor editor");
                    }
                }
                AcpEvent::Exited(msg) => {
                    if !self.acp_exit_notice_shown {
                        self.inline_notice = Some(format!("Agent ACP berhenti: {msg}"));
                    }
                    self.acp_reset_client();
                    self.acp_exit_notice_shown = true;
                    self.acp_end_streaming();
                }
            }
        }
        // Process died without an Exited event in the drained batch.
        let dead = self
            .acp_client
            .as_ref()
            .is_some_and(|client| !client.is_alive());
        if dead {
            let tail = self
                .acp_client
                .as_ref()
                .and_then(|client| client.stderr_tail().pop())
                .unwrap_or_else(|| "proses berakhir".to_string());
            if !self.acp_exit_notice_shown {
                self.inline_notice = Some(format!("Agent ACP berhenti: {tail}"));
            }
            self.acp_reset_client();
            self.acp_exit_notice_shown = true;
            self.acp_end_streaming();
        }
        self.flush_acp_model_cache_if_dirty();
    }

    pub fn take_acp_fs_pending(&mut self) -> Vec<AcpFsWork> {
        self.acp_fs_pending.drain(..).collect()
    }

    pub fn take_acp_terminal_pending(&mut self) -> Vec<AcpTerminalWork> {
        self.acp_terminal_pending.drain(..).collect()
    }

    pub fn respond_acp_fs(&self, work: &AcpFsWork, result: Result<Value, String>) {
        if let Some(client) = self.acp_client.as_ref() {
            match result {
                Ok(v) => client.respond(work.id, v),
                Err(m) => client.respond_error(work.id, -32602, &m),
            }
        }
    }

    pub fn respond_acp_terminal(&self, work: &AcpTerminalWork, result: Result<Value, String>) {
        if let Some(client) = self.acp_client.as_ref() {
            match result {
                Ok(v) => client.respond(work.id, v),
                Err(m) => client.respond_error(work.id, -32602, &m),
            }
        }
    }

    /// Record an ACP fs write in the edited-files checkpoint list so the
    /// existing Keep/Restore UI can undo what the agent wrote.
    pub fn record_acp_write_checkpoint(
        &mut self,
        abs_path: PathBuf,
        rel_path: String,
        before: Option<String>,
        after: String,
    ) {
        let existed_before = before.is_some();
        let added_lines = after.lines().count();
        let removed_lines = before
            .as_ref()
            .map(|b| b.lines().count())
            .unwrap_or(0);
        let key = abs_path.to_string_lossy().into_owned();
        if !self.snapshot_tracker.has(&key) {
            self.snapshot_tracker
                .track(&key, before.as_deref().unwrap_or(""));
        }
        self.snapshot_tracker.update(&key, &after);
        if let Some(existing) = self
            .edited_files
            .iter_mut()
            .find(|e| e.abs_path == abs_path)
        {
            existing.current_content = Some(after);
            existing.added_lines = added_lines;
            existing.removed_lines = removed_lines;
        } else {
            self.edited_files.push(FileCheckpointEntry {
                abs_path,
                rel_path,
                existed_before,
                original_content: before,
                current_content: Some(after),
                added_lines,
                removed_lines,
            });
        }
    }

    pub fn apply_acp_model_selection(&mut self, sel: String) {
        if self.acp_current_model.as_deref() == Some(sel.as_str()) {
            return;
        }
        self.acp_current_model = Some(sel.clone());
        self.acp_model_fallback_tried = false;
        if self.acp_session_id.is_none() || self.acp_agent_id != self.selected_agent_id {
            self.acp_pending_model = Some((self.selected_agent_id.clone(), sel));
            return;
        }
        if let (Some(client), Some(sid)) =
            (self.acp_client.as_ref(), self.acp_session_id.clone())
        {
            let rid = client.request(
                "session/set_model",
                json!({"sessionId": sid, "modelId": sel}),
            );
            self.acp_model_request_id = rid;
        }
    }

    fn render_acp_permission_bar(&mut self, ui: &mut egui::Ui, palette: &ThemePalette) {
        let Some((req_id, info)) = self.acp_permissions.front().cloned() else {
            return;
        };
        let queued = self.acp_permissions.len();
        let mut chosen: Option<Option<String>> = None;
        egui::Frame::none()
            .fill(palette.elevated)
            .stroke(Stroke::new(1.25_f32, palette.accent))
            .rounding(Rounding::same(6.0))
            .inner_margin(egui::Margin::symmetric(8.0, 5.0))
            .outer_margin(egui::Margin::symmetric(10.0, 3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(if queued > 1 {
                                format!("Permission: {} (+{} lagi)", info.tool_title, queued - 1)
                            } else {
                                format!("Permission: {}", info.tool_title)
                            })
                            .size(11.0)
                            .color(palette.text)
                            .strong(),
                    );
                    if !info.tool_kind.is_empty() {
                        ui.label(
                            RichText::new(&info.tool_kind)
                                .size(10.0)
                                .color(palette.muted),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if info.options.is_empty() {
                            if ui.small_button("Reject").clicked() {
                                chosen = Some(None);
                            }
                        } else {
                            for (option_id, kind) in &info.options {
                                let label = match kind.as_str() {
                                    "allow_once" => "Allow once",
                                    "allow_always" => "Allow always",
                                    "reject_once" | "reject_always" => "Reject",
                                    "" => "Allow",
                                    other => other,
                                };
                                if ui.small_button(label).clicked() {
                                    chosen = Some(Some(option_id.clone()));
                                }
                            }
                        }
                    });
                });
            });
        if let Some(option_id) = chosen {
            if let Some(client) = self.acp_client.as_mut() {
                client.respond_permission(req_id, option_id.as_deref());
            }
            self.acp_permissions.pop_front();
        }
    }

    fn effective_sessions_dir(&self) -> Option<PathBuf> {
        self.sessions_dir_override
            .clone()
            .or_else(default_sessions_dir)
    }

    fn persist_current_session(&mut self) {
        if self.messages.is_empty() {
            return;
        }
        let sess = ArchivedSession {
            id: self.session_id.clone(),
            title: self.thread_title.clone(),
            updated_at_ms: now_epoch_ms(),
            messages: self.messages.clone(),
        };
        if let Some(dir) = self.effective_sessions_dir() {
            let _ = save_session_to_dir(&dir, &sess);
        }
    }

    fn archive_current_session(&mut self) {
        if self.messages.is_empty() {
            return;
        }
        let sess = ArchivedSession {
            id: self.session_id.clone(),
            title: self.thread_title.clone(),
            updated_at_ms: now_epoch_ms(),
            messages: std::mem::take(&mut self.messages),
        };
        if let Some(dir) = self.effective_sessions_dir() {
            let _ = save_session_to_dir(&dir, &sess);
        }
        self.history_sessions.retain(|s| s.id != sess.id);
        self.history_sessions.push(sess);
    }

    pub fn restore_session(&mut self, history_index: usize) -> bool {
        if history_index >= self.history_sessions.len() {
            return false;
        }
        self.stop_streaming();
        self.acp_reset_client();
        let target = self.history_sessions.remove(history_index);
        if !self.messages.is_empty() {
            self.archive_current_session();
        }
        self.session_id = target.id;
        self.thread_title = target.title;
        self.messages = target.messages;
        self.show_history = false;
        self.todo_items.clear();
        self.edited_files.clear();
        self.turn_checkpoints.clear();
        self.snapshot_tracker.clear();
        self.session_auto_approved = false;
        self.editing_user_msg_idx = None;
        self.inline_notice = None;
        true
    }

    pub fn delete_history_session(&mut self, history_index: usize) -> bool {
        if history_index >= self.history_sessions.len() {
            return false;
        }
        let removed = self.history_sessions.remove(history_index);
        if let Some(dir) = self.effective_sessions_dir() {
            let _ = delete_session_in_dir(&dir, &removed.id);
        }
        true
    }

    pub fn rename_history_session(&mut self, history_index: usize, new_title: String) -> bool {
        let trimmed = new_title.trim();
        if history_index >= self.history_sessions.len() || trimmed.is_empty() {
            return false;
        }
        self.history_sessions[history_index].title = trimmed.to_string();
        if let Some(dir) = self.effective_sessions_dir() {
            let _ = save_session_to_dir(&dir, &self.history_sessions[history_index]);
        }
        true
    }

    pub fn new_thread(&mut self) {
        self.stop_streaming();
        self.acp_reset_client();
        if !self.messages.is_empty() {
            self.archive_current_session();
        }
        self.session_id = generate_session_id();
        self.attached_files.clear();
        self.attached_images.clear();
        self.pending_handoffs.clear();
        self.context_chips.clear();
        self.todo_items.clear();
        self.edited_files.clear();
        self.turn_checkpoints.clear();
        self.snapshot_tracker.clear();
        self.session_auto_approved = false;
        self.confirm_undo_all = false;
        self.editing_user_msg_idx = None;
        self.auto_collapsed_thoughts.clear();
        self.inline_notice = None;
        self.last_error_banner = None;
        self.actual_prompt_tokens = None;
        self.actual_completion_tokens = None;
        self.feed_at_bottom = true;
        self.scroll_to_bottom_requested = false;
        self.active_chip_preview = None;
        self.show_history = false;
        self.thread_title = "NEW CHAT".to_string();
    }

    pub fn prepare_retry_truncation(&mut self, assistant_idx: usize) -> Option<String> {
        if assistant_idx == 0 || assistant_idx >= self.messages.len() {
            return None;
        }
        if self.messages[assistant_idx].role != "assistant"
            || self.messages[assistant_idx - 1].role != "user"
        {
            return None;
        }
        let prompt = self.messages[assistant_idx - 1].content.clone();
        self.messages.truncate(assistant_idx);
        self.turn_checkpoints
            .retain(|tc| tc.assistant_msg_idx < assistant_idx);
        Some(prompt)
    }

    fn ensure_workspace_rules(&mut self, root: &Path) {
        if self.cached_rules_root.as_deref() == Some(root) {
            return;
        }
        let (prompt, count) = load_workspace_rules(root, None);
        self.cached_rules_root = Some(root.to_path_buf());
        self.cached_rules_prompt = prompt;
        self.cached_rules_count = count;
    }

    fn ensure_workspace_prompts(&mut self, root: &Path) {
        if self.cached_prompts_root.as_deref() == Some(root) {
            return;
        }
        self.cached_prompts = discover_workspace_prompts(root);
        self.cached_prompts_root = Some(root.to_path_buf());
    }

    fn ensure_workspace_files_cache(&mut self, root: &Path) {
        if self.cached_files_root.as_deref() == Some(root) {
            return;
        }
        let mut files = Vec::new();
        let walker = WalkBuilder::new(root)
            .max_depth(Some(5))
            .filter_entry(|e| {
                !matches!(
                    e.file_name().to_str(),
                    Some(".git" | "target" | "node_modules" | "dist" | "build")
                )
            })
            .build();
        for entry in walker.flatten() {
            if entry.file_type().is_some_and(|t| t.is_file()) {
                files.push(entry.path().to_path_buf());
                if files.len() >= 400 {
                    break;
                }
            }
        }
        self.cached_files_root = Some(root.to_path_buf());
        self.cached_files = files;
    }

    fn toggle_context_chip(&mut self, chip: ContextChip) {
        if !self.context_chips.contains(&chip) {
            self.context_chips.push(chip);
        }
    }

    pub fn render(&mut self, ui: &mut egui::Ui, rctx: ChatRenderCtx<'_>) -> Vec<ChatEvent> {
        let ctx = ui.ctx().clone();
        let palette = rctx.palette;
        let mut events = Vec::new();
        if self.pending_workspace_refresh {
            self.pending_workspace_refresh = false;
            self.cached_files_root = None;
            events.push(ChatEvent::RefreshWorkspace);
        }
        self.ensure_workspace_rules(rctx.workspace_root);
        self.ensure_workspace_prompts(rctx.workspace_root);

        let active_conns = usize::from(
            self.selected_agent()
                .map(|a| a.installed())
                .unwrap_or(false),
        );

        let (top_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(top_rect), |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(12.0);
                let lbl = ui.label(
                    RichText::new("CHAT")
                        .size(11.0)
                        .color(if palette.dark {
                            Color32::WHITE
                        } else {
                            palette.text
                        })
                        .strong(),
                );
                ui.painter().line_segment(
                    [
                        Pos2::new(lbl.rect.left(), top_rect.bottom() - 1.0),
                        Pos2::new(lbl.rect.right(), top_rect.bottom() - 1.0),
                    ],
                    Stroke::new(2.0_f32, palette.accent),
                );
                if self.cached_rules_count > 0 && top_rect.width() >= 290.0 {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("{} rules", self.cached_rules_count))
                            .size(9.5)
                            .color(palette.accent_bright),
                    )
                    .on_hover_text("Workspace rules auto-loaded into system prompt");
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(6.0);
                    if icon_button(
                        ui,
                        UiIcon::Close,
                        palette.muted,
                        palette.list_hover,
                        "Close Chat (Ctrl+Alt+I)",
                    )
                    .clicked()
                    {
                        events.push(ChatEvent::CloseSidebar);
                    }
                    let max_icon = if self.maximized {
                        UiIcon::RestorePane
                    } else {
                        UiIcon::MaximizePane
                    };
                    if icon_button(
                        ui,
                        max_icon,
                        palette.muted,
                        palette.list_hover,
                        if self.maximized {
                            "Restore Chat Width"
                        } else {
                            "Expand Chat Width"
                        },
                    )
                    .clicked()
                    {
                        self.maximized = !self.maximized;
                        events.push(ChatEvent::ToggleMaximize);
                    }
                    let sep_rect = ui
                        .allocate_exact_size(Vec2::new(6.0, 14.0), Sense::hover())
                        .0;
                    ui.painter().line_segment(
                        [
                            Pos2::new(sep_rect.center().x, sep_rect.top()),
                            Pos2::new(sep_rect.center().x, sep_rect.bottom()),
                        ],
                        Stroke::new(1.0_f32, palette.border),
                    );

                    ui.menu_button(
                        RichText::new(ui_icon_glyph(UiIcon::MoreHorizontal))
                            .font(codicon_font(14.5))
                            .color(palette.muted),
                        |ui| {
                            if ui.button("Chat Session History").clicked() {
                                self.show_history = !self.show_history;
                                ui.close_menu();
                            }
                            if ui.button("Compact Context (/compact)").clicked() {
                                let _ = self.compact_conversation();
                                ui.close_menu();
                            }
                            if ui.button("Copy Conversation").clicked() {
                                let full: String = self
                                    .messages
                                    .iter()
                                    .map(|m| format!("[{}]\n{}\n", m.role, m.content))
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                events.push(ChatEvent::CopyText(full));
                                ui.close_menu();
                            }
                            if ui.button("Export Trace").clicked() {
                                let trace_json = serde_json::to_string_pretty(&json!({
                                    "session_id": self.session_id,
                                    "thread_title": self.thread_title,
                                    "model": self.model,
                                    "mode": self.mode.label(),
                                    "permission_mode": self.permission_mode.label(),
                                    "exported_at_ms": now_epoch_ms(),
                                    "messages": self.messages.iter().map(|m| {
                                        json!({
                                            "role": m.role,
                                            "mode_tag": m.mode_tag,
                                            "content": m.content,
                                            "thinking": m.thinking,
                                            "thinking_duration_ms": m.thinking_duration_ms,
                                            "tools": m.tools.iter().map(|t| {
                                                json!({
                                                    "name": t.name,
                                                    "args_preview": t.args_preview,
                                                    "ok": t.ok,
                                                    "finished": t.finished,
                                                    "elapsed_ms": t.elapsed_ms,
                                                    "summary": t.summary,
                                                    "file_path": t.file_path,
                                                })
                                            }).collect::<Vec<_>>(),
                                        })
                                    }).collect::<Vec<_>>(),
                                }))
                                .unwrap_or_else(|_| "{}".to_string());
                                let trace_dir = rctx.workspace_root.join(".dardcor").join("traces");
                                let _ = std::fs::create_dir_all(&trace_dir);
                                let trace_path = trace_dir.join(format!(
                                    "trace-{}.json",
                                    sanitize_session_id(&self.session_id)
                                ));
                                let _ = std::fs::write(&trace_path, &trace_json);
                                events.push(ChatEvent::CopyText(trace_json));
                                self.inline_notice = Some(format!(
                                    "Trace exported to {} and copied to clipboard.",
                                    trace_path.display()
                                ));
                                ui.close_menu();
                            }
                            if ui.button("Clear Current Chat").clicked() {
                                self.new_thread();
                                ui.close_menu();
                            }
                        },
                    );

                    if icon_button(
                        ui,
                        UiIcon::Gear,
                        palette.muted,
                        palette.list_hover,
                        "Configure Models in Dardcor Router",
                    )
                    .clicked()
                    {
                        events.push(ChatEvent::OpenAgentsPage);
                    }
                    let hist_col = if self.show_history {
                        palette.accent_bright
                    } else {
                        palette.muted
                    };
                    if icon_button(
                        ui,
                        if self.show_history {
                            UiIcon::ArrowLeft
                        } else {
                            UiIcon::History
                        },
                        hist_col,
                        palette.list_hover,
                        if self.show_history {
                            "Back to Active Chat"
                        } else {
                            "Chat History"
                        },
                    )
                    .clicked()
                    {
                        self.show_history = !self.show_history;
                    }
                    if icon_button(
                        ui,
                        UiIcon::Plus,
                        palette.muted,
                        palette.list_hover,
                        "New Chat Session",
                    )
                    .clicked()
                    {
                        self.new_thread();
                    }
                });
            });
        });

        if self.show_history || !self.messages.is_empty() {
            let (sub_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
            ui.painter().line_segment(
                [sub_rect.left_top(), sub_rect.right_top()],
                Stroke::new(1.0_f32, palette.border),
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(sub_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(10.0);
                    let display_title: String = if self.show_history {
                        format!("HISTORY ({})", self.history_sessions.len())
                    } else {
                        self.thread_title.chars().take(32).collect()
                    };
                    ui.label(
                        RichText::new(display_title)
                            .size(11.0)
                            .color(if palette.dark {
                                Color32::WHITE
                            } else {
                                palette.text
                            })
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(8.0);
                        let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().circle_filled(
                            dot_r.center(),
                            3.0,
                            if active_conns > 0 {
                                semantic_ok(palette)
                            } else {
                                palette.muted
                            },
                        );
                    });
                });
            });
        }

        let (prog_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
        if self.stream_rx.is_some() {
            let t = ui.ctx().input(|i| i.time);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
            draw_indeterminate_progress_bar(ui.painter_at(prog_rect), prog_rect, t, palette);
        } else {
            ui.painter().line_segment(
                [prog_rect.left_center(), prog_rect.right_center()],
                Stroke::new(1.0_f32, palette.border),
            );
        }

        if self.show_history {
            self.render_history_view(ui, palette);
            return events;
        }

        let ws_name = rctx
            .workspace_root
            .file_name()
            .unwrap_or(rctx.workspace_root.as_os_str())
            .to_string_lossy()
            .into_owned();
        let stack_name = "local".to_string();

        let mut dispatch_text: Option<String> = None;
        let mut retry_idx: Option<usize> = None;
        let mut fork_idx: Option<usize> = None;
        let mut feedback_toggle: Option<(usize, MessageFeedback)> = None;
        let mut handoff_cmd: Option<String> = None;
        let mut edit_resend: Option<(usize, String)> = None;
        let mut starter_prompt: Option<String> = None;
        let mut restore_session_idx: Option<usize> = None;
        let mut restore_path: Option<PathBuf> = None;
        let mut keep_path: Option<PathBuf> = None;
        let mut keep_all = false;
        let mut restore_all = false;
        let mut restore_turn_idx: Option<usize> = None;

        egui::TopBottomPanel::bottom("chat_composer_dock")
            .show_separator_line(false)
            .frame(egui::Frame::none())
            .show_inside(ui, |ui| {
                if !self.edited_files.is_empty() {
                    self.render_edited_files_bar(
                        ui,
                        palette,
                        &mut restore_path,
                        &mut keep_path,
                        &mut keep_all,
                        &mut restore_all,
                    );
                }

                if let Some(notice) = self.inline_notice.clone() {
                    egui::Frame::none()
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(Rounding::same(5.0))
                        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                        .outer_margin(egui::Margin::symmetric(10.0, 2.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(notice)
                                        .size(10.5)
                                        .color(palette.accent_bright),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("x").clicked() {
                                            self.inline_notice = None;
                                        }
                                    },
                                );
                            });
                        });
                }

                if let Some(err_msg) = self.last_error_banner.clone() {
                    let mut retry_err_turn = false;
                    egui::Frame::none()
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.25_f32, semantic_err(palette)))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                        .outer_margin(egui::Margin::symmetric(10.0, 3.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ic_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                paint_ui_icon(
                                    &ui.painter_at(ic_r),
                                    ic_r.center(),
                                    UiIcon::ErrorCircle,
                                    semantic_err(palette),
                                    0.9,
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&err_msg)
                                            .size(11.0)
                                            .color(semantic_err(palette)),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("x").clicked() {
                                            self.last_error_banner = None;
                                        }
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Retry")
                                                .size(10.5)
                                                .color(Color32::WHITE)
                                                .strong(),
                                        )
                                        .fill(palette.button)
                                        .rounding(Rounding::same(4.0)),
                                    )
                                    .clicked()
                                {
                                    retry_err_turn = true;
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Open Dardcor Router")
                                                .size(10.5)
                                                .color(palette.accent_bright),
                                        )
                                        .fill(palette.panel)
                                        .stroke(Stroke::new(1.0_f32, palette.border))
                                        .rounding(Rounding::same(4.0)),
                                    )
                                    .clicked()
                                {
                                    events.push(ChatEvent::OpenAgentsPage);
                                }
                            });
                        });
                    if retry_err_turn {
                        self.last_error_banner = None;
                        if let Some(last_asst_idx) =
                            self.messages.iter().rposition(|m| m.role == "assistant")
                        {
                            if let Some(retry_prompt) =
                                self.prepare_retry_truncation(last_asst_idx)
                            {
                                dispatch_text = Some(retry_prompt);
                            }
                        }
                    }
                }

                if !self.todo_items.is_empty() {
                    self.render_todo_card(ui, palette);
                }

                if let Some(chip) = self.active_chip_preview {
                    let preview_txt = match chip {
                        ContextChip::Selection => self
                            .editor_context
                            .selection_text
                            .as_deref()
                            .unwrap_or("(No active selection)")
                            .to_string(),
                        ContextChip::Problems => self
                            .editor_context
                            .problems_summary
                            .as_deref()
                            .unwrap_or("(No workspace diagnostics)")
                            .to_string(),
                        ContextChip::Git => self
                            .editor_context
                            .git_summary
                            .as_deref()
                            .unwrap_or("(No git summary)")
                            .to_string(),
                        ContextChip::Terminal => self
                            .editor_context
                            .terminal_output
                            .as_deref()
                            .unwrap_or("(No recent terminal output)")
                            .to_string(),
                        ContextChip::Workspace => {
                            format!("Workspace root: {}", rctx.workspace_root.display())
                        }
                    };
                    egui::Frame::none()
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(Rounding::same(5.0))
                        .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                        .outer_margin(egui::Margin::symmetric(10.0, 2.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{} preview", chip.tag()))
                                        .size(10.5)
                                        .color(palette.accent_bright)
                                        .strong(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("x").clicked() {
                                            self.active_chip_preview = None;
                                        }
                                    },
                                );
                            });
                            ScrollArea::vertical()
                                .id_salt("chip_preview_scroll")
                                .max_height(80.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(preview_txt)
                                                .monospace()
                                                .size(10.0)
                                                .color(palette.muted),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                });
                        });
                }

                self.render_composer_popups(ui, &rctx, &mut events, &mut dispatch_text);

                self.render_acp_permission_bar(ui, palette);

                let composer_fill = palette.elevated;
                let is_working = self.stream_rx.is_some();
                let composer_border = if is_working {
                    let phase = ((ui.ctx().input(|i| i.time) * 2.5).sin() * 0.5 + 0.5) as f32;
                    ui.ctx().request_repaint_after(Duration::from_millis(33));
                    let b = palette.border;
                    let a = palette.accent_bright;
                    let lerp = |x: u8, y: u8| -> u8 {
                        ((x as f32) + ((y as f32) - (x as f32)) * phase).round() as u8
                    };
                    Color32::from_rgb(lerp(b.r(), a.r()), lerp(b.g(), a.g()), lerp(b.b(), a.b()))
                } else {
                    palette.border
                };
                egui::Frame::none()
                    .fill(composer_fill)
                    .stroke(Stroke::new(if is_working { 1.25_f32 } else { 1.0_f32 }, composer_border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                    .outer_margin(egui::Margin::symmetric(10.0, 4.0))
                    .show(ui, |ui| {
                        let has_active_file =
                            self.include_active_file && rctx.active_file_info.is_some();
                        let has_selection = self.include_selection
                            && self
                                .editor_context
                                .selection_text
                                .as_ref()
                                .is_some_and(|s| !s.trim().is_empty());
                        if has_active_file
                            || has_selection
                            || !self.attached_files.is_empty()
                            || !self.attached_images.is_empty()
                            || !self.context_chips.is_empty()
                        {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
                                if has_active_file {
                                    if let Some((ref p, _)) = rctx.active_file_info {
                                        let fname =
                                            p.file_name().unwrap_or_default().to_string_lossy();
                                        let (clicked, removed) = render_removable_chip(
                                            ui,
                                            UiIcon::GoToFile,
                                            &fname,
                                            &format!("Active file: {}", p.display()),
                                            palette.chat_bubble,
                                            palette.accent_bright,
                                            palette,
                                        );
                                        if clicked {
                                            self.extra_actions
                                                .push(ChatExtraAction::OpenFile(p.clone()));
                                        }
                                        if removed {
                                            self.include_active_file = false;
                                        }
                                    }
                                }
                                if has_selection {
                                    let sel_preview: String = self
                                        .editor_context
                                        .selection_text
                                        .as_deref()
                                        .unwrap_or("")
                                        .chars()
                                        .take(180)
                                        .collect();
                                    let (_, removed) = render_removable_chip(
                                        ui,
                                        UiIcon::CodeContext,
                                        "Selection",
                                        &sel_preview,
                                        palette.selection,
                                        palette.accent_bright,
                                        palette,
                                    );
                                    if removed {
                                        self.include_selection = false;
                                    }
                                }
                                let mut remove_file_idx = None;
                                for (i, path) in self.attached_files.iter().enumerate() {
                                    let fname =
                                        path.file_name().unwrap_or_default().to_string_lossy();
                                    let (clicked, removed) = render_removable_chip(
                                        ui,
                                        UiIcon::GoToFile,
                                        &fname,
                                        &format!("Click to open {}", path.display()),
                                        palette.elevated,
                                        palette.text,
                                        palette,
                                    );
                                    if clicked {
                                        self.extra_actions
                                            .push(ChatExtraAction::OpenFile(path.clone()));
                                    }
                                    if removed {
                                        remove_file_idx = Some(i);
                                    }
                                }
                                if let Some(i) = remove_file_idx {
                                    self.attached_files.remove(i);
                                }
                                let mut remove_img_idx = None;
                                for (i, img_path) in self.attached_images.iter().enumerate() {
                                    let fname =
                                        img_path.file_name().unwrap_or_default().to_string_lossy();
                                    let (clicked, removed) = render_removable_chip(
                                        ui,
                                        UiIcon::MediaFrame,
                                        &fname,
                                        &format!("Image attachment: {}", img_path.display()),
                                        palette.selection,
                                        palette.accent_bright,
                                        palette,
                                    );
                                    if clicked {
                                        self.extra_actions
                                            .push(ChatExtraAction::OpenFile(img_path.clone()));
                                    }
                                    if removed {
                                        remove_img_idx = Some(i);
                                    }
                                }
                                if let Some(i) = remove_img_idx {
                                    self.attached_images.remove(i);
                                }
                                let mut remove_chip_idx = None;
                                for (i, chip) in self.context_chips.iter().enumerate() {
                                    let (chip_icon, tip) = match chip {
                                        ContextChip::Selection => {
                                            (UiIcon::CodeContext, "Current editor selection")
                                        }
                                        ContextChip::Problems => {
                                            (UiIcon::WarningTriangle, "Workspace diagnostics")
                                        }
                                        ContextChip::Git => {
                                            (UiIcon::GitBranch, "Git branch, status, and diff")
                                        }
                                        ContextChip::Terminal => {
                                            (UiIcon::TerminalPrompt, "Recent terminal output")
                                        }
                                        ContextChip::Workspace => {
                                            (UiIcon::ListTree, "Workspace project structure")
                                        }
                                    };
                                    let (clicked, removed) = render_removable_chip(
                                        ui,
                                        chip_icon,
                                        chip.tag(),
                                        &format!("{tip} (click to preview)"),
                                        palette.selection,
                                        palette.accent_bright,
                                        palette,
                                    );
                                    if clicked {
                                        self.active_chip_preview =
                                            if self.active_chip_preview == Some(*chip) {
                                                None
                                            } else {
                                                Some(*chip)
                                            };
                                    }
                                    if removed {
                                        if self.active_chip_preview == Some(*chip) {
                                            self.active_chip_preview = None;
                                        }
                                        remove_chip_idx = Some(i);
                                    }
                                }
                                if let Some(i) = remove_chip_idx {
                                    self.context_chips.remove(i);
                                }
                            });
                            ui.add_space(4.0);
                        }

                        let popup_open = is_composer_popup_active_with_prompts(
                            &self.prompt,
                            &self.cached_files,
                            rctx.workspace_root,
                            &self.cached_prompts,
                        );
                        let send_enter = !popup_open
                            && ui.input(|i| {
                                i.key_pressed(Key::Enter)
                                    && !i.modifiers.matches_logically(Modifiers::SHIFT)
                            });
                        let rows = self.prompt.lines().count().clamp(2, 6);
                        let edit = egui::TextEdit::multiline(&mut self.prompt)
                            .hint_text(self.mode.placeholder())
                            .frame(false)
                            .desired_rows(rows)
                            .desired_width(f32::INFINITY);
                        let resp = ui.add(edit);
                        if self.focus_input {
                            resp.request_focus();
                            self.focus_input = false;
                        }

                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let add_id = ui.make_persistent_id("chat_composer_add_menu");
                            let add_resp = icon_button(
                                ui,
                                UiIcon::Plus,
                                palette.muted,
                                palette.list_hover,
                                "Add context file or image",
                            );
                            if add_resp.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(add_id));
                            }
                            egui::popup_above_or_below_widget(
                                ui,
                                add_id,
                                &add_resp,
                                egui::AboveOrBelow::Above,
                                egui::PopupCloseBehavior::CloseOnClickOutside,
                                |ui| {
                                    ui.set_min_width(230.0);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Attach context file")
                                                    .size(11.5)
                                                    .color(palette.text),
                                            )
                                            .min_size(Vec2::new(210.0, 26.0)),
                                        )
                                        .clicked()
                                    {
                                        events.push(ChatEvent::PickContextFile);
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Attach image (PNG, JPG, WebP, GIF)")
                                                    .size(11.5)
                                                    .color(palette.text),
                                            )
                                            .min_size(Vec2::new(210.0, 26.0)),
                                        )
                                        .clicked()
                                    {
                                        ui.memory_mut(|m| m.close_popup());
                                        if let Some(files) = rfd::FileDialog::new()
                                            .add_filter(
                                                "Images",
                                                &["png", "jpg", "jpeg", "webp", "gif"],
                                            )
                                            .pick_files()
                                        {
                                            for f in files {
                                                if !self.attached_images.contains(&f) {
                                                    self.attached_images.push(f);
                                                }
                                            }
                                        }
                                    }
                                    ui.separator();
                                    let include_label = if self.include_active_file {
                                        "Include active editor file \u{2713}"
                                    } else {
                                        "Include active editor file"
                                    };
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(include_label)
                                                    .size(11.5)
                                                    .color(palette.text),
                                            )
                                            .min_size(Vec2::new(210.0, 26.0)),
                                        )
                                        .clicked()
                                    {
                                        self.include_active_file = !self.include_active_file;
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                },
                            );
                            self.render_agent_picker(ui, &rctx, &mut events);

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if self.stream_rx.is_some() {
                                        if icon_button(
                                            ui,
                                            UiIcon::Stop,
                                            semantic_err(palette),
                                            palette.list_hover,
                                            "Stop generation",
                                        )
                                        .clicked()
                                        {
                                            self.stop_streaming();
                                        }
                                    } else {
                                        let can_send = !self.prompt.trim().is_empty();
                                        let send_col = if can_send {
                                            if palette.dark {
                                                Color32::WHITE
                                            } else {
                                                palette.accent
                                            }
                                        } else {
                                            palette.muted
                                        };
                                        let clicked = icon_button(
                                            ui,
                                            UiIcon::ArrowUp,
                                            send_col,
                                            palette.button,
                                            "Send prompt (Enter)",
                                        )
                                        .clicked();
                                        if (clicked || (resp.has_focus() && send_enter))
                                            && can_send
                                        {
                                            let text =
                                                std::mem::take(&mut self.prompt).trim().to_string();
                                            if !text.is_empty() {
                                                dispatch_text = Some(text);
                                            }
                                        }
                                        let voice_btn = egui::Button::new(
                                            RichText::new("Mic")
                                                .size(10.0)
                                                .color(if self.voice_listening {
                                                    palette.accent_bright
                                                } else {
                                                    palette.muted
                                                }),
                                        )
                                        .fill(if self.voice_listening {
                                            palette.list_active
                                        } else {
                                            Color32::TRANSPARENT
                                        })
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            if self.voice_listening {
                                                palette.accent
                                            } else {
                                                palette.border
                                            },
                                        ))
                                        .min_size(Vec2::new(28.0, 20.0));
                                        if ui
                                            .add(voice_btn)
                                            .on_hover_text("Voice dictation")
                                            .clicked()
                                        {
                                            self.toggle_voice_input();
                                        }
                                    }
                                },
                            );
                        });
                    });

                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let target_popup_id = ui.make_persistent_id("chat_target_env_popup");
                    let target_tip = match self.target_env.as_str() {
                        "Background Agent" => {
                            "Background Agent: auto-approves workspace edits and favors background command execution"
                        }
                        "Cloud Agent" => {
                            "Cloud Agent: routes through Dardcor Router remote providers with strict local command approval"
                        }
                        _ => "Local: interactive workspace session with configured permission policy",
                    };
                    let target_resp = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let (m_rect, mr) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::click());
                            paint_ui_icon(
                                &ui.painter_at(m_rect),
                                m_rect.center(),
                                if self.target_env == "Cloud Agent" {
                                    UiIcon::CloudUpload
                                } else {
                                    UiIcon::Monitor
                                },
                                if self.target_env == "Local" {
                                    palette.muted
                                } else {
                                    palette.accent_bright
                                },
                                0.85,
                            );
                            let lr = ui.add(
                                egui::Label::new(
                                    RichText::new(&self.target_env)
                                        .size(11.0)
                                        .color(palette.muted),
                                )
                                .sense(Sense::click()),
                            );
                            mr.union(lr)
                        })
                        .inner
                        .on_hover_text(target_tip);
                    if target_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if target_resp.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(target_popup_id));
                    }
                    egui::popup_above_or_below_widget(
                        ui,
                        target_popup_id,
                        &target_resp,
                        egui::AboveOrBelow::Above,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            ui.set_min_width(220.0);
                            for (tgt, desc) in [
                                ("Local", "Interactive local session"),
                                (
                                    "Background Agent",
                                    "Auto-approves edits & background commands",
                                ),
                                (
                                    "Cloud Agent",
                                    "Remote Router inference, strict local guards",
                                ),
                            ] {
                                let active = self.target_env == tgt;
                                if ui.selectable_label(active, tgt).clicked() {
                                    self.target_env = tgt.to_string();
                                    if tgt == "Background Agent"
                                        && self.permission_mode == PermissionMode::Default
                                    {
                                        self.permission_mode = PermissionMode::AutoApproveEdits;
                                    }
                                }
                                ui.label(RichText::new(desc).size(9.5).color(palette.muted));
                                ui.add_space(2.0);
                            }
                        },
                    );
                    ui.add_space(6.0);

                    self.render_permission_selector(ui, palette);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(12.0);
                        let status_text = if active_conns > 0 {
                            format!("{active_conns} active")
                        } else {
                            "Setup Model".into()
                        };
                        if ui
                            .selectable_label(
                                false,
                                RichText::new(status_text)
                                    .size(10.5)
                                    .color(palette.accent_bright),
                            )
                            .on_hover_text("Open Dardcor Router Provider Configuration")
                            .clicked()
                        {
                            events.push(ChatEvent::OpenAgentsPage);
                        }
                        let active_len = rctx
                            .active_file_info
                            .as_ref()
                            .map(|(_, c)| c.len())
                            .unwrap_or(0);
                        let breakdown = self.estimated_context_breakdown(active_len);
                        let est_tokens = breakdown.total();
                        let ctx_limit = DEFAULT_CONTEXT_WINDOW;
                        let ratio = (est_tokens as f32 / ctx_limit.max(1) as f32).clamp(0.0, 1.0);
                        let pct = ratio * 100.0;
                        let ring_col = if ratio >= 0.8 {
                            semantic_err(palette)
                        } else if ratio >= 0.6 {
                            semantic_warn(palette)
                        } else {
                            semantic_ok(palette)
                        };
                        let actual_line = match (
                            self.actual_prompt_tokens,
                            self.actual_completion_tokens,
                        ) {
                            (Some(p), Some(c)) => format!(
                                "\nReported Usage: {} prompt + {} completion",
                                format_tokens_short(p),
                                format_tokens_short(c)
                            ),
                            (Some(p), None) => {
                                format!("\nReported Prompt: {}", format_tokens_short(p))
                            }
                            _ => String::new(),
                        };
                        let ring_tip = format!(
                            "Context Window: {} / {} ({:.0}%)\nSystem & Rules: {}\nActive File & Chips: {}\nMessages: {}\nTool Outputs: {}\nDraft Prompt: {}{}\nClick to compact conversation",
                            format_tokens_short(est_tokens),
                            format_tokens_short(ctx_limit),
                            pct,
                            format_tokens_short(breakdown.system_and_rules),
                            format_tokens_short(breakdown.active_and_chips),
                            format_tokens_short(breakdown.messages),
                            format_tokens_short(breakdown.tools),
                            format_tokens_short(breakdown.draft_prompt),
                            actual_line,
                        );
                        let ring_resp = render_context_usage_ring(ui, ratio, ring_col, palette)
                            .on_hover_text(ring_tip);
                        if ring_resp.clicked() {
                            let _ = self.compact_conversation();
                        }
                    });
                });
                ui.add_space(4.0);
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show_inside(ui, |ui| {
                let jump_to_bottom = self.scroll_to_bottom_requested;
                let scroll_out = ScrollArea::vertical()
                    .id_salt("chat_feed_scroll")
                    .auto_shrink([false, false])
                    .stick_to_bottom(self.feed_at_bottom || jump_to_bottom)
                    .show(ui, |ui| {
                        ui.add_space(10.0);
                        if self.messages.is_empty() {
                            let top_pad = (ui.available_height() * 0.12).clamp(14.0, 84.0);
                            ui.vertical_centered(|ui| {
                                ui.add_space(top_pad);
                                if let Some(tex) = rctx.logos {
                                    ui.add(
                                        egui::Image::new(&tex.small_icon)
                                            .fit_to_exact_size(Vec2::splat(40.0)),
                                    );
                                }
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Dardcor Code")
                                        .size(16.0)
                                        .color(if palette.dark {
                                            Color32::WHITE
                                        } else {
                                            palette.text
                                        })
                                        .strong(),
                                );
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(format!("{ws_name} ({stack_name})"))
                                        .size(11.5)
                                        .color(palette.muted),
                                );
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    let row_w = 190.0_f32.min(ui.available_width());
                                    let pad = ((ui.available_width() - row_w) * 0.5).max(0.0);
                                    ui.add_space(pad);
                                    render_hint_pill(ui, "@", "context", palette);
                                    ui.add_space(8.0);
                                    render_hint_pill(ui, "/", "commands", palette);
                                });
                                if active_conns == 0 {
                                    ui.add_space(12.0);
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Open Agents")
                                                    .size(11.5)
                                                    .color(Color32::WHITE)
                                                    .strong(),
                                            )
                                            .fill(palette.button)
                                            .rounding(Rounding::same(6.0))
                                            .min_size(Vec2::new(168.0, 28.0)),
                                        )
                                        .clicked()
                                    {
                                        events.push(ChatEvent::OpenAgentsPage);
                                    }
                                }
                                ui.add_space(14.0);
                            });

                            egui::Frame::none()
                                .inner_margin(egui::Margin::symmetric(14.0, 2.0))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                        for (label, full_prompt) in [
                                            (
                                                "Explain architecture",
                                                "Explain the architecture of this workspace",
                                            ),
                                            (
                                                "Find bugs",
                                                "Find potential bugs in the active file",
                                            ),
                                            (
                                                "Summarize modules",
                                                "Inspect project files and summarize key modules",
                                            ),
                                            (
                                                "Review git changes",
                                                "/review",
                                            ),
                                            (
                                                "Write tests",
                                                "/tests",
                                            ),
                                        ] {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(label)
                                                            .size(11.0)
                                                            .color(palette.text),
                                                    )
                                                    .fill(palette.elevated)
                                                    .stroke(Stroke::new(1.0_f32, palette.border))
                                                    .rounding(Rounding::same(14.0)),
                                                )
                                                .clicked()
                                            {
                                                starter_prompt = Some(full_prompt.to_string());
                                            }
                                        }
                                    });
                                });

                            if !self.history_sessions.is_empty() {
                                ui.add_space(14.0);
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(14.0, 2.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("RECENT SESSIONS")
                                                .size(9.5)
                                                .color(palette.muted)
                                                .strong(),
                                        );
                                        ui.add_space(4.0);
                                        let now_ms = now_epoch_ms();
                                        let recent: Vec<(usize, String, usize, u64)> = self
                                            .history_sessions
                                            .iter()
                                            .enumerate()
                                            .rev()
                                            .take(3)
                                            .map(|(i, s)| {
                                                (i, s.title.clone(), s.messages.len(), s.updated_at_ms)
                                            })
                                            .collect();
                                        for (h_idx, title, count, ts) in recent {
                                            let row_resp = egui::Frame::none()
                                                .fill(palette.elevated)
                                                .stroke(Stroke::new(1.0_f32, palette.border))
                                                .rounding(Rounding::same(5.0))
                                                .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        let (ic, _) = ui.allocate_exact_size(
                                                            Vec2::splat(14.0),
                                                            Sense::hover(),
                                                        );
                                                        paint_ui_icon(
                                                            &ui.painter_at(ic),
                                                            ic.center(),
                                                            UiIcon::History,
                                                            palette.muted,
                                                            0.82,
                                                        );
                                                        let short_t: String =
                                                            title.chars().take(26).collect();
                                                        let btn = ui.selectable_label(
                                                            false,
                                                            RichText::new(short_t)
                                                                .size(11.0)
                                                                .color(palette.text),
                                                        );
                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(
                                                                egui::Align::Center,
                                                            ),
                                                            |ui| {
                                                                ui.label(
                                                                    RichText::new(format!(
                                                                        "{} - {}m",
                                                                        format_relative_time(
                                                                            ts, now_ms
                                                                        ),
                                                                        count
                                                                    ))
                                                                    .size(9.5)
                                                                    .color(palette.muted),
                                                                );
                                                            },
                                                        );
                                                        btn.clicked()
                                                    })
                                                    .inner
                                                })
                                                .inner;
                                            if row_resp {
                                                restore_session_idx = Some(h_idx);
                                            }
                                            ui.add_space(3.0);
                                        }
                                    });
                            }
                        }

                        let msg_count = self.messages.len();
                        let thinking_elapsed_secs = self
                            .thinking_started_at
                            .map(|t| t.elapsed().as_secs())
                            .unwrap_or(0);
                        let workspace_root = rctx.workspace_root;
                        let mut edit_start: Option<(usize, String)> = None;
                        let mut edit_cancel = false;
                        for (idx, msg) in self.messages.iter().enumerate() {
                            if msg.role == "user" {
                                let is_editing = self.editing_user_msg_idx == Some(idx);
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(14.0, 4.0))
                                    .show(ui, |ui| {
                                        if is_editing {
                                            egui::Frame::none()
                                                .fill(palette.elevated)
                                                .stroke(Stroke::new(1.0_f32, palette.accent))
                                                .rounding(Rounding::same(8.0))
                                                .inner_margin(egui::Margin::same(8.0))
                                                .show(ui, |ui| {
                                                    ui.add(
                                                        egui::TextEdit::multiline(
                                                            &mut self.editing_user_msg_text,
                                                        )
                                                        .desired_rows(3)
                                                        .desired_width(f32::INFINITY),
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.horizontal(|ui| {
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new("Save & Resend")
                                                                        .size(11.0)
                                                                        .color(Color32::WHITE)
                                                                        .strong(),
                                                                )
                                                                .fill(palette.button),
                                                            )
                                                            .clicked()
                                                        {
                                                            let edited = self
                                                                .editing_user_msg_text
                                                                .trim()
                                                                .to_string();
                                                            if !edited.is_empty() {
                                                                edit_resend = Some((idx, edited));
                                                            }
                                                        }
                                                        if ui.small_button("Cancel").clicked() {
                                                            edit_cancel = true;
                                                        }
                                                    });
                                                });
                                        } else {
                                            let row_w = ui.available_width();
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(row_w, 0.0),
                                                egui::Layout::right_to_left(egui::Align::TOP),
                                                |ui| {
                                                    egui::Frame::none()
                                                        .fill(palette.chat_bubble)
                                                        .stroke(Stroke::new(1.0_f32, palette.border))
                                                        .rounding(Rounding::same(10.0))
                                                        .inner_margin(egui::Margin::symmetric(
                                                            12.0, 8.0,
                                                        ))
                                                        .show(ui, |ui| {
                                                            ui.set_max_width(
                                                                (row_w * 0.85)
                                                                    .min((row_w - 8.0).max(60.0))
                                                                    .max(60.0),
                                                            );
                                                            let fg = if palette.dark {
                                                                Color32::WHITE
                                                            } else {
                                                                palette.text
                                                            };
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(&msg.content)
                                                                        .size(12.5)
                                                                        .color(fg),
                                                                )
                                                                .wrap()
                                                                .selectable(true),
                                                            );
                                                        });
                                                },
                                            );
                                            ui.horizontal(|ui| {
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        ui.spacing_mut().item_spacing.x = 2.0;
                                                        if icon_button(
                                                            ui,
                                                            UiIcon::Copy,
                                                            palette.muted,
                                                            palette.list_hover,
                                                            "Copy prompt",
                                                        )
                                                        .clicked()
                                                        {
                                                            events.push(ChatEvent::CopyText(
                                                                msg.content.clone(),
                                                            ));
                                                        }
                                                        if self.stream_rx.is_none()
                                                            && icon_button(
                                                                ui,
                                                                UiIcon::Replace,
                                                                palette.muted,
                                                                palette.list_hover,
                                                                "Edit and resend message",
                                                            )
                                                            .clicked()
                                                        {
                                                            edit_start =
                                                                Some((idx, msg.content.clone()));
                                                        }
                                                    },
                                                );
                                            });
                                        }
                                    });
                            } else {
                                let is_live_msg = idx + 1 == msg_count && self.stream_rx.is_some();
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(14.0, 6.0))
                                    .show(ui, |ui| {
                                        if !msg.mode_tag.is_empty() && msg.mode_tag != "Agent" {
                                            ui.horizontal(|ui| {
                                                egui::Frame::none()
                                                    .fill(palette.selection)
                                                    .rounding(Rounding::same(3.0))
                                                    .inner_margin(egui::Margin::symmetric(5.0, 1.0))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            RichText::new(&msg.mode_tag)
                                                                .size(9.5)
                                                                .color(palette.accent_bright),
                                                        );
                                                    });
                                            });
                                        }
                                        if !msg.parts.is_empty() {
                                            let parts_len = msg.parts.len();
                                            let mut seen_markdown_after = vec![false; parts_len];
                                            let mut has_md = false;
                                            for p_i in (0..parts_len).rev() {
                                                seen_markdown_after[p_i] = has_md;
                                                if matches!(
                                                    msg.parts[p_i],
                                                    ChatPart::Markdown(ref s) if !s.trim().is_empty()
                                                ) {
                                                    has_md = true;
                                                }
                                            }
                                            for (p_idx, part) in msg.parts.iter().enumerate() {
                                                match part {
                                                    ChatPart::Thinking { text, duration_ms } => {
                                                        if !text.trim().is_empty() {
                                                            ui.add_space(3.0);
                                                            let streaming_this = is_live_msg
                                                                && duration_ms.is_none()
                                                                && !seen_markdown_after[p_idx];
                                                            let should_auto_collapse =
                                                                seen_markdown_after[p_idx]
                                                                    || !is_live_msg;
                                                            render_thinking_card(
                                                                ui,
                                                                idx,
                                                                p_idx,
                                                                text,
                                                                streaming_this,
                                                                *duration_ms,
                                                                thinking_elapsed_secs,
                                                                should_auto_collapse,
                                                                &mut self.auto_collapsed_thoughts,
                                                                palette,
                                                                workspace_root,
                                                                &mut self.extra_actions,
                                                            );
                                                        }
                                                    }
                                                    ChatPart::ToolCall(t_idx) => {
                                                        if let Some(tool) = msg.tools.get(*t_idx) {
                                                            ui.add_space(2.0);
                                                            render_tool_card(
                                                                ui,
                                                                idx,
                                                                *t_idx,
                                                                tool,
                                                                workspace_root,
                                                                palette,
                                                                &mut self.extra_actions,
                                                            );
                                                        }
                                                    }
                                                    ChatPart::Markdown(md) => {
                                                        if !md.is_empty() {
                                                            ui.add_space(3.0);
                                                            render_assistant_body(
                                                                ui,
                                                                idx * 1000 + p_idx,
                                                                md,
                                                                workspace_root,
                                                                palette,
                                                                &mut events,
                                                                &mut self.extra_actions,
                                                            );
                                                        }
                                                    }
                                                }
                                            }
                                        } else {
                                            if !msg.thinking.trim().is_empty() {
                                                ui.add_space(4.0);
                                                let streaming_this =
                                                    is_live_msg && msg.content.is_empty();
                                                render_thinking_card(
                                                    ui,
                                                    idx,
                                                    0,
                                                    &msg.thinking,
                                                    streaming_this,
                                                    msg.thinking_duration_ms,
                                                    thinking_elapsed_secs,
                                                    !msg.content.is_empty() || !is_live_msg,
                                                    &mut self.auto_collapsed_thoughts,
                                                    palette,
                                                    workspace_root,
                                                    &mut self.extra_actions,
                                                );
                                            }
                                            if !msg.tools.is_empty() {
                                                ui.add_space(4.0);
                                                for (t_idx, tool) in msg.tools.iter().enumerate() {
                                                    render_tool_card(
                                                        ui,
                                                        idx,
                                                        t_idx,
                                                        tool,
                                                        workspace_root,
                                                        palette,
                                                        &mut self.extra_actions,
                                                    );
                                                }
                                            }
                                            if !msg.content.is_empty() {
                                                ui.add_space(4.0);
                                                render_assistant_body(
                                                    ui,
                                                    idx * 1000,
                                                    &msg.content,
                                                    workspace_root,
                                                    palette,
                                                    &mut events,
                                                    &mut self.extra_actions,
                                                );
                                            }
                                        }

                                        if is_live_msg
                                            && msg.content.is_empty()
                                            && msg.tools.is_empty()
                                            && msg.thinking.is_empty()
                                        {
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                ui.spinner();
                                                let t = ui.ctx().input(|i| i.time);
                                                let phrases = [
                                                    "Thinking",
                                                    "Analyzing",
                                                    "Working",
                                                ];
                                                let phrase = phrases
                                                    [((t / 2.2) as usize) % phrases.len()];
                                                render_shimmer_text(
                                                    ui,
                                                    &format!("{phrase}..."),
                                                    11.5,
                                                    palette,
                                                );
                                            });
                                        }

                                        if !is_live_msg {
                                            ui.add_space(4.0);
                                            ui.horizontal(|ui| {
                                                if icon_button(
                                                    ui,
                                                    UiIcon::Refresh,
                                                    palette.muted,
                                                    palette.list_hover,
                                                    "Retry response",
                                                )
                                                .clicked()
                                                    && idx > 0
                                                    && self.messages[idx - 1].role == "user"
                                                {
                                                    retry_idx = Some(idx);
                                                }
                                                if icon_button(
                                                    ui,
                                                    UiIcon::Copy,
                                                    palette.muted,
                                                    palette.list_hover,
                                                    "Copy response",
                                                )
                                                .clicked()
                                                {
                                                    events.push(ChatEvent::CopyText(
                                                        msg.content.clone(),
                                                    ));
                                                }
                                                if icon_button(
                                                    ui,
                                                    UiIcon::GitBranch,
                                                    palette.muted,
                                                    palette.list_hover,
                                                    "Fork Chat from Here",
                                                )
                                                .clicked()
                                                {
                                                    fork_idx = Some(idx);
                                                }
                                                let up_active = msg.feedback == Some(MessageFeedback::Up);
                                                let down_active =
                                                    msg.feedback == Some(MessageFeedback::Down);
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("+1").size(10.0).color(
                                                                if up_active {
                                                                    semantic_ok(palette)
                                                                } else {
                                                                    palette.muted
                                                                },
                                                            ),
                                                        )
                                                        .fill(if up_active {
                                                            palette.list_active
                                                        } else {
                                                            Color32::TRANSPARENT
                                                        })
                                                        .stroke(Stroke::NONE)
                                                        .min_size(Vec2::new(20.0, 18.0)),
                                                    )
                                                    .on_hover_text("Thumbs Up")
                                                    .clicked()
                                                {
                                                    feedback_toggle =
                                                        Some((idx, MessageFeedback::Up));
                                                }
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("-1").size(10.0).color(
                                                                if down_active {
                                                                    semantic_err(palette)
                                                                } else {
                                                                    palette.muted
                                                                },
                                                            ),
                                                        )
                                                        .fill(if down_active {
                                                            palette.list_active
                                                        } else {
                                                            Color32::TRANSPARENT
                                                        })
                                                        .stroke(Stroke::NONE)
                                                        .min_size(Vec2::new(20.0, 18.0)),
                                                    )
                                                    .on_hover_text("Thumbs Down")
                                                    .clicked()
                                                {
                                                    feedback_toggle =
                                                        Some((idx, MessageFeedback::Down));
                                                }
                                                if msg.mode_tag == "Plan"
                                                    && !msg.content.trim().is_empty()
                                                {
                                                    ui.add_space(4.0);
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new(
                                                                    "Open Plan in Editor",
                                                                )
                                                                .size(11.0)
                                                                .color(palette.accent_bright),
                                                            )
                                                            .fill(palette.elevated)
                                                            .stroke(Stroke::new(
                                                                1.0_f32,
                                                                palette.accent,
                                                            )),
                                                        )
                                                        .clicked()
                                                    {
                                                        self.extra_actions.push(
                                                            ChatExtraAction::OpenPlanDocument {
                                                                title: format!(
                                                                    "Plan: {}",
                                                                    self.thread_title
                                                                ),
                                                                markdown: msg.content.clone(),
                                                            },
                                                        );
                                                    }
                                                }
                                            });
                                            if !msg.handoffs.is_empty() {
                                                ui.add_space(4.0);
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                                                    for handoff in &msg.handoffs {
                                                        let h_lbl = format!("-> {handoff}");
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new(h_lbl)
                                                                        .size(10.5)
                                                                        .color(palette.accent_bright),
                                                                )
                                                                .fill(palette.elevated)
                                                                .stroke(Stroke::new(
                                                                    1.0_f32,
                                                                    palette.accent,
                                                                ))
                                                                .rounding(Rounding::same(10.0)),
                                                            )
                                                            .on_hover_text(format!("Handoff to /{handoff}"))
                                                            .clicked()
                                                        {
                                                            handoff_cmd = Some(format!("/{handoff}"));
                                                        }
                                                    }
                                                });
                                            }
                                        }
                                    });

                                if !is_live_msg {
                                    if let Some(tc) = self
                                        .turn_checkpoints
                                        .iter()
                                        .find(|t| t.assistant_msg_idx == idx)
                                    {
                                        let fc = tc.files.len();
                                        egui::Frame::none()
                                            .inner_margin(egui::Margin::symmetric(14.0, 2.0))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    let lbl = if fc == 1 {
                                                        "Restore checkpoint (1 file)".to_string()
                                                    } else {
                                                        format!("Restore checkpoint ({fc} files)")
                                                    };
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new(lbl)
                                                                    .size(10.0)
                                                                    .color(palette.muted),
                                                            )
                                                            .fill(Color32::TRANSPARENT)
                                                            .stroke(Stroke::new(
                                                                1.0_f32,
                                                                palette.border,
                                                            ))
                                                            .rounding(Rounding::same(10.0)),
                                                        )
                                                        .on_hover_text(
                                                            "Restore workspace files modified during this turn",
                                                        )
                                                        .clicked()
                                                    {
                                                        restore_turn_idx = Some(idx);
                                                    }
                                                });
                                            });
                                    }
                                }
                            }
                            ui.add_space(4.0);
                        }
                        if let Some((e_idx, e_txt)) = edit_start {
                            self.editing_user_msg_idx = Some(e_idx);
                            self.editing_user_msg_text = e_txt;
                        } else if edit_cancel {
                            self.editing_user_msg_idx = None;
                            self.editing_user_msg_text.clear();
                        }

                        ui.add_space(8.0);
                        if jump_to_bottom {
                            let bottom_rect = egui::Rect::from_min_size(
                                ui.cursor().min,
                                Vec2::new(1.0, 1.0),
                            );
                            ui.scroll_to_rect(bottom_rect, Some(egui::Align::BOTTOM));
                            self.scroll_to_bottom_requested = false;
                        }
                    });
                self.feed_at_bottom = is_scroll_at_bottom(
                    scroll_out.state.offset.y,
                    scroll_out.content_size.y,
                    scroll_out.inner_rect.height(),
                );
                if !self.feed_at_bottom && !self.messages.is_empty() {
                    let pill_w = 128.0_f32;
                    let pill_h = 26.0_f32;
                    let pill_pos = Pos2::new(
                        (scroll_out.inner_rect.right() - pill_w - 14.0)
                            .max(scroll_out.inner_rect.left() + 8.0),
                        (scroll_out.inner_rect.bottom() - pill_h - 10.0)
                            .max(scroll_out.inner_rect.top() + 8.0),
                    );
                    egui::Area::new(ui.id().with("chat_scroll_to_bottom_pill"))
                        .fixed_pos(pill_pos)
                        .order(egui::Order::Foreground)
                        .show(ui.ctx(), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Scroll to Bottom")
                                            .size(11.0)
                                            .color(palette.accent_bright)
                                            .strong(),
                                    )
                                    .fill(palette.elevated)
                                    .stroke(Stroke::new(1.0_f32, palette.border))
                                    .rounding(Rounding::same(13.0))
                                    .min_size(Vec2::new(pill_w, pill_h)),
                                )
                                .clicked()
                            {
                                self.scroll_to_bottom_requested = true;
                                self.feed_at_bottom = true;
                            }
                        });
                }
            });

        if keep_all {
            let _ = self.keep_all_checkpoints();
        } else if let Some(path) = keep_path {
            let _ = self.keep_file_checkpoint(&path);
        } else if restore_all {
            let _ = self.restore_all_checkpoints();
        } else if let Some(path) = restore_path {
            if let Err(err) = self.restore_file_checkpoint(&path) {
                self.inline_notice = Some(format!("Restore failed: {err}"));
            }
        } else if let Some(t_idx) = restore_turn_idx {
            let _ = self.restore_turn_checkpoint(t_idx);
        }
        if let Some(h_idx) = restore_session_idx {
            let _ = self.restore_session(h_idx);
        }
        if let Some((u_idx, new_text)) = edit_resend {
            if self.stream_rx.is_none() && u_idx < self.messages.len() {
                self.editing_user_msg_idx = None;
                self.editing_user_msg_text.clear();
                self.messages.truncate(u_idx);
                self.turn_checkpoints
                    .retain(|tc| tc.assistant_msg_idx < u_idx);
                self.handle_user_submission(&ctx, &rctx, new_text);
            }
        }
        if let Some(sp) = starter_prompt {
            if self.stream_rx.is_none() {
                self.handle_user_submission(&ctx, &rctx, sp);
            }
        }
        if let Some(text) = dispatch_text {
            if self.stream_rx.is_none() {
                self.handle_user_submission(&ctx, &rctx, text);
            }
        }
        if let Some(idx) = retry_idx {
            if self.stream_rx.is_none() && self.prepare_retry_truncation(idx).is_some() {
                self.dispatch_existing_conversation(&ctx, &rctx);
            }
        }
        if let Some(idx) = fork_idx {
            if self.stream_rx.is_none() {
                self.fork_chat_from(idx);
            }
        }
        if let Some((idx, fb)) = feedback_toggle {
            if let Some(m) = self.messages.get_mut(idx) {
                m.feedback = if m.feedback == Some(fb) {
                    None
                } else {
                    Some(fb)
                };
            }
            self.persist_current_session();
        }
        if let Some(cmd) = handoff_cmd {
            if self.stream_rx.is_none() {
                self.handle_user_submission(&ctx, &rctx, cmd);
            }
        }

        events
    }

    fn render_history_view(&mut self, ui: &mut egui::Ui, palette: &ThemePalette) {
        egui::Frame::none()
            .inner_margin(egui::Margin::symmetric(10.0, 8.0))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.history_search)
                        .hint_text("Search chat sessions...")
                        .desired_width(f32::INFINITY),
                );
            });
        let q = self.history_search.trim().to_ascii_lowercase();
        let now_ms = now_epoch_ms();
        let mut restore_idx = None;
        let mut delete_idx = None;
        let mut rename_start: Option<(String, String)> = None;
        let mut rename_commit: Option<(usize, String)> = None;
        let mut rename_cancel = false;

        ScrollArea::vertical()
            .id_salt("chat_history_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                let matching: Vec<(usize, String, String, u64, usize, String)> = self
                    .history_sessions
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(_, s)| {
                        q.is_empty()
                            || s.title.to_ascii_lowercase().contains(&q)
                            || s.messages
                                .iter()
                                .any(|m| m.content.to_ascii_lowercase().contains(&q))
                    })
                    .map(|(i, s)| {
                        let preview = s
                            .messages
                            .first()
                            .map(|m| m.content.chars().take(48).collect::<String>())
                            .unwrap_or_default();
                        (
                            i,
                            s.id.clone(),
                            s.title.clone(),
                            s.updated_at_ms,
                            s.messages.len(),
                            preview,
                        )
                    })
                    .collect();

                if matching.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new(if self.history_sessions.is_empty() {
                                "No saved sessions yet. Start a chat and click + to start a new session."
                            } else {
                                "No sessions match your search."
                            })
                            .size(12.0)
                            .color(palette.muted),
                        );
                    });
                } else {
                    for (i, sess_id, title, updated_at_ms, msg_len, preview) in matching {
                        let is_renaming =
                            self.renaming_history_id.as_deref() == Some(sess_id.as_str());
                        egui::Frame::none()
                            .fill(palette.elevated)
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_renaming {
                                    palette.accent
                                } else {
                                    palette.border
                                },
                            ))
                            .rounding(Rounding::same(5.0))
                            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                            .outer_margin(egui::Margin::symmetric(10.0, 3.0))
                            .show(ui, |ui| {
                                if is_renaming {
                                    ui.horizontal(|ui| {
                                        let te = ui.add(
                                            egui::TextEdit::singleline(
                                                &mut self.renaming_history_title,
                                            )
                                            .desired_width((ui.available_width() - 96.0).max(80.0)),
                                        );
                                        let enter = te.lost_focus()
                                            && ui.input(|inp| inp.key_pressed(Key::Enter));
                                        if enter || ui.small_button("Save").clicked() {
                                            rename_commit =
                                                Some((i, self.renaming_history_title.clone()));
                                        }
                                        if ui.small_button("Cancel").clicked() {
                                            rename_cancel = true;
                                        }
                                    });
                                } else {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .selectable_label(
                                                        false,
                                                        RichText::new(&title)
                                                            .size(11.5)
                                                            .color(if palette.dark {
                                                                Color32::WHITE
                                                            } else {
                                                                palette.text
                                                            })
                                                            .strong(),
                                                    )
                                                    .clicked()
                                                {
                                                    restore_idx = Some(i);
                                                }
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} | {} msgs",
                                                        format_relative_time(updated_at_ms, now_ms),
                                                        msg_len
                                                    ))
                                                    .size(9.5)
                                                    .color(palette.muted),
                                                );
                                            });
                                            if !preview.is_empty() {
                                                ui.label(
                                                    RichText::new(preview)
                                                        .size(10.5)
                                                        .color(palette.muted),
                                                );
                                            }
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if icon_button(
                                                    ui,
                                                    UiIcon::Close,
                                                    palette.muted,
                                                    palette.list_hover,
                                                    "Delete session",
                                                )
                                                .clicked()
                                                {
                                                    delete_idx = Some(i);
                                                }
                                                if icon_button(
                                                    ui,
                                                    UiIcon::Replace,
                                                    palette.muted,
                                                    palette.list_hover,
                                                    "Rename session",
                                                )
                                                .clicked()
                                                {
                                                    rename_start = Some((sess_id, title));
                                                }
                                            },
                                        );
                                    });
                                }
                            });
                    }
                }
            });

        if let Some((sid, cur_title)) = rename_start {
            self.renaming_history_id = Some(sid);
            self.renaming_history_title = cur_title;
        } else if let Some((idx, new_title)) = rename_commit {
            let _ = self.rename_history_session(idx, new_title);
            self.renaming_history_id = None;
            self.renaming_history_title.clear();
        } else if rename_cancel {
            self.renaming_history_id = None;
            self.renaming_history_title.clear();
        }

        if let Some(i) = delete_idx {
            let _ = self.delete_history_session(i);
        } else if let Some(i) = restore_idx {
            let _ = self.restore_session(i);
        }
    }

    fn render_edited_files_bar(
        &mut self,
        ui: &mut egui::Ui,
        palette: &ThemePalette,
        restore_path: &mut Option<PathBuf>,
        keep_path: &mut Option<PathBuf>,
        keep_all: &mut bool,
        restore_all: &mut bool,
    ) {
        let count = self.edited_files.len();
        let total_add: usize = self.edited_files.iter().map(|e| e.added_lines).sum();
        let total_rem: usize = self.edited_files.iter().map(|e| e.removed_lines).sum();
        let title = if count == 1 {
            "1 file changed".to_string()
        } else {
            format!("{count} files changed")
        };
        egui::Frame::none()
            .fill(palette.elevated)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(6.0))
            .inner_margin(egui::Margin::symmetric(8.0, 5.0))
            .outer_margin(egui::Margin::symmetric(10.0, 3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let chev = if self.edited_files_expanded {
                        UiIcon::ChevronDown
                    } else {
                        UiIcon::ChevronRight
                    };
                    if icon_button(
                        ui,
                        chev,
                        palette.muted,
                        palette.list_hover,
                        "Toggle changed files list",
                    )
                    .clicked()
                    {
                        self.edited_files_expanded = !self.edited_files_expanded;
                    }
                    let hdr_resp = ui.selectable_label(
                        false,
                        RichText::new(title)
                            .size(11.0)
                            .color(if palette.dark {
                                Color32::WHITE
                            } else {
                                palette.text
                            })
                            .strong(),
                    );
                    if hdr_resp.clicked() {
                        self.edited_files_expanded = !self.edited_files_expanded;
                    }
                    ui.label(
                        RichText::new(format!("+{total_add}"))
                            .size(10.5)
                            .monospace()
                            .color(semantic_ok(palette)),
                    );
                    ui.label(
                        RichText::new(format!("-{total_rem}"))
                            .size(10.5)
                            .monospace()
                            .color(semantic_err(palette)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Keep All")
                                        .size(10.5)
                                        .color(Color32::WHITE)
                                        .strong(),
                                )
                                .fill(palette.button)
                                .rounding(Rounding::same(4.0)),
                            )
                            .on_hover_text("Accept all AI edits and clear working set")
                            .clicked()
                        {
                            *keep_all = true;
                        }
                        if self.confirm_undo_all {
                            if ui
                                .small_button(RichText::new("Cancel").size(10.0).color(palette.muted))
                                .clicked()
                            {
                                self.confirm_undo_all = false;
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Confirm Undo")
                                            .size(10.0)
                                            .color(Color32::WHITE),
                                    )
                                    .fill(semantic_err(palette))
                                    .rounding(Rounding::same(4.0)),
                                )
                                .clicked()
                            {
                                *restore_all = true;
                            }
                        } else if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Undo All")
                                        .size(10.5)
                                        .color(semantic_warn(palette)),
                                )
                                .fill(palette.panel)
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .rounding(Rounding::same(4.0)),
                            )
                            .on_hover_text("Revert all AI file edits in this session")
                            .clicked()
                        {
                            if count > 1 {
                                self.confirm_undo_all = true;
                            } else {
                                *restore_all = true;
                            }
                        }
                    });
                });

                if self.edited_files_expanded {
                    ui.add_space(3.0);
                    for entry in &self.edited_files {
                        let (status_badge, status_col) = if !entry.existed_before {
                            ("A", semantic_ok(palette))
                        } else if entry.current_content.is_none() {
                            ("D", semantic_err(palette))
                        } else {
                            ("M", semantic_warn(palette))
                        };
                        ui.horizontal(|ui| {
                            egui::Frame::none()
                                .fill(Color32::from_rgba_unmultiplied(
                                    status_col.r(),
                                    status_col.g(),
                                    status_col.b(),
                                    32,
                                ))
                                .rounding(Rounding::same(3.0))
                                .inner_margin(egui::Margin::symmetric(4.0, 0.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(status_badge)
                                            .size(9.5)
                                            .monospace()
                                            .strong()
                                            .color(status_col),
                                    );
                                });
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(&entry.rel_path)
                                        .size(10.5)
                                        .monospace()
                                        .color(palette.text),
                                )
                                .on_hover_text("Open file in editor")
                                .clicked()
                            {
                                self.extra_actions
                                    .push(ChatExtraAction::OpenFile(entry.abs_path.clone()));
                            }
                            ui.label(
                                RichText::new(format!("+{}", entry.added_lines))
                                    .size(10.0)
                                    .monospace()
                                    .color(semantic_ok(palette)),
                            );
                            ui.label(
                                RichText::new(format!("-{}", entry.removed_lines))
                                    .size(10.0)
                                    .monospace()
                                    .color(semantic_err(palette)),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(
                                            RichText::new("Undo")
                                                .size(10.0)
                                                .color(semantic_warn(palette)),
                                        )
                                        .on_hover_text("Revert AI edits to this file")
                                        .clicked()
                                    {
                                        *restore_path = Some(entry.abs_path.clone());
                                    }
                                    if ui
                                        .small_button(
                                            RichText::new("Keep")
                                                .size(10.0)
                                                .color(semantic_ok(palette)),
                                        )
                                        .on_hover_text("Accept edits to this file")
                                        .clicked()
                                    {
                                        *keep_path = Some(entry.abs_path.clone());
                                    }
                                    if ui
                                        .small_button(
                                            RichText::new("Diff")
                                                .size(10.0)
                                                .color(palette.accent_bright),
                                        )
                                        .on_hover_text("View diff against pre-edit checkpoint")
                                        .clicked()
                                    {
                                        let current = std::fs::read_to_string(&entry.abs_path)
                                            .ok()
                                            .or_else(|| entry.current_content.clone());
                                        let diff_body = build_unified_diff(
                                            &entry.rel_path,
                                            entry.original_content.as_deref(),
                                            current.as_deref(),
                                        );
                                        self.extra_actions.push(ChatExtraAction::OpenDiff {
                                            title: entry.rel_path.clone(),
                                            diff_body,
                                        });
                                    }
                                },
                            );
                        });
                    }
                }
            });
    }

    fn render_todo_card(&mut self, ui: &mut egui::Ui, palette: &ThemePalette) {
        let total = self.todo_items.len();
        let done = self
            .todo_items
            .iter()
            .filter(|i| i.status == TodoStatus::Completed)
            .count();
        let mut clear_all = false;
        let mut cycle_idx: Option<usize> = None;
        egui::Frame::none()
            .fill(palette.elevated)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(6.0))
            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
            .outer_margin(egui::Margin::symmetric(10.0, 3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let chev = if self.todo_expanded {
                        UiIcon::ChevronDown
                    } else {
                        UiIcon::ChevronRight
                    };
                    if icon_button(
                        ui,
                        chev,
                        palette.muted,
                        palette.list_hover,
                        "Toggle task plan",
                    )
                    .clicked()
                    {
                        self.todo_expanded = !self.todo_expanded;
                    }
                    ui.label(
                        RichText::new(format!("Task Plan ({done}/{total})"))
                            .size(11.5)
                            .color(if palette.dark {
                                Color32::WHITE
                            } else {
                                palette.text
                            })
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Clear").size(10.0).color(palette.muted),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Clear task plan")
                            .clicked()
                        {
                            clear_all = true;
                        }
                    });
                });
                let ratio = (done as f32 / total.max(1) as f32).clamp(0.0, 1.0);
                let (bar_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 3.0), Sense::hover());
                let painter = ui.painter_at(bar_rect);
                painter.rect_filled(bar_rect, Rounding::same(1.5), palette.border);
                if ratio > 0.0 {
                    let fill_rect = egui::Rect::from_min_size(
                        bar_rect.min,
                        Vec2::new(bar_rect.width() * ratio, bar_rect.height()),
                    );
                    painter.rect_filled(fill_rect, Rounding::same(1.5), semantic_ok(palette));
                }
                if self.todo_expanded {
                    ui.add_space(4.0);
                    for (idx, item) in self.todo_items.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let (icon, col) = match item.status {
                                TodoStatus::Completed => (UiIcon::PassFilled, semantic_ok(palette)),
                                TodoStatus::InProgress => (UiIcon::Sync, palette.accent_bright),
                                TodoStatus::Cancelled => (UiIcon::ErrorCircle, palette.muted),
                                TodoStatus::NotStarted => (UiIcon::InfoCircle, palette.muted),
                            };
                            if icon_button(
                                ui,
                                icon,
                                col,
                                palette.list_hover,
                                "Click to cycle task status",
                            )
                            .clicked()
                            {
                                cycle_idx = Some(idx);
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&item.step)
                                        .size(11.5)
                                        .color(if item.status == TodoStatus::Completed {
                                            palette.muted
                                        } else {
                                            palette.text
                                        }),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        });
                    }
                }
            });
        if clear_all {
            self.todo_items.clear();
        } else if let Some(idx) = cycle_idx {
            if let Some(item) = self.todo_items.get_mut(idx) {
                item.status = cycle_todo_status(item.status);
            }
        }
    }

    fn render_composer_popups(
        &mut self,
        ui: &mut egui::Ui,
        rctx: &ChatRenderCtx<'_>,
        events: &mut Vec<ChatEvent>,
        dispatch_text: &mut Option<String>,
    ) {
        let palette = rctx.palette;
        let trimmed_start = self.prompt.trim_start();
        if trimmed_start.starts_with('/')
            && !trimmed_start.contains('\n')
            && !trimmed_start.contains(' ')
        {
            let q = trimmed_start.to_ascii_lowercase();
            let mut commands: Vec<(String, String)> = BUILTIN_SLASH_COMMANDS
                .iter()
                .map(|(c, d)| ((*c).to_string(), (*d).to_string()))
                .collect();
            for wp in &self.cached_prompts {
                if !commands.iter().any(|(c, _)| c == &wp.command) {
                    commands.push((wp.command.clone(), wp.description.clone()));
                }
            }
            for (name, desc) in &self.acp_commands {
                let cmd = format!("/{name}");
                if !commands.iter().any(|(c, _)| c == &cmd) {
                    commands.push((cmd, desc.clone()));
                }
            }
            let matched: Vec<(String, String)> = commands
                .into_iter()
                .filter(|(cmd, _)| cmd.to_ascii_lowercase().starts_with(&q))
                .collect();
            if !matched.is_empty() {
                if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                    self.popup_selected_idx = (self.popup_selected_idx + 1) % matched.len();
                } else if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                    self.popup_selected_idx =
                        (self.popup_selected_idx + matched.len() - 1) % matched.len();
                }
                let sel_idx = self.popup_selected_idx.min(matched.len() - 1);
                self.popup_selected_idx = sel_idx;
                let enter_pick = ui.input(|i| {
                    (i.key_pressed(Key::Enter) && !i.modifiers.shift) || i.key_pressed(Key::Tab)
                });
                let mut picked_cmd: Option<String> = None;
                egui::Frame::none()
                    .fill(palette.elevated)
                    .stroke(Stroke::new(1.0_f32, palette.accent))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(6.0))
                    .outer_margin(egui::Margin::symmetric(10.0, 2.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("SLASH COMMANDS (Up/Down, Enter)")
                                .size(9.5)
                                .color(palette.muted)
                                .strong(),
                        );
                        ui.add_space(2.0);
                        for (c_idx, (cmd, desc)) in matched.iter().enumerate() {
                            let row = ui.horizontal(|ui| {
                                let btn = ui.selectable_label(
                                    c_idx == sel_idx,
                                    RichText::new(cmd)
                                        .size(11.5)
                                        .monospace()
                                        .color(palette.accent_bright),
                                );
                                ui.label(RichText::new(desc).size(11.0).color(palette.muted));
                                btn.clicked()
                            });
                            if row.inner || (enter_pick && c_idx == sel_idx) {
                                picked_cmd = Some(cmd.clone());
                            }
                        }
                    });
                if let Some(cmd) = picked_cmd {
                    self.popup_selected_idx = 0;
                    match cmd.as_str() {
                        "/compact" => {
                            self.prompt.clear();
                            let _ = self.compact_conversation();
                        }
                        "/clear" | "/new" => {
                            self.prompt.clear();
                            self.new_thread();
                        }
                        "/plan" => {
                            self.mode = ChatMode::Plan;
                            self.prompt = "/plan ".to_string();
                        }
                        other => {
                            self.prompt = format!("{other} ");
                        }
                    }
                }
            }
            return;
        }

        if let Some((start_idx, q_low)) = active_at_mention(&self.prompt)
            .map(|(s, q)| (s, q.to_ascii_lowercase()))
        {
            self.ensure_workspace_files_cache(rctx.workspace_root);
            let file_query = q_low.strip_prefix("file:").unwrap_or(&q_low);
            let mut picked_chip: Option<ContextChip> = None;
            let mut pick_file_dialog = false;
            let mut picked_ws_file: Option<PathBuf> = None;

            let mentions = [
                ("@file", "Pick a workspace file to attach", None),
                ("@selection", "Current editor selection", Some(ContextChip::Selection)),
                ("@problems", "Workspace diagnostics and compiler errors", Some(ContextChip::Problems)),
                ("@git", "Current Git branch, status, and diff", Some(ContextChip::Git)),
                ("@terminal", "Recent terminal and command output", Some(ContextChip::Terminal)),
                ("@workspace", "Workspace directory structure overview", Some(ContextChip::Workspace)),
            ];

            let matched_builtins: Vec<(&str, &str, Option<ContextChip>)> = mentions
                .into_iter()
                .filter(|(tag, _, _)| q_low.is_empty() || tag[1..].starts_with(&q_low))
                .collect();

            let matched_files: Vec<PathBuf> = if !file_query.is_empty() || q_low.starts_with("file:")
            {
                self.cached_files
                    .iter()
                    .filter(|p| {
                        let rel = p
                            .strip_prefix(rctx.workspace_root)
                            .unwrap_or(p)
                            .to_string_lossy()
                            .to_ascii_lowercase();
                        file_query.is_empty() || rel.contains(file_query)
                    })
                    .take(6)
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };

            let total_items = matched_builtins.len() + matched_files.len();
            if total_items > 0 {
                if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                    self.popup_selected_idx = (self.popup_selected_idx + 1) % total_items;
                } else if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                    self.popup_selected_idx =
                        (self.popup_selected_idx + total_items - 1) % total_items;
                }
                let sel_idx = self.popup_selected_idx.min(total_items - 1);
                self.popup_selected_idx = sel_idx;
                let enter_pick = ui.input(|i| {
                    (i.key_pressed(Key::Enter) && !i.modifiers.shift) || i.key_pressed(Key::Tab)
                });

                egui::Frame::none()
                    .fill(palette.elevated)
                    .stroke(Stroke::new(1.0_f32, palette.accent))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(6.0))
                    .outer_margin(egui::Margin::symmetric(10.0, 2.0))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("ATTACH CONTEXT (Up/Down, Enter)")
                                .size(9.5)
                                .color(palette.muted)
                                .strong(),
                        );
                        ui.add_space(2.0);
                        for (m_idx, (tag, desc, chip_opt)) in matched_builtins.iter().enumerate() {
                            let is_sel = m_idx == sel_idx;
                            let clicked = ui
                                .horizontal(|ui| {
                                    let b = ui.selectable_label(
                                        is_sel,
                                        RichText::new(*tag)
                                            .size(11.5)
                                            .monospace()
                                            .color(palette.accent_bright),
                                    );
                                    ui.label(RichText::new(*desc).size(11.0).color(palette.muted));
                                    b.clicked()
                                })
                                .inner;
                            if clicked || (enter_pick && is_sel) {
                                if let Some(c) = *chip_opt {
                                    picked_chip = Some(c);
                                } else {
                                    pick_file_dialog = true;
                                }
                            }
                        }
                        if !matched_files.is_empty() {
                            ui.separator();
                            let base_idx = matched_builtins.len();
                            for (f_idx, f) in matched_files.into_iter().enumerate() {
                                let is_sel = base_idx + f_idx == sel_idx;
                                let rel = f
                                    .strip_prefix(rctx.workspace_root)
                                    .unwrap_or(&f)
                                    .to_string_lossy()
                                    .into_owned();
                                if ui
                                    .selectable_label(
                                        is_sel,
                                        RichText::new(format!("@file:{rel}"))
                                            .size(11.0)
                                            .monospace()
                                            .color(palette.text),
                                    )
                                    .clicked()
                                    || (enter_pick && is_sel)
                                {
                                    picked_ws_file = Some(f);
                                }
                            }
                        }
                    });
            }

            if let Some(c) = picked_chip {
                self.popup_selected_idx = 0;
                self.prompt.truncate(start_idx);
                self.toggle_context_chip(c);
            } else if pick_file_dialog {
                self.popup_selected_idx = 0;
                self.prompt.truncate(start_idx);
                events.push(ChatEvent::PickContextFile);
            } else if let Some(f) = picked_ws_file {
                self.popup_selected_idx = 0;
                self.prompt.truncate(start_idx);
                if !self.attached_files.contains(&f) {
                    self.attached_files.push(f);
                }
            }
        }
        let _ = dispatch_text;
    }

    fn render_agent_picker(
        &mut self,
        ui: &mut egui::Ui,
        rctx: &ChatRenderCtx<'_>,
        events: &mut Vec<ChatEvent>,
    ) {
        let palette = rctx.palette;
        let popup_id = ui.make_persistent_id("chat_agent_picker_popup");
        let agent_label = self.selected_agent_label();
        let active_model_label = self
            .acp_current_model
            .as_deref()
            .or_else(|| self.acp_current_models.get(&self.selected_agent_id).map(|s| s.as_str()))
            .and_then(|cid| {
                self.acp_models
                    .iter()
                    .chain(
                        self.acp_models_cache
                            .get(&self.selected_agent_id)
                            .into_iter()
                            .flatten(),
                    )
                    .find(|m| m.id == cid)
                    .map(|m| m.name.as_str())
                    .or(if cid.is_empty() { None } else { Some(cid) })
            });
        let display_lbl = active_model_label.unwrap_or(&agent_label);
        let short_lbl: String = if display_lbl.chars().count() > 22 {
            format!("{}…", display_lbl.chars().take(21).collect::<String>())
        } else {
            display_lbl.to_string()
        };
        let icon_tex = self
            .selected_agent()
            .and_then(|a| rctx.logos.and_then(|l| l.provider_icon(&a.def.icon_id)));
        let pill_resp = egui::Frame::none()
            .fill(palette.panel)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(6.0))
            .inner_margin(egui::Margin::symmetric(7.0, 3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    if let Some(tex) = icon_tex {
                        ui.add(egui::Image::new(&tex).fit_to_exact_size(Vec2::splat(13.0)));
                    } else {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                        paint_ui_icon(
                            &ui.painter_at(rect),
                            rect.center(),
                            UiIcon::Sparkle,
                            palette.accent_bright,
                            0.8,
                        );
                    }
                    let btn = ui.add(
                        egui::Label::new(RichText::new(short_lbl).size(11.0).color(palette.text))
                            .sense(Sense::click()),
                    );
                    let (cr, cr_resp) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::click());
                    paint_ui_icon(
                        &ui.painter_at(cr),
                        cr.center(),
                        UiIcon::ChevronDown,
                        palette.muted,
                        0.68,
                    );
                    btn.union(cr_resp)
                })
                .inner
            })
            .inner
            .on_hover_text(format!(
                "{agent_label}{} (click to switch model)",
                active_model_label
                    .map(|m| format!(" \u{00b7} {m}"))
                    .unwrap_or_default()
            ));

        if pill_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if pill_resp.clicked() {
            if self.detected_agents.is_empty() {
                self.refresh_detected_agents();
            }
            if self.selected_agent().is_some() {
                let _ = self.ensure_acp_session(rctx.workspace_root);
            }
            let _ = self.start_acp_model_preload(rctx.workspace_root);
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }

        // Avoid cloning any model/agent collections when the popup is closed.
        if !ui.memory(|m| m.is_popup_open(popup_id)) {
            return;
        }

        let screen_w = ui.ctx().screen_rect().width();
        let pop_w = (screen_w - 28.0).clamp(430.0, 520.0);
        let rail_w = 40.0_f32;
        let right_w = 168.0_f32;
        let mid_w = (pop_w - rail_w - right_w - 2.0).max(210.0);
        let body_h = 316.0_f32;
        let header_h = 32.0_f32;
        let divider_col = if palette.dark {
            Color32::from_rgb(38, 38, 43)
        } else {
            palette.border
        };
        let row_hover_fill = if palette.dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 13)
        } else {
            palette.list_hover
        };
        let row_active_fill = if palette.dark {
            Color32::from_rgb(33, 33, 38)
        } else {
            palette.list_active
        };
        let row_active_stroke = if palette.dark {
            Color32::from_rgb(52, 52, 60)
        } else {
            palette.border
        };
        let kbd_fill = if palette.dark {
            Color32::from_rgb(26, 26, 30)
        } else {
            palette.elevated
        };
        let kbd_stroke = if palette.dark {
            Color32::from_rgb(46, 46, 54)
        } else {
            palette.border
        };
        let rail_indicator_col = Color32::from_rgb(59, 130, 246);
        let star_gold = Color32::from_rgb(245, 158, 11);

        let current_id = self.selected_agent_id.clone();
        let agents_snapshot = self.detected_agents.clone();
        let session_agent_id = self.acp_agent_id.clone();
        let source_models: Vec<AcpModelOption> =
            if session_agent_id == current_id && !self.acp_models.is_empty() {
                self.acp_models.clone()
            } else {
                self.acp_models_cache
                    .get(&current_id)
                    .cloned()
                    .unwrap_or_default()
            };
        let source_current: String = if session_agent_id == current_id {
            self.acp_current_model.clone().unwrap_or_default()
        } else {
            self.acp_current_models
                .get(&current_id)
                .cloned()
                .unwrap_or_default()
        };
        let is_loading_models = source_models.is_empty()
            && (session_agent_id == current_id
                || self.acp_preload_requested.contains(&current_id));
        if is_loading_models {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
        let pinned_models_snapshot = self.pinned_models.clone();
        let favorite_models_snapshot = self.favorite_models.clone();
        let pinned_providers_snapshot = self.pinned_providers.clone();
        let collapsed_groups_snapshot = self.collapsed_groups.clone();
        let effort_source: Vec<(String, String)> = if session_agent_id == current_id {
            self.acp_effort_options.clone()
        } else {
            self.acp_effort_options_cache
                .get(&current_id)
                .cloned()
                .unwrap_or_default()
        };
        let effort_current_source: Option<String> = if session_agent_id == current_id {
            self.acp_effort_value.clone()
        } else {
            self.acp_effort_current_cache.get(&current_id).cloned()
        };
        let effort_default_snapshot = self
            .acp_effort_defaults
            .get(&current_id)
            .cloned()
            .unwrap_or_default();
        let effort_title = if self.acp_effort_option_id.as_deref() == Some("thought_level")
            || current_id == "antigravity"
        {
            "Thinking Level"
        } else {
            "Reasoning"
        };
        let favorites_only_snapshot = self.models_favorites_only;
        let current_model_name_snapshot = source_models
            .iter()
            .find(|m| m.id == source_current)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| source_current.clone());
        let permission_label_snapshot: String = if self.mode.is_read_only() {
            "Read-only".to_string()
        } else {
            match self.permission_mode {
                PermissionMode::Default => "Default permissions".to_string(),
                PermissionMode::AutoApproveEdits => "Auto-approve edits".to_string(),
                PermissionMode::FullAuto => "Full access".to_string(),
            }
        };
        let selected_agent_icon = agents_snapshot
            .iter()
            .find(|a| a.def.id == current_id)
            .and_then(|a| rctx.logos.and_then(|l| l.provider_icon(&a.def.icon_id)));

        let mut chosen: Option<String> = None;
        let mut picked_pair: Option<(String, String)> = None;
        let mut group_toggle: Option<String> = None;
        let mut pin_toggle: Option<String> = None;
        let mut fav_toggle: Option<String> = None;
        let mut provider_pin_toggle: Option<String> = None;
        let mut effort_pick: Option<(String, String)> = None;
        let mut fav_only_toggle = false;
        let mut add_clicked = false;
        let mut perm_cycle = false;

        egui::popup_above_or_below_widget(
            ui,
            popup_id,
            &pill_resp,
            egui::AboveOrBelow::Above,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_width(pop_w);
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                // Top 3-column body
                ui.allocate_ui_with_layout(
                    Vec2::new(pop_w, body_h),
                    egui::Layout::left_to_right(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;

                        // --- Column 1: Agent rail ---
                        ui.allocate_ui_with_layout(
                            Vec2::new(rail_w, body_h),
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                // Favorites filter star at top (matches header height)
                                let (fav_rect, fav_resp) = ui.allocate_exact_size(
                                    Vec2::new(rail_w, header_h),
                                    Sense::click(),
                                );
                                if fav_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    ui.painter().rect_filled(
                                        fav_rect.shrink(4.0),
                                        Rounding::same(6.0),
                                        row_hover_fill,
                                    );
                                }
                                paint_star_icon(
                                    &ui.painter_at(fav_rect),
                                    fav_rect.center(),
                                    6.5,
                                    if favorites_only_snapshot {
                                        Color32::WHITE
                                    } else {
                                        palette.muted
                                    },
                                    favorites_only_snapshot,
                                );
                                if fav_resp
                                    .on_hover_text("Show favorites only")
                                    .clicked()
                                {
                                    fav_only_toggle = true;
                                }
                                // Hairline under star
                                let (sep_r, _) = ui.allocate_exact_size(
                                    Vec2::new(rail_w - 12.0, 1.0),
                                    Sense::hover(),
                                );
                                ui.painter().line_segment(
                                    [sep_r.left_center(), sep_r.right_center()],
                                    Stroke::new(1.0_f32, divider_col),
                                );
                                ui.add_space(4.0);

                                let mut used_h = header_h + 7.0;
                                for agent in &agents_snapshot {
                                    let selected = agent.def.id == current_id;
                                    let installed = agent.installed();
                                    let tex = rctx
                                        .logos
                                        .and_then(|l| l.provider_icon(&agent.def.icon_id));
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(rail_w, 34.0),
                                        Sense::click(),
                                    );
                                    used_h += 36.0;
                                    let painter = ui.painter_at(rect);
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        painter.rect_filled(
                                            rect.shrink2(Vec2::new(4.0, 2.0)),
                                            Rounding::same(6.0),
                                            row_hover_fill,
                                        );
                                    }
                                    if selected {
                                        let bar = egui::Rect::from_min_max(
                                            Pos2::new(rect.right() - 2.5, rect.top() + 7.0),
                                            Pos2::new(rect.right(), rect.bottom() - 7.0),
                                        );
                                        painter.rect_filled(
                                            bar,
                                            Rounding::same(1.5),
                                            rail_indicator_col,
                                        );
                                    }
                                    match &tex {
                                        Some(tex) => {
                                            let icon_rect = egui::Rect::from_center_size(
                                                rect.center(),
                                                Vec2::splat(18.0),
                                            );
                                            painter.image(
                                                tex.id(),
                                                icon_rect,
                                                egui::Rect::from_min_size(
                                                    Pos2::ZERO,
                                                    Vec2::splat(1.0),
                                                ),
                                                if installed {
                                                    Color32::WHITE
                                                } else {
                                                    Color32::from_rgba_unmultiplied(
                                                        160, 160, 170, 90,
                                                    )
                                                },
                                            );
                                        }
                                        None => {
                                            painter.text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                agent
                                                    .def
                                                    .name
                                                    .chars()
                                                    .next()
                                                    .unwrap_or('?')
                                                    .to_string(),
                                                FontId::proportional(13.0),
                                                if installed {
                                                    palette.text
                                                } else {
                                                    palette.muted
                                                },
                                            );
                                        }
                                    }
                                    if installed && resp.clicked() {
                                        chosen = Some(agent.def.id.clone());
                                    }
                                    resp.on_hover_text(format!(
                                        "{} \u{00b7} {} \u{00b7} {}",
                                        agent.def.name,
                                        agent.def.transport,
                                        if installed {
                                            "installed"
                                        } else {
                                            agent.def.install_hint.as_str()
                                        }
                                    ));
                                }

                                // Push "+" button cleanly to the bottom of the rail
                                let spare = (body_h - used_h - 34.0).max(4.0);
                                ui.add_space(spare);
                                let (plus_r, plus_resp) = ui.allocate_exact_size(
                                    Vec2::new(rail_w, 30.0),
                                    Sense::click(),
                                );
                                if plus_resp.hovered() {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    ui.painter().rect_filled(
                                        plus_r.shrink2(Vec2::new(5.0, 2.0)),
                                        Rounding::same(6.0),
                                        row_hover_fill,
                                    );
                                }
                                paint_ui_icon(
                                    &ui.painter_at(plus_r),
                                    plus_r.center(),
                                    UiIcon::Plus,
                                    palette.muted,
                                    0.85,
                                );
                                if plus_resp
                                    .on_hover_text("Manage / add agents")
                                    .clicked()
                                {
                                    add_clicked = true;
                                }
                            },
                        );

                        // Vertical hairline divider 1
                        let (v1, _) =
                            ui.allocate_exact_size(Vec2::new(1.0, body_h), Sense::hover());
                        ui.painter().line_segment(
                            [v1.center_top(), v1.center_bottom()],
                            Stroke::new(1.0_f32, divider_col),
                        );

                        // --- Column 2: Search + Model list ---
                        ui.allocate_ui_with_layout(
                            Vec2::new(mid_w, body_h),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                // Borderless search bar aligned with header_h
                                ui.allocate_ui_with_layout(
                                    Vec2::new(mid_w, header_h),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add_space(10.0);
                                        let (sr, _) = ui.allocate_exact_size(
                                            Vec2::splat(13.0),
                                            Sense::hover(),
                                        );
                                        paint_ui_icon(
                                            &ui.painter_at(sr),
                                            sr.center(),
                                            UiIcon::Search,
                                            palette.muted,
                                            0.78,
                                        );
                                        ui.add_space(6.0);
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.agent_search)
                                                .hint_text("Search models...")
                                                .frame(false)
                                                .font(FontId::proportional(11.5))
                                                .desired_width((mid_w - 36.0).max(80.0)),
                                        );
                                    },
                                );
                                let (hsep, _) =
                                    ui.allocate_exact_size(Vec2::new(mid_w, 1.0), Sense::hover());
                                ui.painter().line_segment(
                                    [hsep.left_center(), hsep.right_center()],
                                    Stroke::new(1.0_f32, divider_col),
                                );

                                let q = self.agent_search.trim().to_ascii_lowercase();
                                let filtered: Vec<&AcpModelOption> = source_models
                                    .iter()
                                    .filter(|m| {
                                        if favorites_only_snapshot
                                            && !favorite_models_snapshot.contains(&m.id)
                                        {
                                            return false;
                                        }
                                        q.is_empty()
                                            || m.name.to_ascii_lowercase().contains(&q)
                                            || m.id.to_ascii_lowercase().contains(&q)
                                    })
                                    .collect();

                                let mut display_groups: Vec<(
                                    String,
                                    String,
                                    bool,
                                    Vec<&AcpModelOption>,
                                )> = Vec::new();
                                let favs: Vec<&AcpModelOption> = filtered
                                    .iter()
                                    .filter(|m| favorite_models_snapshot.contains(&m.id))
                                    .copied()
                                    .collect();
                                if !favs.is_empty() && !favorites_only_snapshot {
                                    display_groups.push((
                                        "__fav__".to_string(),
                                        "FAVORITES".to_string(),
                                        true,
                                        favs,
                                    ));
                                }
                                let mut prov_order: Vec<String> = Vec::new();
                                let mut prov_map: HashMap<String, Vec<&AcpModelOption>> =
                                    HashMap::new();
                                for m in &filtered {
                                    let label = match m.id.split('/').next() {
                                        Some(prefix) if m.id.contains('/') => {
                                            pretty_model_provider_label(prefix)
                                        }
                                        _ => "Model".to_string(),
                                    };
                                    if !prov_map.contains_key(&label) {
                                        prov_order.push(label.clone());
                                    }
                                    prov_map.entry(label).or_default().push(*m);
                                }
                                prov_order.sort_by(|a, b| {
                                    let ap = pinned_providers_snapshot.contains(a);
                                    let bp = pinned_providers_snapshot.contains(b);
                                    match (ap, bp) {
                                        (true, false) => std::cmp::Ordering::Less,
                                        (false, true) => std::cmp::Ordering::Greater,
                                        _ => match (a.as_str(), b.as_str()) {
                                            ("Model", _) => std::cmp::Ordering::Greater,
                                            (_, "Model") => std::cmp::Ordering::Less,
                                            _ => a.cmp(b),
                                        },
                                    }
                                });
                                for label in prov_order {
                                    let entries = prov_map.remove(&label).unwrap_or_default();
                                    display_groups.push((
                                        format!("provider:{label}"),
                                        label,
                                        false,
                                        entries,
                                    ));
                                }

                                // Hide redundant header when there's only one default "Model" group
                                let show_group_headers = display_groups.len() > 1
                                    || display_groups
                                        .first()
                                        .is_some_and(|(_, lbl, is_fav, _)| {
                                            *is_fav || lbl != "Model"
                                        });

                                let mut quick_items: Vec<String> = Vec::new();
                                ScrollArea::vertical()
                                    .id_salt("agent_picker_models_unified")
                                    .max_height(body_h - header_h - 1.0)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.add_space(5.0);
                                        let row_w = (mid_w - 18.0).max(160.0);
                                        if source_models.is_empty() {
                                            ui.horizontal(|ui| {
                                                ui.add_space(12.0);
                                                let msg = if favorites_only_snapshot {
                                                    "No favorite models yet."
                                                } else if is_loading_models {
                                                    "Loading models…"
                                                } else {
                                                    "Select an agent to load models."
                                                };
                                                ui.label(
                                                    RichText::new(msg)
                                                        .size(11.0)
                                                        .color(palette.muted),
                                                );
                                            });
                                        } else if filtered.is_empty() {
                                            ui.horizontal(|ui| {
                                                ui.add_space(12.0);
                                                ui.label(
                                                    RichText::new("No matching models.")
                                                        .size(11.0)
                                                        .color(palette.muted),
                                                );
                                            });
                                        }

                                        for (group_key, group_label, is_fav_group, entries) in
                                            &display_groups
                                        {
                                            let collapsed = show_group_headers
                                                && collapsed_groups_snapshot.contains(group_key);
                                            if show_group_headers {
                                                ui.horizontal(|ui| {
                                                    ui.add_space(8.0);
                                                    let (hdr_rect, hdr_resp) =
                                                        ui.allocate_exact_size(
                                                            Vec2::new(row_w, 22.0),
                                                            Sense::click(),
                                                        );
                                                    let hp = ui.painter_at(hdr_rect);
                                                    let chev_c = Pos2::new(
                                                        hdr_rect.left() + 6.0,
                                                        hdr_rect.center().y,
                                                    );
                                                    paint_ui_icon(
                                                        &hp,
                                                        chev_c,
                                                        if collapsed {
                                                            UiIcon::ChevronRight
                                                        } else {
                                                            UiIcon::ChevronDown
                                                        },
                                                        palette.muted,
                                                        0.62,
                                                    );
                                                    hp.text(
                                                        Pos2::new(
                                                            hdr_rect.left() + 16.0,
                                                            hdr_rect.center().y,
                                                        ),
                                                        egui::Align2::LEFT_CENTER,
                                                        format!(
                                                            "{} \u{00b7} {}",
                                                            group_label.to_uppercase(),
                                                            entries.len()
                                                        ),
                                                        FontId::proportional(9.5),
                                                        if *is_fav_group {
                                                            star_gold
                                                        } else {
                                                            palette.muted
                                                        },
                                                    );
                                                    let pin_hit = egui::Rect::from_min_max(
                                                        Pos2::new(
                                                            hdr_rect.right() - 36.0,
                                                            hdr_rect.top(),
                                                        ),
                                                        hdr_rect.right_bottom(),
                                                    );
                                                    let mut pinned_clicked = false;
                                                    if !is_fav_group {
                                                        let pinned = pinned_providers_snapshot
                                                            .contains(group_label);
                                                        if pinned || hdr_resp.hovered() {
                                                            hp.text(
                                                                Pos2::new(
                                                                    hdr_rect.right() - 4.0,
                                                                    hdr_rect.center().y,
                                                                ),
                                                                egui::Align2::RIGHT_CENTER,
                                                                if pinned {
                                                                    "Pinned"
                                                                } else {
                                                                    "Pin"
                                                                },
                                                                FontId::proportional(9.5),
                                                                if pinned {
                                                                    palette.text
                                                                } else {
                                                                    palette.muted
                                                                },
                                                            );
                                                        }
                                                        if hdr_resp.clicked() {
                                                            if let Some(pos) =
                                                                hdr_resp.interact_pointer_pos()
                                                            {
                                                                if pin_hit.contains(pos) {
                                                                    provider_pin_toggle =
                                                                        Some(group_label.clone());
                                                                    pinned_clicked = true;
                                                                }
                                                            }
                                                        }
                                                    }
                                                    if hdr_resp.hovered() {
                                                        ui.ctx().set_cursor_icon(
                                                            egui::CursorIcon::PointingHand,
                                                        );
                                                    }
                                                    if hdr_resp.clicked() && !pinned_clicked {
                                                        group_toggle = Some(group_key.clone());
                                                    }
                                                });
                                            }
                                            if collapsed {
                                                continue;
                                            }
                                            let mut sorted_entries: Vec<&AcpModelOption> =
                                                entries.clone();
                                            if !is_fav_group {
                                                sorted_entries.sort_by_key(|m| {
                                                    !pinned_models_snapshot.contains(&m.id)
                                                });
                                            }
                                            for model in sorted_entries {
                                                if quick_items.len() < 9
                                                    && !quick_items.contains(&model.id)
                                                {
                                                    quick_items.push(model.id.clone());
                                                }
                                                let quick_idx = quick_items
                                                    .iter()
                                                    .position(|id| id == &model.id)
                                                    .map(|i| i + 1);
                                                let is_cur = model.id == source_current;
                                                let pinned =
                                                    pinned_models_snapshot.contains(&model.id);
                                                let fav =
                                                    favorite_models_snapshot.contains(&model.id);

                                                ui.horizontal(|ui| {
                                                    ui.add_space(6.0);
                                                    let (row_rect, row_resp) =
                                                        ui.allocate_exact_size(
                                                            Vec2::new(row_w, 28.0),
                                                            Sense::click(),
                                                        );
                                                    let hovered = row_resp.hovered();
                                                    if hovered {
                                                        ui.ctx().set_cursor_icon(
                                                            egui::CursorIcon::PointingHand,
                                                        );
                                                    }
                                                    let rp = ui.painter_at(row_rect);
                                                    if is_cur {
                                                        rp.rect(
                                                            row_rect,
                                                            Rounding::same(5.0),
                                                            row_active_fill,
                                                            Stroke::new(1.0_f32, row_active_stroke),
                                                        );
                                                    } else if hovered {
                                                        rp.rect_filled(
                                                            row_rect,
                                                            Rounding::same(5.0),
                                                            row_hover_fill,
                                                        );
                                                    }

                                                    // Left agent icon (14x14)
                                                    let mut x = row_rect.left() + 8.0;
                                                    if let Some(tex) = &selected_agent_icon {
                                                        let icon_r = egui::Rect::from_center_size(
                                                            Pos2::new(x + 7.0, row_rect.center().y),
                                                            Vec2::splat(14.0),
                                                        );
                                                        rp.image(
                                                            tex.id(),
                                                            icon_r,
                                                            egui::Rect::from_min_size(
                                                                Pos2::ZERO,
                                                                Vec2::splat(1.0),
                                                            ),
                                                            Color32::WHITE,
                                                        );
                                                        x += 20.0;
                                                    }

                                                    // Right-aligned accessories (allocated right-to-left)
                                                    let mut right_x = row_rect.right() - 6.0;
                                                    if let Some(n) = quick_idx {
                                                        let badge_w = 34.0_f32;
                                                        let badge_rect =
                                                            egui::Rect::from_center_size(
                                                                Pos2::new(
                                                                    right_x - badge_w * 0.5,
                                                                    row_rect.center().y,
                                                                ),
                                                                Vec2::new(badge_w, 17.0),
                                                            );
                                                        rp.rect(
                                                            badge_rect,
                                                            Rounding::same(4.0),
                                                            kbd_fill,
                                                            Stroke::new(1.0_f32, kbd_stroke),
                                                        );
                                                        rp.text(
                                                            badge_rect.center(),
                                                            egui::Align2::CENTER_CENTER,
                                                            format!("Ctrl+{n}"),
                                                            FontId::proportional(9.5),
                                                            palette.muted,
                                                        );
                                                        right_x -= badge_w + 5.0;
                                                    }

                                                    // Favorite star button (always shown if fav, or on hover)
                                                    let fav_rect = egui::Rect::from_center_size(
                                                        Pos2::new(
                                                            right_x - 8.0,
                                                            row_rect.center().y,
                                                        ),
                                                        Vec2::splat(16.0),
                                                    );
                                                    if fav || hovered {
                                                        paint_star_icon(
                                                            &rp,
                                                            fav_rect.center(),
                                                            5.0,
                                                            if fav {
                                                                star_gold
                                                            } else {
                                                                palette.muted
                                                            },
                                                            fav,
                                                        );
                                                        right_x -= 18.0;
                                                    }

                                                    // Pin bookmark button (shown if pinned, or on hover)
                                                    let pin_rect = egui::Rect::from_center_size(
                                                        Pos2::new(
                                                            right_x - 8.0,
                                                            row_rect.center().y,
                                                        ),
                                                        Vec2::splat(16.0),
                                                    );
                                                    if pinned || hovered {
                                                        paint_ui_icon(
                                                            &rp,
                                                            pin_rect.center(),
                                                            UiIcon::Bookmark,
                                                            if pinned {
                                                                palette.text
                                                            } else {
                                                                palette.muted
                                                            },
                                                            0.68,
                                                        );
                                                        right_x -= 18.0;
                                                    }

                                                    // Model name + active checkmark
                                                    let avail_text_w =
                                                        (right_x - x - 4.0).max(40.0);
                                                    let max_chars =
                                                        ((avail_text_w / 6.3) as usize).max(8);
                                                    let clean_name =
                                                        if model.name.chars().count() > max_chars {
                                                            format!(
                                                                "{}…",
                                                                model
                                                                    .name
                                                                    .chars()
                                                                    .take(max_chars.saturating_sub(1))
                                                                    .collect::<String>()
                                                            )
                                                        } else {
                                                            model.name.clone()
                                                        };
                                                    let display = if is_cur {
                                                        format!("{clean_name}  \u{2713}")
                                                    } else {
                                                        clean_name
                                                    };
                                                    rp.text(
                                                        Pos2::new(x, row_rect.center().y),
                                                        egui::Align2::LEFT_CENTER,
                                                        display,
                                                        FontId::proportional(11.5),
                                                        if is_cur {
                                                            Color32::WHITE
                                                        } else {
                                                            palette.text
                                                        },
                                                    );

                                                    if row_resp.clicked() {
                                                        let pos = row_resp.interact_pointer_pos();
                                                        if pos.is_some_and(|p| {
                                                            (fav || hovered)
                                                                && fav_rect.contains(p)
                                                        }) {
                                                            fav_toggle = Some(model.id.clone());
                                                        } else if pos.is_some_and(|p| {
                                                            (pinned || hovered)
                                                                && pin_rect.contains(p)
                                                        }) {
                                                            pin_toggle = Some(model.id.clone());
                                                        } else {
                                                            picked_pair = Some((
                                                                current_id.clone(),
                                                                model.id.clone(),
                                                            ));
                                                        }
                                                    }
                                                });
                                                ui.add_space(1.0);
                                            }
                                            if show_group_headers {
                                                ui.add_space(3.0);
                                            }
                                        }
                                        ui.add_space(4.0);
                                    });

                                for (idx, model_id) in quick_items.iter().enumerate() {
                                    let key = match idx {
                                        0 => Key::Num1,
                                        1 => Key::Num2,
                                        2 => Key::Num3,
                                        3 => Key::Num4,
                                        4 => Key::Num5,
                                        5 => Key::Num6,
                                        6 => Key::Num7,
                                        7 => Key::Num8,
                                        8 => Key::Num9,
                                        _ => continue,
                                    };
                                    if ui.input(|i| i.key_pressed(key) && i.modifiers.ctrl) {
                                        picked_pair =
                                            Some((current_id.clone(), model_id.clone()));
                                    }
                                }
                            },
                        );

                        // Vertical hairline divider 2
                        let (v2, _) =
                            ui.allocate_exact_size(Vec2::new(1.0, body_h), Sense::hover());
                        ui.painter().line_segment(
                            [v2.center_top(), v2.center_bottom()],
                            Stroke::new(1.0_f32, divider_col),
                        );

                        // --- Column 3: Reasoning / Thinking Level ---
                        ui.allocate_ui_with_layout(
                            Vec2::new(right_w, body_h),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                // Header aligned with search bar
                                ui.allocate_ui_with_layout(
                                    Vec2::new(right_w, header_h),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        ui.add_space(10.0);
                                        ui.label(
                                            RichText::new(effort_title)
                                                .size(11.0)
                                                .color(palette.muted),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.add_space(10.0);
                                                let shown =
                                                    if current_model_name_snapshot.is_empty() {
                                                        "\u{2014}".to_string()
                                                    } else if current_model_name_snapshot
                                                        .chars()
                                                        .count()
                                                        > 11
                                                    {
                                                        format!(
                                                            "{}…",
                                                            current_model_name_snapshot
                                                                .chars()
                                                                .take(10)
                                                                .collect::<String>()
                                                        )
                                                    } else {
                                                        current_model_name_snapshot.clone()
                                                    };
                                                ui.label(
                                                    RichText::new(shown)
                                                        .size(10.0)
                                                        .color(palette.muted),
                                                );
                                            },
                                        );
                                    },
                                );
                                let (hsep, _) = ui.allocate_exact_size(
                                    Vec2::new(right_w, 1.0),
                                    Sense::hover(),
                                );
                                ui.painter().line_segment(
                                    [hsep.left_center(), hsep.right_center()],
                                    Stroke::new(1.0_f32, divider_col),
                                );
                                ui.add_space(6.0);

                                if !effort_source.is_empty() {
                                    let opt_w = (right_w - 12.0).max(100.0);
                                    for (value, label) in &effort_source {
                                        let active = effort_current_source.as_deref()
                                            == Some(value.as_str());
                                        let is_default = value == &effort_default_snapshot;
                                        ui.horizontal(|ui| {
                                            ui.add_space(6.0);
                                            let (opt_r, opt_resp) = ui.allocate_exact_size(
                                                Vec2::new(opt_w, 28.0),
                                                Sense::click(),
                                            );
                                            if opt_resp.hovered() {
                                                ui.ctx().set_cursor_icon(
                                                    egui::CursorIcon::PointingHand,
                                                );
                                            }
                                            let op = ui.painter_at(opt_r);
                                            if active {
                                                op.rect(
                                                    opt_r,
                                                    Rounding::same(6.0),
                                                    row_active_fill,
                                                    Stroke::new(1.0_f32, row_active_stroke),
                                                );
                                            } else if opt_resp.hovered() {
                                                op.rect_filled(
                                                    opt_r,
                                                    Rounding::same(6.0),
                                                    row_hover_fill,
                                                );
                                            }
                                            op.text(
                                                Pos2::new(opt_r.left() + 9.0, opt_r.center().y),
                                                egui::Align2::LEFT_CENTER,
                                                label,
                                                FontId::proportional(11.5),
                                                if active {
                                                    Color32::WHITE
                                                } else {
                                                    palette.text
                                                },
                                            );
                                            if active {
                                                op.text(
                                                    Pos2::new(
                                                        opt_r.right() - 9.0,
                                                        opt_r.center().y,
                                                    ),
                                                    egui::Align2::RIGHT_CENTER,
                                                    "\u{2713}",
                                                    FontId::proportional(11.5),
                                                    Color32::WHITE,
                                                );
                                            } else if is_default {
                                                op.text(
                                                    Pos2::new(
                                                        opt_r.right() - 9.0,
                                                        opt_r.center().y,
                                                    ),
                                                    egui::Align2::RIGHT_CENTER,
                                                    "Default",
                                                    FontId::proportional(10.0),
                                                    palette.muted,
                                                );
                                            }
                                            if opt_resp.clicked() {
                                                effort_pick =
                                                    Some((current_id.clone(), value.clone()));
                                            }
                                        });
                                        ui.add_space(2.0);
                                    }
                                } else {
                                    ui.horizontal(|ui| {
                                        ui.add_space(10.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(
                                                    "No reasoning options for this agent.",
                                                )
                                                .size(10.5)
                                                .color(palette.muted),
                                            )
                                            .wrap(),
                                        );
                                    });
                                }
                            },
                        );
                    },
                );

                // Full-width bottom hairline + permission footer bar
                let (fsep, _) = ui.allocate_exact_size(Vec2::new(pop_w, 1.0), Sense::hover());
                ui.painter().line_segment(
                    [fsep.left_center(), fsep.right_center()],
                    Stroke::new(1.0_f32, divider_col),
                );
                ui.allocate_ui_with_layout(
                    Vec2::new(pop_w, 30.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.add_space(10.0);
                        let (btn_r, btn_resp) =
                            ui.allocate_exact_size(Vec2::new(148.0, 22.0), Sense::click());
                        if btn_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(
                                btn_r,
                                Rounding::same(5.0),
                                row_hover_fill,
                            );
                        }
                        let bp = ui.painter_at(btn_r);
                        paint_ui_icon(
                            &bp,
                            Pos2::new(btn_r.right() - 8.0, btn_r.center().y),
                            UiIcon::ChevronUp,
                            palette.muted,
                            0.65,
                        );
                        bp.text(
                            Pos2::new(btn_r.right() - 18.0, btn_r.center().y),
                            egui::Align2::RIGHT_CENTER,
                            &permission_label_snapshot,
                            FontId::proportional(10.5),
                            palette.muted,
                        );
                        paint_ui_icon(
                            &bp,
                            Pos2::new(btn_r.left() + 10.0, btn_r.center().y),
                            UiIcon::Shield,
                            if self.permission_mode == PermissionMode::FullAuto {
                                semantic_warn(palette)
                            } else {
                                palette.muted
                            },
                            0.78,
                        );
                        if btn_resp
                            .on_hover_text("Click to cycle tool permission mode")
                            .clicked()
                        {
                            perm_cycle = true;
                        }
                    },
                );
            },
        );

        if fav_only_toggle {
            self.models_favorites_only = !self.models_favorites_only;
        }
        if let Some(id) = chosen {
            let root = rctx.workspace_root.to_path_buf();
            self.selected_agent_id = id.clone();
            if id != BUILTIN_AGENT_ID {
                let _ = self.ensure_acp_session(&root);
            }
            let label = self.selected_agent_label();
            self.inline_notice = Some(format!("Agent dipilih: {label}"));
            // Popup stays open so the agent's models can be picked right away.
        }
        if let Some((agent_id, model_id)) = picked_pair {
            if agent_id != self.selected_agent_id {
                let root = rctx.workspace_root.to_path_buf();
                self.selected_agent_id = agent_id.clone();
                let _ = self.ensure_acp_session(&root);
            }
            self.apply_acp_model_selection(model_id);
            ui.memory_mut(|m| m.close_popup());
        }
        if add_clicked {
            events.push(ChatEvent::OpenAgentsPage);
            ui.memory_mut(|m| m.close_popup());
        }
        if let Some(id) = pin_toggle {
            self.toggle_pinned_model(&id);
        }
        if let Some(id) = fav_toggle {
            self.toggle_favorite_model(&id);
        }
        if let Some(label) = provider_pin_toggle {
            self.toggle_pinned_provider(&label);
        }
        if let Some(key) = group_toggle {
            self.toggle_collapsed_group(&key);
        }
        if let Some((agent_id, value)) = effort_pick {
            if agent_id != self.acp_agent_id {
                let root = rctx.workspace_root.to_path_buf();
                self.selected_agent_id = agent_id.clone();
                let _ = self.ensure_acp_session(&root);
                self.acp_pending_effort = Some((agent_id, value));
            } else {
                self.apply_acp_effort(value);
            }
        }
        if perm_cycle {
            self.permission_mode = match self.permission_mode {
                PermissionMode::Default => PermissionMode::AutoApproveEdits,
                PermissionMode::AutoApproveEdits => PermissionMode::FullAuto,
                PermissionMode::FullAuto => PermissionMode::Default,
            };
        }
    }


    fn acp_sync_config_options(&mut self, result: &Value) {
        let options = config_options_from_result(result);
        if !options.is_empty() {
            self.acp_config_options = options;
        }
        if let Some(effort) = self
            .acp_config_options
            .iter()
            .find(|o| is_effort_config_option(o))
        {
            self.acp_effort_option_id = Some(effort.id.clone());
            self.acp_effort_options = effort.options.clone();
            if !self.acp_agent_id.is_empty() {
                let agent_key = self.acp_agent_id.clone();
                self.acp_effort_option_ids
                    .insert(agent_key.clone(), effort.id.clone());
                self.acp_effort_defaults
                    .entry(agent_key.clone())
                    .or_insert_with(|| effort.current_value.clone());
                self.acp_effort_options_cache
                    .insert(agent_key.clone(), effort.options.clone());
                if self.acp_effort_request_id == 0 {
                    self.acp_effort_current_cache
                        .insert(agent_key, effort.current_value.clone());
                }
                self.acp_model_cache_dirty = true;
            }
            if self.acp_effort_request_id == 0 {
                self.acp_effort_value = Some(effort.current_value.clone());
            }
        }
    }

    pub fn apply_acp_effort(&mut self, value: String) {
        if self.acp_effort_value.as_deref() == Some(value.as_str()) {
            return;
        }
        let Some(option_id) = self.acp_effort_option_id.clone() else {
            return;
        };
        self.acp_effort_prev = self.acp_effort_value.clone();
        self.acp_effort_value = Some(value.clone());
        if let (Some(client), Some(sid)) =
            (self.acp_client.as_ref(), self.acp_session_id.clone())
        {
            let rid = client.request(
                "session/set_config_option",
                json!({"sessionId": sid, "configId": option_id, "value": value}),
            );
            self.acp_effort_request_id = rid;
        }
    }

    fn flush_acp_model_cache_if_dirty(&mut self) {
        if self.acp_model_cache_dirty {
            self.persist_acp_model_cache();
            self.acp_model_cache_dirty = false;
        }
    }

    fn persist_acp_model_cache(&self) {
        self.persist_acp_model_cache_to(&acp_model_cache_path());
    }

    fn persist_acp_model_cache_to(&self, path: &Path) {
        let mut agent_ids: HashSet<String> = HashSet::new();
        agent_ids.extend(self.acp_models_cache.keys().cloned());
        agent_ids.extend(self.acp_current_models.keys().cloned());
        agent_ids.extend(self.acp_effort_options_cache.keys().cloned());
        agent_ids.extend(self.acp_effort_current_cache.keys().cloned());
        agent_ids.extend(self.acp_effort_defaults.keys().cloned());
        agent_ids.extend(self.acp_effort_option_ids.keys().cloned());
        let mut sorted_ids: Vec<String> = agent_ids.into_iter().collect();
        sorted_ids.sort();
        let mut root = serde_json::Map::new();
        for id in sorted_ids {
            let mut entry = serde_json::Map::new();
            if let Some(models) = self.acp_models_cache.get(&id) {
                entry.insert(
                    "models".to_string(),
                    serde_json::json!(
                        models
                            .iter()
                            .map(|m| serde_json::json!({ "id": m.id, "name": m.name }))
                            .collect::<Vec<_>>()
                    ),
                );
            }
            if let Some(current) = self.acp_current_models.get(&id) {
                entry.insert("currentModel".to_string(), serde_json::json!(current));
            }
            if let Some(option_id) = self.acp_effort_option_ids.get(&id) {
                entry.insert("effortOptionId".to_string(), serde_json::json!(option_id));
            }
            if let Some(options) = self.acp_effort_options_cache.get(&id) {
                entry.insert(
                    "effortOptions".to_string(),
                    serde_json::json!(
                        options
                            .iter()
                            .map(|(v, l)| serde_json::json!([v, l]))
                            .collect::<Vec<_>>()
                    ),
                );
            }
            if let Some(current) = self.acp_effort_current_cache.get(&id) {
                entry.insert("effortCurrent".to_string(), serde_json::json!(current));
            }
            if let Some(default) = self.acp_effort_defaults.get(&id) {
                entry.insert("effortDefault".to_string(), serde_json::json!(default));
            }
            root.insert(id, Value::Object(entry));
        }
        write_json_atomic_file(path, &Value::Object(root));
    }

    fn persist_model_prefs(&self) {
        write_model_prefs(
            &self.pinned_models,
            &self.favorite_models,
            &self.pinned_providers,
            &self.collapsed_groups,
        );
    }

    fn toggle_pinned_model(&mut self, id: &str) {
        if !self.pinned_models.remove(id) {
            self.pinned_models.insert(id.to_string());
        }
        self.persist_model_prefs();
    }

    fn toggle_favorite_model(&mut self, id: &str) {
        if !self.favorite_models.remove(id) {
            self.favorite_models.insert(id.to_string());
        }
        self.persist_model_prefs();
    }

    fn toggle_pinned_provider(&mut self, label: &str) {
        if !self.pinned_providers.remove(label) {
            self.pinned_providers.insert(label.to_string());
        }
        self.persist_model_prefs();
    }

    fn toggle_collapsed_group(&mut self, key: &str) {
        if !self.collapsed_groups.remove(key) {
            self.collapsed_groups.insert(key.to_string());
        }
        self.persist_model_prefs();
    }

    fn render_permission_selector(&mut self, ui: &mut egui::Ui, palette: &ThemePalette) {
        let popup_id = ui.make_persistent_id("chat_permission_mode_popup");
        let full_lbl = if self.mode.is_read_only() {
            "Read-only permissions"
        } else {
            self.permission_mode.label()
        };
        let label_txt = if ui.available_width() < 230.0 {
            full_lbl.strip_suffix(" permissions").unwrap_or(full_lbl)
        } else {
            full_lbl
        };
        let resp = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let (s_rect, s_resp) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::click());
                paint_ui_icon(
                    &ui.painter_at(s_rect),
                    s_rect.center(),
                    UiIcon::Shield,
                    if self.permission_mode == PermissionMode::FullAuto && !self.mode.is_read_only()
                    {
                        semantic_warn(palette)
                    } else {
                        palette.muted
                    },
                    0.85,
                );
                let l_resp = ui.add(
                    egui::Label::new(RichText::new(label_txt).size(11.0).color(palette.muted))
                        .sense(Sense::click()),
                );
                let (c_rect, c_resp) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::click());
                paint_ui_icon(
                    &ui.painter_at(c_rect),
                    c_rect.center(),
                    UiIcon::ChevronDown,
                    palette.muted,
                    0.65,
                );
                s_resp.union(l_resp).union(c_resp)
            })
            .inner
            .on_hover_text("Configure tool execution approval policy");

        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }

        egui::popup_above_or_below_widget(
            ui,
            popup_id,
            &resp,
            egui::AboveOrBelow::Above,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(250.0);
                ui.label(
                    RichText::new("TOOL PERMISSION POLICY")
                        .size(9.5)
                        .color(palette.muted)
                        .strong(),
                );
                ui.add_space(4.0);
                for pm in [
                    PermissionMode::Default,
                    PermissionMode::AutoApproveEdits,
                    PermissionMode::FullAuto,
                ] {
                    let active = self.permission_mode == pm;
                    let clicked = ui
                        .vertical(|ui| {
                            let r = ui.selectable_label(
                                active,
                                RichText::new(pm.label())
                                    .size(11.5)
                                    .color(if active {
                                        palette.accent_bright
                                    } else {
                                        palette.text
                                    })
                                    .strong(),
                            );
                            ui.label(
                                RichText::new(pm.description())
                                    .size(10.0)
                                    .color(palette.muted),
                            );
                            ui.add_space(4.0);
                            r.clicked()
                        })
                        .inner;
                    if clicked {
                        self.permission_mode = pm;
                        if pm == PermissionMode::Default {
                            self.session_auto_approved = false;
                        }
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            },
        );
    }

    fn handle_user_submission(
        &mut self,
        ctx: &egui::Context,
        rctx: &ChatRenderCtx<'_>,
        raw_text: String,
    ) {
        let trimmed = raw_text.trim();
        if trimmed.eq_ignore_ascii_case("/compact") {
            let _ = self.compact_conversation();
            return;
        }
        if trimmed.eq_ignore_ascii_case("/clear") || trimmed.eq_ignore_ascii_case("/new") {
            self.new_thread();
            return;
        }
        let expanded = self.expand_slash_submission(&raw_text);
        self.dispatch_prompt(ctx, rctx, expanded);
    }

    fn expand_slash_submission(&mut self, raw_text: &str) -> String {
        let trimmed = raw_text.trim();
        if let Some(rest) = trimmed.strip_prefix("/explain") {
            let extra = rest.trim();
            if extra.is_empty() {
                "Explain the active file or selected code in clear, concise detail.".to_string()
            } else {
                format!("Explain the following clearly: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/fix") {
            self.toggle_context_chip(ContextChip::Problems);
            let extra = rest.trim();
            if extra.is_empty() {
                "Diagnose and fix any bugs or compiler errors in the active file and workspace."
                    .to_string()
            } else {
                format!("Diagnose and fix: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/review") {
            self.toggle_context_chip(ContextChip::Git);
            let extra = rest.trim();
            if extra.is_empty() {
                "Review the current changes for bugs, edge cases, and security issues.".to_string()
            } else {
                format!("Review the following changes carefully: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/tests") {
            let extra = rest.trim();
            if extra.is_empty() {
                "Write comprehensive unit tests for the active code.".to_string()
            } else {
                format!("Write comprehensive unit tests for: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/refactor") {
            let extra = rest.trim();
            if extra.is_empty() {
                "Refactor the active code for clarity, maintainability, and performance."
                    .to_string()
            } else {
                format!("Refactor the following: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/plan") {
            self.mode = ChatMode::Plan;
            let extra = rest.trim();
            if extra.is_empty() {
                "Draft a structured step-by-step implementation plan for the active workspace task."
                    .to_string()
            } else {
                format!("Create a detailed step-by-step implementation plan for: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/newNotebook") {
            let extra = rest.trim();
            if extra.is_empty() {
                "Create a new Jupyter notebook (.ipynb) in the workspace with clean starter cells using dardcor_editNotebook or write_file.".to_string()
            } else {
                format!("Create a new Jupyter notebook (.ipynb) for: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/semanticSearch") {
            let extra = rest.trim();
            if extra.is_empty() {
                "Run a semantic workspace search (workspace_search) to locate relevant files and symbols.".to_string()
            } else {
                format!("Run workspace_search to find code related to: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/setupTests") {
            let extra = rest.trim();
            if extra.is_empty() {
                "Inspect the project stack, configure the test framework if needed, and write initial unit tests.".to_string()
            } else {
                format!("Set up testing and write initial tests for: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/error") {
            self.toggle_context_chip(ContextChip::Problems);
            let extra = rest.trim();
            if extra.is_empty() {
                "Inspect all current compiler/workspace errors (@problems:errors) and fix them.".to_string()
            } else {
                format!("Diagnose and fix this error: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/search") {
            let extra = rest.trim();
            if extra.is_empty() {
                "Search across workspace files and symbols for the requested pattern.".to_string()
            } else {
                format!("Search the workspace for: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/pr-comments") {
            self.toggle_context_chip(ContextChip::Git);
            let extra = rest.trim();
            if extra.is_empty() {
                "Review the current Git diff and branch changes, and draft actionable PR review comments.".to_string()
            } else {
                format!("Review Git changes and address PR comments: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/security-review") {
            self.toggle_context_chip(ContextChip::Git);
            let extra = rest.trim();
            if extra.is_empty() {
                "Perform a thorough security review of the workspace and recent changes using dardcor_securitySynthesizer and code_review.".to_string()
            } else {
                format!("Perform a thorough security review of: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/simplify") {
            let extra = rest.trim();
            if extra.is_empty() {
                "Review recent changes and simplify complex logic, remove duplication, and improve readability without altering behavior.".to_string()
            } else {
                format!("Simplify and clean up: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/agents") {
            let extra = rest.trim();
            if extra.is_empty() {
                "List all discovered workspace/user agents, skills, and rules using list_skills_and_rules.".to_string()
            } else {
                format!("Inspect or run agent workflow: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/hooks") {
            let extra = rest.trim();
            if extra.is_empty() {
                "Inspect workspace hooks under .dardcor/hooks or .git/hooks and summarize configured triggers.".to_string()
            } else {
                format!("Inspect or configure workspace hooks: {extra}")
            }
        } else if let Some(rest) = trimmed.strip_prefix("/memory") {
            let extra = rest.trim();
            if extra.is_empty() {
                "View persistent project memory using the memory tool (command: view).".to_string()
            } else {
                format!("Inspect or update project memory: {extra}")
            }
        } else if trimmed.starts_with('/') {
            let mut parts = trimmed.splitn(2, char::is_whitespace);
            let cmd = parts.next().unwrap_or("");
            let extra = parts.next().unwrap_or("").trim();
            if let Some(wp) = self
                .cached_prompts
                .iter()
                .find(|p| p.command.eq_ignore_ascii_case(cmd))
                .cloned()
            {
                if let Some(ref agent_mode) = wp.prompt.agent {
                    if let Some(parsed_mode) = parse_chat_mode(agent_mode) {
                        self.mode = parsed_mode;
                    }
                }
                if !wp.prompt.handoffs.is_empty() {
                    self.pending_handoffs = wp.prompt.handoffs.clone();
                }
                let body = wp.prompt.body.trim();
                if body.contains("$ARGUMENTS") {
                    body.replace("$ARGUMENTS", extra)
                } else if extra.is_empty() {
                    body.to_string()
                } else {
                    format!("{body}\n\n{extra}")
                }
            } else {
                raw_text.to_string()
            }
        } else {
            raw_text.to_string()
        }
    }

    fn dispatch_prompt(
        &mut self,
        ctx: &egui::Context,
        rctx: &ChatRenderCtx<'_>,
        user_text: String,
    ) {
        self.last_error_banner = None;
        if self.messages.is_empty() {
            self.thread_title = generate_semantic_title(&user_text);
        }
        self.messages.push(ChatMessage {
            role: "user".to_string(),
            content: user_text,
            tools: Vec::new(),
            thinking: String::new(),
            thinking_duration_ms: None,
            parts: Vec::new(),
            mode_tag: self.mode.label().to_string(),
            handoffs: Vec::new(),
            feedback: None,
        });
        self.dispatch_existing_conversation(ctx, rctx);
    }

    fn dispatch_existing_conversation(&mut self, _ctx: &egui::Context, rctx: &ChatRenderCtx<'_>) {
        self.thinking_started_at = None;
        let handoffs = std::mem::take(&mut self.pending_handoffs);
        self.messages.push(ChatMessage {
            role: "assistant".to_string(),
            content: String::new(),
            tools: Vec::new(),
            thinking: String::new(),
            thinking_duration_ms: None,
            parts: Vec::new(),
            mode_tag: self.mode.label().to_string(),
            handoffs,
            feedback: None,
        });

        if self.selected_agent_id == BUILTIN_AGENT_ID {
            self.messages.pop();
            self.inline_notice =
                Some("Pilih agent ACP lewat pemilih Agent untuk mulai chat.".to_string());
            return;
        }
        self.dispatch_acp_prompt(rctx);
    }

}



fn user_dardcor_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(|h| PathBuf::from(h).join(".dardcor"))
}

fn collect_skill_search_roots(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![
        root.join(".dardcor").join("skills"),
        root.join(".agents").join("skills"),
    ];
    if let Some(home_d) = user_dardcor_home_dir() {
        dirs.push(home_d.join("skills"));
    }
    dirs
}

fn push_prompt_file_if_valid(
    path: &Path,
    out: &mut Vec<WorkspacePromptCommand>,
    seen_commands: &mut HashSet<String>,
) {
    if !path.is_file() {
        return;
    }
    let is_prompt = PromptFileParser::is_prompt_or_instruction_file(path)
        || path.extension().and_then(|s| s.to_str()) == Some("md");
    if !is_prompt {
        return;
    }
    let Ok(parsed) = PromptFileParser::parse_file(path) else {
        return;
    };
    let raw_name = parsed.name.clone().unwrap_or_else(|| {
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("prompt");
        fname
            .trim_end_matches(".prompt.md")
            .trim_end_matches(".instructions.md")
            .trim_end_matches(".agent.md")
            .trim_end_matches(".md")
            .to_string()
    });
    let slug: String = raw_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    if slug.is_empty() {
        return;
    }
    let command = format!("/{slug}");
    if seen_commands.contains(&command.to_ascii_lowercase()) {
        return;
    }
    seen_commands.insert(command.to_ascii_lowercase());
    let description = parsed
        .description
        .clone()
        .unwrap_or_else(|| format!("Custom workspace prompt ({slug})"));
    out.push(WorkspacePromptCommand {
        command,
        description,
        prompt: parsed,
    });
}

fn embedded_bundled_prompts() -> Vec<WorkspacePromptCommand> {
    let defs: &[(&str, &str, Option<&str>, &str)] = &[
        (
            "plan",
            "Draft a structured implementation plan before coding",
            Some("Plan"),
            "Inspect the codebase with read-only tools first, then produce a concrete, step-by-step implementation plan with exact file paths, edge cases, and verification commands.\n\n$ARGUMENTS",
        ),
        (
            "chronicle-standup",
            "Summarize recent workspace commits and active changes for standup",
            Some("Ask"),
            "Inspect recent git_log commits and git_status/git_diff changes in this workspace, then summarize what was completed, what is in progress, and any blockers.\n\n$ARGUMENTS",
        ),
        (
            "chronicle-tips",
            "Analyze workspace patterns and suggest workflow/productivity tips",
            Some("Ask"),
            "Inspect workspace configuration, rules, skills, and recent git history, then provide concise, actionable engineering workflow tips tailored to this repository.\n\n$ARGUMENTS",
        ),
        (
            "init",
            "Initialize DARDCOR.md / .dardcorrules workspace instructions",
            Some("Agent"),
            "Inspect the repository structure, build files, test commands, and coding conventions, then generate or update DARDCOR.md (and .dardcorrules if missing) with accurate build, test, and style guidance.\n\n$ARGUMENTS",
        ),
    ];
    defs.iter()
        .map(|(slug, desc, agent_mode, body)| WorkspacePromptCommand {
            command: format!("/{slug}"),
            description: (*desc).to_string(),
            prompt: PromptFile {
                name: Some((*slug).to_string()),
                description: Some((*desc).to_string()),
                agent: agent_mode.map(str::to_string),
                body: (*body).to_string(),
                ..PromptFile::default()
            },
        })
        .collect()
}

fn discover_workspace_prompts(root: &Path) -> Vec<WorkspacePromptCommand> {
    let mut out = Vec::new();
    let mut seen_commands = HashSet::new();

    let mut prompt_dirs = vec![
        root.join(".dardcor").join("prompts"),
        root.join(".github").join("prompts"),
        root.join(".github").join("instructions"),
        root.join(".github").join("agents"),
    ];
    if let Some(home_d) = user_dardcor_home_dir() {
        prompt_dirs.push(home_d.join("prompts"));
    }

    for dir in prompt_dirs {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for entry in rd.flatten() {
                push_prompt_file_if_valid(&entry.path(), &mut out, &mut seen_commands);
            }
        }
    }

    let gh_instructions = root.join(".github").join("dardcor-instructions.md");
    push_prompt_file_if_valid(&gh_instructions, &mut out, &mut seen_commands);

    for skills_dir in collect_skill_search_roots(root) {
        if let Ok(rd) = std::fs::read_dir(&skills_dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    let skill_md = p.join("SKILL.md");
                    if skill_md.is_file() {
                        if let Ok(mut parsed) = PromptFileParser::parse_file(&skill_md) {
                            if parsed.name.is_none() {
                                parsed.name = p
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .map(str::to_string);
                            }
                            if let Some(ref name) = parsed.name {
                                let slug: String = name
                                    .chars()
                                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                                    .collect();
                                if !slug.is_empty() {
                                    let cmd = format!("/{slug}");
                                    if seen_commands.insert(cmd.to_ascii_lowercase()) {
                                        let desc = parsed
                                            .description
                                            .clone()
                                            .unwrap_or_else(|| format!("Skill ({slug})"));
                                        out.push(WorkspacePromptCommand {
                                            command: cmd,
                                            description: desc,
                                            prompt: parsed,
                                        });
                                    }
                                }
                            }
                        }
                    }
                } else {
                    push_prompt_file_if_valid(&p, &mut out, &mut seen_commands);
                }
            }
        }
    }

    for bundled in embedded_bundled_prompts() {
        if seen_commands.insert(bundled.command.to_ascii_lowercase()) {
            out.push(bundled);
        }
    }

    out.sort_by(|a, b| a.command.cmp(&b.command));
    out
}

fn pretty_model_provider_label(prefix: &str) -> String {
    match prefix {
        "opencode" => "OpenCode".to_string(),
        "opencode-go" => "OpenCode Go".to_string(),
        "claude-agent" => "Claude Agent".to_string(),
        "openai" => "OpenAI".to_string(),
        "anthropic" => "Anthropic".to_string(),
        "google" => "Google".to_string(),
        "deepseek" => "DeepSeek".to_string(),
        "xai" => "xAI".to_string(),
        "mistral" => "Mistral".to_string(),
        "groq" => "Groq".to_string(),
        "openrouter" => "OpenRouter".to_string(),
        other => other
            .split('-')
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn acp_preload_worker(
    targets: Vec<(String, AgentDef, PathBuf)>,
    cwd: PathBuf,
    tx: mpsc::Sender<AcpPreloadMessage>,
) {
    // One thread per agent: every installed agent's session/new runs at the
    // same time instead of queueing behind the previous agent.
    for (agent_id, def, binary) in targets {
        let tx = tx.clone();
        let cwd = cwd.clone();
        std::thread::spawn(move || {
            let (models, current, effort_id, effort_options, effort_current) =
                acp_preload_one(&def, &binary, &cwd);
            let _ = tx.send((
                agent_id,
                models,
                current,
                effort_id,
                effort_options,
                effort_current,
            ));
        });
    }
}

fn acp_preload_one(
    def: &AgentDef,
    binary: &Path,
    cwd: &Path,
) -> AcpPreloadOutcome {
    let empty = (Vec::new(), None, None, Vec::new(), None);
    let Ok(mut client) = AcpClientHandle::spawn(def, binary, cwd) else {
        return empty;
    };
    let init_id = client.send_initialize();
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut init_done = false;
    while Instant::now() < deadline && !init_done {
        for ev in client.poll_events() {
            match ev {
                AcpEvent::Response { id, .. } if id == init_id => init_done = true,
                AcpEvent::Exited(_) => {
                    client.shutdown();
                    return empty;
                }
                _ => {}
            }
        }
        if !init_done {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    if !init_done {
        client.shutdown();
        return empty;
    }
    client.send_initialized();
    let new_id = client.new_session(cwd);
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut out: AcpPreloadOutcome =
        (Vec::new(), None, None, Vec::new(), None);
    while Instant::now() < deadline {
        for ev in client.poll_events() {
            match ev {
                AcpEvent::Response {
                    id,
                    result: Some(result),
                    ..
                } if id == new_id => {
                    let effort = config_options_from_result(&result)
                        .into_iter()
                        .find(is_effort_config_option);
                    out = (
                        models_from_new_result(&result),
                        current_model_from_new_result(&result),
                        effort.as_ref().map(|o| o.id.clone()),
                        effort
                            .as_ref()
                            .map(|o| o.options.clone())
                            .unwrap_or_default(),
                        effort.map(|o| o.current_value.clone()),
                    );
                }
                AcpEvent::Exited(_) => {
                    client.shutdown();
                    return out;
                }
                _ => {}
            }
        }
        if !out.0.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    client.shutdown();
    out
}

struct AcpDiskModelCache {
    models: HashMap<String, Vec<AcpModelOption>>,
    current_models: HashMap<String, String>,
    effort_defaults: HashMap<String, String>,
    effort_options: HashMap<String, Vec<(String, String)>>,
    effort_current: HashMap<String, String>,
    effort_option_ids: HashMap<String, String>,
}

fn acp_model_cache_path() -> PathBuf {
    crate::acp_agents::default_agents_dir().join("acp-models-cache.json")
}

fn write_json_atomic_file(path: &Path, value: &Value) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(body) = serde_json::to_string_pretty(value) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, body).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn load_acp_model_disk_cache() -> AcpDiskModelCache {
    load_acp_model_disk_cache_from(&acp_model_cache_path())
}

fn load_acp_model_disk_cache_from(path: &Path) -> AcpDiskModelCache {
    let mut cache = AcpDiskModelCache {
        models: HashMap::new(),
        current_models: HashMap::new(),
        effort_defaults: HashMap::new(),
        effort_options: HashMap::new(),
        effort_current: HashMap::new(),
        effort_option_ids: HashMap::new(),
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return cache;
    };
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&raw) else {
        return cache;
    };
    for (agent_id, entry) in &root {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let mut models = Vec::new();
        if let Some(arr) = entry.get("models").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    if !s.is_empty() {
                        models.push(AcpModelOption {
                            id: s.to_string(),
                            name: s.to_string(),
                        });
                    }
                } else if let Some(id) =
                    item.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
                {
                    let name = item
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(id);
                    models.push(AcpModelOption {
                        id: id.to_string(),
                        name: if name.is_empty() {
                            id.to_string()
                        } else {
                            name.to_string()
                        },
                    });
                }
            }
        }
        if !models.is_empty() {
            cache.models.insert(agent_id.clone(), models);
        }
        if let Some(current) = entry
            .get("currentModel")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            cache.current_models.insert(agent_id.clone(), current.to_string());
        }
        if let Some(option_id) = entry
            .get("effortOptionId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            cache
                .effort_option_ids
                .insert(agent_id.clone(), option_id.to_string());
        }
        let mut effort_options = Vec::new();
        if let Some(arr) = entry.get("effortOptions").and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(pair) = item.as_array() {
                    if pair.len() >= 2 {
                        if let (Some(v), Some(l)) =
                            (pair[0].as_str(), pair[1].as_str())
                        {
                            if !v.is_empty() {
                                effort_options.push((v.to_string(), l.to_string()));
                            }
                        }
                    }
                } else if let Some(v) = item
                    .get("value")
                    .or_else(|| item.get("id"))
                    .and_then(|x| x.as_str())
                    .filter(|s| !s.is_empty())
                {
                    let label = item
                        .get("label")
                        .or_else(|| item.get("name"))
                        .and_then(|x| x.as_str())
                        .unwrap_or(v);
                    effort_options.push((v.to_string(), label.to_string()));
                }
            }
        }
        if !effort_options.is_empty() {
            cache.effort_options.insert(agent_id.clone(), effort_options);
        }
        if let Some(current) = entry
            .get("effortCurrent")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            cache.effort_current.insert(agent_id.clone(), current.to_string());
        }
        if let Some(default) = entry
            .get("effortDefault")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            cache.effort_defaults.insert(agent_id.clone(), default.to_string());
        }
    }
    cache
}

pub struct ModelPrefs {
    pub pinned_models: HashSet<String>,
    pub favorite_models: HashSet<String>,
    pub pinned_providers: HashSet<String>,
    pub collapsed_groups: HashSet<String>,
}

fn load_model_prefs() -> ModelPrefs {
    let mut prefs = ModelPrefs {
        pinned_models: HashSet::new(),
        favorite_models: HashSet::new(),
        pinned_providers: HashSet::new(),
        collapsed_groups: HashSet::new(),
    };
    let path = crate::acp_agents::default_agents_dir().join("model-prefs.json");
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return prefs;
    };
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&raw) else {
        return prefs;
    };
    let read_set = |key: &str, target: &mut HashSet<String>| {
        if let Some(arr) = obj.get(key).and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    target.insert(s.to_string());
                }
            }
        }
    };
    read_set("pinnedModels", &mut prefs.pinned_models);
    read_set("favoriteModels", &mut prefs.favorite_models);
    read_set("pinnedProviders", &mut prefs.pinned_providers);
    read_set("collapsedGroups", &mut prefs.collapsed_groups);
    prefs
}

fn write_model_prefs(
    pinned_models: &HashSet<String>,
    favorite_models: &HashSet<String>,
    pinned_providers: &HashSet<String>,
    collapsed_groups: &HashSet<String>,
) {
    fn sorted(set: &HashSet<String>) -> Vec<String> {
        let mut v: Vec<String> = set.iter().cloned().collect();
        v.sort();
        v
    }
    let path = crate::acp_agents::default_agents_dir().join("model-prefs.json");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let body = serde_json::json!({
        "pinnedModels": sorted(pinned_models),
        "favoriteModels": sorted(favorite_models),
        "pinnedProviders": sorted(pinned_providers),
        "collapsedGroups": sorted(collapsed_groups),
    });
    let Ok(text) = serde_json::to_string_pretty(&body) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

fn is_effort_config_option(option: &AcpConfigOption) -> bool {
    let id = option.id.to_ascii_lowercase();
    let name = option.name.to_ascii_lowercase();
    id.contains("effort")
        || id.contains("thought")
        || name.contains("effort")
        || name.contains("thinking")
        || name.contains("reasoning")
}

fn parse_chat_mode(raw: &str) -> Option<ChatMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "agent" => Some(ChatMode::Agent),
        "ask" => Some(ChatMode::Ask),
        "edit" => Some(ChatMode::Edit),
        "plan" => Some(ChatMode::Plan),
        _ => None,
    }
}

fn semantic_ok(palette: &ThemePalette) -> Color32 {
    if palette.dark {
        Color32::from_rgb(76, 195, 138)
    } else {
        Color32::from_rgb(21, 128, 61)
    }
}

fn semantic_err(palette: &ThemePalette) -> Color32 {
    if palette.dark {
        Color32::from_rgb(244, 135, 113)
    } else {
        Color32::from_rgb(185, 28, 28)
    }
}

fn semantic_warn(palette: &ThemePalette) -> Color32 {
    if palette.dark {
        Color32::from_rgb(245, 185, 66)
    } else {
        Color32::from_rgb(161, 98, 7)
    }
}

fn render_hint_pill(ui: &mut egui::Ui, key: &str, label: &str, palette: &ThemePalette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        egui::Frame::none()
            .fill(palette.elevated)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(3.0))
            .inner_margin(egui::Margin::symmetric(4.0, 0.5))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(key)
                        .size(10.0)
                        .monospace()
                        .color(palette.accent_bright),
                );
            });
        ui.label(RichText::new(label).size(10.5).color(palette.muted));
    });
}

fn render_context_usage_ring(
    ui: &mut egui::Ui,
    ratio: f32,
    active_col: Color32,
    palette: &ThemePalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let painter = ui.painter_at(rect);
    let center = rect.center();
    let radius = 5.5_f32;
    painter.circle_stroke(center, radius, Stroke::new(1.8_f32, palette.border));
    let clamped = ratio.clamp(0.02, 1.0);
    let segments = 24usize;
    let start_angle = -std::f32::consts::FRAC_PI_2;
    let sweep = std::f32::consts::TAU * clamped;
    let pts: Vec<Pos2> = (0..=segments)
        .map(|i| {
            let a = start_angle + sweep * (i as f32 / segments as f32);
            Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect();
    if pts.len() >= 2 {
        painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, active_col)));
    }
    resp
}

fn paint_star_icon(
    painter: &egui::Painter,
    center: Pos2,
    outer_r: f32,
    color: Color32,
    filled: bool,
) {
    let inner_r = outer_r * 0.44;
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        pts.push(Pos2::new(
            center.x + r * angle.cos(),
            center.y + r * angle.sin(),
        ));
    }
    if filled {
        let mut mesh = egui::Mesh::default();
        let c_idx = mesh.vertices.len() as u32;
        mesh.colored_vertex(center, color);
        for p in &pts {
            mesh.colored_vertex(*p, color);
        }
        for i in 0..10u32 {
            let next = (i + 1) % 10;
            mesh.add_triangle(c_idx, c_idx + 1 + i, c_idx + 1 + next);
        }
        painter.add(egui::Shape::mesh(mesh));
    } else {
        painter.add(egui::Shape::closed_line(pts, Stroke::new(1.15_f32, color)));
    }
}

fn render_shimmer_text(ui: &mut egui::Ui, text: &str, size: f32, palette: &ThemePalette) {
    let t = ui.ctx().input(|i| i.time);
    ui.ctx().request_repaint_after(Duration::from_millis(33));
    let mut job = LayoutJob::default();
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len().max(1) as f32;
    let sweep = ((t * 1.45) % 1.6) as f32 - 0.3;
    let base = palette.muted;
    let hi = if palette.dark {
        Color32::WHITE
    } else {
        palette.accent
    };
    for (i, ch) in chars.iter().enumerate() {
        let pos = i as f32 / len;
        let dist = ((pos - sweep).abs() * 3.5).min(1.0);
        let boost = ((1.0 - dist) * std::f32::consts::FRAC_PI_2).sin().powi(2);
        let r = (base.r() as f32 + (hi.r() as f32 - base.r() as f32) * boost) as u8;
        let g = (base.g() as f32 + (hi.g() as f32 - base.g() as f32) * boost) as u8;
        let b = (base.b() as f32 + (hi.b() as f32 - base.b() as f32) * boost) as u8;
        let mut buf = [0u8; 4];
        job.append(
            ch.encode_utf8(&mut buf),
            0.0,
            TextFormat {
                font_id: FontId::proportional(size),
                color: Color32::from_rgb(r, g, b),
                italics: true,
                ..Default::default()
            },
        );
    }
    ui.label(job);
}

fn render_removable_chip(
    ui: &mut egui::Ui,
    icon: UiIcon,
    text: &str,
    tooltip: &str,
    bg: Color32,
    fg: Color32,
    palette: &ThemePalette,
) -> (bool, bool) {
    let mut clicked = false;
    let mut removed = false;
    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .rounding(Rounding::same(4.0))
        .inner_margin(egui::Margin::symmetric(5.0, 2.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let (ic_r, ic_resp) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::click());
                paint_ui_icon(&ui.painter_at(ic_r), ic_r.center(), icon, fg, 0.72);
                let lbl = ui
                    .add(
                        egui::Label::new(RichText::new(text).size(10.5).color(fg))
                            .sense(Sense::click()),
                    )
                    .on_hover_text(tooltip);
                let body = ic_resp.union(lbl);
                if body.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if body.clicked() {
                    clicked = true;
                }
                let (x_r, x_resp) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::click());
                paint_ui_icon(
                    &ui.painter_at(x_r),
                    x_r.center(),
                    UiIcon::Close,
                    if x_resp.hovered() {
                        semantic_err(palette)
                    } else {
                        palette.muted
                    },
                    0.65,
                );
                if x_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if x_resp.clicked() {
                    removed = true;
                }
            });
        });
    (clicked, removed)
}

#[allow(clippy::too_many_arguments)]
fn render_thinking_card(
    ui: &mut egui::Ui,
    msg_idx: usize,
    part_idx: usize,
    thinking: &str,
    is_streaming_thought: bool,
    duration_ms: Option<u64>,
    live_elapsed_secs: u64,
    should_auto_collapse: bool,
    auto_collapsed_set: &mut HashSet<(usize, usize)>,
    palette: &ThemePalette,
    workspace_root: &Path,
    extra_actions: &mut Vec<ChatExtraAction>,
) {
    let collapse_id = ui.make_persistent_id(("thinking_card", msg_idx, part_idx));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        collapse_id,
        is_streaming_thought,
    );
    if should_auto_collapse && auto_collapsed_set.insert((msg_idx, part_idx)) {
        state.set_open(false);
    }

    let header_label = if is_streaming_thought {
        if live_elapsed_secs > 0 {
            format!("Thinking... {live_elapsed_secs}s")
        } else {
            "Thinking...".to_string()
        }
    } else if let Some(ms) = duration_ms {
        let secs = ms / 1000;
        if secs == 0 {
            "Thought for <1s".to_string()
        } else {
            format!("Thought for {secs}s")
        }
    } else {
        "Thought process".to_string()
    };

    let (card_stroke, anim_time) = if is_streaming_thought {
        let t = ui.ctx().input(|i| i.time);
        ui.ctx().request_repaint_after(Duration::from_millis(33));
        let pulse = 0.5 + 0.5 * (t * 4.5).sin() as f32;
        let b = palette.border;
        let a = palette.accent_bright;
        let lerp = |x: u8, y: u8| -> u8 {
            ((x as f32) + ((y as f32) - (x as f32)) * pulse).round() as u8
        };
        let col = Color32::from_rgb(lerp(b.r(), a.r()), lerp(b.g(), a.g()), lerp(b.b(), a.b()));
        (Stroke::new(1.25_f32, col), Some(t))
    } else {
        (Stroke::new(1.0_f32, palette.border), None)
    };

    egui::Frame::none()
        .fill(palette.elevated)
        .stroke(card_stroke)
        .rounding(Rounding::same(5.0))
        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
        .show(ui, |ui| {
            if let Some(t) = anim_time {
                let (prog_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
                draw_indeterminate_progress_bar(ui.painter_at(prog_rect), prog_rect, t, palette);
                ui.add_space(2.0);
            }
            state
                .show_header(ui, |ui| {
                    ui.horizontal(|ui| {
                        if is_streaming_thought {
                            ui.spinner();
                            render_shimmer_text(ui, &header_label, 11.0, palette);
                        } else {
                            ui.label(
                                RichText::new(&header_label)
                                    .size(11.0)
                                    .color(palette.muted)
                                    .italics(),
                            );
                        }
                    });
                })
                .body(|ui| {
                    ScrollArea::vertical()
                        .id_salt(("thinking_body_scroll", msg_idx, part_idx))
                        .max_height(180.0)
                        .stick_to_bottom(is_streaming_thought)
                        .show(ui, |ui| {
                            render_inline_prose(
                                ui,
                                thinking.trim(),
                                workspace_root,
                                palette,
                                extra_actions,
                            );
                        });
                });
        });
}

fn tool_icon(name: &str) -> UiIcon {
    match name {
        "read_file" | "open_file" | "view_image" => UiIcon::GoToFile,
        "write_file" | "edit_file" | "multi_edit" | "apply_patch" | "move_file"
        | "create_directory" => UiIcon::CodeContext,
        "delete_file" => UiIcon::Trash,
        "find_files" | "grep_search" | "workspace_search" | "semantic_search"
        | "search_symbols" | "find_test_files" => UiIcon::Search,
        "list_directory" | "read_project_structure" => UiIcon::ListTree,
        "run_command" | "run_tests" | "get_terminal_output" | "send_to_terminal"
        | "kill_terminal" => UiIcon::TerminalPrompt,
        "git_status" | "git_diff" | "git_log" | "code_review" => UiIcon::GitBranch,
        "get_diagnostics" => UiIcon::WarningTriangle,
        "web_fetch" | "web_search" => UiIcon::Endpoint,
        "manage_todo_list" => UiIcon::Check,
        "create_checkpoint" | "list_checkpoints" | "restore_checkpoint" => UiIcon::History,
        "memory" | "list_skills_and_rules" => UiIcon::Bookmark,
        "ask_user" | "switch_agent" | "run_subagent" => UiIcon::Layers,
        _ => UiIcon::Gear,
    }
}

fn tool_natural_title(tool: &ToolRunCard) -> String {
    let args_val: Value = serde_json::from_str(&tool.args_full).unwrap_or(Value::Null);
    let short_path = |raw: &str| -> String {
        let norm = raw.replace('\\', "/");
        if norm.len() > 38 {
            norm.rsplit('/').next().unwrap_or(&norm).to_string()
        } else {
            norm
        }
    };
    let path_arg = args_val
        .get("path")
        .or_else(|| args_val.get("file_path"))
        .or_else(|| args_val.get("filePath"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    match tool.name.as_str() {
        "read_file" => format!("Read {}", short_path(path_arg)),
        "write_file" => format!("Wrote {}", short_path(path_arg)),
        "edit_file" => format!("Edited {}", short_path(path_arg)),
        "multi_edit" => {
            if !path_arg.is_empty() {
                format!("Multi-edited {}", short_path(path_arg))
            } else {
                let n = args_val
                    .get("replacements")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                format!("Multi-edited {n} replacement(s)")
            }
        }
        "apply_patch" => "Applied patch".to_string(),
        "delete_file" => format!("Deleted {}", short_path(path_arg)),
        "create_directory" => format!("Created folder {}", short_path(path_arg)),
        "move_file" => {
            let from = args_val.get("from").and_then(|v| v.as_str()).unwrap_or("");
            let to = args_val.get("to").and_then(|v| v.as_str()).unwrap_or("");
            format!("Moved {} -> {}", short_path(from), short_path(to))
        }
        "open_file" => format!("Opened {}", short_path(path_arg)),
        "view_image" => format!("Inspected image {}", short_path(path_arg)),
        "list_directory" => format!(
            "Listed {}",
            if path_arg.is_empty() { "." } else { path_arg }
        ),
        "read_project_structure" => "Scanned project structure".to_string(),
        "find_files" => {
            let q = args_val.get("query").and_then(|v| v.as_str()).unwrap_or("");
            format!("Found files \"{q}\"")
        }
        "grep_search" => {
            let q = args_val.get("query").and_then(|v| v.as_str()).unwrap_or("");
            format!("Searched \"{q}\"")
        }
        "workspace_search" | "semantic_search" => {
            let q = args_val.get("query").and_then(|v| v.as_str()).unwrap_or("");
            format!("Workspace search \"{q}\"")
        }
        "search_symbols" => {
            let q = args_val.get("query").and_then(|v| v.as_str()).unwrap_or("");
            format!("Symbols matching \"{q}\"")
        }
        "find_test_files" => "Located test files".to_string(),
        "run_command" => {
            let cmd = args_val
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let short: String = cmd.chars().take(36).collect();
            format!("Ran {short}")
        }
        "run_tests" => {
            let filter = args_val
                .get("filter")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if filter.is_empty() {
                "Ran tests".to_string()
            } else {
                format!("Ran tests ({filter})")
            }
        }
        "get_terminal_output" => "Read terminal output".to_string(),
        "send_to_terminal" => "Sent input to terminal".to_string(),
        "kill_terminal" => "Stopped background terminal".to_string(),
        "git_status" => "Checked git status".to_string(),
        "git_diff" => {
            if !path_arg.is_empty() {
                format!("Checked git diff ({})", short_path(path_arg))
            } else {
                "Checked git diff".to_string()
            }
        }
        "git_log" => "Inspected git log".to_string(),
        "code_review" => "Reviewed code changes".to_string(),
        "get_diagnostics" => {
            if !path_arg.is_empty() {
                format!("Checked diagnostics ({})", short_path(path_arg))
            } else {
                "Checked workspace diagnostics".to_string()
            }
        }
        "manage_todo_list" => "Updated task plan".to_string(),
        "web_fetch" => {
            let url = args_val.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let short: String = url.chars().take(34).collect();
            if short.is_empty() {
                "Fetched web pages".to_string()
            } else {
                format!("Fetched {short}")
            }
        }
        "web_search" => {
            let q = args_val.get("query").and_then(|v| v.as_str()).unwrap_or("");
            format!("Web search \"{q}\"")
        }
        "memory" => {
            let cmd = args_val
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("view");
            format!("Memory ({cmd})")
        }
        "create_checkpoint" => "Created checkpoint".to_string(),
        "list_checkpoints" => "Listed checkpoints".to_string(),
        "restore_checkpoint" => "Restored checkpoint".to_string(),
        "ask_user" => "Asked user".to_string(),
        "switch_agent" => {
            let m = args_val.get("mode").and_then(|v| v.as_str()).unwrap_or("");
            format!("Switched mode to {m}")
        }
        "list_skills_and_rules" => "Listed skills and rules".to_string(),
        "run_subagent" => {
            let role = args_val
                .get("role")
                .and_then(|v| v.as_str())
                .unwrap_or("subagent");
            format!("Delegated to {role}")
        }
        other => other.to_string(),
    }
}

fn format_duration_short(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else {
        format!("{:.1}s", (ms as f64) / 1000.0)
    }
}

fn render_tool_card(
    ui: &mut egui::Ui,
    msg_idx: usize,
    tool_idx: usize,
    tool: &ToolRunCard,
    workspace_root: &Path,
    palette: &ThemePalette,
    extra_actions: &mut Vec<ChatExtraAction>,
) {
    let collapse_id = ui.make_persistent_id(("tool_card", msg_idx, tool_idx));
    let state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        collapse_id,
        false,
    );
    let title = tool_natural_title(tool);
    let is_edit_tool = matches!(
        tool.name.as_str(),
        "write_file" | "edit_file" | "multi_edit" | "apply_patch" | "delete_file" | "move_file"
    );

    let (card_stroke, anim_time) = if !tool.finished {
        let t = ui.ctx().input(|i| i.time);
        ui.ctx().request_repaint_after(Duration::from_millis(33));
        let pulse = 0.5 + 0.5 * (t * 4.5).sin() as f32;
        let b = palette.border;
        let a = palette.accent_bright;
        let lerp = |x: u8, y: u8| -> u8 {
            ((x as f32) + ((y as f32) - (x as f32)) * pulse).round() as u8
        };
        let col = Color32::from_rgb(lerp(b.r(), a.r()), lerp(b.g(), a.g()), lerp(b.b(), a.b()));
        (Stroke::new(1.25_f32, col), Some(t))
    } else {
        (Stroke::new(1.0_f32, palette.border), None)
    };

    egui::Frame::none()
        .fill(palette.elevated)
        .stroke(card_stroke)
        .rounding(Rounding::same(5.0))
        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
        .show(ui, |ui| {
            if let Some(t) = anim_time {
                let (prog_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
                draw_indeterminate_progress_bar(ui.painter_at(prog_rect), prog_rect, t, palette);
                ui.add_space(2.0);
            }
            state
                .show_header(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if !tool.finished {
                            ui.spinner();
                        } else {
                            let (st_icon, st_col) = if tool.ok {
                                (UiIcon::PassFilled, semantic_ok(palette))
                            } else {
                                (UiIcon::ErrorCircle, semantic_err(palette))
                            };
                            let (sr, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                            paint_ui_icon(&ui.painter_at(sr), sr.center(), st_icon, st_col, 0.85);
                        }
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                        paint_ui_icon(
                            &ui.painter_at(ir),
                            ir.center(),
                            tool_icon(&tool.name),
                            palette.muted,
                            0.82,
                        );
                        ui.label(RichText::new(&title).size(11.0).color(palette.text));

                        if let Some(ref fp) = tool.file_path {
                            let base = fp.rsplit(['/', '\\']).next().unwrap_or(fp);
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(base)
                                        .size(10.0)
                                        .monospace()
                                        .color(palette.accent_bright),
                                )
                                .on_hover_text(format!("Open {fp}"))
                                .clicked()
                            {
                                if let Ok(abs) = resolve_workspace_path(workspace_root, fp) {
                                    extra_actions.push(ChatExtraAction::OpenFile(abs));
                                }
                            }
                        }

                        if is_edit_tool && (tool.added_lines > 0 || tool.removed_lines > 0) {
                            if tool.added_lines > 0 {
                                ui.label(
                                    RichText::new(format!("+{}", tool.added_lines))
                                        .size(10.0)
                                        .monospace()
                                        .color(semantic_ok(palette)),
                                );
                            }
                            if tool.removed_lines > 0 {
                                ui.label(
                                    RichText::new(format!("-{}", tool.removed_lines))
                                        .size(10.0)
                                        .monospace()
                                        .color(semantic_err(palette)),
                                );
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let dur_txt = if let Some(ms) = tool.elapsed_ms {
                                format_duration_short(ms)
                            } else if tool.started_at_ms > 0 {
                                let live_ms = now_epoch_ms().saturating_sub(tool.started_at_ms);
                                ui.ctx().request_repaint_after(Duration::from_millis(120));
                                format_duration_short(live_ms)
                            } else {
                                String::new()
                            };
                            if !dur_txt.is_empty() {
                                ui.label(
                                    RichText::new(dur_txt)
                                        .size(9.5)
                                        .monospace()
                                        .color(palette.muted),
                                );
                            }
                        });
                    });
                })
                .body(|ui| {
                    let diff_lines = if is_edit_tool {
                        extract_tool_diff_lines(&tool.name, &tool.args_full, &tool.summary)
                    } else {
                        Vec::new()
                    };
                    if !diff_lines.is_empty() {
                        ui.label(
                            RichText::new("Diff")
                                .size(9.5)
                                .color(palette.muted)
                                .strong(),
                        );
                        egui::Frame::none()
                            .fill(palette.editor)
                            .rounding(Rounding::same(4.0))
                            .inner_margin(egui::Margin::same(5.0))
                            .show(ui, |ui| {
                                ScrollArea::both()
                                    .id_salt(("tool_diff", msg_idx, tool_idx))
                                    .max_height(160.0)
                                    .show(ui, |ui| {
                                        let mut job = LayoutJob::default();
                                        let font = FontId::monospace(10.2);
                                        for (prefix, line) in diff_lines.iter().take(120) {
                                            let (col, bg) = match prefix {
                                                '+' => (
                                                    semantic_ok(palette),
                                                    Color32::from_rgba_unmultiplied(
                                                        semantic_ok(palette).r(),
                                                        semantic_ok(palette).g(),
                                                        semantic_ok(palette).b(),
                                                        22,
                                                    ),
                                                ),
                                                '-' => (
                                                    semantic_err(palette),
                                                    Color32::from_rgba_unmultiplied(
                                                        semantic_err(palette).r(),
                                                        semantic_err(palette).g(),
                                                        semantic_err(palette).b(),
                                                        22,
                                                    ),
                                                ),
                                                '@' => (palette.accent_bright, Color32::TRANSPARENT),
                                                _ => (palette.muted, Color32::TRANSPARENT),
                                            };
                                            let formatted = if *prefix == '@' {
                                                format!("{line}\n")
                                            } else {
                                                format!("{prefix} {line}\n")
                                            };
                                            let mut fmt = TextFormat::simple(font.clone(), col);
                                            fmt.background = bg;
                                            job.append(&formatted, 0.0, fmt);
                                        }
                                        ui.add(egui::Label::new(job).selectable(true));
                                    });
                            });
                        ui.add_space(4.0);
                    } else if !tool.args_full.trim().is_empty() && tool.args_full.trim() != "{}" {
                        let pretty_args = serde_json::from_str::<Value>(&tool.args_full)
                            .ok()
                            .and_then(|v| serde_json::to_string_pretty(&v).ok())
                            .unwrap_or_else(|| tool.args_full.clone());
                        ui.label(
                            RichText::new("Input")
                                .size(9.5)
                                .color(palette.muted)
                                .strong(),
                        );
                        egui::Frame::none()
                            .fill(palette.editor)
                            .rounding(Rounding::same(4.0))
                            .inner_margin(egui::Margin::same(5.0))
                            .show(ui, |ui| {
                                ScrollArea::vertical()
                                    .id_salt(("tool_args", msg_idx, tool_idx))
                                    .max_height(100.0)
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(pretty_args)
                                                    .monospace()
                                                    .size(10.0)
                                                    .color(palette.muted),
                                            )
                                            .wrap()
                                            .selectable(true),
                                        );
                                    });
                            });
                        ui.add_space(4.0);
                    }
                    ui.label(
                        RichText::new("Output")
                            .size(9.5)
                            .color(palette.muted)
                            .strong(),
                    );
                    egui::Frame::none()
                        .fill(palette.editor)
                        .rounding(Rounding::same(4.0))
                        .inner_margin(egui::Margin::same(5.0))
                        .show(ui, |ui| {
                            ScrollArea::vertical()
                                .id_salt(("tool_out", msg_idx, tool_idx))
                                .max_height(200.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&tool.summary)
                                                .monospace()
                                                .size(10.2)
                                                .color(if tool.ok {
                                                    palette.text
                                                } else {
                                                    semantic_err(palette)
                                                }),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                });
                        });
                });
        });
    ui.add_space(3.0);
}

pub fn resolve_workspace_path(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let norm_root = crate::explorer::canonical_clean(root).unwrap_or_else(|_| root.to_path_buf());
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "." {
        return Ok(norm_root);
    }
    let candidate = Path::new(trimmed);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        norm_root.join(candidate)
    };
    let mut normalized = PathBuf::new();
    for comp in joined.components() {
        match comp {
            Component::ParentDir => {
                if !normalized.pop() {
                    return Err("Path escapes workspace root".to_string());
                }
            }
            Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    if !normalized.starts_with(&norm_root) {
        return Err("Access outside active workspace is blocked".to_string());
    }
    if normalized.exists() {
        if let Ok(canon) = crate::explorer::canonical_clean(&normalized) {
            if !canon.starts_with(&norm_root) {
                return Err("Symlink outside active workspace is blocked".to_string());
            }
            return Ok(canon);
        }
    } else {
        let mut anc = normalized.parent();
        while let Some(p) = anc {
            if p.exists() {
                if let Ok(canon) = crate::explorer::canonical_clean(p) {
                    if !canon.starts_with(&norm_root) {
                        return Err("Target ancestor escapes active workspace".to_string());
                    }
                }
                break;
            }
            anc = p.parent();
        }
    }
    Ok(normalized)
}

pub fn load_workspace_rules(root: &Path, active_rel: Option<&str>) -> (String, usize) {
    let mut loader = RuleLoader::new();
    let dot_rules = root.join(".dardcorrules");
    if dot_rules.is_file() {
        if let Ok(content) = std::fs::read_to_string(&dot_rules) {
            loader.add_rule(RuleItem {
                name: ".dardcorrules".to_string(),
                source_path: dot_rules,
                content,
                always_apply: true,
                globs: Vec::new(),
            });
        }
    }
    loader.discover_from_workspace(root);
    let count = loader.get_rules().len();
    let prompt = loader.format_rules_prompt(active_rel);
    (prompt, count)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdSpan {
    Text(String),
    Code(String),
    Bold(String),
    Italic(String),
    BoldItalic(String),
    Strikethrough(String),
    Link { label: String, url: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownTable {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn parse_markdown_inline_spans(text: &str) -> Vec<MdSpan> {
    let mut spans = Vec::new();
    let mut buf = String::new();
    let mut i = 0usize;

    let flush_text = |buf: &mut String, spans: &mut Vec<MdSpan>| {
        if !buf.is_empty() {
            spans.push(MdSpan::Text(std::mem::take(buf)));
        }
    };

    while i < text.len() {
        let rest = &text[i..];
        if let Some(after_bt) = rest.strip_prefix('`') {
            if let Some(end) = after_bt.find('`') {
                flush_text(&mut buf, &mut spans);
                spans.push(MdSpan::Code(after_bt[..end].to_string()));
                i += end + 2;
                continue;
            }
        }
        if let Some(after_lb) = rest.strip_prefix('[') {
            if let Some(close_br) = after_lb.find(']') {
                let after_br = &after_lb[close_br + 1..];
                if let Some(after_open) = after_br.strip_prefix('(') {
                    if let Some(close_par) = after_open.find(')') {
                        let label = &after_lb[..close_br];
                        let url = after_open[..close_par].trim();
                        if !label.is_empty() && !url.is_empty() {
                            flush_text(&mut buf, &mut spans);
                            spans.push(MdSpan::Link {
                                label: label.to_string(),
                                url: url.to_string(),
                            });
                            i += close_br + 2 + 1 + close_par + 1;
                            continue;
                        }
                    }
                }
            }
        }
        if let Some(after_bi) = rest.strip_prefix("***") {
            if let Some(end) = after_bi.find("***") {
                if end > 0 {
                    flush_text(&mut buf, &mut spans);
                    spans.push(MdSpan::BoldItalic(after_bi[..end].to_string()));
                    i += end + 6;
                    continue;
                }
            }
        }
        if let Some(after_b) = rest.strip_prefix("**") {
            if let Some(end) = after_b.find("**") {
                if end > 0 {
                    flush_text(&mut buf, &mut spans);
                    spans.push(MdSpan::Bold(after_b[..end].to_string()));
                    i += end + 4;
                    continue;
                }
            }
        }
        if let Some(after_st) = rest.strip_prefix("~~") {
            if let Some(end) = after_st.find("~~") {
                if end > 0 {
                    flush_text(&mut buf, &mut spans);
                    spans.push(MdSpan::Strikethrough(after_st[..end].to_string()));
                    i += end + 4;
                    continue;
                }
            }
        }
        if !rest.starts_with("**") {
            if let Some(after_it) = rest.strip_prefix('*') {
                if let Some(end) = after_it.find('*') {
                    if end > 0 && !after_it[..end].starts_with(' ') {
                        flush_text(&mut buf, &mut spans);
                        spans.push(MdSpan::Italic(after_it[..end].to_string()));
                        i += end + 2;
                        continue;
                    }
                }
            }
        }
        if let Some(after_ub) = rest.strip_prefix("__") {
            if let Some(end) = after_ub.find("__") {
                if end > 0 {
                    flush_text(&mut buf, &mut spans);
                    spans.push(MdSpan::Bold(after_ub[..end].to_string()));
                    i += end + 4;
                    continue;
                }
            }
        }
        let prev_is_alnum = i > 0
            && text[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric());
        if !prev_is_alnum && !rest.starts_with("__") {
            if let Some(after_ui) = rest.strip_prefix('_') {
                if let Some(end) = after_ui.find('_') {
                    let next_after = after_ui[end + 1..].chars().next();
                    let next_is_alnum = next_after.is_some_and(|c| c.is_alphanumeric());
                    if end > 0 && !after_ui[..end].starts_with(' ') && !next_is_alnum {
                        flush_text(&mut buf, &mut spans);
                        spans.push(MdSpan::Italic(after_ui[..end].to_string()));
                        i += end + 2;
                        continue;
                    }
                }
            }
        }
        let ch = rest.chars().next().unwrap();
        buf.push(ch);
        i += ch.len_utf8();
    }
    flush_text(&mut buf, &mut spans);
    spans
}

fn split_table_cells(line: &str) -> Vec<String> {
    let trimmed = line.trim();
    let stripped = trimmed
        .strip_prefix('|')
        .unwrap_or(trimmed)
        .strip_suffix('|')
        .unwrap_or(trimmed.strip_prefix('|').unwrap_or(trimmed));
    stripped
        .split('|')
        .map(|c| c.trim().to_string())
        .collect()
}

fn is_table_separator_line(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.contains('|') || !trimmed.contains('-') {
        return false;
    }
    let cells = split_table_cells(trimmed);
    !cells.is_empty()
        && cells.iter().all(|c| {
            let t = c.trim();
            !t.is_empty()
                && t.chars().all(|ch| matches!(ch, '-' | ':' | ' '))
                && t.contains('-')
        })
}

pub fn parse_markdown_table(lines: &[&str], start: usize) -> Option<(MarkdownTable, usize)> {
    if start + 1 >= lines.len() {
        return None;
    }
    let header_line = lines[start].trim();
    let sep_line = lines[start + 1].trim();
    if !header_line.contains('|') || !is_table_separator_line(sep_line) {
        return None;
    }
    let headers = split_table_cells(header_line);
    if headers.is_empty() {
        return None;
    }
    let mut rows = Vec::new();
    let mut idx = start + 2;
    while idx < lines.len() {
        let l = lines[idx].trim();
        if l.is_empty() || !l.contains('|') {
            break;
        }
        let mut cells = split_table_cells(l);
        cells.resize(headers.len(), String::new());
        rows.push(cells);
        idx += 1;
    }
    Some((MarkdownTable { headers, rows }, idx))
}

fn append_span_to_job(
    job: &mut LayoutJob,
    span: &MdSpan,
    base_size: f32,
    base_col: Color32,
    base_italics: bool,
    palette: &ThemePalette,
) {
    let strong_col = if palette.dark {
        Color32::WHITE
    } else {
        palette.text
    };
    let code_bg = if palette.dark {
        palette.panel
    } else {
        palette.elevated
    };
    match span {
        MdSpan::Text(s) => {
            job.append(
                s,
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_size),
                    color: base_col,
                    italics: base_italics,
                    ..Default::default()
                },
            );
        }
        MdSpan::Code(s) => {
            job.append(
                &format!(" {s} "),
                0.0,
                TextFormat {
                    font_id: FontId::monospace((base_size - 1.0).max(10.0)),
                    color: palette.accent_bright,
                    background: code_bg,
                    ..Default::default()
                },
            );
        }
        MdSpan::Bold(s) => {
            job.append(
                s,
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_size),
                    color: strong_col,
                    italics: base_italics,
                    ..Default::default()
                },
            );
        }
        MdSpan::Italic(s) => {
            job.append(
                s,
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_size),
                    color: base_col,
                    italics: true,
                    ..Default::default()
                },
            );
        }
        MdSpan::BoldItalic(s) => {
            job.append(
                s,
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_size),
                    color: strong_col,
                    italics: true,
                    ..Default::default()
                },
            );
        }
        MdSpan::Strikethrough(s) => {
            job.append(
                s,
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_size),
                    color: palette.muted,
                    italics: base_italics,
                    strikethrough: Stroke::new(1.0_f32, palette.muted),
                    ..Default::default()
                },
            );
        }
        MdSpan::Link { label, .. } => {
            job.append(
                label,
                0.0,
                TextFormat {
                    font_id: FontId::proportional(base_size),
                    color: palette.accent_bright,
                    underline: Stroke::new(1.0_f32, palette.accent_bright),
                    ..Default::default()
                },
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_inline_markdown_line(
    ui: &mut egui::Ui,
    prefix: Option<(&str, Color32)>,
    text: &str,
    base_size: f32,
    base_col: Color32,
    base_italics: bool,
    workspace_root: &Path,
    palette: &ThemePalette,
    extra_actions: &mut Vec<ChatExtraAction>,
) {
    let spans = parse_markdown_inline_spans(text);
    let has_link = spans.iter().any(|s| matches!(s, MdSpan::Link { .. }));
    if !has_link {
        let mut job = LayoutJob::default();
        if let Some((pfx, pcol)) = prefix {
            job.append(pfx, 0.0, TextFormat::simple(FontId::proportional(base_size), pcol));
        }
        for span in &spans {
            append_span_to_job(&mut job, span, base_size, base_col, base_italics, palette);
        }
        ui.add(egui::Label::new(job).wrap().selectable(true));
        return;
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if let Some((pfx, pcol)) = prefix {
            ui.label(RichText::new(pfx).size(base_size).color(pcol));
        }
        for span in &spans {
            if let MdSpan::Link { label, url } = span {
                let link_resp = ui
                    .add(
                        egui::Label::new(
                            RichText::new(label)
                                .size(base_size)
                                .color(palette.accent_bright)
                                .underline(),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_text(url);
                if link_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if link_resp.clicked() {
                    if url.starts_with("http://") || url.starts_with("https://") {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    } else if let Ok(abs) = resolve_workspace_path(workspace_root, url) {
                        if abs.is_file() {
                            extra_actions.push(ChatExtraAction::OpenFile(abs));
                        }
                    }
                }
            } else {
                let mut job = LayoutJob::default();
                append_span_to_job(&mut job, span, base_size, base_col, base_italics, palette);
                ui.add(egui::Label::new(job).selectable(true));
            }
        }
    });
}

fn parse_numbered_list_prefix(trimmed: &str) -> Option<(&str, &str)> {
    let dot = trimmed.find(". ")?;
    if dot == 0 || dot > 4 {
        return None;
    }
    let digits = &trimmed[..dot];
    if digits.chars().all(|c| c.is_ascii_digit()) {
        Some((&trimmed[..=dot], &trimmed[dot + 2..]))
    } else {
        None
    }
}

fn render_inline_prose(
    ui: &mut egui::Ui,
    text: &str,
    workspace_root: &Path,
    palette: &ThemePalette,
    extra_actions: &mut Vec<ChatExtraAction>,
) {
    let heading_col = if palette.dark {
        Color32::WHITE
    } else {
        palette.text
    };
    let lines: Vec<&str> = text.split('\n').collect();
    let mut i = 0usize;
    let mut table_seq = 0usize;
    while i < lines.len() {
        let raw_line = lines[i];
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            ui.add_space(4.0);
            i += 1;
            continue;
        }
        if let Some((table, next_i)) = parse_markdown_table(&lines, i) {
            table_seq += 1;
            egui::Frame::none()
                .fill(palette.editor)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(Rounding::same(5.0))
                .inner_margin(egui::Margin::same(6.0))
                .show(ui, |ui| {
                    ScrollArea::horizontal()
                        .id_salt(("md_table", table_seq, table.headers.len(), table.rows.len()))
                        .show(ui, |ui| {
                            egui::Grid::new(("md_table_grid", table_seq, i))
                                .striped(true)
                                .spacing(Vec2::new(12.0, 4.0))
                                .show(ui, |ui| {
                                    for h in &table.headers {
                                        render_inline_markdown_line(
                                            ui,
                                            None,
                                            h,
                                            11.5,
                                            heading_col,
                                            false,
                                            workspace_root,
                                            palette,
                                            extra_actions,
                                        );
                                    }
                                    ui.end_row();
                                    for row in &table.rows {
                                        for cell in row {
                                            render_inline_markdown_line(
                                                ui,
                                                None,
                                                cell,
                                                11.2,
                                                palette.text,
                                                false,
                                                workspace_root,
                                                palette,
                                                extra_actions,
                                            );
                                        }
                                        ui.end_row();
                                    }
                                });
                        });
                });
            ui.add_space(4.0);
            i = next_i;
            continue;
        }
        if trimmed == "---" || trimmed == "***" || trimmed == "___" {
            ui.separator();
            i += 1;
            continue;
        }
        if let Some(h6) = trimmed.strip_prefix("###### ") {
            render_inline_markdown_line(
                ui,
                None,
                h6,
                11.6,
                heading_col,
                false,
                workspace_root,
                palette,
                extra_actions,
            );
            ui.add_space(1.0);
            i += 1;
            continue;
        }
        if let Some(h5) = trimmed.strip_prefix("##### ") {
            render_inline_markdown_line(
                ui,
                None,
                h5,
                12.0,
                heading_col,
                false,
                workspace_root,
                palette,
                extra_actions,
            );
            ui.add_space(1.0);
            i += 1;
            continue;
        }
        if let Some(h4) = trimmed.strip_prefix("#### ") {
            render_inline_markdown_line(
                ui,
                None,
                h4,
                12.4,
                heading_col,
                false,
                workspace_root,
                palette,
                extra_actions,
            );
            ui.add_space(1.0);
            i += 1;
            continue;
        }
        if let Some(h3) = trimmed.strip_prefix("### ") {
            render_inline_markdown_line(
                ui,
                None,
                h3,
                13.0,
                heading_col,
                false,
                workspace_root,
                palette,
                extra_actions,
            );
            ui.add_space(2.0);
            i += 1;
            continue;
        }
        if let Some(h2) = trimmed.strip_prefix("## ") {
            render_inline_markdown_line(
                ui,
                None,
                h2,
                13.8,
                heading_col,
                false,
                workspace_root,
                palette,
                extra_actions,
            );
            ui.add_space(2.0);
            i += 1;
            continue;
        }
        if let Some(h1) = trimmed.strip_prefix("# ") {
            render_inline_markdown_line(
                ui,
                None,
                h1,
                14.8,
                heading_col,
                false,
                workspace_root,
                palette,
                extra_actions,
            );
            ui.add_space(3.0);
            i += 1;
            continue;
        }
        if let Some(quote) = trimmed.strip_prefix("> ") {
            egui::Frame::none()
                .fill(Color32::TRANSPARENT)
                .inner_margin(egui::Margin {
                    left: 8.0,
                    right: 2.0,
                    top: 1.0,
                    bottom: 1.0,
                })
                .show(ui, |ui| {
                    render_inline_markdown_line(
                        ui,
                        Some(("| ", palette.accent_bright)),
                        quote,
                        12.0,
                        palette.muted,
                        true,
                        workspace_root,
                        palette,
                        extra_actions,
                    );
                });
            i += 1;
            continue;
        }

        let leading_spaces = raw_line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum::<usize>();
        let indent_px = ((leading_spaces / 2).min(4) as f32) * 12.0;

        if let Some(rest) = trimmed
            .strip_prefix("- [x] ")
            .or_else(|| trimmed.strip_prefix("- [X] "))
        {
            ui.horizontal(|ui| {
                ui.add_space(indent_px);
                render_inline_markdown_line(
                    ui,
                    Some(("[x] ", semantic_ok(palette))),
                    rest,
                    12.2,
                    palette.muted,
                    false,
                    workspace_root,
                    palette,
                    extra_actions,
                );
            });
            i += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- [ ] ") {
            ui.horizontal(|ui| {
                ui.add_space(indent_px);
                render_inline_markdown_line(
                    ui,
                    Some(("[ ] ", palette.accent_bright)),
                    rest,
                    12.2,
                    palette.text,
                    false,
                    workspace_root,
                    palette,
                    extra_actions,
                );
            });
            i += 1;
            continue;
        }
        if let Some((num_pfx, rest)) = parse_numbered_list_prefix(trimmed) {
            let pfx_str = format!("  {num_pfx} ");
            ui.horizontal(|ui| {
                if indent_px > 0.0 {
                    ui.add_space(indent_px);
                }
                render_inline_markdown_line(
                    ui,
                    Some((&pfx_str, palette.accent_bright)),
                    rest,
                    12.4,
                    palette.text,
                    false,
                    workspace_root,
                    palette,
                    extra_actions,
                );
            });
            i += 1;
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            ui.horizontal(|ui| {
                if indent_px > 0.0 {
                    ui.add_space(indent_px);
                }
                render_inline_markdown_line(
                    ui,
                    Some(("  \u{2022} ", palette.accent_bright)),
                    rest,
                    12.4,
                    palette.text,
                    false,
                    workspace_root,
                    palette,
                    extra_actions,
                );
            });
            i += 1;
            continue;
        }

        render_inline_markdown_line(
            ui,
            None,
            trimmed,
            12.4,
            palette.text,
            false,
            workspace_root,
            palette,
            extra_actions,
        );
        i += 1;
    }
}

fn is_shell_language(lang: &str) -> bool {
    matches!(
        lang.trim().to_ascii_lowercase().as_str(),
        "bash" | "sh" | "shell" | "zsh" | "pwsh" | "powershell" | "cmd" | "bat" | "console"
    )
}

fn language_to_extension(lang: &str) -> &'static str {
    match lang.trim().to_ascii_lowercase().as_str() {
        "rust" | "rs" => "rs",
        "typescript" | "ts" => "ts",
        "tsx" => "tsx",
        "javascript" | "js" => "js",
        "jsx" => "jsx",
        "python" | "py" => "py",
        "go" => "go",
        "json" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "html" => "html",
        "css" => "css",
        "sql" => "sql",
        "markdown" | "md" => "md",
        "bash" | "sh" | "shell" => "sh",
        "powershell" | "pwsh" => "ps1",
        _ => "txt",
    }
}

enum MarkdownSegment {
    Prose(String),
    CodeBlock {
        index: usize,
        language: String,
        file_path: Option<String>,
        code: String,
        vulnerabilities: Vec<String>,
        streaming_unclosed: bool,
    },
}

fn split_markdown_and_code_blocks(text: &str) -> Vec<MarkdownSegment> {
    let mut segments = Vec::new();
    let mut prose_lines: Vec<&str> = Vec::new();
    let mut code_lines: Vec<&str> = Vec::new();
    let mut in_fence: Option<(&str, String, Option<String>)> = None;
    let mut block_idx = 0usize;

    let flush_prose = |prose_lines: &mut Vec<&str>, segments: &mut Vec<MarkdownSegment>| {
        if !prose_lines.is_empty() {
            let joined = prose_lines.join("\n");
            if !joined.trim().is_empty() {
                segments.push(MarkdownSegment::Prose(joined));
            }
            prose_lines.clear();
        }
    };

    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some((fence_marker, ref lang, ref fp)) = in_fence {
            if trimmed.starts_with(fence_marker) && trimmed.trim_matches(fence_marker.chars().next().unwrap()).is_empty() {
                let code = code_lines.join("\n");
                let extracted = CodeBlockProcessor::extract_blocks(&format!(
                    "{fence_marker}{lang}\n{code}\n{fence_marker}"
                ));
                let vulns = extracted
                    .first()
                    .map(|b| b.vulnerabilities.clone())
                    .unwrap_or_default();
                segments.push(MarkdownSegment::CodeBlock {
                    index: block_idx,
                    language: lang.clone(),
                    file_path: fp.clone(),
                    code,
                    vulnerabilities: vulns,
                    streaming_unclosed: false,
                });
                block_idx += 1;
                code_lines.clear();
                in_fence = None;
            } else {
                code_lines.push(line);
            }
        } else if let Some(after) = trimmed.strip_prefix("```").or_else(|| trimmed.strip_prefix("~~~"))
        {
            let marker = if trimmed.starts_with("```") { "```" } else { "~~~" };
            flush_prose(&mut prose_lines, &mut segments);
            let meta = after.trim();
            let lang = meta
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(':')
                .to_string();
            let fp = extract_fence_filepath(meta);
            in_fence = Some((marker, lang, fp));
        } else {
            prose_lines.push(line);
        }
    }

    if let Some((_, lang, fp)) = in_fence {
        let code = code_lines.join("\n");
        segments.push(MarkdownSegment::CodeBlock {
            index: block_idx,
            language: lang,
            file_path: fp,
            code,
            vulnerabilities: Vec::new(),
            streaming_unclosed: true,
        });
    } else {
        flush_prose(&mut prose_lines, &mut segments);
    }

    segments
}

fn extract_fence_filepath(meta: &str) -> Option<String> {
    let low = meta.to_ascii_lowercase();
    for key in ["filepath:", "file:", "path:"] {
        if let Some(pos) = low.find(key) {
            let after = meta[pos + key.len()..].trim();
            let fp = after
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(['"', '\'', '`']);
            if !fp.is_empty() {
                return Some(fp.to_string());
            }
        }
    }
    None
}

fn render_assistant_body(
    ui: &mut egui::Ui,
    scope_id: usize,
    text: &str,
    workspace_root: &Path,
    palette: &ThemePalette,
    events: &mut Vec<ChatEvent>,
    extra_actions: &mut Vec<ChatExtraAction>,
) {
    let segments = split_markdown_and_code_blocks(text);
    let code_theme = if palette.dark {
        CodeTheme::dark(11.5)
    } else {
        CodeTheme::light(11.5)
    };
    let now_time = ui.ctx().input(|i| i.time);

    for seg in segments {
        match seg {
            MarkdownSegment::Prose(prose) => {
                render_inline_prose(ui, &prose, workspace_root, palette, extra_actions);
                ui.add_space(4.0);
            }
            MarkdownSegment::CodeBlock {
                index,
                language,
                file_path,
                code,
                vulnerabilities,
                streaming_unclosed,
            } => {
                let copy_mem_id = ui.make_persistent_id(("code_copied_at", scope_id, index));
                let copied_at: Option<f64> = ui.ctx().data(|d| d.get_temp(copy_mem_id));
                let recently_copied = copied_at.is_some_and(|t| now_time - t < 1.5);
                if recently_copied {
                    ui.ctx().request_repaint_after(Duration::from_millis(120));
                }

                egui::Frame::none()
                    .fill(palette.editor)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let lang = if language.is_empty() {
                                "code"
                            } else {
                                &language
                            };
                            ui.label(
                                RichText::new(lang)
                                    .size(10.5)
                                    .color(palette.accent_bright)
                                    .monospace(),
                            );
                            if streaming_unclosed {
                                ui.spinner();
                            }
                            if let Some(ref fp) = file_path {
                                if ui
                                    .selectable_label(
                                        false,
                                        RichText::new(fp)
                                            .size(10.0)
                                            .color(palette.muted)
                                            .monospace(),
                                    )
                                    .on_hover_text(format!("Open {fp}"))
                                    .clicked()
                                {
                                    if let Ok(abs) = resolve_workspace_path(workspace_root, fp) {
                                        extra_actions.push(ChatExtraAction::OpenFile(abs));
                                    }
                                }
                            }
                            if !vulnerabilities.is_empty() {
                                ui.label(
                                    RichText::new(format!("! {}", vulnerabilities.len()))
                                        .size(10.0)
                                        .color(semantic_warn(palette))
                                        .strong(),
                                )
                                .on_hover_text(vulnerabilities.join("\n"));
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if is_shell_language(lang)
                                    && icon_button(
                                        ui,
                                        UiIcon::TerminalPrompt,
                                        palette.muted,
                                        palette.list_hover,
                                        "Run command in terminal",
                                    )
                                    .clicked()
                                {
                                    extra_actions
                                        .push(ChatExtraAction::RunTerminalCommand(code.clone()));
                                }
                                if icon_button(
                                    ui,
                                    UiIcon::NewFile,
                                    palette.muted,
                                    palette.list_hover,
                                    "Insert into new file",
                                )
                                .clicked()
                                {
                                    let ext = language_to_extension(lang);
                                    extra_actions.push(ChatExtraAction::OpenPlanDocument {
                                        title: format!("untitled.{ext}"),
                                        markdown: code.clone(),
                                    });
                                }
                                if icon_button(
                                    ui,
                                    UiIcon::ArrowLeft,
                                    palette.muted,
                                    palette.list_hover,
                                    "Insert at cursor",
                                )
                                .clicked()
                                {
                                    events.push(ChatEvent::InsertCode(code.clone()));
                                }
                                if icon_button(
                                    ui,
                                    UiIcon::Plus,
                                    palette.muted,
                                    palette.list_hover,
                                    "Apply code to file",
                                )
                                .clicked()
                                {
                                    extra_actions.push(ChatExtraAction::ApplyCode {
                                        code: code.clone(),
                                        file_path: file_path.clone(),
                                    });
                                }
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Diff")
                                                .size(9.5)
                                                .color(palette.accent_bright),
                                        )
                                        .fill(palette.elevated)
                                        .stroke(Stroke::new(1.0_f32, palette.border))
                                        .min_size(Vec2::new(28.0, 16.0)),
                                    )
                                    .on_hover_text("Apply in Editor (Diff Preview)")
                                    .clicked()
                                {
                                    let resolved = file_path.as_deref().and_then(|fp| {
                                        resolve_workspace_path(workspace_root, fp).ok()
                                    });
                                    extra_actions.push(build_apply_diff_preview(
                                        resolved.as_deref(),
                                        &code,
                                    ));
                                }
                                if recently_copied {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        let (cr, _) =
                                            ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                                        paint_ui_icon(
                                            &ui.painter_at(cr),
                                            cr.center(),
                                            UiIcon::Check,
                                            semantic_ok(palette),
                                            0.8,
                                        );
                                        ui.label(
                                            RichText::new("Copied")
                                                .size(10.0)
                                                .color(semantic_ok(palette)),
                                        );
                                    });
                                } else if icon_button(
                                    ui,
                                    UiIcon::Copy,
                                    palette.muted,
                                    palette.list_hover,
                                    "Copy code block",
                                )
                                .clicked()
                                {
                                    ui.ctx().data_mut(|d| d.insert_temp(copy_mem_id, now_time));
                                    events.push(ChatEvent::CopyText(code.clone()));
                                }
                            });
                        });
                        ui.separator();
                        let mut job = highlight(ui.ctx(), ui.style(), &code_theme, &code, &language);
                        job.wrap.max_width = f32::INFINITY;
                        ScrollArea::horizontal()
                            .id_salt(("code_blk", scope_id, index, code.len()))
                            .show(ui, |ui| {
                                ui.add(egui::Label::new(job).selectable(true));
                            });
                    });
                ui.add_space(4.0);
            }
        }
    }
}

fn is_composer_popup_active_with_prompts(
    prompt: &str,
    cached_files: &[PathBuf],
    workspace_root: &Path,
    workspace_prompts: &[WorkspacePromptCommand],
) -> bool {
    let trimmed = prompt.trim_start();
    if trimmed.starts_with('/') && !trimmed.contains('\n') && !trimmed.contains(' ') {
        let q = trimmed.to_ascii_lowercase();
        let builtin_match = BUILTIN_SLASH_COMMANDS
            .iter()
            .any(|(c, _)| c.to_ascii_lowercase().starts_with(&q));
        let custom_match = workspace_prompts
            .iter()
            .any(|p| p.command.to_ascii_lowercase().starts_with(&q));
        return builtin_match || custom_match;
    }
    let Some((_, q)) = active_at_mention(prompt) else {
        return false;
    };
    let q_low = q.to_ascii_lowercase();
    if q_low.is_empty()
        || ["file", "selection", "problems", "git", "terminal", "workspace"]
            .iter()
            .any(|tag| tag.starts_with(&q_low))
    {
        return true;
    }
    let file_query = q_low.strip_prefix("file:").unwrap_or(&q_low);
    cached_files.iter().any(|p| {
        let rel = p
            .strip_prefix(workspace_root)
            .unwrap_or(p)
            .to_string_lossy()
            .to_ascii_lowercase();
        file_query.is_empty() || rel.contains(file_query)
    })
}

#[cfg(test)]
#[cfg(test)]
fn is_composer_popup_active(prompt: &str, cached_files: &[PathBuf], workspace_root: &Path) -> bool {
    is_composer_popup_active_with_prompts(prompt, cached_files, workspace_root, &[])
}

fn active_at_mention(prompt: &str) -> Option<(usize, &str)> {
    let last_ws = prompt
        .rfind(|c: char| c.is_whitespace())
        .map(|i| i + 1)
        .unwrap_or(0);
    let token = &prompt[last_ws..];
    let query = token.strip_prefix('@')?;
    Some((last_ws, query))
}

fn format_tokens_short(tokens: usize) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", (tokens as f64) / 1_000_000.0)
    } else if tokens >= 1000 {
        format!("{:.1}k", (tokens as f64) / 1000.0)
    } else {
        tokens.to_string()
    }
}

pub fn build_apply_diff_preview(file_path: Option<&Path>, new_code: &str) -> ChatExtraAction {
    let mut diff_body = String::new();
    let title = if let Some(path) = file_path {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file");
        let old_text = std::fs::read_to_string(path).unwrap_or_default();
        diff_body.push_str(&format!("--- a/{name}\n+++ b/{name}\n"));
        for line in old_text.lines().take(200) {
            diff_body.push_str(&format!("-{line}\n"));
        }
        for line in new_code.lines() {
            diff_body.push_str(&format!("+{line}\n"));
        }
        format!("Preview: {name}")
    } else {
        diff_body.push_str("--- a/untitled\n+++ b/untitled\n");
        for line in new_code.lines() {
            diff_body.push_str(&format!("+{line}\n"));
        }
        "Preview: New Code".to_string()
    };
    ChatExtraAction::OpenDiff { title, diff_body }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn generate_session_id() -> String {
    let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("sess_{}_{}", now_epoch_ms(), seq)
}

fn sanitize_session_id(id: &str) -> String {
    let clean: String = id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(64)
        .collect();
    if clean.is_empty() {
        generate_session_id()
    } else {
        clean
    }
}

fn default_sessions_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    Some(home.join(".dardcor-code").join("chat-sessions"))
}

pub fn format_relative_time(timestamp_ms: u64, now_ms: u64) -> String {
    if timestamp_ms == 0 || now_ms <= timestamp_ms {
        return "Just now".to_string();
    }
    let diff_secs = (now_ms - timestamp_ms) / 1000;
    if diff_secs < 60 {
        "Just now".to_string()
    } else if diff_secs < 3600 {
        format!("{}m ago", diff_secs / 60)
    } else if diff_secs < 86_400 {
        format!("{}h ago", diff_secs / 3600)
    } else if diff_secs < 172_800 {
        "Yesterday".to_string()
    } else {
        format!("{}d ago", diff_secs / 86_400)
    }
}

pub fn save_session_to_dir(dir: &Path, session: &ArchivedSession) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let safe_id = sanitize_session_id(&session.id);
    let path = dir.join(format!("{safe_id}.json"));
    let msgs: Vec<Value> = session
        .messages
        .iter()
        .map(|m| {
            let tools: Vec<Value> = m
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "args_preview": t.args_preview,
                        "args_full": t.args_full,
                        "finished": t.finished,
                        "ok": t.ok,
                        "summary": t.summary,
                        "started_at_ms": t.started_at_ms,
                        "elapsed_ms": t.elapsed_ms,
                        "file_path": t.file_path,
                        "added_lines": t.added_lines,
                        "removed_lines": t.removed_lines,
                    })
                })
                .collect();
            let parts: Vec<Value> = m
                .parts
                .iter()
                .map(|p| match p {
                    ChatPart::Thinking { text, duration_ms } => json!({
                        "kind": "thinking",
                        "text": text,
                        "duration_ms": duration_ms,
                    }),
                    ChatPart::ToolCall(idx) => json!({
                        "kind": "tool",
                        "index": idx,
                    }),
                    ChatPart::Markdown(md) => json!({
                        "kind": "markdown",
                        "text": md,
                    }),
                })
                .collect();
            json!({
                "role": m.role,
                "content": m.content,
                "thinking": m.thinking,
                "thinking_duration_ms": m.thinking_duration_ms,
                "mode_tag": m.mode_tag,
                "tools": tools,
                "parts": parts,
            })
        })
        .collect();
    let payload = json!({
        "id": safe_id,
        "title": session.title,
        "updated_at_ms": session.updated_at_ms,
        "messages": msgs,
    });
    let text = serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn load_sessions_from_dir(dir: &Path) -> Vec<ArchivedSession> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut sessions = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let id = val
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .or_else(|| path.file_stem().and_then(|s| s.to_str()).map(str::to_owned))
            .unwrap_or_else(generate_session_id);
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("CHAT")
            .to_string();
        let updated_at_ms = val
            .get("updated_at_ms")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let mut messages = Vec::new();
        if let Some(arr) = val.get("messages").and_then(|v| v.as_array()) {
            for m in arr {
                let role = m
                    .get("role")
                    .and_then(|v| v.as_str())
                    .unwrap_or("assistant")
                    .to_string();
                let content = m
                    .get("content")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let thinking = m
                    .get("thinking")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let thinking_duration_ms = m.get("thinking_duration_ms").and_then(|v| v.as_u64());
                let mode_tag = m
                    .get("mode_tag")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let mut tools = Vec::new();
                if let Some(t_arr) = m.get("tools").and_then(|v| v.as_array()) {
                    for t in t_arr {
                        let args_preview = t
                            .get("args_preview")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let args_full = t
                            .get("args_full")
                            .and_then(|v| v.as_str())
                            .map(str::to_owned)
                            .unwrap_or_else(|| args_preview.clone());
                        tools.push(ToolRunCard {
                            name: t
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            args_preview,
                            args_full,
                            finished: t.get("finished").and_then(|v| v.as_bool()).unwrap_or(true),
                            ok: t.get("ok").and_then(|v| v.as_bool()).unwrap_or(true),
                            summary: t
                                .get("summary")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            started_at_ms: t
                                .get("started_at_ms")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0),
                            elapsed_ms: t.get("elapsed_ms").and_then(|v| v.as_u64()),
                            file_path: t
                                .get("file_path")
                                .and_then(|v| v.as_str())
                                .map(str::to_owned),
                            added_lines: t
                                .get("added_lines")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0) as usize,
                            removed_lines: t
                                .get("removed_lines")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0) as usize,
                        });
                    }
                }
                let mut parts = Vec::new();
                if let Some(p_arr) = m.get("parts").and_then(|v| v.as_array()) {
                    for p in p_arr {
                        match p.get("kind").and_then(|v| v.as_str()) {
                            Some("thinking") => {
                                let text = p
                                    .get("text")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                let duration_ms = p.get("duration_ms").and_then(|v| v.as_u64());
                                parts.push(ChatPart::Thinking { text, duration_ms });
                            }
                            Some("tool") => {
                                if let Some(idx) = p.get("index").and_then(|v| v.as_u64()) {
                                    parts.push(ChatPart::ToolCall(idx as usize));
                                }
                            }
                            Some("markdown") => {
                                let text = p
                                    .get("text")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                parts.push(ChatPart::Markdown(text));
                            }
                            _ => {}
                        }
                    }
                }
                messages.push(ChatMessage {
                    role,
                    content,
                    tools,
                    thinking,
                    thinking_duration_ms,
                    parts,
                    mode_tag,
                    handoffs: Vec::new(),
                    feedback: None,
                });
            }
        }
        if !messages.is_empty() {
            sessions.push(ArchivedSession {
                id,
                title,
                updated_at_ms,
                messages,
            });
        }
    }
    sessions.sort_by_key(|s| s.updated_at_ms);
    sessions
}

pub fn delete_session_in_dir(dir: &Path, id: &str) -> Result<(), String> {
    let safe_id = sanitize_session_id(id);
    let path = dir.join(format!("{safe_id}.json"));
    if path.exists() {
        std::fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn build_unified_diff(rel_path: &str, old: Option<&str>, new: Option<&str>) -> String {
    let old_lines: Vec<&str> = old.map(|s| s.lines().collect()).unwrap_or_default();
    let new_lines: Vec<&str> = new.map(|s| s.lines().collect()).unwrap_or_default();
    let mut out = format!("--- a/{rel_path}\n+++ b/{rel_path}\n");
    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix + prefix < old_lines.len()
        && suffix + prefix < new_lines.len()
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let ctx_before = prefix.saturating_sub(3);
    let old_end = (old_lines.len() - suffix + 3).min(old_lines.len());
    let new_end = (new_lines.len() - suffix + 3).min(new_lines.len());
    out.push_str(&format!(
        "@@ -{},{} +{},{} @@\n",
        ctx_before + 1,
        old_end.saturating_sub(ctx_before),
        ctx_before + 1,
        new_end.saturating_sub(ctx_before)
    ));
    for l in &old_lines[ctx_before..prefix] {
        out.push_str(&format!(" {l}\n"));
    }
    for l in &old_lines[prefix..old_lines.len() - suffix] {
        out.push_str(&format!("-{l}\n"));
    }
    for l in &new_lines[prefix..new_lines.len() - suffix] {
        out.push_str(&format!("+{l}\n"));
    }
    for l in &old_lines[old_lines.len() - suffix..old_end] {
        out.push_str(&format!(" {l}\n"));
    }
    out
}

fn is_scroll_at_bottom(offset_y: f32, content_height: f32, viewport_height: f32) -> bool {
    let max_scroll = (content_height - viewport_height).max(0.0);
    max_scroll <= 2.0 || offset_y >= max_scroll - 18.0
}

fn cycle_todo_status(status: TodoStatus) -> TodoStatus {
    match status {
        TodoStatus::NotStarted => TodoStatus::InProgress,
        TodoStatus::InProgress => TodoStatus::Completed,
        TodoStatus::Completed | TodoStatus::Cancelled => TodoStatus::NotStarted,
    }
}

fn extract_tool_diff_lines(tool_name: &str, args_full: &str, summary: &str) -> Vec<(char, String)> {
    let mut out = Vec::new();
    let parsed = serde_json::from_str::<Value>(args_full).ok();
    match tool_name {
        "edit_file" => {
            if let Some(ref val) = parsed {
                let old_s = val
                    .get("old_string")
                    .or_else(|| val.get("old_str"))
                    .or_else(|| val.get("search"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let new_s = val
                    .get("new_string")
                    .or_else(|| val.get("new_str"))
                    .or_else(|| val.get("replace"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                for line in old_s.lines().take(60) {
                    out.push(('-', line.to_string()));
                }
                for line in new_s.lines().take(60) {
                    out.push(('+', line.to_string()));
                }
            }
        }
        "multi_edit" => {
            if let Some(ref val) = parsed {
                if let Some(edits) = val.get("edits").and_then(|v| v.as_array()) {
                    for (idx, edit) in edits.iter().take(12).enumerate() {
                        if idx > 0 {
                            out.push(('@', format!("@@ edit {} @@", idx + 1)));
                        }
                        let old_s = edit
                            .get("old_string")
                            .or_else(|| edit.get("old_str"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let new_s = edit
                            .get("new_string")
                            .or_else(|| edit.get("new_str"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        for line in old_s.lines().take(25) {
                            out.push(('-', line.to_string()));
                        }
                        for line in new_s.lines().take(25) {
                            out.push(('+', line.to_string()));
                        }
                    }
                }
            }
        }
        "write_file" => {
            if let Some(ref val) = parsed {
                if let Some(content) = val.get("content").and_then(|v| v.as_str()) {
                    for line in content.lines().take(60) {
                        out.push(('+', line.to_string()));
                    }
                }
            }
        }
        "apply_patch" => {
            if let Some(ref val) = parsed {
                let patch = val
                    .get("patch")
                    .or_else(|| val.get("diff"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                for line in patch.lines().take(100) {
                    if line.starts_with("@@") {
                        out.push(('@', line.to_string()));
                    } else if let Some(rest) = line.strip_prefix('+') {
                        out.push(('+', rest.to_string()));
                    } else if let Some(rest) = line.strip_prefix('-') {
                        out.push(('-', rest.to_string()));
                    } else if let Some(rest) = line.strip_prefix(' ') {
                        out.push((' ', rest.to_string()));
                    }
                }
            }
        }
        "delete_file" => {
            if let Some(ref val) = parsed {
                if let Some(p) = val.get("path").and_then(|v| v.as_str()) {
                    out.push(('-', format!("Deleted {p}")));
                }
            }
        }
        "move_file" => {
            if let Some(ref val) = parsed {
                let from = val
                    .get("from")
                    .or_else(|| val.get("source"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let to = val
                    .get("to")
                    .or_else(|| val.get("destination"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !from.is_empty() {
                    out.push(('-', from.to_string()));
                }
                if !to.is_empty() {
                    out.push(('+', to.to_string()));
                }
            }
        }
        _ => {}
    }
    if out.is_empty() {
        for line in summary.lines().take(80) {
            if line.starts_with("@@") {
                out.push(('@', line.to_string()));
            } else if let Some(rest) = line.strip_prefix('+') {
                if !rest.starts_with("++") {
                    out.push(('+', rest.to_string()));
                }
            } else if let Some(rest) = line.strip_prefix('-') {
                if !rest.starts_with("--") {
                    out.push(('-', rest.to_string()));
                }
            }
        }
    }
    out
}

fn generate_semantic_title(user_text: &str) -> String {
    let first_line = user_text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let mut cleaned = first_line.trim().to_string();
    if let Some(rest) = cleaned.strip_prefix('/') {
        cleaned = rest.to_string();
    }
    let prefixes = [
        "please ",
        "can you ",
        "could you ",
        "help me ",
        "i need you to ",
        "let's ",
    ];
    loop {
        let lower = cleaned.to_ascii_lowercase();
        let mut matched = false;
        for p in prefixes {
            if lower.starts_with(p) {
                cleaned = cleaned[p.len()..].trim_start().to_string();
                matched = true;
                break;
            }
        }
        if !matched {
            break;
        }
    }
    let cleaned = cleaned.trim_end_matches(['!', '?', '.', ',', ':', ';']).trim();
    if cleaned.is_empty() {
        return "New Chat".to_string();
    }
    let small_words = ["a", "an", "and", "as", "at", "by", "for", "in", "of", "on", "or", "the", "to", "with"];
    let mut out = String::new();
    for (idx, word) in cleaned.split_whitespace().enumerate() {
        let next_len = if out.is_empty() {
            word.len()
        } else {
            out.len() + 1 + word.len()
        };
        if !out.is_empty() && next_len > 42 {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        let lower = word.to_ascii_lowercase();
        if idx > 0 && small_words.contains(&lower.as_str()) {
            out.push_str(&lower);
        } else if word.contains('.') || word.contains('/') || word.contains('_') {
            out.push_str(word);
        } else {
            let mut chars = word.chars();
            if let Some(first) = chars.next() {
                for up in first.to_uppercase() {
                    out.push(up);
                }
                out.push_str(&chars.as_str().to_ascii_lowercase());
            }
        }
    }
    if out.is_empty() {
        "New Chat".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_msg(role: &str, content: &str, mode_tag: &str) -> ChatMessage {
        ChatMessage {
            role: role.into(),
            content: content.into(),
            tools: Vec::new(),
            thinking: String::new(),
            thinking_duration_ms: None,
            parts: Vec::new(),
            mode_tag: mode_tag.into(),
            handoffs: Vec::new(),
            feedback: None,
        }
    }

    #[test]
    fn acp_model_disk_cache_round_trips_antigravity_models_and_effort() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("acp-models-cache.json");
        let mut state = ChatState::new();
        state.acp_models_cache.insert(
            "antigravity".to_string(),
            vec![
                AcpModelOption {
                    id: "gemini-4-neon-high".to_string(),
                    name: "Gemini 4 Neon (High)".to_string(),
                },
                AcpModelOption {
                    id: "gemini-4-carbon-low".to_string(),
                    name: "Gemini 4 Carbon (Low)".to_string(),
                },
            ],
        );
        state.acp_current_models.insert(
            "antigravity".to_string(),
            "gemini-4-neon-high".to_string(),
        );
        state.acp_effort_option_ids.insert(
            "antigravity".to_string(),
            "thought_level".to_string(),
        );
        state.acp_effort_options_cache.insert(
            "antigravity".to_string(),
            vec![
                ("low".to_string(), "Low".to_string()),
                ("high".to_string(), "High".to_string()),
            ],
        );
        state.acp_effort_current_cache.insert(
            "antigravity".to_string(),
            "high".to_string(),
        );
        state.acp_effort_defaults.insert(
            "antigravity".to_string(),
            "high".to_string(),
        );

        state.persist_acp_model_cache_to(&path);
        let loaded = load_acp_model_disk_cache_from(&path);

        assert_eq!(
            loaded.models.get("antigravity").map(|models| models.len()),
            Some(2)
        );
        assert_eq!(
            loaded
                .models
                .get("antigravity")
                .and_then(|models| models.first())
                .map(|model| model.id.as_str()),
            Some("gemini-4-neon-high")
        );
        assert_eq!(
            loaded.current_models.get("antigravity").map(String::as_str),
            Some("gemini-4-neon-high")
        );
        assert_eq!(
            loaded.effort_option_ids.get("antigravity").map(String::as_str),
            Some("thought_level")
        );
        assert_eq!(
            loaded.effort_options.get("antigravity").map(|options| options.len()),
            Some(2)
        );
        assert_eq!(
            loaded.effort_current.get("antigravity").map(String::as_str),
            Some("high")
        );
        assert_eq!(
            loaded.effort_defaults.get("antigravity").map(String::as_str),
            Some("high")
        );
    }

    #[test]
    fn retry_truncates_assistant_reply_without_duplicating_user_message() {
        let mut state = ChatState::new();
        state.messages = vec![
            mk_msg("user", "First question", "Agent"),
            mk_msg("assistant", "First answer", "Agent"),
            mk_msg("user", "Second question", "Agent"),
            mk_msg("assistant", "Second answer", "Agent"),
        ];
        let retried = state.prepare_retry_truncation(1);
        assert_eq!(retried.as_deref(), Some("First question"));
        assert_eq!(state.messages.len(), 1);
        assert_eq!(state.messages[0].role, "user");
        assert_eq!(state.messages[0].content, "First question");
    }

    #[test]
    fn persistent_sessions_roundtrip_and_restore_preserves_active_chat() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = ChatState::new();
        state.sessions_dir_override = Some(dir.path().to_path_buf());
        state.history_sessions.clear();

        state.thread_title = "SESSION ONE".into();
        state.messages.push(mk_msg("user", "Hello one", "Agent"));
        state.new_thread();
        assert_eq!(state.history_sessions.len(), 1);

        state.thread_title = "SESSION TWO".into();
        state.messages.push(mk_msg("user", "Hello two", "Ask"));
        assert!(state.restore_session(0));
        assert_eq!(state.thread_title, "SESSION ONE");
        assert_eq!(state.history_sessions.len(), 1);
        assert_eq!(state.history_sessions[0].title, "SESSION TWO");

        let loaded = load_sessions_from_dir(dir.path());
        assert_eq!(loaded.len(), 2);
        assert!(state.rename_history_session(0, "RENAMED TWO".into()));
        assert_eq!(state.history_sessions[0].title, "RENAMED TWO");
        assert!(state.delete_history_session(0));
        assert_eq!(load_sessions_from_dir(dir.path()).len(), 1);
    }

    #[test]
    fn blocks_path_traversal_outside_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let ok = resolve_workspace_path(dir.path(), "src/main.rs");
        assert!(ok.is_ok());
        let escaped = resolve_workspace_path(dir.path(), "../../etc/passwd");
        assert!(escaped.is_err());
    }

    #[test]
    fn parses_markdown_tables_and_rich_inline_formatting() {
        let spans = parse_markdown_inline_spans(
            "See *italic*, **bold**, ***both***, ~~old~~, `code`, and [Docs](https://dardcor.dev).",
        );
        assert!(spans.contains(&MdSpan::Italic("italic".into())));
        assert!(spans.contains(&MdSpan::Bold("bold".into())));
        assert!(spans.contains(&MdSpan::BoldItalic("both".into())));
        assert!(spans.contains(&MdSpan::Strikethrough("old".into())));
        assert!(spans.contains(&MdSpan::Code("code".into())));
        assert!(spans.contains(&MdSpan::Link {
            label: "Docs".into(),
            url: "https://dardcor.dev".into(),
        }));

        let md = "| Tool | Mode |\n| --- | ---: |\n| read_file | Ask |\n| apply_patch | Agent |";
        let lines: Vec<&str> = md.lines().collect();
        let (table, next_idx) = parse_markdown_table(&lines, 0).unwrap();
        assert_eq!(next_idx, 4);
        assert_eq!(table.headers, vec!["Tool", "Mode"]);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[1], vec!["apply_patch", "Agent"]);

        assert_eq!(format_relative_time(100_000, 110_000), "Just now");
        assert_eq!(format_relative_time(0, 100_000), "Just now");
        assert_eq!(format_relative_time(100_000, 100_000 + 180_000), "3m ago");
        assert_eq!(format_relative_time(100_000, 100_000 + 7_200_000), "2h ago");
        assert_eq!(format_relative_time(100_000, 100_000 + 90_000_000), "Yesterday");
    }

    #[test]
    fn composer_popup_guard_only_blocks_matching_slash_and_mentions() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src_demo.rs");
        std::fs::write(&src, "fn x() {}").unwrap();
        let cached = vec![src];
        assert!(is_composer_popup_active("/fix", &cached, dir.path()));
        assert!(!is_composer_popup_active("/unknowncmd", &cached, dir.path()));
        assert!(is_composer_popup_active("@", &cached, dir.path()));
        assert!(is_composer_popup_active("@git", &cached, dir.path()));
        assert!(is_composer_popup_active("@src_demo", &cached, dir.path()));
        assert!(!is_composer_popup_active("user@example.com", &cached, dir.path()));
        assert!(!is_composer_popup_active("halo @nonexistent_xyz", &cached, dir.path()));
    }

    #[test]
    fn test_slash_commands_init_and_security_review() {
        let dir = tempfile::tempdir().unwrap();
        let prompts = discover_workspace_prompts(dir.path());
        assert!(prompts.iter().any(|p| p.command == "/init"));
        assert!(prompts.iter().any(|p| p.command == "/plan"));
        assert!(prompts.iter().any(|p| p.command == "/chronicle-standup"));
        assert!(prompts.iter().any(|p| p.command == "/chronicle-tips"));

        let mut state = ChatState::new();
        state.cached_prompts = prompts;
        let init_out = state.expand_slash_submission("/init");
        assert!(!init_out.is_empty());
        assert_ne!(init_out.trim(), "/init");

        let sec_out = state.expand_slash_submission("/security-review auth module");
        assert!(sec_out.to_ascii_lowercase().contains("security"));
        assert!(sec_out.contains("auth module"));
    }
}
