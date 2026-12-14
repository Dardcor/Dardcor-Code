/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{
    icons::{icon_button, paint_ui_icon, ui_icon_glyph, LogoTextures, UiIcon},
    scm::draw_indeterminate_progress_bar,
    search::{path_matches_glob_filter, search_with_options, SearchOptions},
    theme::{codicon_font, ThemePalette},
};
use dardcor_agent_engine::{
    CheckpointManager, CodeBlockProcessor, CodeReviewEngine, ContextCompactor, ContextPacker,
    DiagnosticEngine, DoomLoopDetector, IgnoreRuleSet, NetworkRetry, PromptFile, PromptFileParser,
    RetryOptions, RiskLevel, RuleItem, RuleLoader, SafetyConfig, SafetyGuard, SmartEditOptions,
    SmartEditor, SnapshotTracker, TerminalSecurityGuard, WorkspaceIndex,
};
use dardcor_router::AppState;
use dardcor_tools::{
    DirectoryTreeScanner, FsTools, GitInspector, PatchActionType, PatchParser, TodoItem,
    TodoListManager, TodoStatus, TreeScannerOptions, WebFetchTool,
};
use eframe::egui::{
    self, text::LayoutJob, Color32, FontId, Key, Modifiers, Pos2, Rect, RichText, Rounding,
    ScrollArea, Sense, Stroke, TextFormat, Vec2,
};
use egui_extras::syntax_highlighting::{highlight, CodeTheme};
use ignore::WalkBuilder;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::ToSocketAddrs;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, Receiver, Sender, TryRecvError},
    Arc, Mutex, OnceLock,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BUILTIN_SLASH_COMMANDS: &[(&str, &str)] = &[
    ("/explain", "Explain active file or selected code"),
    ("/fix", "Diagnose and fix bugs or compiler errors"),
    ("/doc", "Generate documentation comments for active code"),
    ("/review", "Review workspace changes for issues and risks"),
    ("/tests", "Generate unit tests for active code"),
    ("/refactor", "Refactor code for clarity and performance"),
    ("/plan", "Switch to Plan mode and draft step-by-step plan"),
    ("/compact", "Compact older turns to free context window"),
    ("/clear", "Archive current chat and start fresh"),
    ("/new", "Archive current chat and start a new session"),
    ("/newNotebook", "Create a new Jupyter notebook (.ipynb)"),
    (
        "/semanticSearch",
        "Run semantic search across the workspace",
    ),
    ("/setupTests", "Set up testing framework and initial tests"),
    (
        "/error",
        "Diagnose and fix current compiler/workspace errors",
    ),
    ("/search", "Search across workspace files and symbols"),
    (
        "/init",
        "Initialize workspace instructions (DARDCOR.md / .dardcorrules)",
    ),
    (
        "/pr-comments",
        "Review diff and draft or address PR comments",
    ),
    (
        "/security-review",
        "Perform a security audit of workspace and changes",
    ),
    ("/simplify", "Simplify and clean up recent code changes"),
    ("/agents", "List available .agent.md agents and subagents"),
    ("/hooks", "Inspect or configure workspace hooks"),
    ("/memory", "Inspect or update persistent project memory"),
];

const MAX_AGENT_TURNS: usize = 25;
const DEFAULT_CONTEXT_WINDOW: usize = 128_000;
const DEFAULT_CMD_TIMEOUT_SECS: u64 = 30;
const READ_ONLY_TOOL_NAMES: &[&str] = &[
    "read_file",
    "list_directory",
    "find_files",
    "grep_search",
    "workspace_search",
    "read_project_structure",
    "git_status",
    "git_diff",
    "git_log",
    "get_diagnostics",
    "search_symbols",
    "find_test_files",
    "list_checkpoints",
    "code_review",
    "get_terminal_output",
    "view_image",
    "list_skills_and_rules",
    "skill",
    "dardcor_lsp",
    "dardcor_getNotebookSummary",
    "dardcor_reverseDependencyXRay",
    "dardcor_securitySynthesizer",
    "dardcor_swarmConsensusMesh",
    "ask_user",
    "memory",
    "manage_todo_list",
    "run_subagent",
    "open_file",
];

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
            Self::Agent => "Describe what to build",
            Self::Ask => "Ask a question about your codebase (@ to mention, / for commands)",
            Self::Edit => "Describe code changes to apply (@ to mention, / for commands)",
            Self::Plan => "Describe a feature to plan step by step (@ to mention)",
        }
    }

    pub fn supports_tools(self) -> bool {
        matches!(self, Self::Agent | Self::Edit)
    }

    pub fn is_read_only(self) -> bool {
        matches!(self, Self::Ask | Self::Plan)
    }

    pub fn is_tool_allowed(self, tool_name: &str) -> bool {
        if self.supports_tools() {
            true
        } else {
            READ_ONLY_TOOL_NAMES.contains(&tool_name)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PermissionMode {
    Default,
    AutoApproveEdits,
    FullAuto,
    Autopilot,
}

impl PermissionMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default permissions",
            Self::AutoApproveEdits => "Auto-approve edits",
            Self::FullAuto => "Full Auto",
            Self::Autopilot => "Autopilot (Preview)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Default => {
                "Ask approval before editing files, deleting files, or running commands"
            }
            Self::AutoApproveEdits => {
                "Auto-approve file edits; ask before deletions, commands, or web fetch"
            }
            Self::FullAuto => {
                "Auto-approve all safe workspace tools (dangerous commands remain blocked)"
            }
            Self::Autopilot => {
                "Auto-approve all tool calls and continue autonomously until the task is complete"
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ApprovalDecision {
    Allow,
    AllowAllSession,
    AllowAlways,
    Skip,
    Reject(String),
}

pub fn tool_requires_approval(
    mode: PermissionMode,
    tool_name: &str,
    session_auto_approved: bool,
) -> bool {
    if READ_ONLY_TOOL_NAMES.contains(&tool_name)
        || tool_name == "manage_todo_list"
        || tool_name == "create_checkpoint"
        || tool_name == "switch_agent"
    {
        return false;
    }
    if session_auto_approved || matches!(mode, PermissionMode::FullAuto | PermissionMode::Autopilot)
    {
        return false;
    }
    match mode {
        PermissionMode::Default => true,
        PermissionMode::AutoApproveEdits => matches!(
            tool_name,
            "delete_file"
                | "run_command"
                | "run_tests"
                | "send_to_terminal"
                | "kill_terminal"
                | "restore_checkpoint"
                | "web_fetch"
                | "web_search"
        ),
        PermissionMode::FullAuto | PermissionMode::Autopilot => false,
    }
}

#[allow(dead_code)]
fn tool_call_requires_approval(
    mode: PermissionMode,
    tool_name: &str,
    args: &Value,
    session_auto_approved: bool,
    always_allowed: &HashSet<String>,
) -> bool {
    tool_call_requires_approval_with_prefixes(
        mode,
        tool_name,
        args,
        session_auto_approved,
        always_allowed,
        &[],
    )
}

fn tool_call_requires_approval_with_prefixes(
    mode: PermissionMode,
    tool_name: &str,
    args: &Value,
    session_auto_approved: bool,
    always_allowed: &HashSet<String>,
    always_allowed_command_prefixes: &[String],
) -> bool {
    if always_allowed.contains(tool_name) {
        return false;
    }
    if tool_name == "run_command" {
        let cmd = args
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !cmd.is_empty()
            && always_allowed_command_prefixes.iter().any(|prefix| {
                let p = prefix.trim();
                !p.is_empty()
                    && (cmd == p
                        || cmd.starts_with(&format!("{p} "))
                        || cmd.starts_with(&format!("{p}\t")))
            })
        {
            return false;
        }
    }
    if tool_name == "memory" {
        let cmd = args
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("view")
            .to_ascii_lowercase();
        if matches!(cmd.as_str(), "view" | "list") {
            return false;
        }
        return !session_auto_approved && mode == PermissionMode::Default;
    }
    tool_requires_approval(mode, tool_name, session_auto_approved)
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
    pub pinned: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChatArtifactKind {
    Plan,
    Screenshot,
    DevServer,
    File,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ChatArtifact {
    pub label: String,
    pub uri_or_path: String,
    pub kind: ChatArtifactKind,
}

pub enum ChatEvent {
    CloseSidebar,
    ToggleMaximize,
    OpenRouterDashboard,
    InsertCode(String),
    CopyText(String),
    PickContextFile,
    RefreshWorkspace,
}

pub struct ChatRenderCtx<'a> {
    pub router_state: &'a Arc<AppState>,
    pub router_port: u16,
    pub workspace_root: &'a Path,
    pub active_file_info: Option<(PathBuf, String)>,
    pub logos: Option<&'a LogoTextures>,
    pub palette: &'a ThemePalette,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ToolRiskBadge {
    Low,
    Medium,
    High,
}

struct PendingApproval {
    call_id: String,
    tool_name: String,
    summary: String,
    preview: String,
    caution: Option<String>,
    risk: ToolRiskBadge,
    responder: Sender<ApprovalDecision>,
}

#[derive(Clone)]
struct UserQuestionItem {
    question: String,
    options: Vec<String>,
    multi_select: bool,
}

struct PendingUserQuestion {
    #[allow(dead_code)]
    call_id: String,
    questions: Vec<UserQuestionItem>,
    current_idx: usize,
    selections: Vec<HashSet<usize>>,
    custom_answers: Vec<String>,
    responder: Sender<String>,
}

impl PendingUserQuestion {
    fn from_items(
        call_id: String,
        questions: Vec<UserQuestionItem>,
        responder: Sender<String>,
    ) -> Self {
        let count = questions.len().max(1);
        Self {
            call_id,
            questions,
            current_idx: 0,
            selections: vec![HashSet::new(); count],
            custom_answers: vec![String::new(); count],
            responder,
        }
    }

    fn toggle_option(&mut self, q_idx: usize, opt_idx: usize) {
        if let (Some(q), Some(sel)) = (self.questions.get(q_idx), self.selections.get_mut(q_idx)) {
            if opt_idx < q.options.len() {
                if q.multi_select {
                    if !sel.remove(&opt_idx) {
                        sel.insert(opt_idx);
                    }
                } else {
                    sel.clear();
                    sel.insert(opt_idx);
                }
            }
        }
    }

    fn next_question(&mut self) {
        if self.current_idx + 1 < self.questions.len() {
            self.current_idx += 1;
        }
    }

    fn prev_question(&mut self) {
        if self.current_idx > 0 {
            self.current_idx -= 1;
        }
    }

    fn format_answers(&self) -> String {
        if self.questions.len() <= 1 {
            let mut parts: Vec<String> = Vec::new();
            if let (Some(q), Some(sel)) = (self.questions.first(), self.selections.first()) {
                let mut chosen: Vec<String> = sel
                    .iter()
                    .copied()
                    .filter_map(|i| q.options.get(i).cloned())
                    .collect();
                chosen.sort();
                parts.extend(chosen);
            }
            if let Some(custom) = self
                .custom_answers
                .first()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                parts.push(custom.to_string());
            }
            if parts.is_empty() {
                return "Skipped".to_string();
            }
            return parts.join(", ");
        }
        let mut lines = Vec::new();
        for (idx, q) in self.questions.iter().enumerate() {
            let mut parts: Vec<String> = self
                .selections
                .get(idx)
                .map(|sel| {
                    let mut indices: Vec<usize> = sel.iter().copied().collect();
                    indices.sort_unstable();
                    indices
                        .into_iter()
                        .filter_map(|i| q.options.get(i).cloned())
                        .collect()
                })
                .unwrap_or_default();
            if let Some(custom) = self
                .custom_answers
                .get(idx)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                parts.push(custom.to_string());
            }
            let ans = if parts.is_empty() {
                "Skipped".to_string()
            } else {
                parts.join(", ")
            };
            lines.push(format!("Q{}: {} -> {}", idx + 1, q.question, ans));
        }
        lines.join("\n")
    }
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

enum ChatStreamEvent {
    Delta(String),
    ThinkingDelta(String),
    ToolStart {
        name: String,
        args_preview: String,
        args_full: String,
        file_path: Option<String>,
        started_at_ms: u64,
    },
    ToolResult {
        name: String,
        ok: bool,
        summary: String,
        elapsed_ms: u64,
        added_lines: usize,
        removed_lines: usize,
        file_path: Option<String>,
    },
    ApprovalRequest(PendingApproval),
    UserQuestion(PendingUserQuestion),
    SessionAutoApproved,
    AlwaysAllowedTool(String),
    SwitchMode(ChatMode),
    OpenFile {
        abs_path: PathBuf,
        line: Option<usize>,
    },
    FileCheckpoint {
        abs_path: PathBuf,
        rel_path: String,
        existed_before: bool,
        original_content: Option<String>,
        current_content: Option<String>,
    },
    TodoUpdated(Vec<TodoItem>),
    CommandOutput(String),
    WorkspaceMutated,
    Usage(SseUsage),
    Done,
    Error(String),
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
    composer_focused: bool,
    pub prompt: String,
    pub model: String,
    pub model_search: String,
    pub mode: ChatMode,
    pub permission_mode: PermissionMode,
    pub target_env: String,
    pub disabled_tools: HashSet<String>,
    pub always_allowed_tools: HashSet<String>,
    pub always_allowed_command_prefixes: Vec<String>,
    pub include_active_file: bool,
    pub include_selection: bool,
    pub attached_files: Vec<PathBuf>,
    pub attached_images: Vec<PathBuf>,
    pub context_chips: Vec<ContextChip>,
    pub todo_items: Vec<TodoItem>,
    pub todo_expanded: bool,
    pub edited_files_expanded: bool,
    confirm_undo_all: bool,
    tools_search: String,
    popup_selected_idx: usize,
    reject_feedback: String,
    ask_user_custom_input: String,
    editing_user_msg_idx: Option<usize>,
    editing_user_msg_text: String,
    renaming_history_id: Option<String>,
    renaming_history_title: String,
    thinking_started_at: Option<Instant>,
    auto_collapsed_thoughts: HashSet<(usize, usize)>,
    edited_files: Vec<FileCheckpointEntry>,
    turn_checkpoints: Vec<TurnCheckpoint>,
    snapshot_tracker: SnapshotTracker,
    pending_approval: Option<PendingApproval>,
    pending_question: Option<PendingUserQuestion>,
    session_auto_approved: bool,
    editor_context: EditorContextSnapshot,
    last_command_output: String,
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
    stream_rx: Option<Receiver<ChatStreamEvent>>,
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
    pub queued_prompts: VecDeque<String>,
    pub session_goal: Option<String>,
    pub goal_dismissed: bool,
    pub active_user_prompt_cursor: Option<usize>,
    pub scroll_to_msg_idx: Option<usize>,
    pub find_open: bool,
    pub find_query: String,
    pub find_case_sensitive: bool,
    pub find_match_cursor: usize,
    focus_find_input: bool,
    pub artifacts_expanded: bool,
    pub artifacts_dismissed: bool,
    renaming_active_thread: bool,
    renaming_active_title: String,
}

impl ChatState {
    pub fn new(router_state: &AppState) -> Self {
        let default_model = select_initial_model(router_state);
        let loaded_history = default_sessions_dir()
            .map(|d| load_sessions_from_dir(&d))
            .unwrap_or_default();
        let always_allowed = load_always_allowed_tools();
        Self {
            session_id: generate_session_id(),
            thread_title: "NEW CHAT".to_string(),
            messages: Vec::new(),
            history_sessions: loaded_history,
            show_history: false,
            history_search: String::new(),
            maximized: false,
            focus_input: false,
            composer_focused: false,
            prompt: String::new(),
            model: default_model,
            model_search: String::new(),
            mode: ChatMode::Agent,
            permission_mode: PermissionMode::Default,
            target_env: "Local".to_string(),
            disabled_tools: HashSet::new(),
            always_allowed_tools: always_allowed,
            always_allowed_command_prefixes: Vec::new(),
            include_active_file: true,
            include_selection: true,
            attached_files: Vec::new(),
            attached_images: Vec::new(),
            context_chips: Vec::new(),
            todo_items: Vec::new(),
            todo_expanded: true,
            edited_files_expanded: false,
            confirm_undo_all: false,
            tools_search: String::new(),
            popup_selected_idx: 0,
            reject_feedback: String::new(),
            ask_user_custom_input: String::new(),
            editing_user_msg_idx: None,
            editing_user_msg_text: String::new(),
            renaming_history_id: None,
            renaming_history_title: String::new(),
            thinking_started_at: None,
            auto_collapsed_thoughts: HashSet::new(),
            edited_files: Vec::new(),
            turn_checkpoints: Vec::new(),
            snapshot_tracker: SnapshotTracker::new(),
            pending_approval: None,
            pending_question: None,
            session_auto_approved: false,
            editor_context: EditorContextSnapshot::default(),
            last_command_output: String::new(),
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
            queued_prompts: VecDeque::new(),
            session_goal: None,
            goal_dismissed: false,
            active_user_prompt_cursor: None,
            scroll_to_msg_idx: None,
            find_open: false,
            find_query: String::new(),
            find_case_sensitive: false,
            find_match_cursor: 0,
            focus_find_input: false,
            artifacts_expanded: false,
            artifacts_dismissed: false,
            renaming_active_thread: false,
            renaming_active_title: String::new(),
        }
    }

    pub fn find_matching_message_indices(&self) -> Vec<usize> {
        let q = self.find_query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let q_lower = if self.find_case_sensitive {
            String::new()
        } else {
            q.to_ascii_lowercase()
        };
        self.messages
            .iter()
            .enumerate()
            .filter_map(|(idx, m)| {
                let matched = if self.find_case_sensitive {
                    m.content.contains(q) || m.thinking.contains(q)
                } else {
                    m.content.to_ascii_lowercase().contains(&q_lower)
                        || m.thinking.to_ascii_lowercase().contains(&q_lower)
                };
                if matched {
                    Some(idx)
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn step_find_match(&mut self, reverse: bool) -> Option<usize> {
        let matches = self.find_matching_message_indices();
        if matches.is_empty() {
            self.find_match_cursor = 0;
            return None;
        }
        let next_pos =
            if self.scroll_to_msg_idx.is_none() && self.find_match_cursor == 0 && !reverse {
                0
            } else if reverse {
                if self.find_match_cursor == 0 {
                    matches.len() - 1
                } else {
                    self.find_match_cursor - 1
                }
            } else {
                (self.find_match_cursor + 1) % matches.len()
            };
        self.find_match_cursor = next_pos;
        let msg_idx = matches[next_pos];
        self.scroll_to_msg_idx = Some(msg_idx);
        self.feed_at_bottom = false;
        Some(msg_idx)
    }

    pub fn open_find_bar(&mut self) {
        self.show_history = false;
        self.find_open = true;
        self.focus_find_input = true;
    }

    pub fn prepare_implement_plan(&mut self) -> String {
        self.mode = ChatMode::Agent;
        "Implement the approved plan above step by step and verify all changes.".to_string()
    }

    pub fn navigate_user_prompt(&mut self, reverse: bool) -> Option<usize> {
        let user_indices: Vec<usize> = self
            .messages
            .iter()
            .enumerate()
            .filter_map(|(i, m)| if m.role == "user" { Some(i) } else { None })
            .collect();
        if user_indices.is_empty() {
            return None;
        }
        let next_pos = match self.active_user_prompt_cursor {
            None => {
                if reverse {
                    user_indices.len() - 1
                } else {
                    0
                }
            }
            Some(cur) => {
                if reverse {
                    cur.saturating_sub(1)
                } else {
                    (cur + 1).min(user_indices.len() - 1)
                }
            }
        };
        self.active_user_prompt_cursor = Some(next_pos);
        let msg_idx = user_indices[next_pos];
        self.scroll_to_msg_idx = Some(msg_idx);
        self.feed_at_bottom = false;
        Some(msg_idx)
    }

    pub fn set_session_goal(&mut self, goal: &str) {
        let trimmed = goal.trim();
        if trimmed.is_empty() {
            self.session_goal = None;
        } else {
            self.goal_dismissed = false;
            self.session_goal = Some(trimmed.chars().take(120).collect());
        }
    }

    pub fn dismiss_goal(&mut self) {
        self.session_goal = None;
        self.goal_dismissed = true;
    }

    pub fn rename_active_thread(&mut self, new_title: &str) -> bool {
        let trimmed = new_title.trim();
        if trimmed.is_empty() {
            return false;
        }
        self.thread_title = trimmed.to_string();
        if let Some(sess) = self
            .history_sessions
            .iter_mut()
            .find(|s| s.id == self.session_id)
        {
            sess.title = self.thread_title.clone();
        }
        self.persist_current_session();
        true
    }

    pub fn collect_session_artifacts(&self) -> Vec<ChatArtifact> {
        let mut out: Vec<ChatArtifact> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let is_img_path = |p: &str| {
            let low = p.to_ascii_lowercase();
            low.ends_with(".png")
                || low.ends_with(".jpg")
                || low.ends_with(".jpeg")
                || low.ends_with(".webp")
                || low.ends_with(".svg")
        };
        let mut push_artifact = |kind: ChatArtifactKind, label: String, uri_or_path: String| {
            if seen.insert(uri_or_path.clone()) {
                out.push(ChatArtifact {
                    label,
                    uri_or_path,
                    kind,
                });
            }
        };

        for img in &self.attached_images {
            let p = img.to_string_lossy().into_owned();
            let base = img
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.clone());
            push_artifact(ChatArtifactKind::Screenshot, base, p);
        }

        for ef in &self.edited_files {
            let p = ef.rel_path.clone();
            let base = ef
                .rel_path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&ef.rel_path)
                .to_string();
            let kind = if is_img_path(&p) {
                ChatArtifactKind::Screenshot
            } else {
                ChatArtifactKind::File
            };
            push_artifact(kind, base, p);
        }

        for (mi, msg) in self.messages.iter().enumerate() {
            if msg.role == "assistant" && msg.mode_tag == "Plan" && !msg.content.trim().is_empty() {
                push_artifact(
                    ChatArtifactKind::Plan,
                    format!("Plan: {}", self.thread_title),
                    format!("plan://{mi}"),
                );
            }
            for tool in &msg.tools {
                if let Some(ref fp) = tool.file_path {
                    let base = fp.rsplit(['/', '\\']).next().unwrap_or(fp).to_string();
                    let kind = if is_img_path(fp) {
                        ChatArtifactKind::Screenshot
                    } else {
                        ChatArtifactKind::File
                    };
                    push_artifact(kind, base, fp.clone());
                }
                for tok in tool.summary.split_whitespace() {
                    if tok.starts_with("http://localhost:") || tok.starts_with("http://127.0.0.1:")
                    {
                        let cleaned = tok
                            .trim_end_matches([')', ']', ',', '.', '"', '\''])
                            .to_string();
                        push_artifact(ChatArtifactKind::DevServer, cleaned.clone(), cleaned);
                    }
                }
            }
            for tok in msg.content.split_whitespace() {
                if tok.starts_with("http://localhost:") || tok.starts_with("http://127.0.0.1:") {
                    let cleaned = tok
                        .trim_end_matches([')', ']', ',', '.', '"', '\''])
                        .to_string();
                    push_artifact(ChatArtifactKind::DevServer, cleaned.clone(), cleaned);
                }
            }
        }
        out
    }

    #[allow(dead_code)]
    pub fn suggested_followups(&self) -> Vec<(&'static str, &'static str)> {
        if self.stream_rx.is_some() {
            return Vec::new();
        }
        let Some(last) = self.messages.last() else {
            return Vec::new();
        };
        if last.role != "assistant" || last.content.trim().is_empty() {
            return Vec::new();
        }
        suggested_followups_for_message(last, self.edited_files.len())
    }

    pub fn export_session_json(&self) -> String {
        let msgs = serialize_messages_json(&self.messages);
        let payload = json!({
            "id": sanitize_session_id(&self.session_id),
            "title": self.thread_title,
            "model": self.model,
            "mode": self.mode.label(),
            "session_goal": self.session_goal,
            "updated_at_ms": now_epoch_ms(),
            "messages": msgs,
        });
        serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn import_session_json(&mut self, json_str: &str) -> Result<(), String> {
        let val: Value =
            serde_json::from_str(json_str).map_err(|e| format!("Invalid JSON: {e}"))?;
        let messages = deserialize_messages_json(&val)
            .ok_or_else(|| "Missing or invalid 'messages' array in chat session".to_string())?;
        let id = val
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(sanitize_session_id)
            .unwrap_or_else(generate_session_id);
        let title = val
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("IMPORTED CHAT")
            .to_string();
        if let Some(model) = val
            .get("model")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
        {
            self.model = model.to_string();
        }
        if let Some(mode_lbl) = val.get("mode").and_then(|v| v.as_str()) {
            if let Some(parsed) = parse_chat_mode(mode_lbl) {
                self.mode = parsed;
            }
        }
        self.session_id = id;
        self.thread_title = title;
        self.messages = messages;
        self.session_goal = val
            .get("session_goal")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        self.goal_dismissed = false;
        self.last_error_banner = None;
        self.scroll_to_bottom_requested = true;
        self.feed_at_bottom = true;
        Ok(())
    }

    pub fn enqueue_prompt(&mut self, text: String) {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            self.queued_prompts.push_back(trimmed.to_string());
        }
    }

    pub fn pop_queued_prompt(&mut self) -> Option<String> {
        self.queued_prompts.pop_front()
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
            let prev_pinned = self
                .history_sessions
                .iter()
                .find(|s| s.id == self.session_id)
                .map(|s| s.pinned)
                .unwrap_or(false);
            let archived = ArchivedSession {
                id: self.session_id.clone(),
                title: self.thread_title.clone(),
                updated_at_ms: now_epoch_ms(),
                messages: std::mem::take(&mut self.messages),
                pinned: prev_pinned,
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

    #[cfg(test)]
    pub fn set_selection_text(&mut self, selection: Option<String>) {
        self.editor_context.selection_text = selection;
    }

    #[cfg(test)]
    pub fn edited_file_snapshots(&self) -> Vec<FileCheckpointEntry> {
        self.edited_files.clone()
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
        self.extra_actions
            .push(ChatExtraAction::StatusMessage(format!(
                "Restored {}",
                entry.rel_path
            )));
        Ok(())
    }

    pub fn restore_all_checkpoints(&mut self) -> usize {
        let paths: Vec<PathBuf> = self
            .edited_files
            .iter()
            .map(|e| e.abs_path.clone())
            .collect();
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
        if let Some(pending) = self.pending_approval.take() {
            let _ = pending.responder.send(ApprovalDecision::Skip);
        }
        if let Some(q) = self.pending_question.take() {
            let _ = q.responder.send("Cancelled by user.".to_string());
        }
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
                    if let Some(ChatPart::Thinking { duration_ms, .. }) =
                        last.parts.iter_mut().rev().find(|p| {
                            matches!(
                                p,
                                ChatPart::Thinking {
                                    duration_ms: None,
                                    ..
                                }
                            )
                        })
                    {
                        *duration_ms = Some(ms);
                    }
                }
            }
        }
    }

    pub fn poll(&mut self) -> Option<String> {
        let mut last_error = None;
        let mut finished = false;
        while let Some(rx) = self.stream_rx.as_ref() {
            match rx.try_recv() {
                Ok(ChatStreamEvent::Delta(chunk)) => {
                    self.finalize_active_thinking();
                    if let Some(last) = self.messages.last_mut() {
                        if last.role == "assistant" {
                            last.content.push_str(&chunk);
                            match last.parts.last_mut() {
                                Some(ChatPart::Markdown(s)) => s.push_str(&chunk),
                                _ => last.parts.push(ChatPart::Markdown(chunk)),
                            }
                        }
                    }
                }
                Ok(ChatStreamEvent::ThinkingDelta(chunk)) => {
                    if self.thinking_started_at.is_none() {
                        self.thinking_started_at = Some(Instant::now());
                    }
                    if let Some(last) = self.messages.last_mut() {
                        if last.role == "assistant" {
                            last.thinking.push_str(&chunk);
                            match last.parts.last_mut() {
                                Some(ChatPart::Thinking {
                                    text,
                                    duration_ms: None,
                                }) => text.push_str(&chunk),
                                _ => last.parts.push(ChatPart::Thinking {
                                    text: chunk,
                                    duration_ms: None,
                                }),
                            }
                        }
                    }
                }
                Ok(ChatStreamEvent::ToolStart {
                    name,
                    args_preview,
                    args_full,
                    file_path,
                    started_at_ms,
                }) => {
                    self.finalize_active_thinking();
                    if let Some(last) = self.messages.last_mut() {
                        if last.role == "assistant" {
                            let idx = last.tools.len();
                            last.tools.push(ToolRunCard {
                                name,
                                args_preview,
                                args_full,
                                finished: false,
                                ok: true,
                                summary: "Running...".to_string(),
                                started_at_ms,
                                elapsed_ms: None,
                                file_path,
                                added_lines: 0,
                                removed_lines: 0,
                            });
                            last.parts.push(ChatPart::ToolCall(idx));
                        }
                    }
                }
                Ok(ChatStreamEvent::ToolResult {
                    name,
                    ok,
                    summary,
                    elapsed_ms,
                    added_lines,
                    removed_lines,
                    file_path,
                }) => {
                    if let Some(last) = self.messages.last_mut() {
                        if let Some(card) = last
                            .tools
                            .iter_mut()
                            .rev()
                            .find(|c| c.name == name && !c.finished)
                        {
                            card.finished = true;
                            card.ok = ok;
                            card.summary = summary;
                            card.elapsed_ms = Some(elapsed_ms);
                            card.added_lines = added_lines;
                            card.removed_lines = removed_lines;
                            if card.file_path.is_none() {
                                card.file_path = file_path;
                            }
                        }
                    }
                }
                Ok(ChatStreamEvent::ApprovalRequest(req)) => {
                    self.reject_feedback.clear();
                    self.pending_approval = Some(req);
                }
                Ok(ChatStreamEvent::UserQuestion(q)) => {
                    self.ask_user_custom_input.clear();
                    self.pending_question = Some(q);
                }
                Ok(ChatStreamEvent::SessionAutoApproved) => {
                    self.session_auto_approved = true;
                }
                Ok(ChatStreamEvent::AlwaysAllowedTool(tool_name)) => {
                    self.always_allowed_tools.insert(tool_name);
                    save_always_allowed_tools(&self.always_allowed_tools);
                }
                Ok(ChatStreamEvent::SwitchMode(new_mode)) => {
                    self.mode = new_mode;
                    self.inline_notice = Some(format!("Switched mode to {}", new_mode.label()));
                }
                Ok(ChatStreamEvent::OpenFile { abs_path, line }) => {
                    if let Some(ln) = line {
                        self.extra_actions
                            .push(ChatExtraAction::StatusMessage(format!(
                                "Opened {} at line {}",
                                abs_path.file_name().unwrap_or_default().to_string_lossy(),
                                ln
                            )));
                    }
                    self.extra_actions.push(ChatExtraAction::OpenFile(abs_path));
                }
                Ok(ChatStreamEvent::FileCheckpoint {
                    abs_path,
                    rel_path,
                    existed_before,
                    original_content,
                    current_content,
                }) => {
                    let key = abs_path.to_string_lossy().into_owned();
                    if !self.snapshot_tracker.has(&key) {
                        self.snapshot_tracker
                            .track(&key, original_content.as_deref().unwrap_or(""));
                    }
                    self.snapshot_tracker
                        .update(&key, current_content.as_deref().unwrap_or(""));

                    let msg_idx = self.messages.len().saturating_sub(1);
                    if let Some(tc) = self
                        .turn_checkpoints
                        .iter_mut()
                        .find(|t| t.assistant_msg_idx == msg_idx)
                    {
                        if !tc.files.iter().any(|f| f.abs_path == abs_path) {
                            tc.files.push(TurnFileSnapshot {
                                abs_path: abs_path.clone(),
                                rel_path: rel_path.clone(),
                                existed_before,
                                original_content: original_content.clone(),
                            });
                        }
                    } else {
                        self.turn_checkpoints.push(TurnCheckpoint {
                            assistant_msg_idx: msg_idx,
                            files: vec![TurnFileSnapshot {
                                abs_path: abs_path.clone(),
                                rel_path: rel_path.clone(),
                                existed_before,
                                original_content: original_content.clone(),
                            }],
                        });
                    }

                    if let Some(existing) = self
                        .edited_files
                        .iter_mut()
                        .find(|e| e.abs_path == abs_path)
                    {
                        existing.current_content = current_content.clone();
                        let (a, r) = count_diff_lines(
                            existing.original_content.as_deref(),
                            existing.current_content.as_deref(),
                        );
                        existing.added_lines = a;
                        existing.removed_lines = r;
                    } else {
                        let (a, r) = count_diff_lines(
                            original_content.as_deref(),
                            current_content.as_deref(),
                        );
                        self.edited_files.push(FileCheckpointEntry {
                            abs_path,
                            rel_path,
                            existed_before,
                            original_content,
                            current_content,
                            added_lines: a,
                            removed_lines: r,
                        });
                    }
                }
                Ok(ChatStreamEvent::TodoUpdated(items)) => {
                    self.todo_items = items;
                }
                Ok(ChatStreamEvent::CommandOutput(out)) => {
                    self.last_command_output = out;
                }
                Ok(ChatStreamEvent::WorkspaceMutated) => {
                    self.pending_workspace_refresh = true;
                }
                Ok(ChatStreamEvent::Usage(usage)) => {
                    self.actual_prompt_tokens = Some(usage.prompt_tokens);
                    self.actual_completion_tokens =
                        Some(self.actual_completion_tokens.unwrap_or(0) + usage.completion_tokens);
                }
                Ok(ChatStreamEvent::Done) => {
                    finished = true;
                    break;
                }
                Ok(ChatStreamEvent::Error(err)) => {
                    self.finalize_active_thinking();
                    self.last_error_banner = Some(err.clone());
                    last_error = Some(err);
                    finished = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            self.finalize_active_thinking();
            self.stream_rx = None;
            self.cancel_flag = None;
            self.pending_approval = None;
            self.pending_question = None;
            self.persist_current_session();
        }
        last_error
    }

    #[cfg(test)]
    pub fn set_sessions_dir_override(&mut self, dir: Option<PathBuf>) {
        self.sessions_dir_override = dir;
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
        let prev_pinned = self
            .history_sessions
            .iter()
            .find(|s| s.id == self.session_id)
            .map(|s| s.pinned)
            .unwrap_or(false);
        let sess = ArchivedSession {
            id: self.session_id.clone(),
            title: self.thread_title.clone(),
            updated_at_ms: now_epoch_ms(),
            messages: self.messages.clone(),
            pinned: prev_pinned,
        };
        if let Some(dir) = self.effective_sessions_dir() {
            let _ = save_session_to_dir(&dir, &sess);
        }
    }

    fn archive_current_session(&mut self) {
        if self.messages.is_empty() {
            return;
        }
        let prev_pinned = self
            .history_sessions
            .iter()
            .find(|s| s.id == self.session_id)
            .map(|s| s.pinned)
            .unwrap_or(false);
        let sess = ArchivedSession {
            id: self.session_id.clone(),
            title: self.thread_title.clone(),
            updated_at_ms: now_epoch_ms(),
            messages: std::mem::take(&mut self.messages),
            pinned: prev_pinned,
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
        self.pending_approval = None;
        self.pending_question = None;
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

    pub fn toggle_pin_history_session(&mut self, history_index: usize) -> bool {
        if history_index >= self.history_sessions.len() {
            return false;
        }
        self.history_sessions[history_index].pinned = !self.history_sessions[history_index].pinned;
        if let Some(dir) = self.effective_sessions_dir() {
            let _ = save_session_to_dir(&dir, &self.history_sessions[history_index]);
        }
        true
    }

    pub fn clear_history_sessions(&mut self, keep_pinned: bool) -> usize {
        let dir = self.effective_sessions_dir();
        let mut removed = 0usize;
        self.history_sessions.retain(|sess| {
            if keep_pinned && sess.pinned {
                true
            } else {
                if let Some(ref d) = dir {
                    let _ = delete_session_in_dir(d, &sess.id);
                }
                removed += 1;
                false
            }
        });
        removed
    }

    pub fn new_thread(&mut self) {
        self.stop_streaming();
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
        self.pending_approval = None;
        self.pending_question = None;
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
        self.queued_prompts.clear();
        self.session_goal = None;
        self.goal_dismissed = false;
        self.active_user_prompt_cursor = None;
        self.scroll_to_msg_idx = None;
        self.find_open = false;
        self.find_query.clear();
        self.find_match_cursor = 0;
        self.artifacts_expanded = false;
        self.artifacts_dismissed = false;
        self.renaming_active_thread = false;
        self.renaming_active_title.clear();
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
        let mut dispatch_text: Option<String> = None;

        let active_conns = rctx
            .router_state
            .store
            .list_connections()
            .into_iter()
            .filter(|c| c.is_active)
            .count();

        let (top_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(top_rect), |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(12.0);
                let lbl = ui.label(
                    RichText::new("Chat")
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
                            if ui.button("Find in Chat (Ctrl+F)").clicked() {
                                self.show_history = false;
                                self.find_open = true;
                                self.focus_find_input = true;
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
                            if ui.button("Export Chat...").clicked() {
                                let exported = self.export_session_json();
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_file_name("chat.json")
                                    .add_filter("Chat Session", &["json"])
                                    .save_file()
                                {
                                    if std::fs::write(&path, &exported).is_ok() {
                                        self.inline_notice =
                                            Some(format!("Chat exported to {}.", path.display()));
                                    }
                                }
                                ui.close_menu();
                            }
                            if ui.button("Import Chat...").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Chat Session", &["json"])
                                    .pick_file()
                                {
                                    if let Ok(raw) = std::fs::read_to_string(&path) {
                                        match self.import_session_json(&raw) {
                                            Ok(()) => {
                                                self.inline_notice = Some(format!(
                                                    "Imported chat from {}.",
                                                    path.display()
                                                ));
                                            }
                                            Err(err) => {
                                                self.last_error_banner = Some(err);
                                            }
                                        }
                                    }
                                }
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
                        events.push(ChatEvent::OpenRouterDashboard);
                    }
                    let tools_popup_id = ui.make_persistent_id("chat_configure_tools_header");
                    let sliders_resp = icon_button(
                        ui,
                        UiIcon::Sliders,
                        palette.muted,
                        palette.list_hover,
                        "Configure Tools...",
                    );
                    if sliders_resp.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(tools_popup_id));
                    }
                    egui::popup_above_or_below_widget(
                        ui,
                        tools_popup_id,
                        &sliders_resp,
                        egui::AboveOrBelow::Below,
                        egui::PopupCloseBehavior::CloseOnClickOutside,
                        |ui| {
                            self.render_configure_tools_popup(ui, palette);
                        },
                    );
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
                    if self.show_history {
                        ui.label(
                            RichText::new(format!("HISTORY ({})", self.history_sessions.len()))
                                .size(11.0)
                                .color(if palette.dark {
                                    Color32::WHITE
                                } else {
                                    palette.text
                                })
                                .strong(),
                        );
                    } else if self.renaming_active_thread {
                        let te = ui.add(
                            egui::TextEdit::singleline(&mut self.renaming_active_title)
                                .desired_width(140.0),
                        );
                        let enter = te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        let esc = ui.input(|i| i.key_pressed(Key::Escape));
                        if enter || ui.small_button("Save").clicked() {
                            let next = self.renaming_active_title.clone();
                            let _ = self.rename_active_thread(&next);
                            self.renaming_active_thread = false;
                        } else if esc || ui.small_button("Cancel").clicked() {
                            self.renaming_active_thread = false;
                        }
                    } else {
                        let display_title: String = self.thread_title.chars().take(32).collect();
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
                        if icon_button(
                            ui,
                            UiIcon::Replace,
                            palette.muted,
                            palette.list_hover,
                            "Rename chat thread",
                        )
                        .clicked()
                        {
                            self.renaming_active_thread = true;
                            self.renaming_active_title = self.thread_title.clone();
                        }
                    }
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
                        if !self.show_history && self.messages.iter().any(|m| m.role == "user") {
                            if icon_button(
                                ui,
                                UiIcon::ChevronDown,
                                palette.muted,
                                palette.list_hover,
                                "Next User Prompt (Ctrl+Alt+Down)",
                            )
                            .clicked()
                            {
                                self.navigate_user_prompt(false);
                            }
                            if icon_button(
                                ui,
                                UiIcon::ChevronUp,
                                palette.muted,
                                palette.list_hover,
                                "Previous User Prompt (Ctrl+Alt+Up)",
                            )
                            .clicked()
                            {
                                self.navigate_user_prompt(true);
                            }
                        }
                    });
                });
            });
        }

        if !self.show_history && !self.messages.is_empty() {
            let nav_up =
                ui.input(|i| i.modifiers.command && i.modifiers.alt && i.key_pressed(Key::ArrowUp));
            let nav_down = ui
                .input(|i| i.modifiers.command && i.modifiers.alt && i.key_pressed(Key::ArrowDown));
            if nav_up {
                self.navigate_user_prompt(true);
            } else if nav_down {
                self.navigate_user_prompt(false);
            }
        }

        if self.show_history {
            self.render_history_view(ui, palette);
            return events;
        }

        let (prog_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
        if self.stream_rx.is_some() {
            let t = ui.ctx().input(|i| i.time);
            ui.ctx().request_repaint();
            draw_indeterminate_progress_bar(ui.painter_at(prog_rect), prog_rect, t, palette);
        } else {
            ui.painter().line_segment(
                [prog_rect.left_center(), prog_rect.right_center()],
                Stroke::new(1.0_f32, palette.border),
            );
        }

        if self.find_open && !self.show_history {
            let matches = self.find_matching_message_indices();
            egui::Frame::none()
                .fill(palette.elevated)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let edit_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.find_query)
                                .hint_text("Find in chat...")
                                .desired_width((ui.available_width() - 140.0).max(80.0)),
                        );
                        if self.focus_find_input {
                            edit_resp.request_focus();
                            self.focus_find_input = false;
                        }
                        if edit_resp.changed() {
                            self.find_match_cursor = 0;
                        }
                        let cur_disp = if matches.is_empty() {
                            "0/0".to_string()
                        } else {
                            let pos = (self.find_match_cursor % matches.len()) + 1;
                            format!("{pos}/{}", matches.len())
                        };
                        ui.label(RichText::new(cur_disp).size(10.0).color(palette.muted));
                        if ui
                            .selectable_label(
                                self.find_case_sensitive,
                                RichText::new("Aa").size(10.5).monospace(),
                            )
                            .on_hover_text("Match Case")
                            .clicked()
                        {
                            self.find_case_sensitive = !self.find_case_sensitive;
                            self.find_match_cursor = 0;
                        }
                        if icon_button(
                            ui,
                            UiIcon::ChevronUp,
                            palette.muted,
                            palette.list_hover,
                            "Previous Match (Shift+Enter)",
                        )
                        .clicked()
                            || (edit_resp.has_focus()
                                && ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.shift))
                        {
                            self.step_find_match(true);
                        }
                        if icon_button(
                            ui,
                            UiIcon::ChevronDown,
                            palette.muted,
                            palette.list_hover,
                            "Next Match (Enter)",
                        )
                        .clicked()
                            || (edit_resp.has_focus()
                                && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift))
                        {
                            self.step_find_match(false);
                        }
                        if icon_button(
                            ui,
                            UiIcon::Close,
                            palette.muted,
                            palette.list_hover,
                            "Close Find (Escape)",
                        )
                        .clicked()
                            || (edit_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)))
                        {
                            self.find_open = false;
                        }
                    });
                });
        }

        let mut retry_idx: Option<usize> = None;
        let mut fork_idx: Option<usize> = None;
        let mut feedback_toggle: Option<(usize, MessageFeedback)> = None;
        let mut handoff_cmd: Option<String> = None;
        let mut edit_resend: Option<(usize, String)> = None;
        let mut starter_prompt: Option<String> = None;
        let mut implement_plan_clicked = false;
        let mut restore_path: Option<PathBuf> = None;
        let mut keep_path: Option<PathBuf> = None;
        let mut keep_all = false;
        let mut restore_all = false;
        let mut restore_turn_idx: Option<usize> = None;
        let mut approval_choice: Option<ApprovalDecision> = None;
        let mut user_question_answer: Option<String> = None;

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
                                    events.push(ChatEvent::OpenRouterDashboard);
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

                if !self.goal_dismissed {
                    if let Some(goal_txt) = self.session_goal.clone() {
                        let mut dismissed = false;
                        egui::Frame::none()
                            .fill(palette.elevated)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                            .outer_margin(egui::Margin::symmetric(10.0, 2.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let (ic_r, _) = ui.allocate_exact_size(
                                        Vec2::splat(13.0),
                                        Sense::hover(),
                                    );
                                    paint_ui_icon(
                                        &ui.painter_at(ic_r),
                                        ic_r.center(),
                                        UiIcon::Sparkle,
                                        palette.accent_bright,
                                        0.78,
                                    );
                                    ui.label(
                                        RichText::new("Goal")
                                            .size(10.5)
                                            .color(palette.accent_bright)
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new(goal_txt).size(10.5).color(palette.text),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_button(
                                                ui,
                                                UiIcon::Close,
                                                palette.muted,
                                                palette.list_hover,
                                                "Dismiss goal",
                                            )
                                            .clicked()
                                            {
                                                dismissed = true;
                                            }
                                        },
                                    );
                                });
                            });
                        if dismissed {
                            self.dismiss_goal();
                        }
                    }
                }

                if !self.artifacts_dismissed {
                    let artifacts = self.collect_session_artifacts();
                    if !artifacts.is_empty() {
                        egui::Frame::none()
                            .fill(palette.elevated)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .rounding(Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                            .outer_margin(egui::Margin::symmetric(10.0, 2.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let chev = if self.artifacts_expanded {
                                        UiIcon::ChevronDown
                                    } else {
                                        UiIcon::ChevronRight
                                    };
                                    if icon_button(
                                        ui,
                                        chev,
                                        palette.muted,
                                        palette.list_hover,
                                        "Toggle session artifacts",
                                    )
                                    .clicked()
                                    {
                                        self.artifacts_expanded = !self.artifacts_expanded;
                                    }
                                    ui.label(
                                        RichText::new(format!(
                                            "{} Artifact{}",
                                            artifacts.len(),
                                            if artifacts.len() == 1 { "" } else { "s" }
                                        ))
                                        .size(10.5)
                                        .color(palette.text)
                                        .strong(),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_button(
                                                ui,
                                                UiIcon::Close,
                                                palette.muted,
                                                palette.list_hover,
                                                "Hide artifacts",
                                            )
                                            .clicked()
                                            {
                                                self.artifacts_dismissed = true;
                                            }
                                        },
                                    );
                                });
                                if self.artifacts_expanded {
                                    ui.add_space(3.0);
                                    for art in &artifacts {
                                        let tag = match art.kind {
                                            ChatArtifactKind::Plan => "Plan",
                                            ChatArtifactKind::Screenshot => "Image",
                                            ChatArtifactKind::DevServer => "Server",
                                            ChatArtifactKind::File => "File",
                                        };
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("[{tag}]"))
                                                    .size(9.5)
                                                    .color(palette.accent_bright)
                                                    .strong(),
                                            );
                                            if ui
                                                .selectable_label(
                                                    false,
                                                    RichText::new(&art.label)
                                                        .size(10.5)
                                                        .color(palette.text),
                                                )
                                                .on_hover_text(&art.uri_or_path)
                                                .clicked()
                                            {
                                                match art.kind {
                                                    ChatArtifactKind::DevServer => {
                                                        events.push(ChatEvent::CopyText(
                                                            art.uri_or_path.clone(),
                                                        ));
                                                    }
                                                    ChatArtifactKind::Plan => {
                                                        if let Some(plan_msg) = self
                                                            .messages
                                                            .iter()
                                                            .rev()
                                                            .find(|m| m.mode_tag == "Plan")
                                                        {
                                                            self.extra_actions.push(
                                                                ChatExtraAction::OpenPlanDocument {
                                                                    title: art.label.clone(),
                                                                    markdown: plan_msg
                                                                        .content
                                                                        .clone(),
                                                                },
                                                            );
                                                        }
                                                    }
                                                    ChatArtifactKind::File
                                                    | ChatArtifactKind::Screenshot => {
                                                        if let Ok(abs) = resolve_workspace_path(
                                                            rctx.workspace_root,
                                                            &art.uri_or_path,
                                                        ) {
                                                            self.extra_actions.push(
                                                                ChatExtraAction::OpenFile(abs),
                                                            );
                                                        } else {
                                                            let p =
                                                                PathBuf::from(&art.uri_or_path);
                                                            if p.is_file() {
                                                                self.extra_actions.push(
                                                                    ChatExtraAction::OpenFile(p),
                                                                );
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }
                            });
                    }
                }

                if !self.queued_prompts.is_empty() {
                    egui::Frame::none()
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                        .outer_margin(egui::Margin::symmetric(10.0, 2.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("QUEUED ({})", self.queued_prompts.len()))
                                        .size(9.5)
                                        .color(palette.accent_bright)
                                        .strong(),
                                );
                            });
                            let mut remove_q_idx = None;
                            for (qi, qp) in self.queued_prompts.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    let preview: String = qp.chars().take(48).collect();
                                    ui.label(
                                        RichText::new(preview).size(10.5).color(palette.text),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_button(
                                                ui,
                                                UiIcon::Close,
                                                palette.muted,
                                                palette.list_hover,
                                                "Remove queued prompt",
                                            )
                                            .clicked()
                                            {
                                                remove_q_idx = Some(qi);
                                            }
                                        },
                                    );
                                });
                            }
                            if let Some(qi) = remove_q_idx {
                                self.queued_prompts.remove(qi);
                            }
                        });
                }

                let composer_fill = palette.panel;
                egui::Frame::none()
                    .fill(composer_fill)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(5.0))
                    .inner_margin(egui::Margin::symmetric(6.0, 4.0))
                    .outer_margin(egui::Margin::symmetric(10.0, 3.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.set_max_width(ui.available_width());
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
                        let rows = self.prompt.lines().count().clamp(1, 6);
                        let edit = egui::TextEdit::multiline(&mut self.prompt)
                            .hint_text(self.mode.placeholder())
                            .frame(false)
                            .desired_rows(rows)
                            .desired_width(f32::INFINITY);
                        let input_rect = ui.available_rect_before_wrap();
                        let input_area = Rect::from_min_size(
                            input_rect.min,
                            Vec2::new(
                                input_rect.width(),
                                (rows as f32 * 20.0).clamp(20.0, 120.0),
                            ),
                        );
                        let resp = ui
                            .put(input_area, edit)
                            .on_hover_cursor(egui::CursorIcon::Text);
                        self.composer_focused = resp.has_focus();
                        if self.focus_input {
                            resp.request_focus();
                            self.focus_input = false;
                        }

                        ui.painter().line_segment(
                            [
                                Pos2::new(input_rect.left(), input_rect.bottom()),
                                Pos2::new(input_rect.right(), input_rect.bottom()),
                            ],
                            Stroke::new(1.0_f32, palette.border),
                        );
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            if ui.available_width() < 355.0 {
    let id=ui.make_persistent_id("chat_attach_menu");
    let btn=icon_button(ui, UiIcon::Plus, palette.muted, palette.list_hover, "Add Context");
    if btn.clicked(){ui.memory_mut(|m|m.toggle_popup(id));}
    egui::popup_above_or_below_widget(ui,id,&btn,egui::AboveOrBelow::Above,egui::PopupCloseBehavior::CloseOnClickOutside,|ui|{
        ui.set_min_width(155.0);
        if ui.button("Files...").clicked(){
            ui.memory_mut(|m|m.close_popup());
            events.push(ChatEvent::PickContextFile);
        }
        if ui.button("Image...").clicked(){
            ui.memory_mut(|m|m.close_popup());
            if let Some(files) = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif"])
                                    .pick_files()
                                {
                                    for f in files {
                                        if !self.attached_images.contains(&f) {
                                            self.attached_images.push(f);
                                        }
                                    }
                                }

        }
        ui.checkbox(&mut self.include_active_file,"Include active editor");
    });
} else {
if icon_button(
                                ui,
                                UiIcon::Plus,
                                palette.muted,
                                palette.list_hover,
                                "Attach context file",
                            )
                            .clicked()
                            {
                                events.push(ChatEvent::PickContextFile);
                            }
                            if icon_button(
                                ui,
                                UiIcon::MediaFrame,
                                palette.muted,
                                palette.list_hover,
                                "Attach image (PNG, JPG, WebP, GIF)",
                            )
                            .clicked()
                            {
                                if let Some(files) = rfd::FileDialog::new()
                                    .add_filter("Images", &["png", "jpg", "jpeg", "webp", "gif"])
                                    .pick_files()
                                {
                                    for f in files {
                                        if !self.attached_images.contains(&f) {
                                            self.attached_images.push(f);
                                        }
                                    }
                                }
                            }
                            let ctx_col = if self.include_active_file {
                                palette.accent_bright
                            } else {
                                palette.muted
                            };
                            if icon_button(
                                ui,
                                UiIcon::CodeContext,
                                ctx_col,
                                palette.list_hover,
                                "Include active editor file",
                            )
                            .clicked()
                            {
                                self.include_active_file = !self.include_active_file;
                            }

}
let ctools_id = ui.make_persistent_id("chat_composer_tools_popup");
                            let ctools_resp = icon_button(
                                ui,
                                UiIcon::Sliders,
                                palette.muted,
                                palette.list_hover,
                                "Configure Tools...",
                            );
                            if ctools_resp.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(ctools_id));
                            }
                            egui::popup_above_or_below_widget(
                                ui,
                                ctools_id,
                                &ctools_resp,
                                egui::AboveOrBelow::Above,
                                egui::PopupCloseBehavior::CloseOnClickOutside,
                                |ui| {
                                    self.render_configure_tools_popup(ui, palette);
                                },
                            );

                            let mode_w = if ui.available_width() < 210.0 {
                                54.0
                            } else {
                                62.0
                            };
                            egui::ComboBox::from_id_salt("chat_mode_combo")
                                .selected_text(
                                    RichText::new(self.mode.label())
                                        .size(11.0)
                                        .color(palette.accent_bright),
                                )
                                .width(mode_w)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.mode, ChatMode::Agent, "Agent");
                                    ui.selectable_value(&mut self.mode, ChatMode::Ask, "Ask");
                                    ui.selectable_value(&mut self.mode, ChatMode::Edit, "Edit");
                                    ui.selectable_value(&mut self.mode, ChatMode::Plan, "Plan");
                                });

                            self.render_model_picker(ui, &rctx, &mut events);

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if self.stream_rx.is_some() {
                                        if !self.prompt.trim().is_empty() {
                                            let queue_clicked = ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new("Queue")
                                                            .size(10.5)
                                                            .color(Color32::WHITE)
                                                            .strong(),
                                                    )
                                                    .fill(palette.accent)
                                                    .rounding(Rounding::same(5.0))
                                                    .min_size(Vec2::new(46.0, 22.0)),
                                                )
                                                .on_hover_text("Queue follow-up prompt (Enter)")
                                                .clicked();
                                            if queue_clicked || (resp.has_focus() && send_enter) {
                                                let text = std::mem::take(&mut self.prompt);
                                                self.enqueue_prompt(text);
                                            }
                                        }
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
                                        if dispatch_text.is_none() {
                                            dispatch_text = self.pop_queued_prompt();
                                        }
                                        let can_send = !self.prompt.trim().is_empty();
                                        let send_fg = if can_send {
                                            Color32::WHITE
                                        } else {
                                            palette.muted
                                        };
                                        let send_bg = if can_send {
                                            palette.accent
                                        } else {
                                            palette.elevated
                                        };
                                        let send_btn = egui::Button::new(
                                            RichText::new(ui_icon_glyph(UiIcon::ArrowUp))
                                                .font(codicon_font(13.5))
                                                .color(send_fg),
                                        )
                                        .fill(send_bg)
                                        .rounding(Rounding::same(11.0))
                                        .min_size(Vec2::splat(22.0));
                                        let clicked = ui
                                            .add(send_btn)
                                            .on_hover_text("Send prompt (Enter)")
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
                                            RichText::new(ui_icon_glyph(UiIcon::Mic))
                                                .font(codicon_font(13.0))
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
                                        .rounding(Rounding::same(5.0))
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            if self.voice_listening {
                                                palette.accent
                                            } else {
                                                Color32::TRANSPARENT
                                            },
                                        ))
                                        .min_size(Vec2::new(22.0, 22.0));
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
                    if active_conns == 0 && ui.link("Configure Model").clicked() {
                        events.push(ChatEvent::OpenRouterDashboard);
                    }
                    let active_len = rctx
                        .active_file_info
                        .as_ref()
                        .map(|(_, content)| content.len())
                        .unwrap_or(0);
                    let breakdown = self.estimated_context_breakdown(active_len);
                    let est_tokens = breakdown.total();
                    let ctx_limit = model_context_limit(rctx.router_state, &self.model);
                    let ratio = (est_tokens as f32 / ctx_limit.max(1) as f32).clamp(0.0, 1.0);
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
                        (Some(prompt), Some(completion)) => format!(
                            "\nReported Usage: {} prompt + {} completion",
                            format_tokens_short(prompt),
                            format_tokens_short(completion)
                        ),
                        (Some(prompt), None) => {
                            format!("\nReported Prompt: {}", format_tokens_short(prompt))
                        }
                        _ => String::new(),
                    };
                    let ring_tip = format!(
                        "Context Window: {} / {} ({:.0}%)\nSystem & Rules: {}\nActive File & Chips: {}\nMessages: {}\nTool Outputs: {}\nDraft Prompt: {}{}\nClick to compact conversation",
                        format_tokens_short(est_tokens),
                        format_tokens_short(ctx_limit),
                        ratio * 100.0,
                        format_tokens_short(breakdown.system_and_rules),
                        format_tokens_short(breakdown.active_and_chips),
                        format_tokens_short(breakdown.messages),
                        format_tokens_short(breakdown.tools),
                        format_tokens_short(breakdown.draft_prompt),
                        actual_line,
                    );
                    let ring_response =
                        render_context_usage_ring(ui, ratio, ring_col, palette)
                            .on_hover_text(ring_tip);
                    if ring_response.clicked() {
                        let _ = self.compact_conversation();
                    }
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
                    let target_response = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let (icon_rect, icon_response) =
                                ui.allocate_exact_size(Vec2::splat(14.0), Sense::click());
                            paint_ui_icon(
                                &ui.painter_at(icon_rect),
                                icon_rect.center(),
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
                            let label_response = ui.add(
                                egui::Label::new(
                                    RichText::new(&self.target_env)
                                        .size(11.0)
                                        .color(palette.muted),
                                )
                                .sense(Sense::click()),
                            );
                            icon_response.union(label_response)
                        })
                        .inner
                        .on_hover_text(target_tip);
                    if target_response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if target_response.clicked() {
                        ui.memory_mut(|memory| memory.toggle_popup(target_popup_id));
                    }
                    egui::popup_above_or_below_widget(
                        ui,
                        target_popup_id,
                        &target_response,
                        egui::AboveOrBelow::Above,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            ui.set_min_width(220.0);
                            for (target, description) in [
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
                                let active = self.target_env == target;
                                if ui.selectable_label(active, target).clicked() {
                                    self.target_env = target.to_string();
                                    if target == "Background Agent"
                                        && self.permission_mode == PermissionMode::Default
                                    {
                                        self.permission_mode = PermissionMode::AutoApproveEdits;
                                    }
                                }
                                ui.label(
                                    RichText::new(description)
                                        .size(9.5)
                                        .color(palette.muted),
                                );
                                ui.add_space(2.0);
                            }
                        },
                    );
                    ui.add_space(6.0);
                    self.render_permission_selector(ui, palette);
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
                        let msg_count = self.messages.len();
                        let thinking_elapsed_secs = self
                            .thinking_started_at
                            .map(|t| t.elapsed().as_secs())
                            .unwrap_or(0);
                        let workspace_root = rctx.workspace_root;
                        let mut edit_start: Option<(usize, String)> = None;
                        let mut edit_cancel = false;
                        let target_scroll_idx = self.scroll_to_msg_idx;
                        let mut scrolled_target = false;
                        for (idx, msg) in self.messages.iter().enumerate() {
                            if msg.role == "user" {
                                let is_editing = self.editing_user_msg_idx == Some(idx);
                                let frame_resp = egui::Frame::none()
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
                                                        .stroke(Stroke::NONE)
                                                        .rounding(Rounding::same(8.0))
                                                        .inner_margin(egui::Margin::symmetric(
                                                            11.0, 7.0,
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
                                if target_scroll_idx == Some(idx) {
                                    ui.scroll_to_rect(
                                        frame_resp.response.rect,
                                        Some(egui::Align::TOP),
                                    );
                                    scrolled_target = true;
                                }
                            } else {
                                let is_live_msg = idx + 1 == msg_count && self.stream_rx.is_some();
                                let asst_resp = egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(14.0, 6.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            let (av_rect, _) = ui.allocate_exact_size(
                                                Vec2::splat(20.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle(
                                                av_rect.center(),
                                                9.5,
                                                palette.elevated,
                                                Stroke::new(1.0_f32, palette.border),
                                            );
                                            paint_ui_icon(
                                                &ui.painter_at(av_rect),
                                                av_rect.center(),
                                                UiIcon::ChatSparkle,
                                                palette.accent_bright,
                                                0.78,
                                            );
                                            ui.label(
                                                RichText::new("Dardcor")
                                                    .size(11.5)
                                                    .color(if palette.dark {
                                                        Color32::WHITE
                                                    } else {
                                                        palette.text
                                                    })
                                                    .strong(),
                                            );
                                            if !msg.mode_tag.is_empty() && msg.mode_tag != "Agent" {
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
                                            }
                                        });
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

                                        let mut followup_prompt: Option<String> = None;
                                        if idx + 1 == msg_count
                                            && self.stream_rx.is_none()
                                            && !msg.content.trim().is_empty()
                                        {
                                            let followups = suggested_followups_for_message(
                                                msg,
                                                self.edited_files.len(),
                                            );
                                            if !followups.is_empty() {
                                                ui.add_space(6.0);
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing =
                                                        Vec2::new(6.0, 4.0);
                                                    for (label, prompt) in followups {
                                                        if ui
                                                            .add(
                                                                egui::Button::new(
                                                                    RichText::new(label)
                                                                        .size(10.5)
                                                                        .color(palette.accent_bright),
                                                                )
                                                                .fill(palette.elevated)
                                                                .stroke(Stroke::new(
                                                                    1.0_f32,
                                                                    palette.border,
                                                                ))
                                                                .rounding(Rounding::same(12.0)),
                                                            )
                                                            .clicked()
                                                        {
                                                            followup_prompt =
                                                                Some(prompt.to_string());
                                                        }
                                                    }
                                                });
                                            }
                                        }
                                        if let Some(fp) = followup_prompt {
                                            starter_prompt = Some(fp);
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
                                                            RichText::new(ui_icon_glyph(
                                                                UiIcon::ThumbsUp,
                                                            ))
                                                            .font(codicon_font(12.5))
                                                            .color(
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
                                                    .on_hover_text("Helpful")
                                                    .clicked()
                                                {
                                                    feedback_toggle =
                                                        Some((idx, MessageFeedback::Up));
                                                }
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(ui_icon_glyph(
                                                                UiIcon::ThumbsDown,
                                                            ))
                                                            .font(codicon_font(12.5))
                                                            .color(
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
                                                    .on_hover_text("Unhelpful")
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
                                                                RichText::new("Implement Plan")
                                                                    .size(11.0)
                                                                    .color(Color32::WHITE)
                                                                    .strong(),
                                                            )
                                                            .fill(palette.accent),
                                                        )
                                                        .on_hover_text(
                                                            "Switch to Agent mode and execute this plan",
                                                        )
                                                        .clicked()
                                                    {
                                                        implement_plan_clicked = true;
                                                    }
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
                                if target_scroll_idx == Some(idx) {
                                    ui.scroll_to_rect(
                                        asst_resp.response.rect,
                                        Some(egui::Align::TOP),
                                    );
                                    scrolled_target = true;
                                }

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
                        if scrolled_target {
                            self.scroll_to_msg_idx = None;
                        }
                        if let Some((e_idx, e_txt)) = edit_start {
                            self.editing_user_msg_idx = Some(e_idx);
                            self.editing_user_msg_text = e_txt;
                        } else if edit_cancel {
                            self.editing_user_msg_idx = None;
                            self.editing_user_msg_text.clear();
                        }

                        if let Some(ref mut q) = self.pending_question {
                            user_question_answer = render_user_question_card(
                                ui,
                                q,
                                &mut self.ask_user_custom_input,
                                palette,
                            );
                        }

                        if let Some(ref req) = self.pending_approval {
                            approval_choice = render_approval_card(
                                ui,
                                req,
                                &mut self.reject_feedback,
                                palette,
                            );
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

        if let Some(answer) = user_question_answer {
            if let Some(q) = self.pending_question.take() {
                self.ask_user_custom_input.clear();
                let _ = q.responder.send(answer);
                ctx.request_repaint();
            }
        }
        if let Some(decision) = approval_choice {
            if let Some(req) = self.pending_approval.take() {
                if decision == ApprovalDecision::AllowAllSession {
                    self.session_auto_approved = true;
                } else if decision == ApprovalDecision::AllowAlways {
                    self.always_allowed_tools.insert(req.tool_name.clone());
                    save_always_allowed_tools(&self.always_allowed_tools);
                }
                self.reject_feedback.clear();
                let _ = req.responder.send(decision);
                ctx.request_repaint();
            }
        }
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
        if implement_plan_clicked && starter_prompt.is_none() {
            starter_prompt = Some(self.prepare_implement_plan());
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
        let mut clear_clicked = false;
        egui::Frame::none()
            .inner_margin(egui::Margin::symmetric(10.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let w = if self.history_sessions.is_empty() {
                        ui.available_width()
                    } else {
                        (ui.available_width() - 28.0).max(80.0)
                    };
                    ui.add(
                        egui::TextEdit::singleline(&mut self.history_search)
                            .hint_text("Search chat sessions...")
                            .desired_width(w),
                    );
                    if !self.history_sessions.is_empty()
                        && icon_button(
                            ui,
                            UiIcon::Trash,
                            palette.muted,
                            palette.list_hover,
                            "Clear unpinned history (click again to clear pinned)",
                        )
                        .clicked()
                    {
                        clear_clicked = true;
                    }
                });
            });
        if clear_clicked {
            let has_unpinned = self.history_sessions.iter().any(|s| !s.pinned);
            let _ = self.clear_history_sessions(has_unpinned);
        }
        let q = self.history_search.trim().to_ascii_lowercase();
        let now_ms = now_epoch_ms();
        let mut restore_idx = None;
        let mut delete_idx = None;
        let mut pin_idx = None;
        let mut rename_start: Option<(String, String)> = None;
        let mut rename_commit: Option<(usize, String)> = None;
        let mut rename_cancel = false;

        ScrollArea::vertical()
            .id_salt("chat_history_list")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(4.0);
                let mut matching: Vec<(usize, String, String, u64, usize, String, bool)> = self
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
                            s.pinned,
                        )
                    })
                    .collect();
                matching.sort_by_key(|m| !m.6);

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
                    for (i, sess_id, title, updated_at_ms, msg_len, preview, pinned) in matching {
                        let is_renaming =
                            self.renaming_history_id.as_deref() == Some(sess_id.as_str());
                        egui::Frame::none()
                            .fill(palette.elevated)
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_renaming || pinned {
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
                                                if pinned {
                                                    ui.label(
                                                        RichText::new("Pinned")
                                                            .size(9.0)
                                                            .color(palette.accent_bright)
                                                            .strong(),
                                                    );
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
                                                if icon_button(
                                                    ui,
                                                    UiIcon::Bookmark,
                                                    if pinned {
                                                        palette.accent_bright
                                                    } else {
                                                        palette.muted
                                                    },
                                                    palette.list_hover,
                                                    if pinned {
                                                        "Unpin session"
                                                    } else {
                                                        "Pin session"
                                                    },
                                                )
                                                .clicked()
                                                {
                                                    pin_idx = Some(i);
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

        if let Some(i) = pin_idx {
            let _ = self.toggle_pin_history_session(i);
        } else if let Some(i) = delete_idx {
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
                                .small_button(
                                    RichText::new("Cancel").size(10.0).color(palette.muted),
                                )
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
                                egui::Label::new(RichText::new(&item.step).size(11.5).color(
                                    if item.status == TodoStatus::Completed {
                                        palette.muted
                                    } else {
                                        palette.text
                                    },
                                ))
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

    fn render_configure_tools_popup(&mut self, ui: &mut egui::Ui, palette: &ThemePalette) {
        ui.set_min_width(300.0);
        ui.set_max_width(340.0);
        let all = all_workspace_tool_definitions();
        let total = all.len();
        let enabled_count = all
            .iter()
            .filter(|t| {
                t.pointer("/function/name")
                    .and_then(|v| v.as_str())
                    .is_some_and(|n| !self.disabled_tools.contains(n))
            })
            .count();

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Configure Tools")
                    .size(11.5)
                    .color(palette.accent_bright)
                    .strong(),
            );
            egui::Frame::none()
                .fill(palette.selection)
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::symmetric(6.0, 1.0))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("{enabled_count}/{total}"))
                            .size(9.5)
                            .monospace()
                            .color(palette.accent_bright),
                    );
                });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.small_button("Enable All").clicked() {
                self.disabled_tools.clear();
            }
            if ui.small_button("Disable All").clicked() {
                for t in &all {
                    if let Some(n) = t.pointer("/function/name").and_then(|v| v.as_str()) {
                        self.disabled_tools.insert(n.to_string());
                    }
                }
            }
            if ui.small_button("Reset").clicked() {
                self.disabled_tools.clear();
                self.tools_search.clear();
            }
        });
        ui.add_space(4.0);
        ui.add(
            egui::TextEdit::singleline(&mut self.tools_search)
                .hint_text("Filter tools by name or description...")
                .desired_width(f32::INFINITY),
        );
        ui.separator();

        let q = self.tools_search.trim().to_ascii_lowercase();
        let categories = [
            "Files",
            "Search & Symbols",
            "Edit & Patch",
            "Terminal & Tests",
            "Git & Review",
            "Web & Memory",
            "Agent",
        ];

        egui::ScrollArea::vertical()
            .id_salt("chat_tools_cfg_scroll")
            .max_height(280.0)
            .show(ui, |ui| {
                for cat in categories {
                    let matching: Vec<(&str, &str)> = all
                        .iter()
                        .filter_map(|t| {
                            let name = t.pointer("/function/name")?.as_str()?;
                            let desc = t
                                .pointer("/function/description")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            if tool_category(name) != cat {
                                return None;
                            }
                            if !q.is_empty()
                                && !name.to_ascii_lowercase().contains(&q)
                                && !desc.to_ascii_lowercase().contains(&q)
                                && !cat.to_ascii_lowercase().contains(&q)
                            {
                                return None;
                            }
                            Some((name, desc))
                        })
                        .collect();
                    if matching.is_empty() {
                        continue;
                    }
                    ui.label(
                        RichText::new(cat.to_ascii_uppercase())
                            .size(9.5)
                            .color(palette.accent_bright)
                            .strong(),
                    );
                    for (name, desc) in matching {
                        let mut enabled = !self.disabled_tools.contains(name);
                        let resp =
                            ui.checkbox(&mut enabled, RichText::new(name).monospace().size(11.0));
                        if resp.changed() {
                            if enabled {
                                self.disabled_tools.remove(name);
                            } else {
                                self.disabled_tools.insert(name.to_string());
                            }
                        }
                        if !desc.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(desc).size(9.5).color(palette.muted),
                                    )
                                    .wrap(),
                                );
                            });
                        }
                    }
                    ui.add_space(4.0);
                }
            });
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

        if let Some((start_idx, q_low)) =
            active_at_mention(&self.prompt).map(|(s, q)| (s, q.to_ascii_lowercase()))
        {
            self.ensure_workspace_files_cache(rctx.workspace_root);
            let file_query = q_low.strip_prefix("file:").unwrap_or(&q_low);
            let mut picked_chip: Option<ContextChip> = None;
            let mut pick_file_dialog = false;
            let mut picked_ws_file: Option<PathBuf> = None;

            let mentions = [
                ("@file", "Pick a workspace file to attach", None),
                (
                    "@selection",
                    "Current editor selection",
                    Some(ContextChip::Selection),
                ),
                (
                    "@problems",
                    "Workspace diagnostics and compiler errors",
                    Some(ContextChip::Problems),
                ),
                (
                    "@git",
                    "Current Git branch, status, and diff",
                    Some(ContextChip::Git),
                ),
                (
                    "@terminal",
                    "Recent terminal and command output",
                    Some(ContextChip::Terminal),
                ),
                (
                    "@workspace",
                    "Workspace directory structure overview",
                    Some(ContextChip::Workspace),
                ),
            ];

            let matched_builtins: Vec<(&str, &str, Option<ContextChip>)> = mentions
                .into_iter()
                .filter(|(tag, _, _)| q_low.is_empty() || tag[1..].starts_with(&q_low))
                .collect();

            let matched_files: Vec<PathBuf> =
                if !file_query.is_empty() || q_low.starts_with("file:") {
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

    fn render_model_picker(
        &mut self,
        ui: &mut egui::Ui,
        rctx: &ChatRenderCtx<'_>,
        events: &mut Vec<ChatEvent>,
    ) {
        let palette = rctx.palette;
        let popup_id = ui.make_persistent_id("chat_searchable_model_picker");
        let pretty = pretty_model_name(&self.model);
        let max_pill_chars = ((ui.available_width() - 98.0) / 6.6).clamp(1.0, 22.0) as usize;
        let short_lbl: String = if max_pill_chars < 4 {
            String::new()
        } else if pretty.chars().count() > max_pill_chars {
            format!(
                "{}...",
                pretty
                    .chars()
                    .take(max_pill_chars.saturating_sub(2).max(4))
                    .collect::<String>()
            )
        } else {
            pretty
        };
        let prov_key = self.model.split('/').next().unwrap_or("");
        let pill_resp = egui::Frame::none()
            .fill(palette.elevated)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(4.0))
            .inner_margin(egui::Margin::symmetric(6.0, 2.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if let Some(tex) = rctx.logos.and_then(|l| l.provider_icon(prov_key)) {
                        ui.add(egui::Image::new(&tex).fit_to_exact_size(Vec2::splat(13.0)));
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
            .on_hover_text(format!("Active model: {} (click to switch)", self.model));

        if pill_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if pill_resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup_id));
        }

        let max_pop_w = ui.ctx().screen_rect().width().clamp(220.0, 320.0);
        egui::popup_above_or_below_widget(
            ui,
            popup_id,
            &pill_resp,
            egui::AboveOrBelow::Above,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(230.0_f32.min(max_pop_w));
                ui.set_max_width(max_pop_w);
                ui.add(
                    egui::TextEdit::singleline(&mut self.model_search)
                        .hint_text("Search models or providers...")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(4.0);
                let q = self.model_search.trim().to_ascii_lowercase();
                let groups = grouped_available_models(rctx.router_state);
                let mut selected_new: Option<String> = None;

                ScrollArea::vertical()
                    .id_salt("model_picker_scroll")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        let mut any_shown = false;
                        for group in &groups {
                            let filtered: Vec<&ModelOption> = group
                                .models
                                .iter()
                                .filter(|m| {
                                    q.is_empty()
                                        || m.full_id.to_ascii_lowercase().contains(&q)
                                        || m.display_name.to_ascii_lowercase().contains(&q)
                                        || group.provider_name.to_ascii_lowercase().contains(&q)
                                })
                                .collect();
                            if filtered.is_empty() {
                                continue;
                            }
                            any_shown = true;
                            ui.horizontal(|ui| {
                                if let Some(tex) =
                                    rctx.logos.and_then(|l| l.provider_icon(&group.provider_id))
                                {
                                    ui.add(
                                        egui::Image::new(&tex).fit_to_exact_size(Vec2::splat(13.0)),
                                    );
                                }
                                ui.label(
                                    RichText::new(&group.provider_name)
                                        .size(10.0)
                                        .color(palette.accent_bright)
                                        .strong(),
                                );
                            });
                            for item in filtered {
                                let is_cur = self.model == item.full_id;
                                let caps = infer_model_capabilities(
                                    &item.full_id,
                                    self.model_info_cache.get(&item.full_id),
                                );
                                let row = ui.horizontal(|ui| {
                                    let prefix = if is_cur { "* " } else { "  " };
                                    let resp = ui.selectable_label(
                                        is_cur,
                                        RichText::new(format!("{prefix}{}", item.display_name))
                                            .size(11.0)
                                            .color(if is_cur {
                                                palette.accent_bright
                                            } else {
                                                palette.text
                                            }),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 3.0;
                                            if let Some(ctx_len) = item.context_length {
                                                ui.label(
                                                    RichText::new(format_tokens_short(
                                                        ctx_len as usize,
                                                    ))
                                                    .size(9.5)
                                                    .monospace()
                                                    .color(palette.muted),
                                                );
                                            }
                                            if caps.reasoning {
                                                ui.label(
                                                    RichText::new("R")
                                                        .size(9.0)
                                                        .monospace()
                                                        .color(palette.accent_bright),
                                                )
                                                .on_hover_text("Supports reasoning");
                                            }
                                            if caps.tools {
                                                ui.label(
                                                    RichText::new("T")
                                                        .size(9.0)
                                                        .monospace()
                                                        .color(semantic_ok(palette)),
                                                )
                                                .on_hover_text("Supports tools");
                                            }
                                            if caps.vision {
                                                ui.label(
                                                    RichText::new("V")
                                                        .size(9.0)
                                                        .monospace()
                                                        .color(semantic_warn(palette)),
                                                )
                                                .on_hover_text("Supports vision");
                                            }
                                        },
                                    );
                                    resp.clicked()
                                });
                                if row.inner {
                                    selected_new = Some(item.full_id.clone());
                                }
                            }
                            ui.add_space(4.0);
                        }
                        if !any_shown {
                            ui.label(
                                RichText::new("No matching models.")
                                    .size(11.0)
                                    .color(palette.muted),
                            );
                        }
                    });

                ui.separator();
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Configure in Dardcor Router")
                                .size(11.0)
                                .color(palette.accent_bright),
                        )
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .min_size(Vec2::new(ui.available_width(), 24.0)),
                    )
                    .clicked()
                {
                    events.push(ChatEvent::OpenRouterDashboard);
                    ui.memory_mut(|m| m.close_popup());
                }

                if let Some(m) = selected_new {
                    self.model = m.clone();
                    rctx.router_state
                        .store
                        .update_settings(json!({ "defaultModel": m }));
                    self.model_search.clear();
                    ui.memory_mut(|mem| mem.close_popup());
                }
            },
        );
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
                let perm_icon = if self.mode.is_read_only() {
                    UiIcon::Shield
                } else {
                    match self.permission_mode {
                        PermissionMode::Default => UiIcon::Shield,
                        PermissionMode::AutoApproveEdits => UiIcon::Sparkle,
                        PermissionMode::FullAuto => UiIcon::WarningTriangle,
                        PermissionMode::Autopilot => UiIcon::Sparkle,
                    }
                };
                paint_ui_icon(
                    &ui.painter_at(s_rect),
                    s_rect.center(),
                    perm_icon,
                    if matches!(
                        self.permission_mode,
                        PermissionMode::FullAuto | PermissionMode::Autopilot
                    ) && !self.mode.is_read_only()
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
                    PermissionMode::Autopilot,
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
        } else if let Some(rest) = trimmed.strip_prefix("/doc") {
            let extra = rest.trim();
            if extra.is_empty() {
                "Generate concise, accurate documentation comments for the active file or symbol."
                    .to_string()
            } else {
                format!("Generate concise documentation comments for: {extra}")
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
                "Inspect all current compiler/workspace errors (@problems:errors) and fix them."
                    .to_string()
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
            let title = generate_semantic_title(&user_text);
            self.thread_title = title.clone();
            if !self.goal_dismissed && self.session_goal.is_none() {
                self.set_session_goal(&title);
            }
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

    fn dispatch_existing_conversation(&mut self, ctx: &egui::Context, rctx: &ChatRenderCtx<'_>) {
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

        let ws_name = rctx
            .workspace_root
            .file_name()
            .unwrap_or(rctx.workspace_root.as_os_str())
            .to_string_lossy()
            .into_owned();
        let stack = detect_workspace_stack(rctx.workspace_root);
        let active_rel = rctx.active_file_info.as_ref().map(|(p, _)| {
            p.strip_prefix(rctx.workspace_root)
                .unwrap_or(p)
                .to_string_lossy()
                .into_owned()
        });
        let (rules_prompt, rules_count) =
            load_workspace_rules(rctx.workspace_root, active_rel.as_deref());
        self.cached_rules_root = Some(rctx.workspace_root.to_path_buf());
        self.cached_rules_prompt = rules_prompt.clone();
        self.cached_rules_count = rules_count;

        let mode_guidance = match self.mode {
            ChatMode::Ask => {
                "Read-only Q&A mode. You may inspect workspace files, search code, inspect git status/diff/log, and read diagnostics, but do not modify files or execute shell commands."
            }
            ChatMode::Plan => {
                "Structured implementation planning mode. First inspect the codebase with read-only tools, then write a clear, actionable markdown implementation plan with concrete file paths, architecture choices, and verification steps. Do not modify files."
            }
            ChatMode::Edit => {
                "Targeted code editing mode. Apply minimal, accurate edits to workspace files using workspace tools and verify your changes."
            }
            ChatMode::Agent => {
                "Autonomous software engineering mode. Inspect relevant files, track multi-step tasks with manage_todo_list, apply changes cleanly, and verify with diagnostics or tests."
            }
        };

        let env_guidance = match self.target_env.as_str() {
            "Background Agent" => {
                "Session target: Background Agent. Work autonomously with minimal interruption and use run_command(is_background: true) for long-running servers or watchers."
            }
            "Cloud Agent" => {
                "Session target: Cloud Agent. Prefer read-only analysis and targeted patches; local shell execution remains strictly approval-gated."
            }
            _ => "Session target: Local interactive session.",
        };

        let mut sys = format!(
            "You are Dardcor Code, an AI Software Engineer integrated directly into Dardcor Code Editor, created by Dardcor Corporation.\n\
            Identity rules:\n\
            1. Always identify yourself solely as Dardcor Code.\n\
            2. Never mention upstream model names or third-party vendor identities.\n\
            3. Automatically reply in the exact language used by the developer.\n\
            4. Current mode: {} - {}\n\
            5. {}\n\
            6. Active workspace: `{}` ({}). Provide concise, accurate engineering solutions.",
            self.mode.label(),
            mode_guidance,
            env_guidance,
            ws_name,
            stack
        );

        if !rules_prompt.is_empty() {
            let clipped_rules: String = rules_prompt.chars().take(6000).collect();
            sys.push_str("\n\n");
            sys.push_str(&clipped_rules);
        }

        if self.include_active_file {
            if let Some((ref path, ref content)) = rctx.active_file_info {
                let snippet: String = content.chars().take(6000).collect();
                sys.push_str(&format!(
                    "\n\nActive file: {}\n```\n{}\n```",
                    path.display(),
                    snippet
                ));
            }
        }
        if self.include_selection {
            if let Some(ref sel) = self.editor_context.selection_text {
                if !sel.trim().is_empty() {
                    let clipped: String = sel.chars().take(3000).collect();
                    sys.push_str(&format!("\n\nSelected code:\n```\n{clipped}\n```"));
                }
            }
        }
        for att in &self.attached_files {
            if let Ok(text) = std::fs::read_to_string(att) {
                let snippet: String = text.chars().take(4000).collect();
                sys.push_str(&format!(
                    "\n\nAttached file: {}\n```\n{}\n```",
                    att.display(),
                    snippet
                ));
            }
        }

        let chips_to_attach = self.context_chips.clone();
        for chip in chips_to_attach {
            match chip {
                ContextChip::Selection => {
                    if let Some(ref sel) = self.editor_context.selection_text {
                        if !sel.trim().is_empty() {
                            let clipped: String = sel.chars().take(3000).collect();
                            sys.push_str(&format!("\n\n@selection:\n```\n{clipped}\n```"));
                        }
                    }
                }
                ContextChip::Problems => {
                    let summary = self
                        .editor_context
                        .problems_summary
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| quick_workspace_diagnostics_text(rctx.workspace_root));
                    let clipped: String = summary.chars().take(3000).collect();
                    sys.push_str(&format!("\n\n@problems:\n{clipped}"));
                }
                ContextChip::Git => {
                    let summary = self
                        .editor_context
                        .git_summary
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| quick_git_summary_text(rctx.workspace_root));
                    let clipped: String = summary.chars().take(3500).collect();
                    sys.push_str(&format!("\n\n@git:\n{clipped}"));
                }
                ContextChip::Terminal => {
                    let summary = self
                        .editor_context
                        .terminal_output
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| self.last_command_output.clone());
                    if !summary.trim().is_empty() {
                        let clipped: String = summary.chars().take(3000).collect();
                        sys.push_str(&format!("\n\n@terminal:\n```\n{clipped}\n```"));
                    }
                }
                ContextChip::Workspace => {
                    let opts = TreeScannerOptions {
                        max_depth: 3,
                        ..TreeScannerOptions::default()
                    };
                    if let Ok(tree) = DirectoryTreeScanner::scan(rctx.workspace_root, &opts) {
                        let formatted = DirectoryTreeScanner::format_tree(&tree);
                        let clipped: String = formatted.chars().take(3500).collect();
                        sys.push_str(&format!("\n\n@workspace:\n```\n{clipped}\n```"));
                    }
                }
            }
        }

        let latest_user_text = self
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content.as_str())
            .unwrap_or("");
        let inline_ctx = expand_inline_context_mentions(
            latest_user_text,
            rctx.workspace_root,
            &self.editor_context,
            &self.last_command_output,
        );
        if !inline_ctx.is_empty() {
            sys.push_str("\n\n");
            sys.push_str(&inline_ctx);
        }

        let last_user_idx = self
            .messages
            .iter()
            .take(self.messages.len().saturating_sub(1))
            .rposition(|m| m.role == "user");
        let mut image_parts: Vec<Value> = Vec::new();
        for img_path in &self.attached_images {
            if let Some(data_uri) = encode_image_data_uri(img_path) {
                image_parts.push(json!({
                    "type": "image_url",
                    "image_url": { "url": data_uri }
                }));
            }
        }

        let mut payload_messages: Vec<Value> = Vec::with_capacity(self.messages.len() + 1);
        payload_messages.push(json!({ "role": "system", "content": sys }));
        for (m_idx, m) in self
            .messages
            .iter()
            .take(self.messages.len().saturating_sub(1))
            .enumerate()
        {
            if Some(m_idx) == last_user_idx && !image_parts.is_empty() {
                let mut content_arr = vec![json!({ "type": "text", "text": m.content })];
                content_arr.extend(image_parts.clone());
                payload_messages.push(json!({ "role": m.role, "content": content_arr }));
            } else {
                payload_messages.push(json!({ "role": m.role, "content": m.content }));
            }
        }

        let auth_key = std::env::var("DARDCORROUTER_KEY").ok().or_else(|| {
            rctx.router_state
                .store
                .list_api_keys()
                .into_iter()
                .find(|k| k.is_active)
                .map(|k| k.key)
        });

        let internal_token = rctx.router_state.internal_token.clone();

        let model = self.model.clone();
        let port = rctx.router_port;
        let chat_mode = self.mode;
        let perm_mode = if self.target_env == "Background Agent"
            && self.permission_mode == PermissionMode::Default
        {
            PermissionMode::AutoApproveEdits
        } else {
            self.permission_mode
        };
        let session_approved = self.session_auto_approved;
        let workspace_root = rctx.workspace_root.to_path_buf();
        let existing_todos = self.todo_items.clone();
        let disabled_tools = self.disabled_tools.clone();
        let always_allowed_tools = self.always_allowed_tools.clone();
        let always_allowed_prefixes = self.always_allowed_command_prefixes.clone();
        let (send, recv) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let ctx_clone = ctx.clone();

        std::thread::spawn(move || {
            run_agent_stream(
                port,
                auth_key.as_deref(),
                Some(&internal_token),
                model,
                payload_messages,
                chat_mode,
                perm_mode,
                session_approved,
                existing_todos,
                disabled_tools,
                always_allowed_tools,
                always_allowed_prefixes,
                workspace_root,
                send,
                cancel_worker,
                ctx_clone,
            );
        });
        self.stream_rx = Some(recv);
        self.cancel_flag = Some(cancel);
        self.inline_notice = None;
    }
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

fn parse_file_mention_target(raw: &str) -> (&str, Option<usize>, Option<usize>) {
    if let Some((path_part, frag)) = raw.rsplit_once("#L") {
        let mut nums = frag.split('-').map(|s| s.trim_start_matches('L'));
        let start = nums.next().and_then(|n| n.parse::<usize>().ok());
        let end = nums.next().and_then(|n| n.parse::<usize>().ok()).or(start);
        return (path_part, start, end);
    }
    (raw, None, None)
}

fn expand_inline_context_mentions(
    text: &str,
    root: &Path,
    editor_ctx: &EditorContextSnapshot,
    last_cmd_output: &str,
) -> String {
    let mut sections: Vec<String> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let cancel = AtomicBool::new(false);

    for (idx, raw_tok) in tokens.iter().enumerate() {
        let tok = raw_tok.trim_end_matches([',', '.', ';', ')', ']', '"', '\'']);
        if tok.starts_with('@') && !tok[1..].is_empty() {
            let key = tok.to_ascii_lowercase();
            if !seen_keys.insert(key.clone()) {
                continue;
            }
            if tok.eq_ignore_ascii_case("@selection") {
                if let Some(ref sel) = editor_ctx.selection_text {
                    if !sel.trim().is_empty() {
                        let clipped: String = sel.chars().take(3000).collect();
                        sections.push(format!("@selection:\n```\n{clipped}\n```"));
                    }
                }
            } else if tok.eq_ignore_ascii_case("@problems:errors") {
                let summary = editor_ctx
                    .problems_summary
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| quick_workspace_diagnostics_text(root));
                let errors_only: Vec<&str> = summary
                    .lines()
                    .filter(|l| l.contains("[Error]") || l.to_ascii_lowercase().contains("error"))
                    .collect();
                let body = if errors_only.is_empty() {
                    "No errors detected.".to_string()
                } else {
                    errors_only.join("\n")
                };
                sections.push(format!("@problems:errors:\n{body}"));
            } else if tok.eq_ignore_ascii_case("@problems") {
                let summary = editor_ctx
                    .problems_summary
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| quick_workspace_diagnostics_text(root));
                let clipped: String = summary.chars().take(3000).collect();
                sections.push(format!("@problems:\n{clipped}"));
            } else if tok.eq_ignore_ascii_case("@git") || tok.eq_ignore_ascii_case("@git-changes") {
                let summary = editor_ctx
                    .git_summary
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| quick_git_summary_text(root));
                let clipped: String = summary.chars().take(3500).collect();
                sections.push(format!("{tok}:\n{clipped}"));
            } else if tok.eq_ignore_ascii_case("@terminal") {
                let summary = editor_ctx
                    .terminal_output
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| last_cmd_output.to_string());
                if !summary.trim().is_empty() {
                    let clipped: String = summary.chars().take(3000).collect();
                    sections.push(format!("@terminal:\n```\n{clipped}\n```"));
                }
            } else if tok.eq_ignore_ascii_case("@workspace") {
                let opts = TreeScannerOptions {
                    max_depth: 3,
                    ..TreeScannerOptions::default()
                };
                if let Ok(tree) = DirectoryTreeScanner::scan(root, &opts) {
                    let formatted = DirectoryTreeScanner::format_tree(&tree);
                    let clipped: String = formatted.chars().take(3500).collect();
                    sections.push(format!("@workspace:\n```\n{clipped}\n```"));
                }
            } else if let Some(target) = tok.strip_prefix("@file:") {
                let (rel_path, start, end) = parse_file_mention_target(target);
                if let Ok(abs) = resolve_workspace_path(root, rel_path) {
                    if let Ok(res) = FsTools::read_file(&abs, start, end, None) {
                        let clipped = ContextCompactor::truncate_tool_output(
                            &res.content,
                            Some(6000),
                            Some(200),
                        );
                        sections.push(format!("{tok}:\n```\n{}\n```", clipped.text));
                    }
                }
            } else if let Some(folder_path) = tok.strip_prefix("@folder:") {
                if let Ok(abs) = resolve_workspace_path(root, folder_path) {
                    let opts = TreeScannerOptions {
                        max_depth: 2,
                        ..TreeScannerOptions::default()
                    };
                    if let Ok(tree) = DirectoryTreeScanner::scan(&abs, &opts) {
                        let formatted = DirectoryTreeScanner::format_tree(&tree);
                        let clipped: String = formatted.chars().take(3500).collect();
                        sections.push(format!("{tok}:\n```\n{clipped}\n```"));
                    }
                }
            } else if let Some(url) = tok.strip_prefix("@url:") {
                if url.starts_with("http://") || url.starts_with("https://") {
                    if let Ok(fetched) = safe_web_fetch(url, 6000, &cancel) {
                        sections.push(format!("{tok}:\n{fetched}"));
                    }
                }
            }
        } else if tok.starts_with('#') && !tok[1..].is_empty() {
            let key = tok.to_ascii_lowercase();
            if !seen_keys.insert(key.clone()) {
                continue;
            }
            match tok {
                "#codebase" => {
                    let files = find_workspace_files(root, "", 50);
                    let opts = TreeScannerOptions {
                        max_depth: 3,
                        ..TreeScannerOptions::default()
                    };
                    let tree_txt = DirectoryTreeScanner::scan(root, &opts)
                        .map(|t| DirectoryTreeScanner::format_tree(&t))
                        .unwrap_or_default();
                    let clipped_tree: String = tree_txt.chars().take(2500).collect();
                    let file_list = files.join("\n");
                    sections.push(format!(
                        "#codebase:\n```\n{clipped_tree}\n```\nFiles:\n{file_list}"
                    ));
                }
                "#fileSearch" => {
                    let files = find_workspace_files(root, "", 80);
                    if !files.is_empty() {
                        sections.push(format!("#fileSearch:\n{}", files.join("\n")));
                    }
                }
                "#symbols" => {
                    let syms = collect_workspace_symbols_preview(root, 40);
                    if !syms.is_empty() {
                        sections.push(format!("#symbols:\n{syms}"));
                    }
                }
                "#changes" => {
                    let summary = quick_git_summary_text(root);
                    let clipped: String = summary.chars().take(3500).collect();
                    sections.push(format!("#changes:\n{clipped}"));
                }
                "#problems" => {
                    let summary = editor_ctx
                        .problems_summary
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| quick_workspace_diagnostics_text(root));
                    let clipped: String = summary.chars().take(3000).collect();
                    sections.push(format!("#problems:\n{clipped}"));
                }
                "#fetch" => {
                    if let Some(next_url) = tokens.get(idx + 1) {
                        let u = next_url.trim_end_matches([',', '.', ';', ')']);
                        if u.starts_with("http://") || u.starts_with("https://") {
                            if let Ok(fetched) = safe_web_fetch(u, 6000, &cancel) {
                                sections.push(format!("#fetch ({u}):\n{fetched}"));
                            }
                        }
                    }
                }
                "#terminalSelection" => {
                    let txt = editor_ctx
                        .terminal_output
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| editor_ctx.selection_text.clone())
                        .unwrap_or_default();
                    if !txt.trim().is_empty() {
                        let clipped: String = txt.chars().take(3000).collect();
                        sections.push(format!("#terminalSelection:\n```\n{clipped}\n```"));
                    }
                }
                "#terminalLastCommand" => {
                    let txt = if !last_cmd_output.trim().is_empty() {
                        last_cmd_output.to_string()
                    } else {
                        editor_ctx.terminal_output.clone().unwrap_or_default()
                    };
                    if !txt.trim().is_empty() {
                        let clipped: String = txt.chars().take(3000).collect();
                        sections.push(format!("#terminalLastCommand:\n```\n{clipped}\n```"));
                    }
                }
                _ => {}
            }
        }
    }

    sections.join("\n\n")
}

fn collect_workspace_symbols_preview(root: &Path, limit: usize) -> String {
    let mut out = Vec::new();
    let files = find_workspace_files(root, "", 120);
    for rel in files {
        let abs = root.join(&rel);
        let Ok(text) = std::fs::read_to_string(&abs) else {
            continue;
        };
        for (ln_idx, line) in text.lines().enumerate() {
            let t = line.trim();
            if t.starts_with("pub fn ")
                || t.starts_with("fn ")
                || t.starts_with("pub struct ")
                || t.starts_with("struct ")
                || t.starts_with("pub enum ")
                || t.starts_with("enum ")
                || t.starts_with("def ")
                || t.starts_with("class ")
                || t.starts_with("export function ")
                || t.starts_with("function ")
            {
                let sig: String = t.chars().take(90).collect();
                out.push(format!("{}:{}: {}", rel, ln_idx + 1, sig));
                if out.len() >= limit {
                    return out.join("\n");
                }
            }
        }
    }
    out.join("\n")
}

fn encode_image_data_uri(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > 8 * 1024 * 1024 {
        return None;
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        _ => "image/png",
    };
    Some(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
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

#[allow(dead_code)]
fn render_hint_pill(ui: &mut egui::Ui, key: &str, label: &str, palette: &ThemePalette) -> bool {
    let resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let k = egui::Frame::none()
                .fill(palette.elevated)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .rounding(Rounding::same(3.0))
                .inner_margin(egui::Margin::symmetric(4.0, 0.5))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(key)
                                .size(10.0)
                                .monospace()
                                .color(palette.accent_bright),
                        )
                        .sense(Sense::click()),
                    )
                })
                .inner;
            let l = ui.add(
                egui::Label::new(RichText::new(label).size(10.5).color(palette.muted))
                    .sense(Sense::click()),
            );
            k.union(l)
        })
        .inner;
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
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

fn render_shimmer_text(ui: &mut egui::Ui, text: &str, size: f32, palette: &ThemePalette) {
    let t = ui.ctx().input(|i| i.time);
    ui.ctx().request_repaint();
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
        ui.ctx().request_repaint();
        let pulse = 0.5 + 0.5 * (t * 4.5).sin() as f32;
        let b = palette.border;
        let a = palette.accent_bright;
        let lerp =
            |x: u8, y: u8| -> u8 { ((x as f32) + ((y as f32) - (x as f32)) * pulse).round() as u8 };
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

fn render_user_question_card(
    ui: &mut egui::Ui,
    q: &mut PendingUserQuestion,
    custom_input: &mut String,
    palette: &ThemePalette,
) -> Option<String> {
    let mut answer = None;
    let total = q.questions.len();
    if total == 0 {
        return Some("Skipped".to_string());
    }
    let idx = q.current_idx.min(total - 1);
    q.current_idx = idx;
    if let Some(saved) = q.custom_answers.get(idx) {
        if custom_input != saved && !saved.is_empty() && custom_input.is_empty() {
            *custom_input = saved.clone();
        }
    }

    egui::Frame::none()
        .fill(palette.elevated)
        .stroke(Stroke::new(1.5_f32, palette.accent))
        .rounding(Rounding::same(7.0))
        .inner_margin(egui::Margin::same(10.0))
        .outer_margin(egui::Margin::symmetric(14.0, 6.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                paint_ui_icon(
                    &ui.painter_at(ic_r),
                    ic_r.center(),
                    UiIcon::ChatSparkle,
                    palette.accent_bright,
                    0.95,
                );
                ui.label(
                    RichText::new("Clarification needed")
                        .size(12.0)
                        .color(if palette.dark {
                            Color32::WHITE
                        } else {
                            palette.text
                        })
                        .strong(),
                );
                if total > 1 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{} of {}", idx + 1, total))
                                .size(10.5)
                                .color(palette.muted),
                        );
                    });
                }
            });
            ui.add_space(4.0);
            let cur_q = q.questions[idx].clone();
            ui.add(
                egui::Label::new(
                    RichText::new(&cur_q.question)
                        .size(11.5)
                        .color(palette.text),
                )
                .wrap()
                .selectable(true),
            );
            if !cur_q.options.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for (opt_idx, opt) in cur_q.options.iter().enumerate() {
                        let is_selected =
                            q.selections.get(idx).is_some_and(|s| s.contains(&opt_idx));
                        let fill = if is_selected {
                            palette.selection
                        } else {
                            palette.panel
                        };
                        let label = if cur_q.multi_select && is_selected {
                            format!("[x] {opt}")
                        } else if cur_q.multi_select {
                            format!("[ ] {opt}")
                        } else {
                            opt.clone()
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(label).size(11.0).color(palette.accent_bright),
                                )
                                .fill(fill)
                                .stroke(Stroke::new(1.0_f32, palette.accent))
                                .rounding(Rounding::same(5.0)),
                            )
                            .clicked()
                        {
                            if total == 1 && !cur_q.multi_select {
                                answer = Some(opt.clone());
                            } else {
                                q.toggle_option(idx, opt_idx);
                                if !cur_q.multi_select && idx + 1 < total {
                                    if let Some(slot) = q.custom_answers.get_mut(idx) {
                                        *slot = custom_input.clone();
                                    }
                                    custom_input.clear();
                                    q.next_question();
                                }
                            }
                        }
                    }
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let te = ui.add(
                    egui::TextEdit::singleline(custom_input)
                        .hint_text("Or type a custom answer...")
                        .desired_width((ui.available_width() - 140.0).max(110.0)),
                );
                if let Some(slot) = q.custom_answers.get_mut(idx) {
                    *slot = custom_input.clone();
                }
                let enter = te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if total > 1 {
                    if ui
                        .add_enabled(
                            idx > 0,
                            egui::Button::new(RichText::new("Prev").size(10.5).color(palette.text))
                                .fill(palette.panel)
                                .stroke(Stroke::new(1.0_f32, palette.border)),
                        )
                        .clicked()
                    {
                        custom_input.clear();
                        q.prev_question();
                    }
                    if idx + 1 < total
                        && ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Next")
                                        .size(10.5)
                                        .color(palette.accent_bright),
                                )
                                .fill(palette.panel)
                                .stroke(Stroke::new(1.0_f32, palette.accent)),
                            )
                            .clicked()
                    {
                        custom_input.clear();
                        q.next_question();
                    }
                }
                let is_last = idx + 1 >= total;
                let can_submit = !custom_input.trim().is_empty()
                    || q.selections.iter().any(|s| !s.is_empty())
                    || (total > 1 && is_last);
                if (enter && !custom_input.trim().is_empty())
                    || (is_last
                        && ui
                            .add_enabled(
                                can_submit,
                                egui::Button::new(
                                    RichText::new("Submit")
                                        .size(11.0)
                                        .color(Color32::WHITE)
                                        .strong(),
                                )
                                .fill(palette.button),
                            )
                            .clicked())
                {
                    if total == 1 && !cur_q.multi_select && !custom_input.trim().is_empty() {
                        answer = Some(custom_input.trim().to_string());
                    } else {
                        answer = Some(q.format_answers());
                    }
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("Skip").size(10.5).color(palette.muted))
                            .fill(palette.panel)
                            .stroke(Stroke::new(1.0_f32, palette.border)),
                    )
                    .clicked()
                {
                    if idx + 1 < total {
                        if let Some(sel) = q.selections.get_mut(idx) {
                            sel.clear();
                        }
                        if let Some(slot) = q.custom_answers.get_mut(idx) {
                            slot.clear();
                        }
                        custom_input.clear();
                        q.next_question();
                    } else if total == 1 {
                        answer = Some("Skipped".to_string());
                    } else {
                        answer = Some(q.format_answers());
                    }
                }
            });
        });
    answer
}

fn render_approval_card(
    ui: &mut egui::Ui,
    req: &PendingApproval,
    reject_feedback: &mut String,
    palette: &ThemePalette,
) -> Option<ApprovalDecision> {
    let mut choice = None;
    let (risk_lbl, risk_col) = match req.risk {
        ToolRiskBadge::Low => ("Low Risk", semantic_ok(palette)),
        ToolRiskBadge::Medium => ("Medium Risk", semantic_warn(palette)),
        ToolRiskBadge::High => ("High Risk", semantic_err(palette)),
    };
    egui::Frame::none()
        .fill(palette.elevated)
        .stroke(Stroke::new(1.5_f32, palette.accent))
        .rounding(Rounding::same(7.0))
        .inner_margin(egui::Margin::same(10.0))
        .outer_margin(egui::Margin::symmetric(14.0, 6.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                paint_ui_icon(
                    &ui.painter_at(ic_r),
                    ic_r.center(),
                    UiIcon::Shield,
                    palette.accent_bright,
                    0.95,
                );
                ui.label(
                    RichText::new(format!("Approval required: {}", req.tool_name))
                        .size(12.0)
                        .color(if palette.dark {
                            Color32::WHITE
                        } else {
                            palette.text
                        })
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::Frame::none()
                        .fill(Color32::from_rgba_unmultiplied(
                            risk_col.r(),
                            risk_col.g(),
                            risk_col.b(),
                            30,
                        ))
                        .stroke(Stroke::new(1.0_f32, risk_col))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 1.0))
                        .show(ui, |ui| {
                            ui.label(RichText::new(risk_lbl).size(9.5).color(risk_col).strong());
                        });
                });
            });
            ui.add_space(3.0);
            ui.add(
                egui::Label::new(RichText::new(&req.summary).size(11.5).color(palette.text))
                    .wrap()
                    .selectable(true),
            );
            if let Some(ref warn) = req.caution {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(format!("Caution: {warn}"))
                        .size(10.5)
                        .color(semantic_warn(palette)),
                );
            }
            if !req.preview.trim().is_empty() {
                ui.add_space(4.0);
                egui::Frame::none()
                    .fill(palette.editor)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(4.0))
                    .inner_margin(egui::Margin::same(6.0))
                    .show(ui, |ui| {
                        ScrollArea::both()
                            .id_salt(("approval_preview", &req.call_id))
                            .max_height(140.0)
                            .show(ui, |ui| {
                                let mut job = LayoutJob::default();
                                let font = FontId::monospace(11.0);
                                for line in req.preview.lines().take(40) {
                                    let col = if line.starts_with('+') {
                                        semantic_ok(palette)
                                    } else if line.starts_with('-') {
                                        semantic_err(palette)
                                    } else {
                                        palette.text
                                    };
                                    job.append(line, 0.0, TextFormat::simple(font.clone(), col));
                                    job.append("\n", 0.0, TextFormat::simple(font.clone(), col));
                                }
                                ui.add(egui::Label::new(job).selectable(true));
                            });
                    });
            }
            ui.add_space(5.0);
            ui.add(
                egui::TextEdit::singleline(reject_feedback)
                    .hint_text("Optional feedback if rejecting...")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Allow")
                                .size(11.5)
                                .color(Color32::WHITE)
                                .strong(),
                        )
                        .fill(palette.button),
                    )
                    .clicked()
                {
                    choice = Some(ApprovalDecision::Allow);
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Allow Session")
                                .size(11.0)
                                .color(palette.accent_bright),
                        )
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0_f32, palette.accent)),
                    )
                    .clicked()
                {
                    choice = Some(ApprovalDecision::AllowAllSession);
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Allow Always")
                                .size(11.0)
                                .color(semantic_ok(palette)),
                        )
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0_f32, palette.border)),
                    )
                    .on_hover_text(format!(
                        "Always auto-approve '{}' across sessions",
                        req.tool_name
                    ))
                    .clicked()
                {
                    choice = Some(ApprovalDecision::AllowAlways);
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(approval_decline_label(reject_feedback))
                                .size(11.0)
                                .color(semantic_err(palette)),
                        )
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0_f32, palette.border)),
                    )
                    .clicked()
                {
                    let fb = reject_feedback.trim().to_string();
                    if fb.is_empty() {
                        choice = Some(ApprovalDecision::Skip);
                    } else {
                        choice = Some(ApprovalDecision::Reject(fb));
                    }
                }
            });
        });
    choice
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
        "run_command"
        | "run_tests"
        | "get_terminal_output"
        | "send_to_terminal"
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

fn suggested_followups_for_message(
    msg: &ChatMessage,
    edited_files_count: usize,
) -> Vec<(&'static str, &'static str)> {
    if edited_files_count > 0
        || msg
            .tools
            .iter()
            .any(|t| t.name.contains("edit") || t.name.contains("write"))
    {
        vec![
            ("Run tests", "/tests"),
            ("Review changes", "/review"),
            ("Explain changes", "Explain the changes you just made"),
        ]
    } else if msg.content.contains("```") {
        vec![
            ("Explain code", "Explain the code above in detail"),
            ("Write tests", "/tests"),
        ]
    } else {
        vec![
            ("Continue", "Continue"),
            ("Summarize", "Summarize the key points concisely"),
        ]
    }
}

fn format_duration_short(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else {
        format!("{:.1}s", (ms as f64) / 1000.0)
    }
}

pub fn format_tool_card_output(tool: &ToolRunCard) -> String {
    let mut parts = vec![format!("[{}]", tool.name)];
    let trimmed_args = tool.args_full.trim();
    if !trimmed_args.is_empty() && trimmed_args != "{}" {
        parts.push(format!("Args: {trimmed_args}"));
    }
    if !tool.summary.trim().is_empty() {
        parts.push(tool.summary.clone());
    }
    parts.join("\n")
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
        ui.ctx().request_repaint();
        let pulse = 0.5 + 0.5 * (t * 4.5).sin() as f32;
        let b = palette.border;
        let a = palette.accent_bright;
        let lerp =
            |x: u8, y: u8| -> u8 { ((x as f32) + ((y as f32) - (x as f32)) * pulse).round() as u8 };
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
                                ui.ctx().request_repaint();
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
                                                '@' => {
                                                    (palette.accent_bright, Color32::TRANSPARENT)
                                                }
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
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Output")
                                .size(9.5)
                                .color(palette.muted)
                                .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icon_button(
                                ui,
                                UiIcon::Copy,
                                palette.muted,
                                palette.list_hover,
                                "Copy tool output",
                            )
                            .clicked()
                            {
                                ui.ctx().copy_text(format_tool_card_output(tool));
                                extra_actions.push(ChatExtraAction::StatusMessage(format!(
                                    "Copied {} output",
                                    tool.name
                                )));
                            }
                        });
                    });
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

#[derive(Default)]
struct PendingToolCall {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
struct SseTurnOutput {
    content: String,
    tool_calls: Vec<PendingToolCall>,
}

#[derive(Default)]
pub struct ThinkTagSplitter {
    in_think: bool,
    pending: String,
}

impl ThinkTagSplitter {
    const OPEN: &'static str = "<think>";
    const CLOSE: &'static str = "</think>";

    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, chunk: &str) -> (String, String) {
        self.pending.push_str(chunk);
        let mut visible = String::new();
        let mut thinking = String::new();
        loop {
            if !self.in_think {
                if let Some(pos) = self.pending.find(Self::OPEN) {
                    visible.push_str(&self.pending[..pos]);
                    self.pending.drain(..pos + Self::OPEN.len());
                    self.in_think = true;
                    continue;
                }
                let keep = trailing_tag_prefix_len(&self.pending, Self::OPEN);
                let emit_len = self.pending.len() - keep;
                if emit_len > 0 {
                    visible.push_str(&self.pending[..emit_len]);
                    self.pending.drain(..emit_len);
                }
                break;
            } else {
                if let Some(pos) = self.pending.find(Self::CLOSE) {
                    thinking.push_str(&self.pending[..pos]);
                    self.pending.drain(..pos + Self::CLOSE.len());
                    self.in_think = false;
                    continue;
                }
                let keep = trailing_tag_prefix_len(&self.pending, Self::CLOSE);
                let emit_len = self.pending.len() - keep;
                if emit_len > 0 {
                    thinking.push_str(&self.pending[..emit_len]);
                    self.pending.drain(..emit_len);
                }
                break;
            }
        }
        (visible, thinking)
    }

    pub fn flush(&mut self) -> (String, String) {
        let rest = std::mem::take(&mut self.pending);
        if self.in_think {
            (String::new(), rest)
        } else {
            (rest, String::new())
        }
    }
}

fn trailing_tag_prefix_len(text: &str, tag: &str) -> usize {
    let max_check = text.len().min(tag.len().saturating_sub(1));
    for len in (1..=max_check).rev() {
        let start = text.len() - len;
        if text.is_char_boundary(start) && text[start..] == tag[..len] {
            return len;
        }
    }
    0
}

pub fn workspace_tool_definitions_for_mode(mode: ChatMode) -> Value {
    let all = all_workspace_tool_definitions();
    if mode.supports_tools() {
        return Value::Array(all);
    }
    let filtered: Vec<Value> = all
        .into_iter()
        .filter(|item| {
            item.pointer("/function/name")
                .and_then(|v| v.as_str())
                .is_some_and(|n| mode.is_tool_allowed(n))
        })
        .collect();
    Value::Array(filtered)
}

fn tool_category(name: &str) -> &'static str {
    match name {
        "read_file"
        | "write_file"
        | "delete_file"
        | "create_directory"
        | "move_file"
        | "list_directory"
        | "read_project_structure"
        | "open_file"
        | "view_image" => "Files",
        "find_files" | "grep_search" | "workspace_search" | "semantic_search"
        | "search_symbols" | "find_test_files" => "Search & Symbols",
        "edit_file" | "multi_edit" | "apply_patch" => "Edit & Patch",
        "run_command"
        | "get_terminal_output"
        | "send_to_terminal"
        | "kill_terminal"
        | "run_tests"
        | "get_diagnostics" => "Terminal & Tests",
        "git_status" | "git_diff" | "git_log" | "code_review" | "create_checkpoint"
        | "list_checkpoints" | "restore_checkpoint" => "Git & Review",
        "web_fetch" | "web_search" | "memory" => "Web & Memory",
        _ => "Agent",
    }
}

fn all_workspace_tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a text file inside the active workspace with optional 1-based line range.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "start_line": { "type": "integer" },
                        "end_line": { "type": "integer" }
                    },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "write_file",
                "description": "Create or overwrite a text file inside the active workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "content": { "type": "string" },
                        "overwrite": { "type": "boolean" }
                    },
                    "required": ["path", "content"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "edit_file",
                "description": "Replace a target snippet (single or replace_all) or insert text at insert_line inside a workspace file.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "target": { "type": "string" },
                        "replacement": { "type": "string" },
                        "replace_all": { "type": "boolean" },
                        "insert_line": { "type": "integer" }
                    },
                    "required": ["path", "replacement"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "multi_edit",
                "description": "Apply multiple sequential edits atomically on one file ({path, edits}) or across multiple files ({replacements}).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "edits": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "target": { "type": "string" },
                                    "replacement": { "type": "string" }
                                },
                                "required": ["target", "replacement"]
                            }
                        },
                        "replacements": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" },
                                    "filePath": { "type": "string" },
                                    "target": { "type": "string" },
                                    "oldString": { "type": "string" },
                                    "replacement": { "type": "string" },
                                    "newString": { "type": "string" }
                                }
                            }
                        }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "apply_patch",
                "description": "Apply a structured *** Begin Patch / *** Update File / *** Add File / *** Delete File patch atomically.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "input": { "type": "string" },
                        "explanation": { "type": "string" }
                    },
                    "required": ["input"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "delete_file",
                "description": "Delete an existing file inside the active workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" }
                    },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "create_directory",
                "description": "Create a directory (including nested parent folders) inside the active workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" }
                    },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "move_file",
                "description": "Move or rename a file inside the active workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "from": { "type": "string" },
                        "to": { "type": "string" }
                    },
                    "required": ["from", "to"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "open_file",
                "description": "Open a workspace file in the editor at an optional 1-based line number.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "line": { "type": "integer" }
                    },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "view_image",
                "description": "Inspect image file format, dimensions, size, and base64 metadata inside the workspace.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" }
                    },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "list_directory",
                "description": "List files and directories inside a workspace folder with optional recursive depth.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "recursive": { "type": "boolean" },
                        "max_depth": { "type": "integer" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "read_project_structure",
                "description": "Render an ASCII directory tree of the workspace or subfolder up to max_depth.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "max_depth": { "type": "integer" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "find_files",
                "description": "Search workspace file paths supporting **/ globstar, {a,b} braces, and substrings.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "max_results": { "type": "integer" }
                    },
                    "required": ["query"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "grep_search",
                "description": "Fast regex or literal content search with include_pattern glob filter and context_lines.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "path": { "type": "string" },
                        "case_sensitive": { "type": "boolean" },
                        "is_regexp": { "type": "boolean" },
                        "include_pattern": { "type": "string" },
                        "context_lines": { "type": "integer" },
                        "max_results": { "type": "integer" }
                    },
                    "required": ["query"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "workspace_search",
                "description": "BM25 relevance-ranked semantic code search across workspace source chunks.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "max_results": { "type": "integer" }
                    },
                    "required": ["query"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "search_symbols",
                "description": "Find functions, structs, enums, traits, classes, interfaces, methods, and headings with file:line locations.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "path": { "type": "string" },
                        "max_results": { "type": "integer" }
                    },
                    "required": ["query"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "find_test_files",
                "description": "Locate unit and integration test files matching workspace conventions or source paths.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "file_paths": {
                            "type": "array",
                            "items": { "type": "string" }
                        },
                        "max_results": { "type": "integer" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "run_command",
                "description": "Run a shell command inside a workspace cwd with safety checks, timeout, or background mode.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string" },
                        "cwd": { "type": "string" },
                        "timeout_secs": { "type": "integer" },
                        "is_background": { "type": "boolean" }
                    },
                    "required": ["command"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "get_terminal_output",
                "description": "Read recent buffered output and status from a background command terminal.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string" },
                        "tail_lines": { "type": "integer" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "send_to_terminal",
                "description": "Send stdin text to a running background command terminal.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string" },
                        "input": { "type": "string" }
                    },
                    "required": ["id", "input"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "kill_terminal",
                "description": "Terminate a running background command terminal process.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string" }
                    },
                    "required": ["id"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "run_tests",
                "description": "Auto-detect and run workspace tests (cargo test, npm test, pytest, go test) with structured summary.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "filter": { "type": "string" },
                        "path": { "type": "string" },
                        "timeout_secs": { "type": "integer" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "get_diagnostics",
                "description": "Run diagnostics scoped to an optional path (JSON/TOML/merge conflicts, cargo check, tsc, node, python).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "run_cargo": { "type": "boolean" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "git_status",
                "description": "Show current Git branch and working tree status.",
                "parameters": { "type": "object", "properties": {} }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "git_diff",
                "description": "Show Git diff for unstaged changes, staged changes, or a specific file.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "staged": { "type": "boolean" },
                        "path": { "type": "string" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "git_log",
                "description": "Show recent Git commits in the workspace repository.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "count": { "type": "integer" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "code_review",
                "description": "Run static code review and security analysis on git diff or a specific file.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "staged": { "type": "boolean" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "create_checkpoint",
                "description": "Create a named checkpoint snapshot of current modified workspace files.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "list_checkpoints",
                "description": "List saved Git and in-memory workspace checkpoints.",
                "parameters": { "type": "object", "properties": {} }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "restore_checkpoint",
                "description": "Restore workspace files to a saved Git checkpoint ID.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "checkpoint_id": { "type": "string" }
                    },
                    "required": ["checkpoint_id"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "web_fetch",
                "description": "Fetch one or more public HTTP/HTTPS URLs safely with SSRF protection and optional query snippet extraction.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "url": { "type": "string" },
                        "urls": {
                            "type": "array",
                            "items": { "type": "string" }
                        },
                        "query": { "type": "string" },
                        "max_chars": { "type": "integer" }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "web_search",
                "description": "Search the public web via DuckDuckGo with SSRF protection and clean parsed snippets.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "max_results": { "type": "integer" }
                    },
                    "required": ["query"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "memory",
                "description": "Persistent cross-session workspace memory store under .dardcor/memory/ (commands: view, create, replace, delete, list).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string" },
                        "key": { "type": "string" },
                        "content": { "type": "string" },
                        "old_str": { "type": "string" },
                        "new_str": { "type": "string" }
                    },
                    "required": ["command"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "manage_todo_list",
                "description": "Manage the active task plan checklist (actions: set, add, update, list, clear).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string" },
                        "id": { "type": "string" },
                        "step": { "type": "string" },
                        "status": { "type": "string" },
                        "explanation": { "type": "string" },
                        "items": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "step": { "type": "string" },
                                    "status": { "type": "string" },
                                    "explanation": { "type": "string" }
                                },
                                "required": ["step"]
                            }
                        }
                    },
                    "required": ["action"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "ask_user",
                "description": "Ask the user one or more clarifying questions with optional clickable choices and wait for their reply.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "question": { "type": "string" },
                        "options": {
                            "type": "array",
                            "items": { "type": "string" }
                        },
                        "multi_select": { "type": "boolean" },
                        "questions": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "question": { "type": "string" },
                                    "options": {
                                        "type": "array",
                                        "items": { "type": "string" }
                                    },
                                    "multi_select": { "type": "boolean" }
                                },
                                "required": ["question"]
                            }
                        }
                    }
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "switch_agent",
                "description": "Switch the active chat mode (agent, ask, edit, plan).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "mode": { "type": "string" }
                    },
                    "required": ["mode"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "list_skills_and_rules",
                "description": "List loaded .dardcor/rules, .dardcor/prompts, and workspace skills.",
                "parameters": { "type": "object", "properties": {} }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "run_subagent",
                "description": "Run a bounded nested read-only subagent via Dardcor Router to investigate a focused task and return findings.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "task": { "type": "string" },
                        "role": { "type": "string" },
                        "read_only": { "type": "boolean" }
                    },
                    "required": ["task"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "execution_subagent",
                "description": "Run a bounded nested execution subagent capable of reading and editing workspace files.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "task": { "type": "string" },
                        "role": { "type": "string" },
                        "read_only": { "type": "boolean" }
                    },
                    "required": ["task"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "skill",
                "description": "Load and read an installed SKILL.md instruction file and list its supporting files.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" }
                    },
                    "required": ["name"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "dardcor_lsp",
                "description": "Query workspace symbols, definitions, or references for a symbol or file.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "operation": { "type": "string", "enum": ["goToDefinition", "findReferences", "hover", "documentSymbol", "workspaceSymbol"] },
                        "symbol": { "type": "string" },
                        "path": { "type": "string" }
                    },
                    "required": ["operation"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "dardcor_getNotebookSummary",
                "description": "Summarize the cells of a Jupyter .ipynb notebook.",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "dardcor_editNotebook",
                "description": "Create or edit a cell in a Jupyter .ipynb notebook.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "cell_index": { "type": "integer" },
                        "source": { "type": "string" },
                        "cell_type": { "type": "string" }
                    },
                    "required": ["path", "source"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "dardcor_reverseDependencyXRay",
                "description": "Find files and symbols that depend on or reference a target file or symbol.",
                "parameters": {
                    "type": "object",
                    "properties": { "target": { "type": "string" } },
                    "required": ["target"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "dardcor_securitySynthesizer",
                "description": "Analyze code or file for security vulnerabilities.",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "dardcor_swarmConsensusMesh",
                "description": "Arbitrate candidate outputs via SwarmEngine consensus.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "candidates": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["candidates"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "dardcor_shadowWorktree",
                "description": "Create or remove an isolated shadow git worktree for speculative edits.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": ["create", "remove"] },
                        "branch": { "type": "string" },
                        "path": { "type": "string" }
                    },
                    "required": ["action"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "dardcor_sessionStoreSql",
                "description": "Search indexed workspace/chronicle history entries.",
                "parameters": {
                    "type": "object",
                    "properties": { "query": { "type": "string" } },
                    "required": ["query"]
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "dardcor_codeMode",
                "description": "Summarize workspace stack, structure, and available rules for multi-step coding.",
                "parameters": {
                    "type": "object",
                    "properties": { "goal": { "type": "string" } }
                }
            }
        }),
    ]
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

pub fn run_shell_command_cancellable(
    cmd_str: &str,
    cwd: &Path,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<(bool, String), String> {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", cmd_str]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", cmd_str]);
        c
    };
    run_process_cancellable(cmd.current_dir(cwd), timeout, cancel)
}

fn run_process_cancellable(
    cmd: &mut Command,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<(bool, String), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_reader = std::thread::spawn(move || {
        stdout_pipe
            .map(read_limited_pipe)
            .unwrap_or_else(String::new)
    });
    let err_reader = std::thread::spawn(move || {
        stderr_pipe
            .map(read_limited_pipe)
            .unwrap_or_else(String::new)
    });

    let started = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            terminate_child_tree(&mut child);
            return Err("Command cancelled by user.".to_string());
        }
        if started.elapsed() >= timeout {
            terminate_child_tree(&mut child);
            return Err(format!("Command timed out after {}s.", timeout.as_secs()));
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut combined = out_reader.join().unwrap_or_default();
                let err_txt = err_reader.join().unwrap_or_default();
                if !err_txt.is_empty() {
                    if !combined.is_empty() {
                        combined.push('\n');
                    }
                    combined.push_str(&err_txt);
                }
                let truncated =
                    ContextCompactor::truncate_tool_output(&combined, Some(6000), Some(180));
                return Ok((status.success(), truncated.text));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => {
                terminate_child_tree(&mut child);
                return Err(e.to_string());
            }
        }
    }
}

fn terminate_child_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid])
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn read_limited_pipe(mut reader: impl Read) -> String {
    const LIMIT: usize = 256 * 1024;
    let mut bytes = Vec::new();
    let _ = reader
        .by_ref()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes);
    let truncated = bytes.len() > LIMIT;
    if truncated {
        bytes.truncate(LIMIT);
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    }
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if truncated {
        text.push_str("\n[Output clipped at 256 KiB]");
    }
    text
}

struct BackgroundTerminal {
    child: Child,
    stdin: Option<ChildStdin>,
    buffer: Arc<Mutex<VecDeque<String>>>,
    exit_code: Arc<Mutex<Option<i32>>>,
    command: String,
}

static BG_TERMINAL_SEQ: AtomicU64 = AtomicU64::new(1);
static BG_TERMINALS: OnceLock<Mutex<HashMap<String, BackgroundTerminal>>> = OnceLock::new();

fn bg_terminals() -> &'static Mutex<HashMap<String, BackgroundTerminal>> {
    BG_TERMINALS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn spawn_background_command(cmd_str: &str, cwd: &Path) -> Result<String, String> {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", cmd_str]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", cmd_str]);
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;

    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let buffer = Arc::new(Mutex::new(VecDeque::with_capacity(256)));
    let exit_code = Arc::new(Mutex::new(None));

    let push_lines = |reader: Box<dyn Read + Send>, buf: Arc<Mutex<VecDeque<String>>>| {
        std::thread::spawn(move || {
            let mut br = BufReader::new(reader);
            let mut line = String::new();
            loop {
                line.clear();
                match br.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let clean = line.trim_end_matches(['\r', '\n']).to_string();
                        if let Ok(mut guard) = buf.lock() {
                            if guard.len() >= 2000 {
                                guard.pop_front();
                            }
                            guard.push_back(clean);
                        }
                    }
                }
            }
        });
    };

    if let Some(out) = stdout {
        push_lines(Box::new(out), Arc::clone(&buffer));
    }
    if let Some(err) = stderr {
        push_lines(Box::new(err), Arc::clone(&buffer));
    }

    let id = format!("term_{}", BG_TERMINAL_SEQ.fetch_add(1, Ordering::Relaxed));
    let entry = BackgroundTerminal {
        child,
        stdin,
        buffer,
        exit_code,
        command: cmd_str.to_string(),
    };
    if let Ok(mut guard) = bg_terminals().lock() {
        guard.insert(id.clone(), entry);
    }
    Ok(id)
}

fn read_background_output(id: &str, tail_lines: usize) -> Result<String, String> {
    let mut guard = bg_terminals()
        .lock()
        .map_err(|_| "Terminal registry lock poisoned".to_string())?;
    if id.is_empty() {
        if guard.is_empty() {
            return Ok("No background terminals running.".to_string());
        }
        let mut lines = Vec::new();
        for (tid, term) in guard.iter_mut() {
            if let Ok(Some(st)) = term.child.try_wait() {
                if let Ok(mut ec) = term.exit_code.lock() {
                    *ec = Some(st.code().unwrap_or(-1));
                }
            }
            let status = match term.exit_code.lock().ok().and_then(|g| *g) {
                Some(code) => format!("exited({code})"),
                None => "running".to_string(),
            };
            lines.push(format!("{tid} [{status}] {}", term.command));
        }
        return Ok(lines.join("\n"));
    }
    let Some(term) = guard.get_mut(id) else {
        return Err(format!("Unknown background terminal id '{id}'"));
    };
    if let Ok(Some(st)) = term.child.try_wait() {
        if let Ok(mut ec) = term.exit_code.lock() {
            *ec = Some(st.code().unwrap_or(-1));
        }
    }
    let status = match term.exit_code.lock().ok().and_then(|g| *g) {
        Some(code) => format!("exited (code {code})"),
        None => "running".to_string(),
    };
    let output = if let Ok(buf) = term.buffer.lock() {
        let skip = buf.len().saturating_sub(tail_lines);
        buf.iter()
            .skip(skip)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };
    Ok(format!("Terminal {id} [{status}]:\n{output}"))
}

fn send_background_input(id: &str, input: &str) -> Result<String, String> {
    let mut guard = bg_terminals()
        .lock()
        .map_err(|_| "Terminal registry lock poisoned".to_string())?;
    let Some(term) = guard.get_mut(id) else {
        return Err(format!("Unknown background terminal id '{id}'"));
    };
    let Some(stdin) = term.stdin.as_mut() else {
        return Err(format!("Terminal '{id}' stdin is closed"));
    };
    stdin
        .write_all(input.as_bytes())
        .map_err(|e| format!("Failed writing to stdin: {e}"))?;
    if !input.ends_with('\n') {
        let _ = stdin.write_all(b"\n");
    }
    let _ = stdin.flush();
    Ok(format!("Sent {} bytes to terminal {id}.", input.len()))
}

fn kill_background_terminal(id: &str) -> Result<String, String> {
    let mut guard = bg_terminals()
        .lock()
        .map_err(|_| "Terminal registry lock poisoned".to_string())?;
    let Some(mut term) = guard.remove(id) else {
        return Err(format!("Unknown background terminal id '{id}'"));
    };
    terminate_child_tree(&mut term.child);
    Ok(format!("Terminated background terminal {id}."))
}

struct AgentToolRuntime<'a> {
    root: &'a Path,
    todos: &'a mut TodoListManager,
    snapshots: &'a mut SnapshotTracker,
    send: &'a Sender<ChatStreamEvent>,
    cancel: &'a AtomicBool,
    router_port: u16,
    auth_key: Option<&'a str>,
    model: &'a str,
    last_added_lines: usize,
    last_removed_lines: usize,
    last_file_path: Option<String>,
}

fn build_approval_request(
    call_id: String,
    tool_name: &str,
    args: &Value,
    root: &Path,
    responder: Sender<ApprovalDecision>,
) -> PendingApproval {
    let mut caution = None;
    let mut risk = ToolRiskBadge::Medium;
    let (summary, preview) = match tool_name {
        "write_file" => {
            risk = ToolRiskBadge::Low;
            let rel = arg_path(args);
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let preview: String = content.lines().take(24).collect::<Vec<_>>().join("\n");
            (format!("Write {} ({} bytes)", rel, content.len()), preview)
        }
        "edit_file" => {
            risk = ToolRiskBadge::Low;
            let rel = arg_path(args);
            let target = arg_target(args);
            let replacement = arg_replacement(args);
            let mut diff = String::new();
            for l in target.lines().take(12) {
                diff.push_str(&format!("-{l}\n"));
            }
            for l in replacement.lines().take(12) {
                diff.push_str(&format!("+{l}\n"));
            }
            (format!("Edit {rel}"), diff)
        }
        "multi_edit" => {
            risk = ToolRiskBadge::Medium;
            if let Some(reps) = args.get("replacements").and_then(|v| v.as_array()) {
                let mut diff = String::new();
                for (i, item) in reps.iter().take(4).enumerate() {
                    let fp = arg_path(item);
                    diff.push_str(&format!("@@ {fp} (#{}) @@\n", i + 1));
                    for l in arg_target(item).lines().take(3) {
                        diff.push_str(&format!("-{l}\n"));
                    }
                    for l in arg_replacement(item).lines().take(3) {
                        diff.push_str(&format!("+{l}\n"));
                    }
                }
                (
                    format!("Apply {} multi-file replacement(s)", reps.len()),
                    diff,
                )
            } else {
                let rel = arg_path(args);
                let count = args
                    .get("edits")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                let mut diff = String::new();
                if let Some(arr) = args.get("edits").and_then(|v| v.as_array()) {
                    for (i, item) in arr.iter().take(4).enumerate() {
                        diff.push_str(&format!("@@ edit {} @@\n", i + 1));
                        for l in arg_target(item).lines().take(4) {
                            diff.push_str(&format!("-{l}\n"));
                        }
                        for l in arg_replacement(item).lines().take(4) {
                            diff.push_str(&format!("+{l}\n"));
                        }
                    }
                }
                (format!("Apply {count} edit(s) to {rel}"), diff)
            }
        }
        "apply_patch" => {
            risk = ToolRiskBadge::Medium;
            let patch = args
                .get("input")
                .or_else(|| args.get("patch"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let exp = args
                .get("explanation")
                .and_then(|v| v.as_str())
                .unwrap_or("Apply structured patch");
            let preview: String = patch.lines().take(28).collect::<Vec<_>>().join("\n");
            (exp.to_string(), preview)
        }
        "delete_file" => {
            risk = ToolRiskBadge::High;
            let rel = arg_path(args);
            caution = Some("This will permanently remove the file (checkpoint saved).".to_string());
            (format!("Delete file {rel}"), rel.to_string())
        }
        "create_directory" => {
            risk = ToolRiskBadge::Low;
            let rel = arg_path(args);
            (format!("Create directory {rel}"), rel.to_string())
        }
        "move_file" => {
            risk = ToolRiskBadge::Medium;
            let from = args.get("from").and_then(|v| v.as_str()).unwrap_or("");
            let to = args.get("to").and_then(|v| v.as_str()).unwrap_or("");
            (format!("Move {from} -> {to}"), format!("{from} -> {to}"))
        }
        "restore_checkpoint" => {
            risk = ToolRiskBadge::High;
            let cid = args
                .get("checkpoint_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            caution =
                Some("Restoring a git checkpoint resets tracked workspace files.".to_string());
            (format!("Restore checkpoint {cid}"), cid.to_string())
        }
        "run_command" => {
            let cmd = args
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let root_s = root.to_string_lossy();
            let analysis = TerminalSecurityGuard::analyze_command(cmd, Some(&root_s));
            risk = match analysis.risk_level {
                RiskLevel::Safe => ToolRiskBadge::Low,
                RiskLevel::Caution => {
                    caution = Some(analysis.reasons.join("; "));
                    ToolRiskBadge::Medium
                }
                RiskLevel::Dangerous => {
                    caution = Some(analysis.reasons.join("; "));
                    ToolRiskBadge::High
                }
            };
            (
                format!("Run command in {}", root.display()),
                cmd.to_string(),
            )
        }
        "run_tests" => {
            risk = ToolRiskBadge::Low;
            let filter = args.get("filter").and_then(|v| v.as_str()).unwrap_or("");
            (
                if filter.is_empty() {
                    "Run workspace test suite".to_string()
                } else {
                    format!("Run tests matching '{filter}'")
                },
                filter.to_string(),
            )
        }
        "send_to_terminal" | "kill_terminal" => {
            risk = ToolRiskBadge::Medium;
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
            (format!("{tool_name} on {id}"), args.to_string())
        }
        "web_fetch" => {
            risk = ToolRiskBadge::Low;
            let url = args.get("url").and_then(|v| v.as_str()).unwrap_or("");
            (format!("Fetch URL: {url}"), url.to_string())
        }
        _ => (
            format!("Execute {tool_name}"),
            args.to_string().chars().take(240).collect(),
        ),
    };
    PendingApproval {
        call_id,
        tool_name: tool_name.to_string(),
        summary,
        preview,
        caution,
        risk,
        responder,
    }
}

fn arg_path(args: &Value) -> &str {
    args.get("path")
        .or_else(|| args.get("file_path"))
        .or_else(|| args.get("filePath"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

fn arg_target(args: &Value) -> &str {
    args.get("target")
        .or_else(|| args.get("old_string"))
        .or_else(|| args.get("oldString"))
        .or_else(|| args.get("old_text"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

fn arg_replacement(args: &Value) -> &str {
    args.get("replacement")
        .or_else(|| args.get("new_string"))
        .or_else(|| args.get("newString"))
        .or_else(|| args.get("new_text"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

fn record_file_checkpoint(
    rt: &mut AgentToolRuntime<'_>,
    abs_path: &Path,
    existed_before: bool,
    original_content: Option<String>,
    current_content: Option<String>,
) {
    let (added, removed) =
        count_diff_lines(original_content.as_deref(), current_content.as_deref());
    rt.last_added_lines = rt.last_added_lines.saturating_add(added);
    rt.last_removed_lines = rt.last_removed_lines.saturating_add(removed);
    let key = abs_path.to_string_lossy().into_owned();
    if !rt.snapshots.has(&key) {
        rt.snapshots
            .track(&key, original_content.as_deref().unwrap_or(""));
    }
    rt.snapshots
        .update(&key, current_content.as_deref().unwrap_or(""));
    let norm_root =
        crate::explorer::canonical_clean(rt.root).unwrap_or_else(|_| rt.root.to_path_buf());
    let rel = abs_path
        .strip_prefix(&norm_root)
        .unwrap_or(abs_path)
        .to_string_lossy()
        .replace('\\', "/");
    if rt.last_file_path.is_none() {
        rt.last_file_path = Some(rel.clone());
    }
    let _ = rt.send.send(ChatStreamEvent::FileCheckpoint {
        abs_path: abs_path.to_path_buf(),
        rel_path: rel,
        existed_before,
        original_content,
        current_content,
    });
}

fn execute_workspace_tool(
    rt: &mut AgentToolRuntime<'_>,
    mode: ChatMode,
    name: &str,
    args: &Value,
) -> (bool, String, bool) {
    let effective_name = if name == "semantic_search" {
        "workspace_search"
    } else {
        name
    };
    if !mode.is_tool_allowed(effective_name) {
        return (
            false,
            format!(
                "Tool '{name}' is disabled in {} mode (read-only tools only).",
                mode.label()
            ),
            false,
        );
    }
    if effective_name == "memory" && mode.is_read_only() {
        let cmd = args
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("view")
            .to_ascii_lowercase();
        if !matches!(cmd.as_str(), "view" | "list") {
            return (
                false,
                format!(
                    "Memory command '{cmd}' is disabled in {} mode (read-only).",
                    mode.label()
                ),
                false,
            );
        }
    }

    match effective_name {
        "read_file" => {
            let rel = arg_path(args);
            let mut ignore_rules = IgnoreRuleSet::new();
            ignore_rules.load_from_dir(rt.root);
            if ignore_rules.is_ignored(rel) {
                return (
                    false,
                    format!(
                        "Access denied: '{}' is ignored by .dardcorignore / .gitignore",
                        rel
                    ),
                    false,
                );
            }
            let start = args
                .get("start_line")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize);
            let end = args
                .get("end_line")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize);
            match resolve_workspace_path(rt.root, rel)
                .and_then(|p| FsTools::read_file(&p, start, end, None).map_err(|e| e.to_string()))
            {
                Ok(res) => {
                    rt.last_file_path = Some(rel.to_string());
                    let clipped =
                        ContextCompactor::truncate_tool_output(&res.content, Some(8000), Some(260));
                    (
                        true,
                        format!("Lines {} total:\n{}", res.total_lines, clipped.text),
                        false,
                    )
                }
                Err(err) => (false, err, false),
            }
        }
        "write_file" => {
            let rel = arg_path(args);
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            if let Err(err) =
                SafetyGuard::validate_file_content(content.as_bytes(), &SafetyConfig::default())
            {
                return (false, format!("SafetyGuard rejected write: {err}"), false);
            }
            let overwrite = args
                .get("overwrite")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            match resolve_workspace_path(rt.root, rel) {
                Ok(p) => {
                    let existed_before = p.exists();
                    let original = if existed_before {
                        std::fs::read_to_string(&p).ok()
                    } else {
                        None
                    };
                    match FsTools::write_file(&p, content, overwrite, false) {
                        Ok(()) => {
                            record_file_checkpoint(
                                rt,
                                &p,
                                existed_before,
                                original,
                                Some(content.to_string()),
                            );
                            (
                                true,
                                format!("Wrote {} bytes to {rel}", content.len()),
                                true,
                            )
                        }
                        Err(e) => (false, e.to_string(), false),
                    }
                }
                Err(err) => (false, err, false),
            }
        }
        "edit_file" => {
            let rel = arg_path(args);
            let target = arg_target(args);
            let replacement = arg_replacement(args);
            let replace_all = args
                .get("replace_all")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let insert_line = args
                .get("insert_line")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize);
            match resolve_workspace_path(rt.root, rel) {
                Ok(path) => match std::fs::read_to_string(&path) {
                    Ok(orig) => {
                        if let Some(line_num) = insert_line {
                            if target.is_empty() {
                                let mut lines: Vec<String> =
                                    orig.lines().map(|l| l.to_string()).collect();
                                let idx = line_num.saturating_sub(1).min(lines.len());
                                let ins_lines: Vec<String> =
                                    replacement.lines().map(|l| l.to_string()).collect();
                                let count = ins_lines.len().max(1);
                                if ins_lines.is_empty() {
                                    lines.insert(idx, String::new());
                                } else {
                                    for (off, l) in ins_lines.into_iter().enumerate() {
                                        lines.insert(idx + off, l);
                                    }
                                }
                                let mut updated = lines.join("\n");
                                if orig.ends_with('\n') || !updated.ends_with('\n') {
                                    updated.push('\n');
                                }
                                return match std::fs::write(&path, &updated) {
                                    Ok(()) => {
                                        record_file_checkpoint(
                                            rt,
                                            &path,
                                            true,
                                            Some(orig),
                                            Some(updated),
                                        );
                                        (
                                            true,
                                            format!(
                                                "Inserted {count} line(s) at line {line_num} in {rel}"
                                            ),
                                            true,
                                        )
                                    }
                                    Err(e) => (false, e.to_string(), false),
                                };
                            }
                        }
                        if target.is_empty() {
                            return (
                                false,
                                "Missing 'target' (or specify 'insert_line' for line insertion)."
                                    .to_string(),
                                false,
                            );
                        }
                        if replace_all {
                            let count = orig.matches(target).count();
                            if count == 0 {
                                return (
                                    false,
                                    format!("Target snippet not found in {rel}."),
                                    false,
                                );
                            }
                            let updated = orig.replace(target, replacement);
                            return match std::fs::write(&path, &updated) {
                                Ok(()) => {
                                    record_file_checkpoint(
                                        rt,
                                        &path,
                                        true,
                                        Some(orig),
                                        Some(updated),
                                    );
                                    (
                                        true,
                                        format!("Replaced {count} occurrence(s) in {rel}"),
                                        true,
                                    )
                                }
                                Err(e) => (false, e.to_string(), false),
                            };
                        }
                        match SmartEditor::replace(
                            &orig,
                            target,
                            replacement,
                            &SmartEditOptions::default(),
                        ) {
                            Ok(res) => match std::fs::write(&path, &res.new_content) {
                                Ok(()) => {
                                    record_file_checkpoint(
                                        rt,
                                        &path,
                                        true,
                                        Some(orig),
                                        Some(res.new_content),
                                    );
                                    (
                                        true,
                                        format!(
                                            "Updated {rel} (matched layer {})",
                                            res.layer_matched
                                        ),
                                        true,
                                    )
                                }
                                Err(e) => (false, e.to_string(), false),
                            },
                            Err(e) => (false, e.to_string(), false),
                        }
                    }
                    Err(e) => (false, e.to_string(), false),
                },
                Err(err) => (false, err, false),
            }
        }
        "multi_edit" => {
            let opts = SmartEditOptions::default();
            if let Some(reps) = args.get("replacements").and_then(|v| v.as_array()) {
                if reps.is_empty() {
                    return (false, "Empty 'replacements' array".to_string(), false);
                }
                let mut staged: BTreeMap<PathBuf, (String, String, String)> = BTreeMap::new();
                for (i, item) in reps.iter().enumerate() {
                    let rel = arg_path(item);
                    if rel.trim().is_empty() {
                        return (
                            false,
                            format!("Replacement #{} is missing path/filePath", i + 1),
                            false,
                        );
                    }
                    let path = match resolve_workspace_path(rt.root, rel) {
                        Ok(p) => p,
                        Err(e) => return (false, format!("Replacement #{}: {e}", i + 1), false),
                    };
                    if !staged.contains_key(&path) {
                        match std::fs::read_to_string(&path) {
                            Ok(orig) => {
                                staged.insert(path.clone(), (rel.to_string(), orig.clone(), orig));
                            }
                            Err(e) => {
                                return (
                                    false,
                                    format!("Replacement #{} failed reading {rel}: {e}", i + 1),
                                    false,
                                );
                            }
                        }
                    }
                    let entry = staged.get_mut(&path).unwrap();
                    let target = arg_target(item);
                    let replacement = arg_replacement(item);
                    match SmartEditor::replace(&entry.2, target, replacement, &opts) {
                        Ok(res) => entry.2 = res.new_content,
                        Err(e) => {
                            return (
                                false,
                                format!("Replacement #{} failed in {rel}: {e}", i + 1),
                                false,
                            );
                        }
                    }
                }
                let mut touched = Vec::new();
                for (path, (rel, orig, working)) in staged {
                    if let Err(e) = std::fs::write(&path, &working) {
                        return (false, format!("Failed writing {rel}: {e}"), false);
                    }
                    record_file_checkpoint(rt, &path, true, Some(orig), Some(working));
                    touched.push(rel);
                }
                return (
                    true,
                    format!(
                        "Applied {} replacement(s) across {} file(s): {}",
                        reps.len(),
                        touched.len(),
                        touched.join(", ")
                    ),
                    true,
                );
            }

            let rel = arg_path(args);
            let Some(edits) = args.get("edits").and_then(|v| v.as_array()) else {
                return (
                    false,
                    "Missing 'edits' or 'replacements' array".to_string(),
                    false,
                );
            };
            if edits.is_empty() {
                return (false, "Empty 'edits' array".to_string(), false);
            }
            match resolve_workspace_path(rt.root, rel) {
                Ok(path) => match std::fs::read_to_string(&path) {
                    Ok(orig) => {
                        let mut working = orig.clone();
                        for (i, edit) in edits.iter().enumerate() {
                            let target = arg_target(edit);
                            let replacement = arg_replacement(edit);
                            match SmartEditor::replace(&working, target, replacement, &opts) {
                                Ok(res) => working = res.new_content,
                                Err(e) => {
                                    return (
                                        false,
                                        format!("Edit #{} failed in {rel}: {e}", i + 1),
                                        false,
                                    );
                                }
                            }
                        }
                        match std::fs::write(&path, &working) {
                            Ok(()) => {
                                record_file_checkpoint(rt, &path, true, Some(orig), Some(working));
                                (
                                    true,
                                    format!("Applied {} edit(s) to {rel}", edits.len()),
                                    true,
                                )
                            }
                            Err(e) => (false, e.to_string(), false),
                        }
                    }
                    Err(e) => (false, e.to_string(), false),
                },
                Err(err) => (false, err, false),
            }
        }
        "apply_patch" => {
            let input = args
                .get("input")
                .or_else(|| args.get("patch"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if input.trim().is_empty() {
                return (false, "Empty patch input".to_string(), false);
            }
            let parsed = match PatchParser::parse_patch(input) {
                Ok(files) if !files.is_empty() => files,
                Ok(_) => {
                    return (
                        false,
                        "Patch contained no file operations".to_string(),
                        false,
                    )
                }
                Err(e) => return (false, format!("Patch parse failed: {e}"), false),
            };

            enum StagedPatchOp {
                Write {
                    abs: PathBuf,
                    rel: String,
                    existed_before: bool,
                    orig: Option<String>,
                    next: String,
                },
                Delete {
                    abs: PathBuf,
                    rel: String,
                    orig: Option<String>,
                },
            }

            let mut ops = Vec::new();
            for pf in parsed {
                let abs = match resolve_workspace_path(rt.root, &pf.file_path) {
                    Ok(p) => p,
                    Err(e) => return (false, format!("{}: {e}", pf.file_path), false),
                };
                match pf.action_type {
                    PatchActionType::Add => {
                        let existed = abs.exists();
                        let orig = if existed {
                            std::fs::read_to_string(&abs).ok()
                        } else {
                            None
                        };
                        let next = pf.new_content.unwrap_or_default();
                        ops.push(StagedPatchOp::Write {
                            abs,
                            rel: pf.file_path,
                            existed_before: existed,
                            orig,
                            next,
                        });
                    }
                    PatchActionType::Update => {
                        let orig = match std::fs::read_to_string(&abs) {
                            Ok(s) => s,
                            Err(e) => {
                                return (
                                    false,
                                    format!("Cannot read {}: {e}", pf.file_path),
                                    false,
                                );
                            }
                        };
                        let updated = match PatchParser::apply_to_content(&orig, &pf.chunks) {
                            Ok(s) => s,
                            Err(e) => {
                                return (
                                    false,
                                    format!("Failed applying patch to {}: {e}", pf.file_path),
                                    false,
                                );
                            }
                        };
                        ops.push(StagedPatchOp::Write {
                            abs,
                            rel: pf.file_path,
                            existed_before: true,
                            orig: Some(orig),
                            next: updated,
                        });
                    }
                    PatchActionType::Delete => {
                        if !abs.exists() || abs.is_dir() {
                            return (
                                false,
                                format!("Cannot delete non-file {}", pf.file_path),
                                false,
                            );
                        }
                        let orig = std::fs::read_to_string(&abs).ok();
                        ops.push(StagedPatchOp::Delete {
                            abs,
                            rel: pf.file_path,
                            orig,
                        });
                    }
                    PatchActionType::Move => {
                        let orig = match std::fs::read_to_string(&abs) {
                            Ok(s) => s,
                            Err(e) => {
                                return (false, format!("Cannot read {}: {e}", pf.file_path), false)
                            }
                        };
                        let dest_rel = pf.move_path.unwrap_or_else(|| pf.file_path.clone());
                        let dest_abs = match resolve_workspace_path(rt.root, &dest_rel) {
                            Ok(p) => p,
                            Err(e) => return (false, format!("{dest_rel}: {e}"), false),
                        };
                        ops.push(StagedPatchOp::Delete {
                            abs,
                            rel: pf.file_path,
                            orig: Some(orig.clone()),
                        });
                        ops.push(StagedPatchOp::Write {
                            abs: dest_abs,
                            rel: dest_rel,
                            existed_before: false,
                            orig: None,
                            next: orig,
                        });
                    }
                }
            }

            let mut summary_lines = Vec::new();
            for op in ops {
                match op {
                    StagedPatchOp::Write {
                        abs,
                        rel,
                        existed_before,
                        orig,
                        next,
                    } => {
                        if let Some(parent) = abs.parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        if let Err(e) = std::fs::write(&abs, &next) {
                            return (false, format!("Failed writing {rel}: {e}"), false);
                        }
                        record_file_checkpoint(rt, &abs, existed_before, orig, Some(next));
                        summary_lines.push(format!(
                            "{} {rel}",
                            if existed_before { "Updated" } else { "Added" }
                        ));
                    }
                    StagedPatchOp::Delete { abs, rel, orig } => {
                        if let Err(e) = std::fs::remove_file(&abs) {
                            return (false, format!("Failed deleting {rel}: {e}"), false);
                        }
                        record_file_checkpoint(rt, &abs, true, orig, None);
                        summary_lines.push(format!("Deleted {rel}"));
                    }
                }
            }
            (true, summary_lines.join("\n"), true)
        }
        "delete_file" => {
            let rel = arg_path(args);
            match resolve_workspace_path(rt.root, rel) {
                Ok(path) => {
                    let norm_root = crate::explorer::canonical_clean(rt.root)
                        .unwrap_or_else(|_| rt.root.to_path_buf());
                    if path == norm_root {
                        return (false, "Cannot delete workspace root".to_string(), false);
                    }
                    if !path.exists() {
                        return (false, format!("File not found: {rel}"), false);
                    }
                    if path.is_dir() {
                        return (false, format!("Refusing to delete directory: {rel}"), false);
                    }
                    let orig = std::fs::read_to_string(&path).ok();
                    match std::fs::remove_file(&path) {
                        Ok(()) => {
                            record_file_checkpoint(rt, &path, true, orig, None);
                            (true, format!("Deleted {rel}"), true)
                        }
                        Err(e) => (false, e.to_string(), false),
                    }
                }
                Err(err) => (false, err, false),
            }
        }
        "create_directory" => {
            let rel = arg_path(args);
            if rel.trim().is_empty() {
                return (false, "Missing directory 'path'".to_string(), false);
            }
            match resolve_workspace_path(rt.root, rel) {
                Ok(path) => match std::fs::create_dir_all(&path) {
                    Ok(()) => (true, format!("Created directory {rel}"), true),
                    Err(e) => (false, e.to_string(), false),
                },
                Err(e) => (false, e, false),
            }
        }
        "move_file" => {
            let from_rel = args
                .get("from")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let to_rel = args.get("to").and_then(|v| v.as_str()).unwrap_or("").trim();
            if from_rel.is_empty() || to_rel.is_empty() {
                return (
                    false,
                    "Both 'from' and 'to' paths are required".to_string(),
                    false,
                );
            }
            let from_abs = match resolve_workspace_path(rt.root, from_rel) {
                Ok(p) => p,
                Err(e) => return (false, e, false),
            };
            let to_abs = match resolve_workspace_path(rt.root, to_rel) {
                Ok(p) => p,
                Err(e) => return (false, e, false),
            };
            if !from_abs.exists() {
                return (false, format!("Source not found: {from_rel}"), false);
            }
            let orig_from = std::fs::read_to_string(&from_abs).ok();
            let existed_to = to_abs.exists();
            let orig_to = if existed_to {
                std::fs::read_to_string(&to_abs).ok()
            } else {
                None
            };
            if let Some(parent) = to_abs.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::rename(&from_abs, &to_abs) {
                Ok(()) => {
                    if let Some(ref content) = orig_from {
                        record_file_checkpoint(rt, &from_abs, true, orig_from.clone(), None);
                        record_file_checkpoint(
                            rt,
                            &to_abs,
                            existed_to,
                            orig_to,
                            Some(content.clone()),
                        );
                    }
                    (true, format!("Moved {from_rel} -> {to_rel}"), true)
                }
                Err(e) => (false, e.to_string(), false),
            }
        }
        "open_file" => {
            let rel = arg_path(args);
            let line = args
                .get("line")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize);
            match resolve_workspace_path(rt.root, rel) {
                Ok(abs) => {
                    if !abs.is_file() {
                        return (false, format!("File not found: {rel}"), false);
                    }
                    rt.last_file_path = Some(rel.to_string());
                    let _ = rt.send.send(ChatStreamEvent::OpenFile {
                        abs_path: abs,
                        line,
                    });
                    let msg = match line {
                        Some(l) => format!("Opened {rel} at line {l}."),
                        None => format!("Opened {rel} in editor."),
                    };
                    (true, msg, false)
                }
                Err(e) => (false, e, false),
            }
        }
        "view_image" => {
            let rel = arg_path(args);
            match resolve_workspace_path(rt.root, rel) {
                Ok(abs) => match inspect_image_metadata(&abs, rel) {
                    Ok(summary) => {
                        rt.last_file_path = Some(rel.to_string());
                        (true, summary, false)
                    }
                    Err(e) => (false, e, false),
                },
                Err(e) => (false, e, false),
            }
        }
        "list_directory" => {
            let rel = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let recursive = args
                .get("recursive")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let max_depth = args
                .get("max_depth")
                .and_then(|v| v.as_u64())
                .map(|d| (d as usize).clamp(1, 4))
                .unwrap_or(if recursive { 2 } else { 1 });
            match resolve_workspace_path(rt.root, rel).and_then(|p| {
                FsTools::list_directory(&p, recursive, max_depth).map_err(|e| e.to_string())
            }) {
                Ok(entries) => {
                    let norm_root = crate::explorer::canonical_clean(rt.root)
                        .unwrap_or_else(|_| rt.root.to_path_buf());
                    let lines: Vec<String> = entries
                        .into_iter()
                        .filter(|e| {
                            !e.path.contains(".git")
                                && !e.path.contains("node_modules")
                                && !e.path.contains("target")
                        })
                        .take(120)
                        .map(|e| {
                            let ep = Path::new(&e.path);
                            let rel_s = ep
                                .strip_prefix(&norm_root)
                                .unwrap_or(ep)
                                .to_string_lossy()
                                .replace('\\', "/");
                            if e.is_dir {
                                format!("{rel_s}/")
                            } else {
                                rel_s
                            }
                        })
                        .collect();
                    (true, lines.join("\n"), false)
                }
                Err(err) => (false, err, false),
            }
        }
        "read_project_structure" => {
            let rel = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let max_depth = args
                .get("max_depth")
                .and_then(|v| v.as_u64())
                .map(|d| (d as usize).clamp(1, 6))
                .unwrap_or(4);
            match resolve_workspace_path(rt.root, rel) {
                Ok(target) => {
                    let opts = TreeScannerOptions {
                        max_depth,
                        ..TreeScannerOptions::default()
                    };
                    match DirectoryTreeScanner::scan(&target, &opts) {
                        Ok(tree) => {
                            let formatted = DirectoryTreeScanner::format_tree(&tree);
                            let clipped = ContextCompactor::truncate_tool_output(
                                &formatted,
                                Some(6000),
                                Some(200),
                            );
                            (true, clipped.text, false)
                        }
                        Err(e) => (false, e.to_string(), false),
                    }
                }
                Err(e) => (false, e, false),
            }
        }
        "find_files" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if query.is_empty() {
                return (false, "Empty file search query".to_string(), false);
            }
            let limit = args
                .get("max_results")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(1, 120))
                .unwrap_or(60);
            let hits = find_workspace_files(rt.root, query, limit);
            if hits.is_empty() {
                (true, format!("No files matched '{query}'."), false)
            } else {
                (true, hits.join("\n"), false)
            }
        }
        "grep_search" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if query.is_empty() {
                return (false, "Empty grep query".to_string(), false);
            }
            let search_root = match args.get("path").and_then(|v| v.as_str()) {
                Some(p) if !p.trim().is_empty() => match resolve_workspace_path(rt.root, p) {
                    Ok(rp) => rp,
                    Err(e) => return (false, e, false),
                },
                _ => rt.root.to_path_buf(),
            };
            let case_sensitive = args
                .get("case_sensitive")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let is_regexp = args
                .get("is_regexp")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let include_pattern = args
                .get("include_pattern")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let context_lines = args
                .get("context_lines")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).min(5))
                .unwrap_or(0);
            let limit = args
                .get("max_results")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(1, 80))
                .unwrap_or(40);
            let opts = SearchOptions {
                case_sensitive,
                whole_word: false,
                use_regex: is_regexp,
                include_filter: include_pattern.clone(),
                ..SearchOptions::default()
            };
            let res = if is_regexp {
                search_with_options(&search_root, query, &opts, limit, rt.cancel).or_else(|_| {
                    let literal_opts = SearchOptions {
                        use_regex: false,
                        ..opts.clone()
                    };
                    search_with_options(&search_root, query, &literal_opts, limit, rt.cancel)
                })
            } else {
                search_with_options(&search_root, query, &opts, limit, rt.cancel)
            };
            match res {
                Ok(hits) => {
                    let norm_root = crate::explorer::canonical_clean(rt.root)
                        .unwrap_or_else(|_| rt.root.to_path_buf());
                    let mut out_lines = Vec::new();
                    let mut file_cache: HashMap<PathBuf, Vec<String>> = HashMap::new();
                    for h in hits {
                        let rel = h
                            .path
                            .strip_prefix(&norm_root)
                            .unwrap_or(&h.path)
                            .to_string_lossy()
                            .replace('\\', "/");
                        if context_lines == 0 {
                            out_lines.push(format!("{rel}:{}: {}", h.line, h.preview));
                        } else {
                            let lines = file_cache.entry(h.path.clone()).or_insert_with(|| {
                                std::fs::read_to_string(&h.path)
                                    .map(|s| s.lines().map(|l| l.to_string()).collect())
                                    .unwrap_or_default()
                            });
                            let idx = (h.line as usize).saturating_sub(1);
                            let start = idx.saturating_sub(context_lines);
                            let end = (idx + context_lines + 1).min(lines.len());
                            for (li, line_txt) in lines.iter().enumerate().take(end).skip(start) {
                                let sep = if li == idx { ':' } else { '-' };
                                out_lines.push(format!("{rel}{sep}{}{sep} {}", li + 1, line_txt));
                            }
                            out_lines.push("--".to_string());
                        }
                    }
                    if out_lines.is_empty() {
                        (true, "No matches found.".to_string(), false)
                    } else {
                        (true, out_lines.join("\n"), false)
                    }
                }
                Err(e) => (false, e, false),
            }
        }
        "workspace_search" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if query.is_empty() {
                return (false, "Empty workspace search query".to_string(), false);
            }
            let max_results = args
                .get("max_results")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(1, 20))
                .unwrap_or(8);
            let out = run_workspace_bm25_search(rt.root, query, max_results);
            (true, out, false)
        }
        "search_symbols" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let search_root = match args.get("path").and_then(|v| v.as_str()) {
                Some(p) if !p.trim().is_empty() => match resolve_workspace_path(rt.root, p) {
                    Ok(rp) => rp,
                    Err(e) => return (false, e, false),
                },
                _ => rt.root.to_path_buf(),
            };
            let max_results = args
                .get("max_results")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(1, 100))
                .unwrap_or(40);
            let hits = extract_workspace_symbols(rt.root, &search_root, query, max_results);
            if hits.is_empty() {
                (true, format!("No symbols matched '{query}'."), false)
            } else {
                (true, hits.join("\n"), false)
            }
        }
        "find_test_files" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let file_paths: Vec<String> = args
                .get("file_paths")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let max_results = args
                .get("max_results")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(1, 80))
                .unwrap_or(40);
            let hits = locate_workspace_test_files(rt.root, query, &file_paths, max_results);
            if hits.is_empty() {
                (true, "No matching test files found.".to_string(), false)
            } else {
                (true, hits.join("\n"), false)
            }
        }
        "run_command" => {
            let cmd = args
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if cmd.is_empty() {
                return (false, "Empty command".to_string(), false);
            }
            let cwd = match args.get("cwd").and_then(|v| v.as_str()) {
                Some(c) if !c.trim().is_empty() => match resolve_workspace_path(rt.root, c) {
                    Ok(p) if p.is_dir() => p,
                    Ok(_) => return (false, format!("cwd is not a directory: {c}"), false),
                    Err(e) => return (false, e, false),
                },
                _ => rt.root.to_path_buf(),
            };
            let cwd_s = cwd.to_string_lossy();
            let analysis = TerminalSecurityGuard::analyze_command(cmd, Some(&cwd_s));
            if analysis.risk_level == RiskLevel::Dangerous {
                return (
                    false,
                    format!("Blocked dangerous command: {}", analysis.reasons.join("; ")),
                    false,
                );
            }
            let is_background = args
                .get("is_background")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if is_background {
                return match spawn_background_command(cmd, &cwd) {
                    Ok(id) => (
                        true,
                        format!(
                            "Started background terminal '{id}' in {} running: {cmd}\nUse get_terminal_output(id: \"{id}\") to inspect output or kill_terminal(id: \"{id}\") to stop.",
                            cwd.display()
                        ),
                        false,
                    ),
                    Err(e) => (false, e, false),
                };
            }
            let secs = args
                .get("timeout_secs")
                .and_then(|v| v.as_u64())
                .unwrap_or(DEFAULT_CMD_TIMEOUT_SECS)
                .clamp(1, 120);
            match run_shell_command_cancellable(cmd, &cwd, Duration::from_secs(secs), rt.cancel) {
                Ok((ok, out)) => {
                    let _ = rt.send.send(ChatStreamEvent::CommandOutput(out.clone()));
                    (ok, out, false)
                }
                Err(e) => (false, e, false),
            }
        }
        "get_terminal_output" => {
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
            let tail = args
                .get("tail_lines")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(1, 500))
                .unwrap_or(80);
            match read_background_output(id, tail) {
                Ok(out) => (true, out, false),
                Err(e) => (false, e, false),
            }
        }
        "send_to_terminal" => {
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
            let input = args.get("input").and_then(|v| v.as_str()).unwrap_or("");
            match send_background_input(id, input) {
                Ok(msg) => (true, msg, false),
                Err(e) => (false, e, false),
            }
        }
        "kill_terminal" => {
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
            match kill_background_terminal(id) {
                Ok(msg) => (true, msg, false),
                Err(e) => (false, e, false),
            }
        }
        "run_tests" => {
            let filter = args
                .get("filter")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let target_dir = match args.get("path").and_then(|v| v.as_str()) {
                Some(p) if !p.trim().is_empty() => match resolve_workspace_path(rt.root, p) {
                    Ok(rp) => {
                        if rp.is_file() {
                            rp.parent().unwrap_or(rt.root).to_path_buf()
                        } else {
                            rp
                        }
                    }
                    Err(e) => return (false, e, false),
                },
                _ => rt.root.to_path_buf(),
            };
            let timeout = Duration::from_secs(
                args.get("timeout_secs")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(90)
                    .clamp(5, 300),
            );
            run_workspace_tests_tool(&target_dir, filter, timeout, rt.cancel)
        }
        "git_status" => {
            let branch =
                GitInspector::get_current_branch(rt.root).unwrap_or_else(|_| "unknown".to_string());
            match GitInspector::get_status(rt.root) {
                Ok(files) => {
                    if files.is_empty() {
                        (
                            true,
                            format!("Branch: {branch}\nWorking tree clean."),
                            false,
                        )
                    } else {
                        let lines: Vec<String> = files
                            .into_iter()
                            .take(100)
                            .map(|f| {
                                let scope = if f.is_staged { "staged" } else { "unstaged" };
                                format!("[{scope}] {} {}", f.status_code, f.path)
                            })
                            .collect();
                        (
                            true,
                            format!("Branch: {branch}\n{}", lines.join("\n")),
                            false,
                        )
                    }
                }
                Err(e) => (false, e, false),
            }
        }
        "git_diff" => {
            let staged = args
                .get("staged")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let path_opt = args
                .get("path")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let raw = if let Some(rel) = path_opt {
                match resolve_workspace_path(rt.root, rel) {
                    Ok(abs) => {
                        let norm_root = crate::explorer::canonical_clean(rt.root)
                            .unwrap_or_else(|_| rt.root.to_path_buf());
                        let rel_norm = abs
                            .strip_prefix(&norm_root)
                            .unwrap_or(&abs)
                            .to_string_lossy()
                            .into_owned();
                        let mut cmd = Command::new("git");
                        cmd.arg("diff").arg("--no-color");
                        if staged {
                            cmd.arg("--cached");
                        }
                        cmd.arg("--").arg(&rel_norm).current_dir(rt.root);
                        run_process_cancellable(&mut cmd, Duration::from_secs(15), rt.cancel)
                            .map(|(_, s)| s)
                    }
                    Err(e) => Err(e),
                }
            } else {
                GitInspector::get_diff(rt.root, staged)
            };
            match raw {
                Ok(diff) => {
                    if diff.trim().is_empty() {
                        (true, "No diff changes.".to_string(), false)
                    } else {
                        let clipped =
                            ContextCompactor::truncate_tool_output(&diff, Some(6000), Some(180));
                        (true, clipped.text, false)
                    }
                }
                Err(e) => (false, e, false),
            }
        }
        "git_log" => {
            let count = args
                .get("count")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(1, 50))
                .unwrap_or(10);
            match GitInspector::get_log(rt.root, count) {
                Ok(entries) => {
                    let lines: Vec<String> = entries
                        .into_iter()
                        .map(|e| {
                            let short: String = e.hash.chars().take(8).collect();
                            format!("{short} | {} | {} | {}", e.author, e.date, e.message)
                        })
                        .collect();
                    (true, lines.join("\n"), false)
                }
                Err(e) => (false, e, false),
            }
        }
        "code_review" => {
            let staged = args
                .get("staged")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let path_opt = args
                .get("path")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let diff_text = if let Some(rel) = path_opt {
                match resolve_workspace_path(rt.root, rel) {
                    Ok(abs) => {
                        let norm_root = crate::explorer::canonical_clean(rt.root)
                            .unwrap_or_else(|_| rt.root.to_path_buf());
                        let rel_norm = abs
                            .strip_prefix(&norm_root)
                            .unwrap_or(&abs)
                            .to_string_lossy()
                            .replace('\\', "/");
                        let mut cmd = Command::new("git");
                        cmd.arg("diff").arg("--no-color");
                        if staged {
                            cmd.arg("--cached");
                        }
                        cmd.arg("--").arg(&rel_norm).current_dir(rt.root);
                        let git_out =
                            run_process_cancellable(&mut cmd, Duration::from_secs(15), rt.cancel)
                                .map(|(_, s)| s)
                                .unwrap_or_default();
                        if !git_out.trim().is_empty() {
                            git_out
                        } else if abs.is_file() {
                            match std::fs::read_to_string(&abs) {
                                Ok(content) => synthesize_diff_for_review(&rel_norm, &content),
                                Err(e) => return (false, e.to_string(), false),
                            }
                        } else {
                            String::new()
                        }
                    }
                    Err(e) => return (false, e, false),
                }
            } else {
                GitInspector::get_diff(rt.root, staged).unwrap_or_default()
            };
            if diff_text.trim().is_empty() {
                return (true, "No changes available to review.".to_string(), false);
            }
            let report = CodeReviewEngine::analyze_diff(&diff_text);
            let mut out = format!("{}\n", report.summary);
            for f in &report.findings {
                out.push_str(&format!(
                    "- [{:?} {}] {}:{} {}\n",
                    f.severity, f.rule_id, f.file_path, f.line_number, f.message
                ));
                if let Some(ref patch) = f.suggested_patch {
                    out.push_str(&format!("  Suggestion: {patch}\n"));
                }
            }
            (true, out, false)
        }
        "get_diagnostics" => {
            let run_cargo = args
                .get("run_cargo")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let path_opt = args
                .get("path")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            run_scoped_diagnostics(rt.root, path_opt, run_cargo, rt.cancel)
        }
        "manage_todo_list" => {
            let (ok, text) = execute_todo_tool(rt.todos, args);
            let _ = rt
                .send
                .send(ChatStreamEvent::TodoUpdated(rt.todos.list().to_vec()));
            (ok, text, false)
        }
        "web_fetch" => {
            let max_chars = args
                .get("max_chars")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(500, 12_000))
                .unwrap_or(6000);
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let mut urls = Vec::new();
            if let Some(arr) = args.get("urls").and_then(|v| v.as_array()) {
                for u in arr.iter().take(5) {
                    if let Some(s) = u.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        urls.push(s.to_string());
                    }
                }
            }
            if let Some(single) = args.get("url").and_then(|v| v.as_str()).map(str::trim) {
                if !single.is_empty() && !urls.iter().any(|u| u == single) {
                    urls.push(single.to_string());
                }
            }
            if urls.is_empty() {
                return (
                    false,
                    "Missing 'url' or 'urls' parameter.".to_string(),
                    false,
                );
            }
            let per_url_budget = (max_chars / urls.len()).max(800);
            let mut sections = Vec::new();
            let mut any_ok = false;
            for u in &urls {
                match safe_web_fetch(
                    u,
                    if query.is_some() {
                        24_000
                    } else {
                        per_url_budget
                    },
                    rt.cancel,
                ) {
                    Ok(text) => {
                        any_ok = true;
                        let body = if let Some(q) = query {
                            extract_query_snippets(&text, q, per_url_budget)
                        } else {
                            text
                        };
                        if urls.len() == 1 {
                            sections.push(body);
                        } else {
                            sections.push(format!("=== {u} ===\n{body}"));
                        }
                    }
                    Err(err) => {
                        sections.push(format!("=== {u} ===\nError: {err}"));
                    }
                }
            }
            (any_ok, sections.join("\n\n"), false)
        }
        "web_search" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if query.is_empty() {
                return (false, "Empty web search query".to_string(), false);
            }
            let max_results = args
                .get("max_results")
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).clamp(1, 10))
                .unwrap_or(5);
            match run_duckduckgo_search(query, max_results, rt.cancel) {
                Ok(out) => (true, out, false),
                Err(err) => (false, err, false),
            }
        }
        "memory" => execute_memory_tool(rt.root, args),
        "create_checkpoint" => {
            let name = args
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("agent-checkpoint");
            let modified_count = rt.snapshots.all_modified().len();
            let mgr = CheckpointManager::new(rt.root);
            match mgr.create_checkpoint(name) {
                Ok(cp) => (
                    true,
                    format!(
                        "Created git checkpoint '{}' ({}) with {} tracked modified file(s).",
                        cp.description,
                        &cp.id[..12.min(cp.id.len())],
                        modified_count
                    ),
                    false,
                ),
                Err(_) => (
                    true,
                    format!(
                        "Recorded in-memory file checkpoint '{}' covering {} tracked modified file(s).",
                        name, modified_count
                    ),
                    false,
                ),
            }
        }
        "list_checkpoints" => {
            let mut out = Vec::new();
            let mut cmd = Command::new("git");
            cmd.args([
                "for-each-ref",
                "--sort=-creatordate",
                "--format=%(refname:short) | %(objectname:short) | %(creatordate:relative) | %(subject)",
                "refs/dardcor/checkpoints/",
            ])
            .current_dir(rt.root);
            if let Ok((true, git_out)) =
                run_process_cancellable(&mut cmd, Duration::from_secs(10), rt.cancel)
            {
                if !git_out.trim().is_empty() {
                    out.push("Git checkpoints:".to_string());
                    out.push(git_out.trim().to_string());
                }
            }
            let mem_count = rt.snapshots.all_modified().len();
            out.push(format!("In-memory modified file snapshots: {mem_count}"));
            (true, out.join("\n"), false)
        }
        "restore_checkpoint" => {
            let cid = args
                .get("checkpoint_id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if cid.is_empty()
                || !cid
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/' | '.'))
            {
                return (false, "Invalid checkpoint_id".to_string(), false);
            }
            let mgr = CheckpointManager::new(rt.root);
            match mgr.restore_checkpoint(cid) {
                Ok(()) => (true, format!("Restored git checkpoint '{cid}'."), true),
                Err(e) => (false, e.to_string(), false),
            }
        }
        "ask_user" => {
            let mut items: Vec<UserQuestionItem> = Vec::new();
            if let Some(q_arr) = args.get("questions").and_then(|v| v.as_array()) {
                for entry in q_arr.iter().take(6) {
                    let q_text = entry
                        .get("question")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if q_text.is_empty() {
                        continue;
                    }
                    let opts: Vec<String> = entry
                        .get("options")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                                .filter(|s| !s.is_empty())
                                .take(8)
                                .collect()
                        })
                        .unwrap_or_default();
                    let multi = entry
                        .get("multi_select")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    items.push(UserQuestionItem {
                        question: q_text.to_string(),
                        options: opts,
                        multi_select: multi,
                    });
                }
            }
            if items.is_empty() {
                let question = args
                    .get("question")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if question.is_empty() {
                    return (false, "Missing 'question' parameter".to_string(), false);
                }
                let options: Vec<String> = args
                    .get("options")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                            .filter(|s| !s.is_empty())
                            .take(8)
                            .collect()
                    })
                    .unwrap_or_default();
                let multi_select = args
                    .get("multi_select")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                items.push(UserQuestionItem {
                    question: question.to_string(),
                    options,
                    multi_select,
                });
            }
            let (resp_tx, resp_rx) = mpsc::channel();
            let _ = rt.send.send(ChatStreamEvent::UserQuestion(
                PendingUserQuestion::from_items(format!("q_{}", now_epoch_ms()), items, resp_tx),
            ));
            let answer = wait_for_user_answer(&resp_rx, rt.cancel);
            (true, format!("User answered: {answer}"), false)
        }
        "switch_agent" => {
            let raw = args.get("mode").and_then(|v| v.as_str()).unwrap_or("");
            match parse_chat_mode(raw) {
                Some(new_mode) => {
                    let _ = rt.send.send(ChatStreamEvent::SwitchMode(new_mode));
                    (
                        true,
                        format!("Switched active chat mode to {}.", new_mode.label()),
                        false,
                    )
                }
                None => (
                    false,
                    format!("Unknown mode '{raw}'. Expected one of: agent, ask, edit, plan."),
                    false,
                ),
            }
        }
        "list_skills_and_rules" => (true, list_workspace_skills_and_rules(rt.root), false),
        "run_subagent" => {
            let task = args
                .get("task")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if task.is_empty() {
                return (false, "Missing 'task' for subagent".to_string(), false);
            }
            let role = args
                .get("role")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Workspace Researcher");
            let read_only = args
                .get("read_only")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            run_nested_subagent(rt, task, role, read_only)
        }
        "execution_subagent" => {
            let task = args
                .get("task")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if task.is_empty() {
                return (
                    false,
                    "Missing 'task' for execution_subagent".to_string(),
                    false,
                );
            }
            let role = args
                .get("role")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Execution Subagent");
            let read_only = args
                .get("read_only")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            run_nested_subagent(rt, task, role, read_only)
        }
        "skill" => {
            let skill_name = args
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if skill_name.is_empty() {
                return (
                    false,
                    "Missing 'name' parameter for skill".to_string(),
                    false,
                );
            }
            let mut search_roots = vec![
                rt.root.join(".dardcor").join("skills"),
                rt.root.join(".agents").join("skills"),
                rt.root.join(".github").join("skills"),
            ];
            if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
            {
                let h = PathBuf::from(home);
                search_roots.push(h.join(".dardcor").join("skills"));
                search_roots.push(h.join(".agents").join("skills"));
            }
            for base in search_roots {
                let skill_dir = base.join(skill_name);
                let skill_file = skill_dir.join("SKILL.md");
                if skill_file.is_file() {
                    if let Ok(content) = std::fs::read_to_string(&skill_file) {
                        let clipped =
                            ContextCompactor::truncate_tool_output(&content, Some(8000), Some(240));
                        return (
                            true,
                            format!(
                                "Skill '{skill_name}' ({}):\n{}",
                                skill_file.display(),
                                clipped.text
                            ),
                            false,
                        );
                    }
                }
            }
            (
                false,
                format!("Skill '{skill_name}' not found in workspace or user skill directories."),
                false,
            )
        }
        "dardcor_lsp" => {
            let op = args
                .get("operation")
                .and_then(|v| v.as_str())
                .unwrap_or("workspaceSymbol");
            let symbol = args
                .get("symbol")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let target_rel = arg_path(args);
            if !target_rel.is_empty() && op == "documentSymbol" {
                match resolve_workspace_path(rt.root, target_rel) {
                    Ok(p) => {
                        let syms = extract_workspace_symbols(rt.root, &p, "", 60);
                        (
                            true,
                            if syms.is_empty() {
                                "No symbols found.".to_string()
                            } else {
                                syms.join("\n")
                            },
                            false,
                        )
                    }
                    Err(e) => (false, e, false),
                }
            } else if !symbol.is_empty() {
                let syms = extract_workspace_symbols(rt.root, rt.root, symbol, 60);
                (
                    true,
                    if syms.is_empty() {
                        format!("No symbols matching '{symbol}'.")
                    } else {
                        syms.join("\n")
                    },
                    false,
                )
            } else {
                (
                    false,
                    "Provide 'symbol' or 'path' for dardcor_lsp".to_string(),
                    false,
                )
            }
        }
        "dardcor_getNotebookSummary" => {
            let rel = arg_path(args);
            match resolve_workspace_path(rt.root, rel).and_then(|p| {
                dardcor_tools::NotebookTools::get_notebook_summary(&p).map_err(|e| e.to_string())
            }) {
                Ok(summary) => (
                    true,
                    serde_json::to_string_pretty(&summary).unwrap_or_default(),
                    false,
                ),
                Err(e) => (false, e, false),
            }
        }
        "dardcor_editNotebook" => {
            let rel = arg_path(args);
            let source = args.get("source").and_then(|v| v.as_str()).unwrap_or("");
            let cell_idx = args
                .get("cell_index")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize);
            let cell_type = args
                .get("cell_type")
                .and_then(|v| v.as_str())
                .unwrap_or("code");
            match resolve_workspace_path(rt.root, rel) {
                Ok(p) => {
                    let res = if !p.exists() {
                        dardcor_tools::NotebookTools::create_notebook(
                            &p,
                            None,
                            None,
                            &[(cell_type, source)],
                        )
                    } else if let Some(idx) = cell_idx {
                        dardcor_tools::NotebookTools::edit_notebook_cell(
                            &p,
                            idx,
                            source,
                            Some(cell_type),
                        )
                    } else {
                        dardcor_tools::NotebookTools::edit_notebook_cell(
                            &p,
                            0,
                            source,
                            Some(cell_type),
                        )
                    };
                    match res {
                        Ok(()) => (true, format!("Updated notebook '{rel}'."), true),
                        Err(e) => (false, e.to_string(), false),
                    }
                }
                Err(e) => (false, e, false),
            }
        }
        "dardcor_reverseDependencyXRay" => {
            let target = args
                .get("target")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if target.is_empty() {
                return (false, "Missing 'target' parameter".to_string(), false);
            }
            match dardcor_tools::DependencyXRay::find_reverse_dependents(rt.root, target) {
                Ok(hits) if hits.is_empty() => (
                    true,
                    format!("No reverse dependents found for '{target}'."),
                    false,
                ),
                Ok(hits) => {
                    let lines: Vec<String> = hits
                        .into_iter()
                        .take(50)
                        .map(|h| {
                            format!(
                                "{}:{} [{}] {}",
                                h.file_path, h.line_number, h.kind, h.line_content
                            )
                        })
                        .collect();
                    (true, lines.join("\n"), false)
                }
                Err(e) => (false, e.to_string(), false),
            }
        }
        "dardcor_securitySynthesizer" => {
            let rel = arg_path(args);
            match resolve_workspace_path(rt.root, rel)
                .and_then(|p| std::fs::read_to_string(&p).map_err(|e| e.to_string()))
            {
                Ok(content) => {
                    let added: Vec<String> = content.lines().map(|l| format!("+{l}")).collect();
                    let synthetic = format!("diff --git a/{rel} b/{rel}\n--- a/{rel}\n+++ b/{rel}\n@@ -1,0 +1,{} @@\n{}", added.len(), added.join("\n"));
                    let report = CodeReviewEngine::analyze_diff(&synthetic);
                    (
                        true,
                        serde_json::to_string_pretty(&report).unwrap_or_default(),
                        false,
                    )
                }
                Err(e) => (false, e, false),
            }
        }
        "dardcor_swarmConsensusMesh" => {
            let candidates: Vec<String> = args
                .get("candidates")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            if candidates.is_empty() {
                return (
                    false,
                    "Provide non-empty 'candidates' array".to_string(),
                    false,
                );
            }
            let params = dardcor_agent_engine::SwarmConsensusParams {
                problem_statement: args
                    .get("problem")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Select best candidate")
                    .to_string(),
                candidate_approach_a: candidates.first().cloned(),
                candidate_approach_b: candidates.get(1).cloned(),
                participating_models: Vec::new(),
                strictness: dardcor_agent_engine::StrictnessLevel::Normal,
            };
            let res = dardcor_agent_engine::SwarmEngine::arbitrate(&params);
            (
                true,
                serde_json::to_string_pretty(&res).unwrap_or_default(),
                false,
            )
        }
        "dardcor_shadowWorktree" => {
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("create");
            let branch = args
                .get("branch")
                .and_then(|v| v.as_str())
                .unwrap_or("HEAD");
            let wt_path = args
                .get("path")
                .and_then(|v| v.as_str())
                .map(PathBuf::from)
                .unwrap_or_else(|| rt.root.join(".dardcor").join("shadow-wt"));
            if action == "remove" {
                match GitInspector::remove_shadow_worktree(rt.root, &wt_path, true) {
                    Ok(()) => (
                        true,
                        format!("Removed shadow worktree '{}'.", wt_path.display()),
                        false,
                    ),
                    Err(e) => (false, e, false),
                }
            } else {
                match GitInspector::create_shadow_worktree(rt.root, &wt_path, Some(branch)) {
                    Ok(info) => (true, info, false),
                    Err(e) => (false, e, false),
                }
            }
        }
        "dardcor_sessionStoreSql" => {
            let q = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            let hits = run_workspace_bm25_search(rt.root, q, 12);
            (true, hits, false)
        }
        "dardcor_codeMode" => {
            let goal = args
                .get("goal")
                .and_then(|v| v.as_str())
                .unwrap_or("Inspect workspace");
            let stack = detect_workspace_stack(rt.root);
            let rules_info = list_workspace_skills_and_rules(rt.root);
            (
                true,
                format!("Stack: {stack}\nGoal: {goal}\n{rules_info}"),
                false,
            )
        }
        other => (false, format!("Unknown tool '{other}'"), false),
    }
}

fn wait_for_user_answer(rx: &Receiver<String>, cancel: &AtomicBool) -> String {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return "Cancelled by user.".to_string();
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(ans) => return ans,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return "No response provided.".to_string()
            }
        }
    }
}

pub fn execute_todo_tool(mgr: &mut TodoListManager, args: &Value) -> (bool, String) {
    let action = args
        .get("action")
        .and_then(|v| v.as_str())
        .unwrap_or("list")
        .to_ascii_lowercase();
    match action.as_str() {
        "clear" => {
            mgr.clear();
            (true, "Cleared task checklist.".to_string())
        }
        "list" => {
            if mgr.list().is_empty() {
                (true, "Task checklist is empty.".to_string())
            } else {
                (true, mgr.to_markdown())
            }
        }
        "add" => {
            let step = args
                .get("step")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if step.is_empty() {
                return (false, "Missing 'step' for add action.".to_string());
            }
            let exp = args.get("explanation").and_then(|v| v.as_str());
            match mgr.add_item(step, exp) {
                Ok(item) => {
                    if let Some(st_raw) = args.get("status").and_then(|v| v.as_str()) {
                        if let Some(st) = parse_todo_status(st_raw) {
                            let _ = mgr.set_status(&item.id, st);
                        }
                    }
                    (true, mgr.to_markdown())
                }
                Err(e) => (false, e),
            }
        }
        "update" => {
            let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("").trim();
            let st_raw = args
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("completed");
            let Some(status) = parse_todo_status(st_raw) else {
                return (false, format!("Invalid todo status '{st_raw}'."));
            };
            if status == TodoStatus::InProgress {
                let active_ids: Vec<String> = mgr
                    .list()
                    .iter()
                    .filter(|i| i.id != id && i.status == TodoStatus::InProgress)
                    .map(|i| i.id.clone())
                    .collect();
                for prev in active_ids {
                    let _ = mgr.set_status(&prev, TodoStatus::NotStarted);
                }
            }
            match mgr.set_status(id, status) {
                Ok(()) => (true, mgr.to_markdown()),
                Err(e) => (false, e),
            }
        }
        "set" => {
            let Some(items) = args.get("items").and_then(|v| v.as_array()) else {
                return (false, "Missing 'items' array for set action.".to_string());
            };
            mgr.clear();
            let mut has_in_progress = false;
            for item in items {
                let step = item
                    .get("step")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if step.is_empty() {
                    continue;
                }
                let exp = item.get("explanation").and_then(|v| v.as_str());
                if let Ok(added) = mgr.add_item(step, exp) {
                    if let Some(st_raw) = item.get("status").and_then(|v| v.as_str()) {
                        if let Some(mut st) = parse_todo_status(st_raw) {
                            if st == TodoStatus::InProgress {
                                if has_in_progress {
                                    st = TodoStatus::NotStarted;
                                } else {
                                    has_in_progress = true;
                                }
                            }
                            let _ = mgr.set_status(&added.id, st);
                        }
                    }
                }
            }
            (true, mgr.to_markdown())
        }
        other => (false, format!("Unknown manage_todo_list action '{other}'.")),
    }
}

fn parse_todo_status(raw: &str) -> Option<TodoStatus> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "not_started" | "pending" | "todo" => Some(TodoStatus::NotStarted),
        "in_progress" | "active" | "doing" => Some(TodoStatus::InProgress),
        "completed" | "done" => Some(TodoStatus::Completed),
        "cancelled" | "canceled" => Some(TodoStatus::Cancelled),
        _ => None,
    }
}

fn raw_safe_web_fetch(raw_url: &str, cancel: &AtomicBool) -> Result<(String, String), String> {
    let parsed = WebFetchTool::validate_url(raw_url).map_err(|e| e.to_string())?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "Missing host in URL".to_string())?;
    let port = parsed.port_or_known_default().unwrap_or(80);
    let addrs: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS resolution failed: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err("DNS resolution returned no addresses".to_string());
    }
    let mut allowed_ip = None;
    for addr in &addrs {
        if WebFetchTool::is_blocked_ip(addr.ip()) {
            return Err(format!("Blocked by SSRF policy: resolved IP {}", addr.ip()));
        }
        if allowed_ip.is_none() {
            allowed_ip = Some(addr.ip());
        }
    }

    if parsed.scheme() == "http" {
        let resp = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(15))
            .build()
            .get(parsed.as_str())
            .set("User-Agent", "Dardcor-Code/1.0.1")
            .call()
            .map_err(|e| e.to_string())?;
        let ct = resp
            .header("content-type")
            .unwrap_or("text/plain")
            .to_ascii_lowercase();
        let mut bytes = Vec::new();
        resp.into_reader()
            .take(1024 * 1024)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        return Ok((ct, String::from_utf8_lossy(&bytes).into_owned()));
    }

    let ip_str = allowed_ip
        .map(|ip| ip.to_string())
        .ok_or_else(|| "No validated IP address".to_string())?;
    let resolve_arg = format!("{host}:{port}:{ip_str}");
    let mut cmd = Command::new("curl");
    cmd.args([
        "-fsS",
        "--max-time",
        "15",
        "--max-redirs",
        "0",
        "--proto",
        "=https",
        "--resolve",
        &resolve_arg,
        "-A",
        "Dardcor-Code/1.0.1",
        parsed.as_str(),
    ]);
    let (ok, raw_body) = run_process_cancellable(&mut cmd, Duration::from_secs(18), cancel)?;
    if !ok {
        return Err(format!("HTTPS fetch failed: {raw_body}"));
    }
    let ct = if raw_body.trim_start().starts_with('<') {
        "text/html".to_string()
    } else {
        "text/plain".to_string()
    };
    Ok((ct, raw_body))
}

pub fn safe_web_fetch(
    raw_url: &str,
    max_chars: usize,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let (ct, raw_body) = raw_safe_web_fetch(raw_url, cancel)?;
    let extracted = if ct.contains("html") || raw_body.trim_start().starts_with('<') {
        WebFetchTool::html_to_text(&raw_body)
    } else {
        raw_body
    };
    Ok(extracted.chars().take(max_chars).collect())
}

fn extract_query_snippets(text: &str, query: &str, max_chars: usize) -> String {
    let terms: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() >= 2)
        .map(|s| s.to_ascii_lowercase())
        .collect();
    if terms.is_empty() {
        return text.chars().take(max_chars).collect();
    }
    let mut scored: Vec<(usize, usize, &str)> = text
        .split('\n')
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
        .map(|(idx, line)| {
            let low = line.to_ascii_lowercase();
            let score: usize = terms.iter().filter(|t| low.contains(t.as_str())).count();
            (score, idx, line)
        })
        .filter(|(score, _, _)| *score > 0)
        .collect();
    if scored.is_empty() {
        return text.chars().take(max_chars).collect();
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut out = String::new();
    for (_, _, line) in scored {
        if out.len() + line.len() + 2 > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

fn url_encode_query(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    for b in raw.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

fn run_duckduckgo_search(
    query: &str,
    max_results: usize,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let encoded = url_encode_query(query);
    let endpoint = format!("https://html.duckduckgo.com/html/?q={encoded}");
    let (_, html) = raw_safe_web_fetch(&endpoint, cancel)
        .map_err(|e| format!("Web search unavailable (offline or blocked): {e}"))?;
    let mut results = Vec::new();
    let mut rest = html.as_str();
    while results.len() < max_results {
        let Some(pos) = rest.find("class=\"result__a\"") else {
            break;
        };
        let chunk = &rest[pos..];
        let href = chunk
            .find("href=\"")
            .and_then(|h| {
                let after = &chunk[h + 6..];
                after.find('"').map(|e| &after[..e])
            })
            .unwrap_or("");
        let decoded_url = decode_ddg_url(href);
        let title = chunk
            .find('>')
            .and_then(|gt| {
                let after = &chunk[gt + 1..];
                after
                    .find("</a>")
                    .map(|e| WebFetchTool::html_to_text(&after[..e]))
            })
            .unwrap_or_default();
        let snippet = chunk
            .find("class=\"result__snippet\"")
            .and_then(|sp| {
                let after = &chunk[sp..];
                after.find('>').and_then(|gt| {
                    let body = &after[gt + 1..];
                    body.find("</")
                        .map(|e| WebFetchTool::html_to_text(&body[..e]))
                })
            })
            .unwrap_or_default();
        if !title.trim().is_empty() && !decoded_url.is_empty() {
            results.push(format!(
                "{}. {}\n   URL: {}\n   {}",
                results.len() + 1,
                title.trim(),
                decoded_url,
                snippet.trim()
            ));
        }
        rest = &chunk["class=\"result__a\"".len()..];
    }
    if results.is_empty() {
        let plain = WebFetchTool::html_to_text(&html);
        if plain.trim().is_empty() {
            return Err("No web search results returned.".to_string());
        }
        return Ok(extract_query_snippets(&plain, query, 2000));
    }
    Ok(results.join("\n\n"))
}

fn decode_ddg_url(raw: &str) -> String {
    let clean = raw.replace("&amp;", "&");
    if let Some(pos) = clean.find("uddg=") {
        let val = &clean[pos + 5..];
        let end = val.find('&').unwrap_or(val.len());
        return percent_decode(&val[..end]);
    }
    if clean.starts_with("//") {
        format!("https:{clean}")
    } else {
        clean
    }
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn execute_memory_tool(root: &Path, args: &Value) -> (bool, String, bool) {
    let mem_dir = root.join(".dardcor").join("memory");
    let cmd = args
        .get("command")
        .and_then(|v| v.as_str())
        .unwrap_or("list")
        .trim()
        .to_ascii_lowercase();
    let raw_key = args
        .get("key")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let safe_key: String = raw_key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .take(64)
        .collect();
    let key_path = |k: &str| {
        if k.ends_with(".md") || k.ends_with(".json") {
            mem_dir.join(k)
        } else {
            mem_dir.join(format!("{k}.md"))
        }
    };

    match cmd.as_str() {
        "list" => {
            let Ok(entries) = std::fs::read_dir(&mem_dir) else {
                return (true, "No memory entries stored yet.".to_string(), false);
            };
            let mut names: Vec<String> = entries
                .flatten()
                .filter_map(|e| {
                    let p = e.path();
                    if p.is_file() {
                        p.file_stem().and_then(|s| s.to_str()).map(str::to_owned)
                    } else {
                        None
                    }
                })
                .collect();
            names.sort();
            if names.is_empty() {
                (true, "No memory entries stored yet.".to_string(), false)
            } else {
                (true, format!("Memory keys:\n- {}", names.join("\n- ")), false)
            }
        }
        "view" => {
            if safe_key.is_empty() {
                return execute_memory_tool(root, &json!({ "command": "list" }));
            }
            let p = key_path(&safe_key);
            match std::fs::read_to_string(&p) {
                Ok(text) => (true, text, false),
                Err(_) => (false, format!("Memory key '{safe_key}' not found."), false),
            }
        }
        "create" => {
            if safe_key.is_empty() {
                return (false, "Missing valid 'key' for memory create.".to_string(), false);
            }
            let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("");
            if let Err(e) = std::fs::create_dir_all(&mem_dir) {
                return (false, e.to_string(), false);
            }
            let p = key_path(&safe_key);
            match std::fs::write(&p, content) {
                Ok(()) => (true, format!("Saved memory '{safe_key}' ({} bytes).", content.len()), false),
                Err(e) => (false, e.to_string(), false),
            }
        }
        "replace" => {
            if safe_key.is_empty() {
                return (false, "Missing valid 'key' for memory replace.".to_string(), false);
            }
            let p = key_path(&safe_key);
            let existing = match std::fs::read_to_string(&p) {
                Ok(s) => s,
                Err(_) => return (false, format!("Memory key '{safe_key}' not found."), false),
            };
            let old_s = args.get("old_str").and_then(|v| v.as_str()).unwrap_or("");
            let new_s = args
                .get("new_str")
                .or_else(|| args.get("content"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let updated = if old_s.is_empty() {
                new_s.to_string()
            } else if existing.contains(old_s) {
                existing.replacen(old_s, new_s, 1)
            } else {
                return (false, format!("Target text not found in memory '{safe_key}'."), false);
            };
            match std::fs::write(&p, &updated) {
                Ok(()) => (true, format!("Updated memory '{safe_key}'."), false),
                Err(e) => (false, e.to_string(), false),
            }
        }
        "delete" => {
            if safe_key.is_empty() {
                return (false, "Missing valid 'key' for memory delete.".to_string(), false);
            }
            let p = key_path(&safe_key);
            if !p.exists() {
                return (false, format!("Memory key '{safe_key}' not found."), false);
            }
            match std::fs::remove_file(&p) {
                Ok(()) => (true, format!("Deleted memory '{safe_key}'."), false),
                Err(e) => (false, e.to_string(), false),
            }
        }
        other => (
            false,
            format!("Unknown memory command '{other}'. Expected view, create, replace, delete, or list."),
            false,
        ),
    }
}

fn inspect_image_metadata(abs: &Path, rel: &str) -> Result<String, String> {
    let bytes = std::fs::read(abs).map_err(|e| format!("Failed reading image {rel}: {e}"))?;
    let size = bytes.len();
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha_hex: String = hasher
        .finalize()
        .iter()
        .take(6)
        .map(|b| format!("{b:02x}"))
        .collect();
    let ext = abs
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (format_name, dims) = if bytes
        .starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
    {
        let d = image::load_from_memory(&bytes)
            .ok()
            .map(|im| (im.width(), im.height()));
        ("PNG", d)
    } else if bytes.len() >= 10 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
        ("GIF", Some((w, h)))
    } else if bytes.len() >= 26 && bytes.starts_with(b"BM") {
        let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
        let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
        ("BMP", Some((w, h)))
    } else if bytes.len() >= 30 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        let dims = if &bytes[12..16] == b"VP8X" {
            let w = (u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0])) + 1;
            let h = (u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0])) + 1;
            Some((w, h))
        } else {
            None
        };
        ("WebP", dims)
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        ("JPEG", parse_jpeg_dimensions(&bytes))
    } else if ext == "svg" || bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
        ("SVG", None)
    } else {
        ("Unknown", None)
    };
    let dim_str = match dims {
        Some((w, h)) => format!("{w}x{h} px"),
        None => "dimensions unknown".to_string(),
    };
    let b64_prefix = encode_base64(&bytes[..bytes.len().min(96)]);
    Ok(format!(
        "Image: {rel}\nFormat: {format_name}\nDimensions: {dim_str}\nSize: {size} bytes\nSHA256(prefix): {sha_hex}\nBase64(prefix): {b64_prefix}..."
    ))
}

fn parse_jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    while i + 9 < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        let marker = bytes[i + 1];
        if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
            return Some((w, h));
        }
        let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        if seg_len < 2 {
            break;
        }
        i += 2 + seg_len;
    }
    None
}

fn run_workspace_bm25_search(root: &Path, query: &str, max_results: usize) -> String {
    let norm_root = crate::explorer::canonical_clean(root).unwrap_or_else(|_| root.to_path_buf());
    let mut index = WorkspaceIndex::new();
    let walker = WalkBuilder::new(&norm_root)
        .max_depth(Some(6))
        .filter_entry(|e| {
            !matches!(
                e.file_name().to_str(),
                Some(".git" | "target" | "node_modules" | "dist" | "build")
            )
        })
        .build();
    let mut indexed_files = 0usize;
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.len() > 128 * 1024 {
                continue;
            }
        }
        let path = entry.path();
        if let Ok(text) = std::fs::read_to_string(path) {
            let rel = path
                .strip_prefix(&norm_root)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            index.index_file(&rel, &text);
            indexed_files += 1;
            if indexed_files >= 240 {
                break;
            }
        }
    }
    let results = index.search(query, max_results);
    if results.is_empty() {
        return format!(
            "No semantic BM25 matches for '{query}' across {indexed_files} indexed file(s)."
        );
    }
    let mut out = format!(
        "Top {} BM25 matches ({indexed_files} files, {} chunks):\n",
        results.len(),
        index.chunk_count()
    );
    for r in results {
        let preview: String = r.chunk.text.lines().take(8).collect::<Vec<_>>().join("\n");
        out.push_str(&format!(
            "\n--- {}:{}-{} (score {:.2}) ---\n{}\n",
            r.chunk.file_path, r.chunk.start_line, r.chunk.end_line, r.score, preview
        ));
    }
    out
}

fn extract_workspace_symbols(
    root: &Path,
    search_root: &Path,
    query: &str,
    max_results: usize,
) -> Vec<String> {
    let norm_root = crate::explorer::canonical_clean(root).unwrap_or_else(|_| root.to_path_buf());
    let q_low = query.to_ascii_lowercase();
    let walker = WalkBuilder::new(search_root)
        .max_depth(Some(6))
        .filter_entry(|e| {
            !matches!(
                e.file_name().to_str(),
                Some(".git" | "target" | "node_modules" | "dist" | "build")
            )
        })
        .build();
    let mut out = Vec::new();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(
            ext.as_str(),
            "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "go" | "md"
        ) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&norm_root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        for (idx, raw_line) in text.lines().enumerate() {
            if let Some((kind, sym_name)) = parse_symbol_from_line(&ext, raw_line) {
                if q_low.is_empty() || sym_name.to_ascii_lowercase().contains(&q_low) {
                    out.push(format!("{rel}:{} [{kind}] {sym_name}", idx + 1));
                    if out.len() >= max_results {
                        return out;
                    }
                }
            }
        }
    }
    out
}

fn parse_symbol_from_line(ext: &str, raw_line: &str) -> Option<(&'static str, String)> {
    let line = raw_line.trim();
    if line.is_empty() {
        return None;
    }
    let ident_after = |rest: &str| -> Option<String> {
        let trimmed = rest.trim_start();
        let name: String = trimmed
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':')
            .collect();
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    };
    match ext {
        "rs" => {
            let s = line
                .strip_prefix("pub(crate) ")
                .or_else(|| line.strip_prefix("pub(super) "))
                .or_else(|| line.strip_prefix("pub "))
                .unwrap_or(line);
            let s = s.strip_prefix("async ").unwrap_or(s);
            let s = s.strip_prefix("unsafe ").unwrap_or(s);
            for (kw, kind) in [
                ("fn ", "fn"),
                ("struct ", "struct"),
                ("enum ", "enum"),
                ("trait ", "trait"),
                ("impl ", "impl"),
                ("type ", "type"),
                ("const ", "const"),
                ("mod ", "mod"),
            ] {
                if let Some(rest) = s.strip_prefix(kw) {
                    let clean = rest.trim_start_matches('<');
                    return ident_after(clean).map(|n| (kind, n));
                }
            }
            None
        }
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => {
            let s = line.strip_prefix("export ").unwrap_or(line);
            let s = s.strip_prefix("default ").unwrap_or(s);
            let s = s.strip_prefix("async ").unwrap_or(s);
            for (kw, kind) in [
                ("function ", "function"),
                ("class ", "class"),
                ("interface ", "interface"),
                ("type ", "type"),
                ("enum ", "enum"),
            ] {
                if let Some(rest) = s.strip_prefix(kw) {
                    return ident_after(rest).map(|n| (kind, n));
                }
            }
            None
        }
        "py" => {
            let s = line.strip_prefix("async ").unwrap_or(line);
            if let Some(rest) = s.strip_prefix("def ") {
                ident_after(rest).map(|n| ("def", n))
            } else if let Some(rest) = s.strip_prefix("class ") {
                ident_after(rest).map(|n| ("class", n))
            } else {
                None
            }
        }
        "go" => {
            if let Some(rest) = line.strip_prefix("func ") {
                let after_recv = if rest.starts_with('(') {
                    rest.split_once(')').map(|(_, r)| r).unwrap_or(rest)
                } else {
                    rest
                };
                ident_after(after_recv).map(|n| ("func", n))
            } else if let Some(rest) = line.strip_prefix("type ") {
                ident_after(rest).map(|n| ("type", n))
            } else {
                None
            }
        }
        "md" => {
            for prefix in ["###### ", "##### ", "#### ", "### ", "## ", "# "] {
                if let Some(rest) = line.strip_prefix(prefix) {
                    let t = rest.trim();
                    if !t.is_empty() {
                        return Some(("heading", t.to_string()));
                    }
                }
            }
            None
        }
        _ => None,
    }
}

fn locate_workspace_test_files(
    root: &Path,
    query: &str,
    file_paths: &[String],
    max_results: usize,
) -> Vec<String> {
    let norm_root = crate::explorer::canonical_clean(root).unwrap_or_else(|_| root.to_path_buf());
    let q_low = query.to_ascii_lowercase();
    let stems: Vec<String> = file_paths
        .iter()
        .filter_map(|p| {
            Path::new(p)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
        })
        .collect();
    let walker = WalkBuilder::new(&norm_root)
        .max_depth(Some(6))
        .filter_entry(|e| {
            !matches!(
                e.file_name().to_str(),
                Some(".git" | "target" | "node_modules" | "dist" | "build")
            )
        })
        .build();
    let mut out = Vec::new();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let rel = path
            .strip_prefix(&norm_root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let low = rel.to_ascii_lowercase();
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_test_named = low.contains("/tests/")
            || low.starts_with("tests/")
            || low.contains("__tests__/")
            || fname.starts_with("test_")
            || fname.contains("_test.")
            || fname.contains(".test.")
            || fname.contains(".spec.");
        let has_inline_rust_tests = !is_test_named
            && low.ends_with(".rs")
            && std::fs::read_to_string(path)
                .map(|s| s.contains("#[cfg(test)]") || s.contains("#[test]"))
                .unwrap_or(false);
        if !is_test_named && !has_inline_rust_tests {
            continue;
        }
        let matches_query = q_low.is_empty() || low.contains(&q_low);
        let matches_stems = stems.is_empty() || stems.iter().any(|st| low.contains(st));
        if matches_query && matches_stems {
            out.push(rel);
            if out.len() >= max_results {
                break;
            }
        }
    }
    out.sort();
    out
}

fn run_workspace_tests_tool(
    target_dir: &Path,
    filter: Option<&str>,
    timeout: Duration,
    cancel: &AtomicBool,
) -> (bool, String, bool) {
    let mut cmd = if target_dir.join("Cargo.toml").exists() {
        let mut c = Command::new("cargo");
        c.arg("test");
        if let Some(f) = filter {
            c.arg(f);
        }
        c
    } else if target_dir.join("package.json").exists() {
        let mut c = Command::new("npm");
        c.arg("test");
        if let Some(f) = filter {
            c.args(["--", f]);
        }
        c
    } else if target_dir.join("pyproject.toml").exists()
        || target_dir.join("pytest.ini").exists()
        || target_dir.join("requirements.txt").exists()
    {
        let mut c = Command::new("pytest");
        if let Some(f) = filter {
            c.args(["-k", f]);
        }
        c
    } else if target_dir.join("go.mod").exists() {
        let mut c = Command::new("go");
        c.args(["test", "./..."]);
        if let Some(f) = filter {
            c.args(["-run", f]);
        }
        c
    } else {
        return (
            false,
            format!(
                "Could not auto-detect test runner in {} (no Cargo.toml, package.json, pyproject.toml, or go.mod).",
                target_dir.display()
            ),
            false,
        );
    };
    cmd.current_dir(target_dir);
    match run_process_cancellable(&mut cmd, timeout, cancel) {
        Ok((ok, out)) => {
            let summary_lines: Vec<&str> = out
                .lines()
                .filter(|l| {
                    let low = l.to_ascii_lowercase();
                    low.contains("test result:")
                        || low.contains("passed")
                        || low.contains("failed")
                        || low.contains("error[")
                        || low.starts_with("fail ")
                })
                .take(16)
                .collect();
            let header = format!("Test run {}:\n", if ok { "PASSED" } else { "FAILED" });
            let mut report = header;
            if !summary_lines.is_empty() {
                report.push_str(&summary_lines.join("\n"));
                report.push_str("\n\n");
            }
            report.push_str(&out);
            let clipped = ContextCompactor::truncate_tool_output(&report, Some(6000), Some(180));
            (ok, clipped.text, false)
        }
        Err(e) => (false, e, false),
    }
}

fn synthesize_diff_for_review(rel_path: &str, content: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let mut out = format!(
        "diff --git a/{rel_path} b/{rel_path}\n--- /dev/null\n+++ b/{rel_path}\n@@ -0,0 +1,{} @@\n",
        lines.len().max(1)
    );
    for l in lines.iter().take(400) {
        out.push('+');
        out.push_str(l);
        out.push('\n');
    }
    out
}

fn check_basic_toml_syntax(text: &str) -> Option<(usize, String)> {
    for (idx, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && !line.ends_with(']') {
            return Some((idx + 1, "Unclosed TOML table header".to_string()));
        }
    }
    None
}

fn run_scoped_diagnostics(
    root: &Path,
    path_opt: Option<&str>,
    run_cargo: bool,
    cancel: &AtomicBool,
) -> (bool, String, bool) {
    let norm_root = crate::explorer::canonical_clean(root).unwrap_or_else(|_| root.to_path_buf());
    let scoped = match path_opt {
        Some(rel) => match resolve_workspace_path(root, rel) {
            Ok(abs) => {
                let rel_norm = abs
                    .strip_prefix(&norm_root)
                    .unwrap_or(&abs)
                    .to_string_lossy()
                    .replace('\\', "/");
                Some((abs, rel_norm))
            }
            Err(e) => return (false, e, false),
        },
        None => None,
    };

    let mut report = match scoped {
        Some((ref abs, ref rel_norm)) => {
            if abs.is_file() {
                let mut issues = Vec::new();
                if let Ok(text) = std::fs::read_to_string(abs) {
                    let low = rel_norm.to_ascii_lowercase();
                    if low.ends_with(".json") {
                        if let Err(err) = serde_json::from_str::<Value>(&text) {
                            issues.push(format!(
                                "[Error] {rel_norm}:{}:{} JSON parse error: {err}",
                                err.line().max(1),
                                err.column().max(1)
                            ));
                        }
                    } else if low.ends_with(".toml") {
                        if let Some((ln, msg)) = check_basic_toml_syntax(&text) {
                            issues.push(format!("[Error] {rel_norm}:{ln}:1 TOML error: {msg}"));
                        }
                    }
                    if GitInspector::contains_merge_conflict(&text) {
                        issues.push(format!(
                            "[Warning] {rel_norm}: Unresolved Git merge conflict markers"
                        ));
                    }
                } else {
                    issues.push(format!("[Error] Could not read {rel_norm}"));
                }
                if issues.is_empty() {
                    format!("No JSON/TOML or merge conflict issues in {rel_norm}.")
                } else {
                    issues.join("\n")
                }
            } else {
                quick_workspace_diagnostics_text(abs)
            }
        }
        None => quick_workspace_diagnostics_text(root),
    };

    let target_ext = scoped
        .as_ref()
        .and_then(|(abs, _)| abs.extension().and_then(|s| s.to_str()))
        .map(|s| s.to_ascii_lowercase());

    if let Some((ref abs, ref rel_norm)) = scoped {
        if abs.is_file() {
            match target_ext.as_deref() {
                Some("js" | "mjs" | "cjs") => {
                    let mut cmd = Command::new("node");
                    cmd.args(["--check"]).arg(abs).current_dir(root);
                    if let Ok((ok, out)) =
                        run_process_cancellable(&mut cmd, Duration::from_secs(15), cancel)
                    {
                        if ok {
                            report.push_str(&format!("\nnode --check passed for {rel_norm}."));
                        } else {
                            report.push_str(&format!("\nnode --check failed:\n{out}"));
                        }
                    }
                }
                Some("py") => {
                    let mut cmd = Command::new("python");
                    cmd.args(["-m", "py_compile"]).arg(abs).current_dir(root);
                    if let Ok((ok, out)) =
                        run_process_cancellable(&mut cmd, Duration::from_secs(15), cancel)
                    {
                        if ok {
                            report.push_str(&format!("\npython py_compile passed for {rel_norm}."));
                        } else {
                            report.push_str(&format!("\npython py_compile failed:\n{out}"));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let should_run_ts = matches!(target_ext.as_deref(), Some("ts" | "tsx"))
        || (target_ext.is_none() && root.join("tsconfig.json").exists());
    if should_run_ts && root.join("tsconfig.json").exists() {
        let mut cmd = Command::new("npx");
        cmd.args(["--no-install", "tsc", "--noEmit"])
            .current_dir(root);
        if let Ok((ok, out)) = run_process_cancellable(&mut cmd, Duration::from_secs(30), cancel) {
            if let Some((_, ref rel_norm)) = scoped {
                let filtered: Vec<&str> = out
                    .lines()
                    .filter(|l| l.replace('\\', "/").contains(rel_norm))
                    .take(40)
                    .collect();
                if filtered.is_empty() && ok {
                    report.push_str(&format!("\ntsc --noEmit passed for {rel_norm}."));
                } else if !filtered.is_empty() {
                    report.push_str(&format!("\ntsc diagnostics:\n{}", filtered.join("\n")));
                }
            } else if ok {
                report.push_str("\ntsc --noEmit passed with zero issues.");
            } else {
                report.push_str(&format!("\ntsc diagnostics:\n{out}"));
            }
        }
    }

    let should_run_cargo = run_cargo
        && root.join("Cargo.toml").exists()
        && matches!(target_ext.as_deref(), None | Some("rs" | "toml"));
    if should_run_cargo {
        let mut cmd = Command::new("cargo");
        cmd.args(["check", "--message-format=short"])
            .current_dir(root);
        match run_process_cancellable(&mut cmd, Duration::from_secs(30), cancel) {
            Ok((ok, out)) => {
                let parsed = DiagnosticEngine::parse_compiler_output(&out);
                let filtered: Vec<_> = if let Some((_, ref rel_norm)) = scoped {
                    parsed
                        .into_iter()
                        .filter(|item| {
                            let fp = item.file_path.replace('\\', "/");
                            fp.ends_with(rel_norm) || fp.contains(rel_norm)
                        })
                        .collect()
                } else {
                    parsed
                };
                if !filtered.is_empty() {
                    report.push_str("\nCargo diagnostics:\n");
                    for item in filtered.iter().take(40) {
                        report.push_str(&format!(
                            "- [{:?}] {}:{}:{} {}\n",
                            item.level, item.file_path, item.line, item.column, item.message
                        ));
                    }
                } else if scoped.is_some() {
                    report.push_str(&format!(
                        "\nCargo check: zero diagnostics for {}.",
                        scoped.as_ref().map(|(_, r)| r.as_str()).unwrap_or("")
                    ));
                } else if !out.trim().is_empty() {
                    report.push_str(&format!("\nCargo check (ok={ok}):\n{out}"));
                } else {
                    report.push_str("\nCargo check passed with zero issues.");
                }
            }
            Err(e) => report.push_str(&format!("\nCargo check skipped: {e}")),
        }
    }
    let clipped = ContextCompactor::truncate_tool_output(&report, Some(5000), Some(140));
    (true, clipped.text, false)
}

fn list_workspace_skills_and_rules(root: &Path) -> String {
    let mut sections = Vec::new();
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
    let rules = loader.get_rules();
    if !rules.is_empty() {
        let mut s = format!("Rules ({}):\n", rules.len());
        for r in rules {
            s.push_str(&format!("- {} ({})\n", r.name, r.source_path.display()));
        }
        sections.push(s);
    }

    let prompts = discover_workspace_prompts(root);
    if !prompts.is_empty() {
        let mut s = format!("Prompts ({}):\n", prompts.len());
        for p in prompts {
            s.push_str(&format!("- {}: {}\n", p.command, p.description));
        }
        sections.push(s);
    }

    let skill_roots = collect_skill_search_roots(root);
    let mut skill_names = Vec::new();
    for skills_dir in skill_roots {
        if skills_dir.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&skills_dir) {
                for e in rd.flatten() {
                    if let Some(name) = e.file_name().to_str() {
                        if !skill_names.iter().any(|n| n == name) {
                            skill_names.push(name.to_string());
                        }
                    }
                }
            }
        }
    }
    if !skill_names.is_empty() {
        skill_names.sort();
        sections.push(format!(
            "Skills ({}):\n- {}",
            skill_names.len(),
            skill_names.join("\n- ")
        ));
    }

    if sections.is_empty() {
        "No workspace rules, prompt files, or skills found under .dardcor/, .github/, .agents/, or ~/.dardcor/.".to_string()
    } else {
        sections.join("\n")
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
                                parsed.name =
                                    p.file_name().and_then(|s| s.to_str()).map(str::to_string);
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

fn run_nested_subagent(
    rt: &mut AgentToolRuntime<'_>,
    task: &str,
    role: &str,
    read_only: bool,
) -> (bool, String, bool) {
    if rt.router_port == 0 || rt.model.trim().is_empty() {
        return (
            false,
            "Subagent unavailable: router port or active model is not configured.".to_string(),
            false,
        );
    }
    let sub_mode = ChatMode::Ask;
    let mode_note = if read_only {
        "Read-only research mode."
    } else {
        "Bounded read-only inspection mode (file writes stay delegated to parent agent)."
    };
    let tools = match workspace_tool_definitions_for_mode(sub_mode) {
        Value::Array(arr) => Value::Array(
            arr.into_iter()
                .filter(|item| {
                    item.pointer("/function/name")
                        .and_then(|v| v.as_str())
                        .is_none_or(|n| !matches!(n, "run_subagent" | "ask_user"))
                })
                .collect(),
        ),
        other => other,
    };
    let sys = format!(
        "You are a focused subagent acting as {role}. {mode_note} Investigate the task concisely using the available workspace tools and return a structured, factual summary with file paths and line numbers."
    );
    let mut messages = vec![
        json!({ "role": "system", "content": sys }),
        json!({ "role": "user", "content": task }),
    ];

    for _step in 0..6 {
        if rt.cancel.load(Ordering::Relaxed) {
            return (false, "Subagent cancelled.".to_string(), false);
        }
        let mut req = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(60))
            .build()
            .post(&format!(
                "http://127.0.0.1:{}/v1/chat/completions",
                rt.router_port
            ));
        if let Some(k) = rt.auth_key.filter(|k| !k.is_empty()) {
            req = req.set("Authorization", &format!("Bearer {k}"));
        }
        let body = json!({
            "model": rt.model,
            "messages": messages,
            "stream": false,
            "tools": tools,
            "tool_choice": "auto"
        });
        let resp = match req.send_json(body) {
            Ok(r) => r,
            Err(e) => return (false, format!("Subagent request failed: {e}"), false),
        };
        let mut bytes = Vec::new();
        if let Err(e) = resp.into_reader().take(1024 * 1024).read_to_end(&mut bytes) {
            return (false, format!("Subagent read failed: {e}"), false);
        }
        let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
            return (
                false,
                "Subagent received invalid JSON response.".to_string(),
                false,
            );
        };
        let content = val
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let tcs = val
            .pointer("/choices/0/message/tool_calls")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        if tcs.is_empty() {
            let trimmed = content.trim();
            if trimmed.is_empty() {
                return (
                    false,
                    "Subagent returned an empty response.".to_string(),
                    false,
                );
            }
            return (true, format!("[Subagent: {role}]\n{trimmed}"), false);
        }
        messages.push(json!({
            "role": "assistant",
            "content": content,
            "tool_calls": tcs
        }));
        for (i, tc) in tcs.iter().enumerate() {
            let cid = tc
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("sub_call_{i}"));
            let tname = tc
                .pointer("/function/name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if matches!(tname, "run_subagent" | "ask_user") {
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": cid,
                    "name": tname,
                    "content": "Nested subagent cannot invoke run_subagent or ask_user."
                }));
                continue;
            }
            let targs_raw = tc
                .pointer("/function/arguments")
                .and_then(|v| v.as_str())
                .unwrap_or("{}");
            let targs: Value = serde_json::from_str(targs_raw).unwrap_or_else(|_| json!({}));
            let (_, tout, _) = execute_workspace_tool(rt, sub_mode, tname, &targs);
            let clipped = ContextCompactor::truncate_tool_output(&tout, Some(3000), Some(100));
            messages.push(json!({
                "role": "tool",
                "tool_call_id": cid,
                "name": tname,
                "content": clipped.text
            }));
        }
    }
    (
        true,
        format!("[Subagent: {role}] Reached bounded turn limit without final summary."),
        false,
    )
}

fn find_workspace_files(root: &Path, query: &str, max_results: usize) -> Vec<String> {
    let norm_root = crate::explorer::canonical_clean(root).unwrap_or_else(|_| root.to_path_buf());
    let q_norm = query.replace('\\', "/");
    let q_low = q_norm.to_ascii_lowercase();
    let is_glob = q_norm.contains('*') || q_norm.contains('?') || q_norm.contains('{');
    let walker = WalkBuilder::new(&norm_root)
        .filter_entry(|e| {
            !matches!(
                e.file_name().to_str(),
                Some(".git" | "target" | "node_modules")
            )
        })
        .build();
    let mut out = Vec::new();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(&norm_root)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        let matched = if is_glob {
            path_matches_glob_filter(&rel, &q_norm)
        } else {
            rel.to_ascii_lowercase().contains(&q_low)
        };
        if matched {
            out.push(rel);
            if out.len() >= max_results {
                break;
            }
        }
    }
    out.sort();
    out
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

fn quick_workspace_diagnostics_text(root: &Path) -> String {
    let mut issues = Vec::new();
    let walker = WalkBuilder::new(root)
        .max_depth(Some(4))
        .filter_entry(|e| {
            !matches!(
                e.file_name().to_str(),
                Some(".git" | "target" | "node_modules")
            )
        })
        .build();
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if let Ok(text) = std::fs::read_to_string(path) {
            let low = rel.to_ascii_lowercase();
            if low.ends_with(".json") {
                if let Err(err) = serde_json::from_str::<Value>(&text) {
                    issues.push(format!(
                        "[Error] {rel}:{}:{} JSON parse error: {err}",
                        err.line().max(1),
                        err.column().max(1)
                    ));
                }
            } else if low.ends_with(".toml") {
                if let Some((ln, msg)) = check_basic_toml_syntax(&text) {
                    issues.push(format!("[Error] {rel}:{ln}:1 TOML error: {msg}"));
                }
            }
            if GitInspector::contains_merge_conflict(&text) {
                issues.push(format!(
                    "[Warning] {rel}: Unresolved Git merge conflict markers"
                ));
            }
        }
        if issues.len() >= 30 {
            break;
        }
    }
    if issues.is_empty() {
        "No JSON/TOML or merge conflict issues detected.".to_string()
    } else {
        issues.join("\n")
    }
}

fn quick_git_summary_text(root: &Path) -> String {
    let branch = GitInspector::get_current_branch(root).unwrap_or_else(|_| "unknown".to_string());
    let mut out = format!("Branch: {branch}\n");
    if let Ok(files) = GitInspector::get_status(root) {
        if files.is_empty() {
            out.push_str("Status: clean\n");
        } else {
            out.push_str("Changed files:\n");
            for f in files.iter().take(30) {
                out.push_str(&format!(
                    "- [{}] {} {}\n",
                    if f.is_staged { "staged" } else { "unstaged" },
                    f.status_code,
                    f.path
                ));
            }
        }
    }
    if let Ok(diff) = GitInspector::get_diff(root, false) {
        if !diff.trim().is_empty() {
            let clipped = ContextCompactor::truncate_tool_output(&diff, Some(2200), Some(70));
            out.push_str("\nUnstaged diff:\n");
            out.push_str(&clipped.text);
        }
    }
    out
}

pub struct ToolCallDelta {
    pub index: usize,
    pub id: Option<String>,
    pub name: Option<String>,
    pub arguments: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SseUsage {
    pub prompt_tokens: usize,
    pub completion_tokens: usize,
    pub total_tokens: usize,
}

#[derive(Default)]
pub struct ParsedSseDelta {
    pub text: Option<String>,
    pub reasoning: Option<String>,
    pub tool_deltas: Vec<ToolCallDelta>,
    pub usage: Option<SseUsage>,
    pub error: Option<String>,
    pub done: bool,
}

pub fn parse_sse_line(line: &str) -> ParsedSseDelta {
    let mut out = ParsedSseDelta::default();
    let trimmed = line.trim();
    let Some(payload) = trimmed.strip_prefix("data:") else {
        return out;
    };
    let data = payload.trim();
    if data.is_empty() {
        return out;
    }
    if data == "[DONE]" {
        out.done = true;
        return out;
    }
    let Ok(val) = serde_json::from_str::<Value>(data) else {
        return out;
    };
    if let Some(err_val) = val.get("error") {
        let msg = err_val
            .get("message")
            .and_then(|v| v.as_str())
            .or_else(|| err_val.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| err_val.to_string());
        out.error = Some(msg);
        return out;
    }
    if let Some(reasoning_text) = val
        .pointer("/choices/0/delta/reasoning_content")
        .or_else(|| val.pointer("/choices/0/delta/reasoning"))
        .or_else(|| val.pointer("/choices/0/delta/thinking"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        out.reasoning = Some(reasoning_text.to_string());
    }
    if let Some(delta_text) = val
        .pointer("/choices/0/delta/content")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        out.text = Some(delta_text.to_string());
    }
    if let Some(tcs) = val
        .pointer("/choices/0/delta/tool_calls")
        .and_then(|v| v.as_array())
    {
        for tc in tcs {
            let index = tc.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let id = tc.get("id").and_then(|v| v.as_str()).map(str::to_owned);
            let name = tc
                .pointer("/function/name")
                .and_then(|v| v.as_str())
                .map(str::to_owned);
            let arguments = tc
                .pointer("/function/arguments")
                .and_then(|v| v.as_str())
                .map(str::to_owned);
            out.tool_deltas.push(ToolCallDelta {
                index,
                id,
                name,
                arguments,
            });
        }
    }
    if let Some(usage_obj) = val.get("usage").and_then(|v| v.as_object()) {
        let prompt_tokens = usage_obj
            .get("prompt_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize;
        let completion_tokens = usage_obj
            .get("completion_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize;
        let total_tokens = usage_obj
            .get("total_tokens")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(prompt_tokens + completion_tokens);
        if prompt_tokens > 0 || completion_tokens > 0 || total_tokens > 0 {
            out.usage = Some(SseUsage {
                prompt_tokens,
                completion_tokens,
                total_tokens,
            });
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn run_agent_stream(
    port: u16,
    key: Option<&str>,
    internal_token: Option<&str>,
    model: String,
    mut messages: Vec<Value>,
    mut chat_mode: ChatMode,
    permission_mode: PermissionMode,
    mut session_auto_approved: bool,
    existing_todos: Vec<TodoItem>,
    disabled_tools: HashSet<String>,
    mut always_allowed_tools: HashSet<String>,
    always_allowed_command_prefixes: Vec<String>,
    workspace_root: PathBuf,
    send: Sender<ChatStreamEvent>,
    cancel: Arc<AtomicBool>,
    ctx: egui::Context,
) {
    let mut doom_detector = DoomLoopDetector::new(3, 24);
    let mut doom_hits = 0usize;
    let mut todos = TodoListManager::new();
    for item in existing_todos {
        if let Ok(added) = todos.add_item(&item.step, item.explanation.as_deref()) {
            let _ = todos.set_status(&added.id, item.status);
        }
    }
    let mut snapshots = SnapshotTracker::new();

    for _turn in 0..MAX_AGENT_TURNS {
        if cancel.load(Ordering::Relaxed) {
            let _ = send.send(ChatStreamEvent::Done);
            ctx.request_repaint();
            return;
        }
        let turn_res = stream_single_turn(
            port,
            key,
            internal_token,
            &model,
            &messages,
            chat_mode,
            &disabled_tools,
            &send,
            &cancel,
            &ctx,
        );
        match turn_res {
            Ok(out) => {
                if out.tool_calls.is_empty() {
                    let _ = send.send(ChatStreamEvent::Done);
                    ctx.request_repaint();
                    return;
                }
                let tc_json: Vec<Value> = out
                    .tool_calls
                    .iter()
                    .enumerate()
                    .map(|(i, tc)| {
                        let id = if tc.id.is_empty() {
                            format!("call_{i}")
                        } else {
                            tc.id.clone()
                        };
                        json!({
                            "id": id,
                            "type": "function",
                            "function": {
                                "name": tc.name,
                                "arguments": tc.arguments
                            }
                        })
                    })
                    .collect();
                messages.push(json!({
                    "role": "assistant",
                    "content": out.content,
                    "tool_calls": tc_json
                }));

                for (i, tc) in out.tool_calls.into_iter().enumerate() {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let call_id = if tc.id.is_empty() {
                        format!("call_{i}")
                    } else {
                        tc.id
                    };
                    let args_val: Value =
                        serde_json::from_str(&tc.arguments).unwrap_or_else(|_| json!({}));
                    let preview: String = tc.arguments.chars().take(64).collect();
                    let initial_file_path = {
                        let p = arg_path(&args_val);
                        if p.is_empty() {
                            None
                        } else {
                            Some(p.to_string())
                        }
                    };

                    let doom = doom_detector.record_and_check(&tc.name, &args_val);
                    if doom.is_doom_loop {
                        doom_hits += 1;
                        let warn_msg = doom.message.unwrap_or_else(|| {
                            format!(
                                "Doom loop detected on tool '{}'. Switch strategy or summarize findings directly.",
                                tc.name
                            )
                        });
                        let _ = send.send(ChatStreamEvent::ToolStart {
                            name: tc.name.clone(),
                            args_preview: preview,
                            args_full: tc.arguments.clone(),
                            file_path: initial_file_path.clone(),
                            started_at_ms: now_epoch_ms(),
                        });
                        let _ = send.send(ChatStreamEvent::ToolResult {
                            name: tc.name.clone(),
                            ok: false,
                            summary: warn_msg.clone(),
                            elapsed_ms: 0,
                            added_lines: 0,
                            removed_lines: 0,
                            file_path: initial_file_path,
                        });
                        ctx.request_repaint();
                        if doom_hits >= 2 {
                            let _ = send.send(ChatStreamEvent::Delta(format!(
                                "\n\n[Agent stopped cleanly: {warn_msg}]"
                            )));
                            let _ = send.send(ChatStreamEvent::Done);
                            ctx.request_repaint();
                            return;
                        }
                        messages.push(json!({
                            "role": "tool",
                            "tool_call_id": call_id,
                            "name": tc.name,
                            "content": format!("RECOVERY NOTICE: {warn_msg} Do NOT repeat this call; change approach or provide your final answer now.")
                        }));
                        continue;
                    }

                    if chat_mode.is_tool_allowed(&tc.name)
                        && tool_call_requires_approval_with_prefixes(
                            permission_mode,
                            &tc.name,
                            &args_val,
                            session_auto_approved,
                            &always_allowed_tools,
                            &always_allowed_command_prefixes,
                        )
                    {
                        let (resp_tx, resp_rx) = mpsc::channel();
                        let req = build_approval_request(
                            call_id.clone(),
                            &tc.name,
                            &args_val,
                            &workspace_root,
                            resp_tx,
                        );
                        let _ = send.send(ChatStreamEvent::ApprovalRequest(req));
                        ctx.request_repaint();

                        let decision = wait_for_approval(&resp_rx, &cancel);
                        match decision {
                            ApprovalDecision::Allow => {}
                            ApprovalDecision::AllowAllSession => {
                                session_auto_approved = true;
                                let _ = send.send(ChatStreamEvent::SessionAutoApproved);
                            }
                            ApprovalDecision::AllowAlways => {
                                always_allowed_tools.insert(tc.name.clone());
                                let _ =
                                    send.send(ChatStreamEvent::AlwaysAllowedTool(tc.name.clone()));
                            }
                            ApprovalDecision::Skip => {
                                let _ = send.send(ChatStreamEvent::ToolStart {
                                    name: tc.name.clone(),
                                    args_preview: preview,
                                    args_full: tc.arguments.clone(),
                                    file_path: initial_file_path.clone(),
                                    started_at_ms: now_epoch_ms(),
                                });
                                let _ = send.send(ChatStreamEvent::ToolResult {
                                    name: tc.name.clone(),
                                    ok: false,
                                    summary: "Rejected by user permission policy.".to_string(),
                                    elapsed_ms: 0,
                                    added_lines: 0,
                                    removed_lines: 0,
                                    file_path: initial_file_path,
                                });
                                ctx.request_repaint();
                                messages.push(json!({
                                    "role": "tool",
                                    "tool_call_id": call_id,
                                    "name": tc.name,
                                    "content": "Rejected by user permission policy. Proceed without this action or ask the user how they prefer to continue."
                                }));
                                continue;
                            }
                            ApprovalDecision::Reject(feedback) => {
                                let msg_text = format!("Rejected by user: {feedback}");
                                let _ = send.send(ChatStreamEvent::ToolStart {
                                    name: tc.name.clone(),
                                    args_preview: preview,
                                    args_full: tc.arguments.clone(),
                                    file_path: initial_file_path.clone(),
                                    started_at_ms: now_epoch_ms(),
                                });
                                let _ = send.send(ChatStreamEvent::ToolResult {
                                    name: tc.name.clone(),
                                    ok: false,
                                    summary: msg_text.clone(),
                                    elapsed_ms: 0,
                                    added_lines: 0,
                                    removed_lines: 0,
                                    file_path: initial_file_path,
                                });
                                ctx.request_repaint();
                                messages.push(json!({
                                    "role": "tool",
                                    "tool_call_id": call_id,
                                    "name": tc.name,
                                    "content": format!("User rejected this tool call with feedback: {feedback}. Adjust your plan accordingly.")
                                }));
                                continue;
                            }
                        }
                    }

                    let started_at_ms = now_epoch_ms();
                    let timer = Instant::now();
                    let _ = send.send(ChatStreamEvent::ToolStart {
                        name: tc.name.clone(),
                        args_preview: preview,
                        args_full: tc.arguments.clone(),
                        file_path: initial_file_path.clone(),
                        started_at_ms,
                    });
                    ctx.request_repaint();

                    let mut rt = AgentToolRuntime {
                        root: &workspace_root,
                        todos: &mut todos,
                        snapshots: &mut snapshots,
                        send: &send,
                        cancel: &cancel,
                        router_port: port,
                        auth_key: key,
                        model: &model,
                        last_added_lines: 0,
                        last_removed_lines: 0,
                        last_file_path: initial_file_path.clone(),
                    };
                    let (ok, raw_output, mutated) =
                        execute_workspace_tool(&mut rt, chat_mode, &tc.name, &args_val);
                    if ok && tc.name == "switch_agent" {
                        if let Some(m) = args_val
                            .get("mode")
                            .and_then(|v| v.as_str())
                            .and_then(parse_chat_mode)
                        {
                            chat_mode = m;
                        }
                    }
                    let elapsed_ms = timer.elapsed().as_millis() as u64;
                    let added_lines = rt.last_added_lines;
                    let removed_lines = rt.last_removed_lines;
                    let final_file_path = rt.last_file_path;
                    let compacted =
                        ContextCompactor::truncate_tool_output(&raw_output, Some(6000), Some(180));
                    let display_summary: String = compacted.text.chars().take(4000).collect();
                    let _ = send.send(ChatStreamEvent::ToolResult {
                        name: tc.name.clone(),
                        ok,
                        summary: display_summary,
                        elapsed_ms,
                        added_lines,
                        removed_lines,
                        file_path: final_file_path,
                    });
                    if mutated {
                        let _ = send.send(ChatStreamEvent::WorkspaceMutated);
                    }
                    ctx.request_repaint();

                    messages.push(json!({
                        "role": "tool",
                        "tool_call_id": call_id,
                        "name": tc.name,
                        "content": compacted.text
                    }));
                }
            }
            Err(err) => {
                let _ = send.send(ChatStreamEvent::Error(err));
                ctx.request_repaint();
                return;
            }
        }
    }
    let _ = send.send(ChatStreamEvent::Done);
    ctx.request_repaint();
}

pub fn wait_for_approval(rx: &Receiver<ApprovalDecision>, cancel: &AtomicBool) -> ApprovalDecision {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return ApprovalDecision::Skip;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(dec) => return dec,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return ApprovalDecision::Skip,
        }
    }
}

pub fn format_http_status_error(status: u16, body: &str) -> String {
    let trimmed = body.trim();
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        if let Some(msg) = val
            .pointer("/error/message")
            .or_else(|| val.get("message"))
            .or_else(|| val.get("error"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return format!("HTTP {status}: {msg}");
        }
    }
    if trimmed.is_empty() {
        format!("HTTP {status}")
    } else {
        let clip: String = trimmed.chars().take(240).collect();
        format!("HTTP {status}: {clip}")
    }
}

#[allow(clippy::too_many_arguments)]
fn stream_single_turn(
    port: u16,
    key: Option<&str>,
    internal_token: Option<&str>,
    model: &str,
    messages: &[Value],
    chat_mode: ChatMode,
    disabled_tools: &std::collections::HashSet<String>,
    send: &Sender<ChatStreamEvent>,
    cancel: &Arc<AtomicBool>,
    ctx: &egui::Context,
) -> Result<SseTurnOutput, String> {
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(90))
        .build();
    let tools = match workspace_tool_definitions_for_mode(chat_mode) {
        Value::Array(arr) if !disabled_tools.is_empty() => Value::Array(
            arr.into_iter()
                .filter(|item| {
                    item.pointer("/function/name")
                        .and_then(|v| v.as_str())
                        .is_none_or(|n| !disabled_tools.contains(n))
                })
                .collect(),
        ),
        other => other,
    };
    let mut body = json!({
        "model": model,
        "messages": messages,
        "stream": true,
        "stream_options": { "include_usage": true },
        "tools": tools,
        "tool_choice": "auto"
    });
    if body["tools"].as_array().is_some_and(|a| a.is_empty()) {
        if let Some(o) = body.as_object_mut() {
            o.remove("tools");
            o.remove("tool_choice");
        }
    }

    let send_post = |payload: &Value| -> Result<ureq::Response, (Option<u16>, String)> {
        let mut req = agent.post(&format!("http://127.0.0.1:{port}/v1/chat/completions"));
        if let Some(tok) = internal_token.filter(|t| !t.is_empty()) {
            req = req.set("x-dardcor-internal-token", tok);
        }
        if let Some(k) = key.filter(|k| !k.is_empty()) {
            req = req.set("Authorization", &format!("Bearer {k}"));
        }
        match req.send_json(payload.clone()) {
            Ok(r) => Ok(r),
            Err(ureq::Error::Status(code, resp)) => {
                let err_body = resp.into_string().unwrap_or_default();
                Err((Some(code), format_http_status_error(code, &err_body)))
            }
            Err(e) => Err((None, e.to_string())),
        }
    };

    let retry_opts = RetryOptions {
        max_retries: 2,
        base_delay_ms: 400,
        max_delay_ms: 4000,
    };
    let mut attempt = 0usize;
    let response = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_string());
        }
        match send_post(&body) {
            Ok(r) => break r,
            Err((Some(400 | 422), first_err))
                if body.get("tools").is_some() || body.get("stream_options").is_some() =>
            {
                if let Some(o) = body.as_object_mut() {
                    o.remove("tools");
                    o.remove("tool_choice");
                    o.remove("stream_options");
                }
                match send_post(&body) {
                    Ok(r) => break r,
                    Err((_, _)) => return Err(first_err),
                }
            }
            Err((status, msg)) => {
                attempt += 1;
                if attempt <= retry_opts.max_retries
                    && NetworkRetry::is_transient_error(status, &msg)
                {
                    let delay_ms = NetworkRetry::calculate_delay(
                        attempt,
                        retry_opts.base_delay_ms,
                        retry_opts.max_delay_ms,
                        1.0,
                    );
                    let mut waited = 0u64;
                    while waited < delay_ms && !cancel.load(Ordering::Relaxed) {
                        let step = (delay_ms - waited).min(100);
                        std::thread::sleep(Duration::from_millis(step));
                        waited += step;
                    }
                    continue;
                }
                return Err(msg);
            }
        }
    };
    let content_type = response
        .header("content-type")
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut splitter = ThinkTagSplitter::new();

    if !content_type.contains("text/event-stream") {
        let mut bytes = Vec::new();
        response
            .into_reader()
            .take(2 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        let val: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let mut out = SseTurnOutput::default();
        if let Some(reason) = val
            .pointer("/choices/0/message/reasoning_content")
            .or_else(|| val.pointer("/choices/0/message/reasoning"))
            .or_else(|| val.pointer("/choices/0/message/thinking"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            let _ = send.send(ChatStreamEvent::ThinkingDelta(reason.to_string()));
        }
        if let Some(txt) = val
            .pointer("/choices/0/message/content")
            .and_then(|v| v.as_str())
        {
            let (vis1, th1) = splitter.push(txt);
            let (vis2, th2) = splitter.flush();
            let full_th = format!("{th1}{th2}");
            let full_vis = format!("{vis1}{vis2}");
            if !full_th.is_empty() {
                let _ = send.send(ChatStreamEvent::ThinkingDelta(full_th));
            }
            if !full_vis.is_empty() {
                out.content = full_vis.clone();
                let _ = send.send(ChatStreamEvent::Delta(full_vis));
            }
            ctx.request_repaint();
        }
        if let Some(tcs) = val
            .pointer("/choices/0/message/tool_calls")
            .and_then(|v| v.as_array())
        {
            for tc in tcs {
                out.tool_calls.push(PendingToolCall {
                    id: tc
                        .get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    name: tc
                        .pointer("/function/name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    arguments: tc
                        .pointer("/function/arguments")
                        .and_then(|v| v.as_str())
                        .unwrap_or("{}")
                        .to_string(),
                });
            }
        }
        if out.content.is_empty() && out.tool_calls.is_empty() {
            return Err("Router returned no message".to_string());
        }
        return Ok(out);
    }

    let mut reader = BufReader::new(response.into_reader());
    let mut line = String::new();
    let mut full_content = String::new();
    let mut tool_map: BTreeMap<usize, PendingToolCall> = BTreeMap::new();

    loop {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let parsed = parse_sse_line(&line);
                if let Some(err_msg) = parsed.error {
                    return Err(err_msg);
                }
                if let Some(reasoning) = parsed.reasoning {
                    let _ = send.send(ChatStreamEvent::ThinkingDelta(reasoning));
                    ctx.request_repaint();
                }
                if let Some(delta) = parsed.text {
                    let (vis, th) = splitter.push(&delta);
                    if !th.is_empty() {
                        let _ = send.send(ChatStreamEvent::ThinkingDelta(th));
                        ctx.request_repaint();
                    }
                    if !vis.is_empty() {
                        full_content.push_str(&vis);
                        let _ = send.send(ChatStreamEvent::Delta(vis));
                        ctx.request_repaint();
                    }
                }
                for td in parsed.tool_deltas {
                    let entry = tool_map.entry(td.index).or_default();
                    if let Some(i) = td.id {
                        entry.id = i;
                    }
                    if let Some(n) = td.name {
                        entry.name.push_str(&n);
                    }
                    if let Some(a) = td.arguments {
                        entry.arguments.push_str(&a);
                    }
                }
                if let Some(usage) = parsed.usage {
                    let _ = send.send(ChatStreamEvent::Usage(usage));
                    ctx.request_repaint();
                }
                if parsed.done {
                    break;
                }
            }
            Err(err) => return Err(err.to_string()),
        }
    }

    let (vis_rem, th_rem) = splitter.flush();
    if !th_rem.is_empty() {
        let _ = send.send(ChatStreamEvent::ThinkingDelta(th_rem));
    }
    if !vis_rem.is_empty() {
        full_content.push_str(&vis_rem);
        let _ = send.send(ChatStreamEvent::Delta(vis_rem));
    }

    let tool_calls: Vec<PendingToolCall> = tool_map
        .into_values()
        .filter(|t| !t.name.trim().is_empty())
        .collect();
    if !cancel.load(Ordering::Relaxed) && full_content.trim().is_empty() && tool_calls.is_empty() {
        return Err("Upstream returned an empty stream response".to_string());
    }

    Ok(SseTurnOutput {
        content: full_content,
        tool_calls,
    })
}

fn detect_workspace_stack(root: &Path) -> &'static str {
    if root.join("Cargo.toml").exists() {
        "Rust"
    } else if root.join("tsconfig.json").exists() {
        "TypeScript"
    } else if root.join("package.json").exists() {
        "JavaScript"
    } else if root.join("pyproject.toml").exists() || root.join("requirements.txt").exists() {
        "Python"
    } else if root.join("go.mod").exists() {
        "Go"
    } else {
        "Codebase"
    }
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
    stripped.split('|').map(|c| c.trim().to_string()).collect()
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
            !t.is_empty() && t.chars().all(|ch| matches!(ch, '-' | ':' | ' ')) && t.contains('-')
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
            job.append(
                pfx,
                0.0,
                TextFormat::simple(FontId::proportional(base_size), pcol),
            );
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
            if trimmed.starts_with(fence_marker)
                && trimmed
                    .trim_matches(fence_marker.chars().next().unwrap())
                    .is_empty()
            {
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
        } else if let Some(after) = trimmed
            .strip_prefix("```")
            .or_else(|| trimmed.strip_prefix("~~~"))
        {
            let marker = if trimmed.starts_with("```") {
                "```"
            } else {
                "~~~"
            };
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
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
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
                                        extra_actions.push(ChatExtraAction::RunTerminalCommand(
                                            code.clone(),
                                        ));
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
                                            let (cr, _) = ui.allocate_exact_size(
                                                Vec2::splat(13.0),
                                                Sense::hover(),
                                            );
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
                                },
                            );
                        });
                        ui.separator();
                        let mut job =
                            highlight(ui.ctx(), ui.style(), &code_theme, &code, &language);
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
        || [
            "file",
            "selection",
            "problems",
            "git",
            "terminal",
            "workspace",
        ]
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

fn model_context_limit(state: &AppState, model: &str) -> usize {
    if let Some((prov_id, model_id)) = model.split_once('/') {
        if let Some(prov) = state.registry.get(prov_id) {
            if let Some(entry) = prov.models.iter().find(|m| m.id == model_id) {
                if let Some(ctx) = entry.context_length {
                    return ctx as usize;
                }
            }
        }
    }
    DEFAULT_CONTEXT_WINDOW
}

pub fn infer_model_capabilities(
    model_id: &str,
    cached: Option<&ModelCapabilities>,
) -> ModelCapabilities {
    if let Some(c) = cached {
        return *c;
    }
    let lower = model_id.to_ascii_lowercase();
    let vision = lower.contains("vision")
        || lower.contains("-vl")
        || lower.contains("vl-")
        || lower.contains("pixtral")
        || lower.contains("llava")
        || lower.contains("gpt-4o")
        || lower.contains("gpt-4.1")
        || lower.contains("gpt-5")
        || lower.contains("claude-3")
        || lower.contains("claude-4")
        || lower.contains("claude-sonnet-4")
        || lower.contains("claude-opus-4")
        || lower.contains("gemini");
    let reasoning = lower.contains("reason")
        || lower.contains("thinking")
        || lower.contains("qwq")
        || lower.contains("deepseek-r1")
        || lower.contains("/o1")
        || lower.contains("/o3")
        || lower.contains("/o4")
        || lower.starts_with("o1")
        || lower.starts_with("o3")
        || lower.starts_with("o4");
    let tools = !lower.contains("embed") && !lower.contains("whisper") && !lower.contains("tts");
    ModelCapabilities {
        vision,
        tools,
        reasoning,
    }
}

pub fn build_apply_diff_preview(file_path: Option<&Path>, new_code: &str) -> ChatExtraAction {
    let mut diff_body = String::new();
    let title = if let Some(path) = file_path {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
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

struct ModelOption {
    full_id: String,
    display_name: String,
    context_length: Option<u64>,
}

struct ModelProviderGroup {
    provider_id: String,
    provider_name: String,
    models: Vec<ModelOption>,
}

fn grouped_available_models(state: &AppState) -> Vec<ModelProviderGroup> {
    let mut groups: Vec<ModelProviderGroup> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    let combos = state.store.list_combos();
    if !combos.is_empty() {
        let mut combo_models = Vec::new();
        for c in combos {
            if !seen.contains(&c.name) {
                seen.push(c.name.clone());
                combo_models.push(ModelOption {
                    full_id: c.name.clone(),
                    display_name: c.name,
                    context_length: None,
                });
            }
        }
        if !combo_models.is_empty() {
            groups.push(ModelProviderGroup {
                provider_id: "combo".to_string(),
                provider_name: "Combos".to_string(),
                models: combo_models,
            });
        }
    }

    let mut active_provider_ids: Vec<String> = Vec::new();
    for conn in state.store.list_connections() {
        if conn.is_active && !active_provider_ids.contains(&conn.provider) {
            active_provider_ids.push(conn.provider);
        }
    }
    for free_id in ["opencode", "mimo-free"] {
        if let Some(prov) = state.registry.get(free_id) {
            if prov.no_auth
                && state.store.is_provider_enabled(&prov.id)
                && !active_provider_ids
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&prov.id))
            {
                active_provider_ids.push(prov.id.clone());
            }
        }
    }

    for prov_key in active_provider_ids {
        if let Some(prov) = state.registry.get(&prov_key) {
            let mut items = Vec::new();
            for m in state.effective_provider_models(&prov.id) {
                if !state.store.is_model_disabled(&prov.id, &m.id) {
                    let full = format!("{}/{}", prov.id, m.id);
                    if !seen.contains(&full) {
                        seen.push(full.clone());
                        items.push(ModelOption {
                            full_id: full,
                            display_name: if m.name.trim().is_empty() {
                                pretty_model_name(&m.id)
                            } else {
                                m.name.clone()
                            },
                            context_length: m.context_length,
                        });
                    }
                }
            }
            if !items.is_empty() {
                groups.push(ModelProviderGroup {
                    provider_id: prov.id.clone(),
                    provider_name: prov.name.clone(),
                    models: items,
                });
            }
        } else {
            let full = format!("{prov_key}/default");
            if !seen.contains(&full) {
                seen.push(full.clone());
                groups.push(ModelProviderGroup {
                    provider_id: prov_key.clone(),
                    provider_name: prov_key,
                    models: vec![ModelOption {
                        full_id: full,
                        display_name: "default".to_string(),
                        context_length: None,
                    }],
                });
            }
        }
    }

    let mut recent_and_aliases = Vec::new();
    for entry in state.store.get_usage_history(40).into_iter().rev() {
        if !entry.model.trim().is_empty() {
            let clean_base = entry.model.split('/').next_back().unwrap_or(&entry.model);
            let prov_known_still_lists = state
                .registry
                .get(&entry.provider)
                .map(|p| {
                    state
                        .effective_provider_models(&p.id)
                        .iter()
                        .any(|m| m.id.eq_ignore_ascii_case(clean_base))
                })
                .unwrap_or(true);
            if !prov_known_still_lists {
                continue;
            }
            let full = if entry.model.contains('/') {
                entry.model
            } else {
                format!("{}/{}", entry.provider, entry.model)
            };
            if !seen.contains(&full) {
                seen.push(full.clone());
                recent_and_aliases.push(ModelOption {
                    display_name: pretty_model_name(&full),
                    full_id: full,
                    context_length: None,
                });
            }
        }
    }
    for alias in state.store.get_aliases().model_aliases.keys() {
        if !seen.contains(alias) {
            seen.push(alias.clone());
            recent_and_aliases.push(ModelOption {
                display_name: pretty_model_name(alias),
                full_id: alias.clone(),
                context_length: None,
            });
        }
    }
    if !recent_and_aliases.is_empty() {
        groups.push(ModelProviderGroup {
            provider_id: "recent".to_string(),
            provider_name: "Aliases & Recent".to_string(),
            models: recent_and_aliases,
        });
    }

    if groups.is_empty() {
        groups.push(ModelProviderGroup {
            provider_id: "antigravity".to_string(),
            provider_name: "Default Catalog".to_string(),
            models: [
                ("antigravity/gemini-3.8-flash", Some(1_000_000)),
                ("openai/gpt-4o", Some(128_000)),
                ("anthropic/claude-sonnet-4", Some(200_000)),
                ("deepseek/deepseek-chat", Some(128_000)),
            ]
            .into_iter()
            .map(|(id, ctx)| ModelOption {
                full_id: id.to_string(),
                display_name: pretty_model_name(id),
                context_length: ctx,
            })
            .collect(),
        });
    }

    groups
}

fn pretty_model_name(raw: &str) -> String {
    let base = raw.rsplit('/').next().unwrap_or(raw);
    match base {
        "gemini-3.8-flash" => "Gemini 3.8 Flash".to_string(),
        "gemini-3-flash" => "Gemini 3 Flash".to_string(),
        "gemini-2.5-flash" => "Gemini 2.5 Flash".to_string(),
        "gemini-2.5-pro" => "Gemini 2.5 Pro".to_string(),
        "gpt-4o" => "GPT-4o".to_string(),
        "claude-sonnet-4" => "Claude Sonnet 4".to_string(),
        "deepseek-chat" => "DeepSeek V3".to_string(),
        "deepseek-reasoner" => "DeepSeek R1".to_string(),
        other => other.to_string(),
    }
}

pub fn available_models(state: &AppState) -> Vec<String> {
    let mut out = Vec::new();
    for group in grouped_available_models(state) {
        for m in group.models {
            if !out.contains(&m.full_id) {
                out.push(m.full_id);
            }
        }
    }
    out
}

pub fn select_initial_model(state: &AppState) -> String {
    let configured = available_models(state);
    if let Some(saved) = state
        .store
        .get_settings()
        .default_model
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        if let Some(matched) = configured.iter().find(|m| m.eq_ignore_ascii_case(&saved)) {
            return matched.clone();
        }
        if state.store.get_combo_by_name(&saved).is_some()
            || state.store.get_aliases().model_aliases.contains_key(&saved)
        {
            return saved;
        }
    }
    configured
        .into_iter()
        .next()
        .unwrap_or_else(|| "opencode/mimo-v2.6-flash-free".to_string())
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

fn always_allowed_tools_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    Some(home.join(".dardcor-code").join("always-allowed-tools.json"))
}

fn load_always_allowed_tools() -> HashSet<String> {
    let Some(path) = always_allowed_tools_path() else {
        return HashSet::new();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return HashSet::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return HashSet::new();
    };
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn save_always_allowed_tools(tools: &HashSet<String>) {
    let Some(path) = always_allowed_tools_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut list: Vec<&str> = tools.iter().map(|s| s.as_str()).collect();
    list.sort();
    if let Ok(text) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(path, text);
    }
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

pub fn serialize_messages_json(messages: &[ChatMessage]) -> Vec<Value> {
    messages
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
        .collect()
}

pub fn deserialize_messages_json(val: &Value) -> Option<Vec<ChatMessage>> {
    let arr = val.get("messages").and_then(|v| v.as_array())?;
    let mut messages = Vec::new();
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
                    started_at_ms: t.get("started_at_ms").and_then(|v| v.as_u64()).unwrap_or(0),
                    elapsed_ms: t.get("elapsed_ms").and_then(|v| v.as_u64()),
                    file_path: t
                        .get("file_path")
                        .and_then(|v| v.as_str())
                        .map(str::to_owned),
                    added_lines: t.get("added_lines").and_then(|v| v.as_u64()).unwrap_or(0)
                        as usize,
                    removed_lines: t.get("removed_lines").and_then(|v| v.as_u64()).unwrap_or(0)
                        as usize,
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
    Some(messages)
}

pub fn save_session_to_dir(dir: &Path, session: &ArchivedSession) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let safe_id = sanitize_session_id(&session.id);
    let path = dir.join(format!("{safe_id}.json"));
    let msgs = serialize_messages_json(&session.messages);
    let payload = json!({
        "id": safe_id,
        "title": session.title,
        "updated_at_ms": session.updated_at_ms,
        "pinned": session.pinned,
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
        let pinned = val.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false);
        let messages = deserialize_messages_json(&val).unwrap_or_default();
        if !messages.is_empty() {
            sessions.push(ArchivedSession {
                id,
                title,
                updated_at_ms,
                messages,
                pinned,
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

fn count_diff_lines(old: Option<&str>, new: Option<&str>) -> (usize, usize) {
    let old_lines: Vec<&str> = old.map(|s| s.lines().collect()).unwrap_or_default();
    let new_lines: Vec<&str> = new.map(|s| s.lines().collect()).unwrap_or_default();
    let mut old_counts: HashMap<&str, usize> = HashMap::new();
    for l in &old_lines {
        *old_counts.entry(*l).or_insert(0) += 1;
    }
    let mut added = 0usize;
    for l in &new_lines {
        if let Some(c) = old_counts.get_mut(*l) {
            if *c > 0 {
                *c -= 1;
                continue;
            }
        }
        added += 1;
    }
    let removed: usize = old_counts.values().sum();
    (added, removed)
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

pub fn post_chat(
    port: u16,
    key: Option<&str>,
    model: String,
    messages: Vec<Value>,
) -> Result<String, String> {
    let mut request = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(90))
        .build()
        .post(&format!("http://127.0.0.1:{port}/v1/chat/completions"));
    if let Some(key) = key.filter(|k| !k.is_empty()) {
        request = request.set("Authorization", &format!("Bearer {key}"));
    }
    let response = request
        .send_json(json!({"model": model, "messages": messages, "stream": false}))
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("Router response exceeds 2 MiB".into());
    }
    let val: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    val.pointer("/choices/0/message/content")
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .ok_or_else(|| "Router returned no message".into())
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

fn approval_decline_label(feedback: &str) -> &'static str {
    if feedback.trim().is_empty() {
        "Skip"
    } else {
        "Reject"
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
    let cleaned = cleaned
        .trim_end_matches(['!', '?', '.', ',', ':', ';'])
        .trim();
    if cleaned.is_empty() {
        return "New Chat".to_string();
    }
    let small_words = [
        "a", "an", "and", "as", "at", "by", "for", "in", "of", "on", "or", "the", "to", "with",
    ];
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

    fn mk_runtime<'a>(
        root: &'a Path,
        todos: &'a mut TodoListManager,
        snapshots: &'a mut SnapshotTracker,
        send: &'a Sender<ChatStreamEvent>,
        cancel: &'a AtomicBool,
    ) -> AgentToolRuntime<'a> {
        AgentToolRuntime {
            root,
            todos,
            snapshots,
            send,
            cancel,
            router_port: 0,
            auth_key: None,
            model: "",
            last_added_lines: 0,
            last_removed_lines: 0,
            last_file_path: None,
        }
    }

    #[test]
    fn parses_sse_text_reasoning_and_tool_call_deltas() {
        let txt = parse_sse_line(
            r#"data: {"choices":[{"delta":{"content":"Hello Rust","reasoning_content":"Checking types"}}]}"#,
        );
        assert_eq!(txt.text.as_deref(), Some("Hello Rust"));
        assert_eq!(txt.reasoning.as_deref(), Some("Checking types"));
        assert!(!txt.done);

        let alt_reason = parse_sse_line(r#"data: {"choices":[{"delta":{"thinking":"Step 1"}}]}"#);
        assert_eq!(alt_reason.reasoning.as_deref(), Some("Step 1"));

        let tc = parse_sse_line(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"read_file","arguments":"{\"path\":\"Cargo.toml\"}"}}]}}]}"#,
        );
        assert_eq!(tc.tool_deltas.len(), 1);
        assert_eq!(tc.tool_deltas[0].id.as_deref(), Some("c1"));
        assert_eq!(tc.tool_deltas[0].name.as_deref(), Some("read_file"));

        let done = parse_sse_line("data: [DONE]");
        assert!(done.done);
    }

    #[test]
    fn splits_inline_think_tags_across_stream_chunks() {
        let mut splitter = ThinkTagSplitter::new();
        let chunks = ["<thi", "nk>Inspecting ", "file</thi", "nk>Done!"];
        let mut vis = String::new();
        let mut th = String::new();
        for c in chunks {
            let (v, t) = splitter.push(c);
            vis.push_str(&v);
            th.push_str(&t);
        }
        let (v, t) = splitter.flush();
        vis.push_str(&v);
        th.push_str(&t);
        assert_eq!(th, "Inspecting file");
        assert_eq!(vis, "Done!");
    }

    #[test]
    fn test_queued_prompts_enqueue_pop_and_clear_on_new_thread() {
        let store = dardcor_router::RouterStore::new_in_memory();
        let app = dardcor_router::AppState::new(store);
        let mut state = ChatState::new(&app);
        state.enqueue_prompt("  first follow-up  ".to_string());
        state.enqueue_prompt("   ".to_string());
        state.enqueue_prompt("second follow-up".to_string());
        assert_eq!(state.queued_prompts.len(), 2);
        assert_eq!(
            state.pop_queued_prompt().as_deref(),
            Some("first follow-up")
        );
        assert_eq!(state.queued_prompts.len(), 1);
        state.new_thread();
        assert!(state.queued_prompts.is_empty());
    }

    #[test]
    fn test_session_goal_dismiss_and_suggested_followups() {
        let store = dardcor_router::RouterStore::new_in_memory();
        let app = dardcor_router::AppState::new(store);
        let mut state = ChatState::new(&app);
        assert!(state.session_goal.is_none());
        assert!(state.suggested_followups().is_empty());

        state.set_session_goal("Fix auth token refresh");
        assert_eq!(
            state.session_goal.as_deref(),
            Some("Fix auth token refresh")
        );
        state.dismiss_goal();
        assert!(state.session_goal.is_none());
        assert!(state.goal_dismissed);

        state.messages.push(mk_msg("user", "Fix auth", "Agent"));
        state
            .messages
            .push(mk_msg("assistant", "Updated token refresh logic.", "Agent"));
        let followups = state.suggested_followups();
        assert!(!followups.is_empty());

        state.new_thread();
        assert!(!state.goal_dismissed);
        assert!(state.session_goal.is_none());
    }

    #[test]
    fn test_export_and_import_chat_session_json_roundtrip() {
        let store = dardcor_router::RouterStore::new_in_memory();
        let app = dardcor_router::AppState::new(store);
        let mut src = ChatState::new(&app);
        src.thread_title = "Auth refactor".to_string();
        src.model = "anthropic/claude-sonnet-4".to_string();
        src.set_session_goal("Refactor JWT verifier");
        src.messages
            .push(mk_msg("user", "Inspect auth.rs", "Agent"));
        src.messages
            .push(mk_msg("assistant", "Checked auth.rs.", "Agent"));

        let exported = src.export_session_json();
        let mut dst = ChatState::new(&app);
        dst.import_session_json(&exported).unwrap();
        assert_eq!(dst.thread_title, "Auth refactor");
        assert_eq!(dst.model, "anthropic/claude-sonnet-4");
        assert_eq!(dst.session_goal.as_deref(), Some("Refactor JWT verifier"));
        assert_eq!(dst.messages.len(), 2);
        assert_eq!(dst.messages[1].content, "Checked auth.rs.");

        assert!(dst.import_session_json("{invalid json").is_err());
        assert_eq!(dst.messages.len(), 2);
    }

    #[test]
    fn test_navigate_user_prompt_previous_and_next() {
        let store = dardcor_router::RouterStore::new_in_memory();
        let app = dardcor_router::AppState::new(store);
        let mut state = ChatState::new(&app);
        assert_eq!(state.navigate_user_prompt(true), None);

        state.messages.push(mk_msg("user", "p0", "Agent"));
        state.messages.push(mk_msg("assistant", "a0", "Agent"));
        state.messages.push(mk_msg("user", "p1", "Agent"));
        state.messages.push(mk_msg("assistant", "a1", "Agent"));
        state.messages.push(mk_msg("user", "p2", "Agent"));

        assert_eq!(state.navigate_user_prompt(true), Some(4));
        assert_eq!(state.navigate_user_prompt(true), Some(2));
        assert_eq!(state.navigate_user_prompt(true), Some(0));
        assert_eq!(state.navigate_user_prompt(true), Some(0));
        assert_eq!(state.navigate_user_prompt(false), Some(2));
        assert_eq!(state.navigate_user_prompt(false), Some(4));
        assert_eq!(state.scroll_to_msg_idx, Some(4));
    }

    #[test]
    fn test_find_in_chat_matching_case_and_navigation() {
        let store = dardcor_router::RouterStore::new_in_memory();
        let app = dardcor_router::AppState::new(store);
        let mut state = ChatState::new(&app);
        state
            .messages
            .push(mk_msg("user", "Fix Token bug", "Agent"));
        state
            .messages
            .push(mk_msg("assistant", "Checked token logic.", "Agent"));
        state.messages.push(mk_msg("user", "Thanks", "Agent"));

        state.find_query = "Token".to_string();
        state.find_case_sensitive = false;
        assert_eq!(state.find_matching_message_indices(), vec![0, 1]);

        state.find_case_sensitive = true;
        assert_eq!(state.find_matching_message_indices(), vec![0]);

        state.find_case_sensitive = false;
        assert_eq!(state.step_find_match(false), Some(0));
        assert_eq!(state.step_find_match(false), Some(1));
        assert_eq!(state.step_find_match(true), Some(0));
        assert_eq!(state.scroll_to_msg_idx, Some(0));
    }

    #[test]
    fn test_prepare_implement_plan_switches_mode_and_builds_prompt() {
        let store = dardcor_router::RouterStore::new_in_memory();
        let app = dardcor_router::AppState::new(store);
        let mut state = ChatState::new(&app);
        state.mode = ChatMode::Plan;
        let prompt = state.prepare_implement_plan();
        assert_eq!(state.mode, ChatMode::Agent);
        assert!(prompt.contains("Implement the approved plan"));
    }

    #[test]
    fn enforces_approval_policy_and_waiting_flow() {
        assert!(!tool_requires_approval(
            PermissionMode::Default,
            "read_file",
            false
        ));
        assert!(tool_requires_approval(
            PermissionMode::Default,
            "edit_file",
            false
        ));
        assert!(tool_requires_approval(
            PermissionMode::Default,
            "run_command",
            false
        ));
        assert!(!tool_requires_approval(
            PermissionMode::AutoApproveEdits,
            "edit_file",
            false
        ));
        assert!(!tool_requires_approval(
            PermissionMode::AutoApproveEdits,
            "write_file",
            false
        ));
        assert!(tool_requires_approval(
            PermissionMode::AutoApproveEdits,
            "run_command",
            false
        ));
        assert!(tool_requires_approval(
            PermissionMode::AutoApproveEdits,
            "delete_file",
            false
        ));
        assert!(!tool_requires_approval(
            PermissionMode::FullAuto,
            "run_command",
            false
        ));
        assert!(!tool_requires_approval(
            PermissionMode::Autopilot,
            "run_command",
            false
        ));
        assert_eq!(PermissionMode::Autopilot.label(), "Autopilot (Preview)");
        assert!(!tool_requires_approval(
            PermissionMode::Default,
            "edit_file",
            true
        ));
        let mut msg = ChatMessage {
            role: "assistant".into(),
            mode_tag: "Agent".into(),
            content: "Updated `src/main.rs`.".into(),
            thinking: String::new(),
            thinking_duration_ms: None,
            tools: Vec::new(),
            parts: Vec::new(),
            feedback: None,
            handoffs: Vec::new(),
        };
        let f_edits = suggested_followups_for_message(&msg, 1);
        assert!(f_edits.iter().any(|(lbl, _)| *lbl == "Run tests"));
        msg.content = "Here is the explanation.".into();
        let f_plain = suggested_followups_for_message(&msg, 0);
        assert!(!f_plain.is_empty());

        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        tx.send(ApprovalDecision::AllowAllSession).unwrap();
        assert_eq!(
            wait_for_approval(&rx, &cancel),
            ApprovalDecision::AllowAllSession
        );

        let (_tx2, rx2) = mpsc::channel();
        let cancel2 = Arc::new(AtomicBool::new(true));
        assert_eq!(wait_for_approval(&rx2, &cancel2), ApprovalDecision::Skip);
    }

    #[test]
    fn ask_and_plan_modes_only_expose_read_only_tools() {
        let ask_tools = workspace_tool_definitions_for_mode(ChatMode::Ask);
        let plan_tools = workspace_tool_definitions_for_mode(ChatMode::Plan);
        let agent_tools = workspace_tool_definitions_for_mode(ChatMode::Agent);

        assert_eq!(
            ask_tools.as_array().unwrap().len(),
            READ_ONLY_TOOL_NAMES.len()
        );
        assert_eq!(
            plan_tools.as_array().unwrap().len(),
            READ_ONLY_TOOL_NAMES.len()
        );
        assert!(agent_tools.as_array().unwrap().len() >= 34);

        assert!(ChatMode::Ask.is_tool_allowed("read_file"));
        assert!(ChatMode::Plan.is_tool_allowed("grep_search"));
        assert!(ChatMode::Ask.is_tool_allowed("workspace_search"));
        assert!(ChatMode::Plan.is_tool_allowed("search_symbols"));
        assert!(!ChatMode::Ask.is_tool_allowed("write_file"));
        assert!(!ChatMode::Plan.is_tool_allowed("run_command"));
        assert!(ChatMode::Agent.is_tool_allowed("multi_edit"));
        assert!(ChatMode::Edit.is_tool_allowed("delete_file"));
        assert!(ChatMode::Agent.is_tool_allowed("apply_patch"));
    }

    #[test]
    fn retry_truncates_assistant_reply_without_duplicating_user_message() {
        let app = AppState::in_memory();
        let mut state = ChatState::new(&app);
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
        let app = AppState::in_memory();
        let mut state = ChatState::new(&app);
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
    fn run_command_honors_cancel_and_timeout_without_hanging() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let sleep_cmd = if cfg!(windows) {
            "Start-Sleep -Seconds 15"
        } else {
            "sleep 15"
        };

        let start_to = Instant::now();
        let to_res = run_shell_command_cancellable(
            sleep_cmd,
            dir.path(),
            Duration::from_millis(350),
            &cancel,
        );
        assert!(to_res.is_err());
        assert!(to_res.unwrap_err().contains("timed out"));
        assert!(start_to.elapsed() < Duration::from_secs(6));

        let cancel2 = Arc::new(AtomicBool::new(false));
        let c_clone = Arc::clone(&cancel2);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(180));
            c_clone.store(true, Ordering::Relaxed);
        });
        let start_c = Instant::now();
        let c_res =
            run_shell_command_cancellable(sleep_cmd, dir.path(), Duration::from_secs(10), &cancel2);
        assert!(c_res.is_err());
        assert!(c_res.unwrap_err().contains("cancelled"));
        assert!(start_c.elapsed() < Duration::from_secs(6));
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
    fn file_checkpoints_restore_modified_and_created_files() {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("lib.rs");
        let created = dir.path().join("new_mod.rs");
        std::fs::write(&existing, "fn a() {}\n").unwrap();

        let (tx, rx) = mpsc::channel();
        let cancel = AtomicBool::new(false);
        let mut todos = TodoListManager::new();
        let mut snaps = SnapshotTracker::new();

        {
            let mut rt = mk_runtime(dir.path(), &mut todos, &mut snaps, &tx, &cancel);
            let (ok1, _, mut1) = execute_workspace_tool(
                &mut rt,
                ChatMode::Agent,
                "edit_file",
                &json!({"path": "lib.rs", "target": "fn a() {}", "replacement": "fn b() {}"}),
            );
            assert!(ok1 && mut1);

            let (ok2, _, mut2) = execute_workspace_tool(
                &mut rt,
                ChatMode::Agent,
                "write_file",
                &json!({"path": "new_mod.rs", "content": "pub fn hi() {}\n"}),
            );
            assert!(ok2 && mut2);
        }

        let app = AppState::in_memory();
        let mut state = ChatState::new(&app);
        state.stream_rx = Some(rx);
        let _ = state.poll();
        assert_eq!(state.edited_file_snapshots().len(), 2);

        let restored = state.restore_all_checkpoints();
        assert_eq!(restored, 2);
        assert_eq!(std::fs::read_to_string(&existing).unwrap(), "fn a() {}\n");
        assert!(!created.exists());
    }

    #[test]
    fn rules_loader_compact_todo_and_ssrf_work_end_to_end() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".dardcorrules"), "Always write clean Rust.").unwrap();
        std::fs::write(dir.path().join("AGENTS.md"), "Run tests before shipping.").unwrap();
        let (rules_prompt, count) = load_workspace_rules(dir.path(), Some("src/main.rs"));
        assert!(count >= 2);
        assert!(rules_prompt.contains("Always write clean Rust."));
        assert!(rules_prompt.contains("Run tests before shipping."));

        let mut mgr = TodoListManager::new();
        let (ok, md) = execute_todo_tool(
            &mut mgr,
            &json!({
                "action": "set",
                "items": [
                    {"step": "Inspect codebase", "status": "completed"},
                    {"step": "Implement feature", "status": "in_progress"}
                ]
            }),
        );
        assert!(ok);
        assert!(md.contains("[x] **Inspect codebase**"));
        assert!(md.contains("[/] **Implement feature**"));

        let cancel = AtomicBool::new(false);
        assert!(safe_web_fetch("http://127.0.0.1:25128/api/settings", 500, &cancel).is_err());
        assert!(safe_web_fetch("http://169.254.169.254/latest/meta-data/", 500, &cancel).is_err());

        let app = AppState::in_memory();
        let mut state = ChatState::new(&app);
        state.sessions_dir_override = Some(dir.path().join("sessions"));
        for i in 0..8 {
            state.messages.push(mk_msg(
                if i % 2 == 0 { "user" } else { "assistant" },
                &format!("Long turn #{i}: {}", "word ".repeat(80)),
                "Agent",
            ));
        }
        let before = state.estimated_context_tokens(0);
        let msg = state.compact_conversation();
        let after = state.estimated_context_tokens(0);
        assert!(msg.contains("Compacted"));
        assert!(after < before);
        assert_eq!(state.messages.len(), 5);
    }

    #[test]
    fn multi_edit_find_files_grep_delete_and_checkpoint_tools_work() {
        let dir = tempfile::tempdir().unwrap();
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        let main_rs = src_dir.join("main.rs");
        std::fs::write(&main_rs, "fn alpha() {}\nfn beta() {}\n").unwrap();
        let temp_txt = dir.path().join("temp.txt");
        std::fs::write(&temp_txt, "disposable").unwrap();

        let (tx, _rx) = mpsc::channel();
        let cancel = AtomicBool::new(false);
        let mut todos = TodoListManager::new();
        let mut snaps = SnapshotTracker::new();
        let mut rt = mk_runtime(dir.path(), &mut todos, &mut snaps, &tx, &cancel);

        let (ok_me, _, mut_me) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "multi_edit",
            &json!({
                "path": "src/main.rs",
                "edits": [
                    {"target": "fn alpha() {}", "replacement": "fn alpha_v2() {}"},
                    {"target": "fn beta() {}", "replacement": "fn beta_v2() {}"}
                ]
            }),
        );
        assert!(ok_me && mut_me);
        let updated = std::fs::read_to_string(&main_rs).unwrap();
        assert!(updated.contains("alpha_v2") && updated.contains("beta_v2"));

        let (ok_ff, ff_out, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "find_files",
            &json!({"query": "*.rs"}),
        );
        assert!(ok_ff && ff_out.contains("src/main.rs"));

        let (ok_gr, gr_out, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Plan,
            "grep_search",
            &json!({"query": "alpha_v2"}),
        );
        assert!(ok_gr && gr_out.contains("alpha_v2"));

        let (ok_blk, blk_msg, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "delete_file",
            &json!({"path": "temp.txt"}),
        );
        assert!(!ok_blk && blk_msg.contains("read-only"));
        assert!(temp_txt.exists());

        let (ok_del, _, mut_del) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "delete_file",
            &json!({"path": "temp.txt"}),
        );
        assert!(ok_del && mut_del && !temp_txt.exists());

        let (ok_cp, cp_out, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "create_checkpoint",
            &json!({"name": "pre-release"}),
        );
        assert!(ok_cp && cp_out.contains("pre-release"));
    }

    #[test]
    fn apply_patch_and_multi_file_edit_are_atomic_with_checkpoints() {
        let dir = tempfile::tempdir().unwrap();
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        let a_rs = src_dir.join("a.rs");
        let b_rs = src_dir.join("b.rs");
        let drop_txt = dir.path().join("drop.txt");
        std::fs::write(&a_rs, "pub fn one() -> i32 {\n    1\n}\n").unwrap();
        std::fs::write(&b_rs, "pub fn two() -> i32 {\n    2\n}\n").unwrap();
        std::fs::write(&drop_txt, "old\n").unwrap();

        let (tx, _rx) = mpsc::channel();
        let cancel = AtomicBool::new(false);
        let mut todos = TodoListManager::new();
        let mut snaps = SnapshotTracker::new();
        let mut rt = mk_runtime(dir.path(), &mut todos, &mut snaps, &tx, &cancel);

        let (ok_fail, _, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "multi_edit",
            &json!({
                "replacements": [
                    {"filePath": "src/a.rs", "oldString": "    1", "newString": "    10"},
                    {"filePath": "src/b.rs", "oldString": "NON_EXISTENT", "newString": "    20"}
                ]
            }),
        );
        assert!(!ok_fail);
        assert_eq!(
            std::fs::read_to_string(&a_rs).unwrap(),
            "pub fn one() -> i32 {\n    1\n}\n"
        );

        let (ok_mf, _, mut_mf) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "multi_edit",
            &json!({
                "replacements": [
                    {"filePath": "src/a.rs", "oldString": "    1", "newString": "    10"},
                    {"filePath": "src/b.rs", "oldString": "    2", "newString": "    20"}
                ]
            }),
        );
        assert!(ok_mf && mut_mf);
        assert!(std::fs::read_to_string(&a_rs).unwrap().contains("10"));
        assert!(std::fs::read_to_string(&b_rs).unwrap().contains("20"));

        let patch = "*** Begin Patch\n*** Update File: src/a.rs\n@@ -1,3 +1,3 @@\n-    10\n+    99\n*** Add File: src/added.rs\n+pub fn added() {}\n*** Delete File: drop.txt\n*** End Patch";
        let (ok_p, p_out, mut_p) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "apply_patch",
            &json!({"input": patch, "explanation": "Update a.rs, add added.rs, delete drop.txt"}),
        );
        assert!(ok_p && mut_p, "patch output: {p_out}");
        assert!(std::fs::read_to_string(&a_rs).unwrap().contains("99"));
        assert!(src_dir.join("added.rs").exists());
        assert!(!drop_txt.exists());
    }

    #[test]
    fn workspace_search_project_structure_symbols_memory_and_edit_extras_work() {
        let dir = tempfile::tempdir().unwrap();
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("engine.rs"),
            "pub struct QuantumRouter {}\npub fn dispatch_quantum_packet() {}\nlet x = 1;\nlet y = 1;\n",
        )
        .unwrap();
        std::fs::write(src_dir.join("config.toml"), "[package\nname = \"bad\"\n").unwrap();
        std::fs::write(src_dir.join("ok.json"), "{\"ok\": true}\n").unwrap();

        let (tx, _rx) = mpsc::channel();
        let cancel = AtomicBool::new(false);
        let mut todos = TodoListManager::new();
        let mut snaps = SnapshotTracker::new();
        let mut rt = mk_runtime(dir.path(), &mut todos, &mut snaps, &tx, &cancel);

        let (ok_ws, ws_out, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "workspace_search",
            &json!({"query": "quantum packet", "max_results": 5}),
        );
        assert!(ok_ws && ws_out.contains("src/engine.rs"));

        let (ok_tree, tree_out, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "read_project_structure",
            &json!({"max_depth": 3}),
        );
        assert!(ok_tree && tree_out.contains("engine.rs"));

        let (ok_sym, sym_out, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "search_symbols",
            &json!({"query": "Quantum"}),
        );
        assert!(
            ok_sym
                && sym_out.contains("QuantumRouter")
                && sym_out.contains("dispatch_quantum_packet")
        );

        let (ok_glob, glob_out, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "find_files",
            &json!({"query": "src/**/*.{rs,toml}"}),
        );
        assert!(
            ok_glob && glob_out.contains("src/engine.rs") && glob_out.contains("src/config.toml")
        );

        let (ok_diag_ok, diag_ok_out, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "get_diagnostics",
            &json!({"path": "src/ok.json", "run_cargo": false}),
        );
        assert!(ok_diag_ok && !diag_ok_out.contains("TOML error"));

        let (ok_diag_bad, diag_bad_out, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "get_diagnostics",
            &json!({"path": "src/config.toml", "run_cargo": false}),
        );
        assert!(ok_diag_bad && diag_bad_out.contains("TOML error"));

        let (ok_mem_c, _, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "memory",
            &json!({"command": "create", "key": "arch", "content": "Uses Rust egui"}),
        );
        assert!(ok_mem_c);
        let (ok_mem_v, mem_v, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "memory",
            &json!({"command": "view", "key": "arch"}),
        );
        assert!(ok_mem_v && mem_v.contains("Uses Rust egui"));
        let (ok_mem_ro, _, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "memory",
            &json!({"command": "delete", "key": "arch"}),
        );
        assert!(!ok_mem_ro);
        let (ok_mem_r, _, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "memory",
            &json!({"command": "replace", "key": "arch", "old_str": "egui", "new_str": "pure Rust"}),
        );
        assert!(ok_mem_r);
        let (ok_mem_v2, mem_v2, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "memory",
            &json!({"command": "view", "key": "arch"}),
        );
        assert!(ok_mem_v2 && mem_v2.contains("pure Rust"));

        let (ok_ra, _, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "edit_file",
            &json!({"path": "src/engine.rs", "target": "= 1;", "replacement": "= 7;", "replace_all": true}),
        );
        assert!(ok_ra);
        let eng_txt = std::fs::read_to_string(src_dir.join("engine.rs")).unwrap();
        assert_eq!(eng_txt.matches("= 7;").count(), 2);

        let (ok_ins, _, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "edit_file",
            &json!({"path": "src/engine.rs", "insert_line": 1, "replacement": "pub const V: u32 = 1;"}),
        );
        assert!(ok_ins);
        assert!(std::fs::read_to_string(src_dir.join("engine.rs"))
            .unwrap()
            .starts_with("pub const V: u32 = 1;"));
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
        assert_eq!(
            format_relative_time(100_000, 100_000 + 90_000_000),
            "Yesterday"
        );
    }

    #[test]
    fn renders_chat_panel_dark_and_light_with_all_widgets() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("demo.rs");
        std::fs::write(&file, "fn main() {}\n").unwrap();
        let router = AppState::in_memory();
        let mut state = ChatState::new(&router);
        state.sessions_dir_override = Some(dir.path().join("sessions"));
        state.history_sessions.clear();
        state.mode = ChatMode::Plan;
        state.set_selection_text(Some("fn main() {}".into()));
        state.context_chips.push(ContextChip::Git);
        state.todo_items.push(TodoItem {
            id: "task_1".into(),
            step: "Verify UI layout".into(),
            status: TodoStatus::InProgress,
            explanation: None,
        });
        state.edited_files.push(FileCheckpointEntry {
            abs_path: file.clone(),
            rel_path: "demo.rs".into(),
            existed_before: true,
            original_content: Some("fn old() {}\n".into()),
            current_content: Some("fn main() {}\n".into()),
            added_lines: 1,
            removed_lines: 1,
        });
        state.edited_files_expanded = true;
        let (tx, _rx) = mpsc::channel();
        state.pending_approval = Some(PendingApproval {
            call_id: "c1".into(),
            tool_name: "run_command".into(),
            summary: "Run cargo test".into(),
            preview: "cargo test".into(),
            caution: None,
            risk: ToolRiskBadge::Medium,
            responder: tx,
        });
        state
            .messages
            .push(mk_msg("user", "Plan the refactor", "Plan"));
        state.messages.push(ChatMessage {
            role: "assistant".into(),
            content: "## Plan\n- Update `demo.rs` with **clean** *italic* ~~old~~ [link](demo.rs).\n| A | B |\n|---|---|\n| 1 | 2 |\n```rust\nfn main() {}\n```\n```bash\ncargo test\n```".into(),
            tools: vec![ToolRunCard {
                name: "read_file".into(),
                args_preview: "{\"path\":\"demo.rs\"}".into(),
                args_full: "{\"path\":\"demo.rs\"}".into(),
                finished: true,
                ok: true,
                summary: "Lines 1 total".into(),
                started_at_ms: 1000,
                elapsed_ms: Some(120),
                file_path: Some("demo.rs".into()),
                added_lines: 0,
                removed_lines: 0,
            }],
            thinking: "Inspecting demo.rs first.".into(),
            thinking_duration_ms: Some(2000),
            parts: vec![
                ChatPart::Thinking {
                    text: "Inspecting demo.rs first.".into(),
                    duration_ms: Some(2000),
                },
                ChatPart::ToolCall(0),
                ChatPart::Markdown("## Plan\n- [x] Done\n- [ ] Next\n1. First step".into()),
            ],
            mode_tag: "Plan".into(),
            handoffs: Vec::new(),
            feedback: None,
        });

        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let dark_pal = ThemePalette::dardcor_default();
        let light_theme = dardcor_extensions::THEMES.iter().find(|t| !t.dark).unwrap();
        let light_pal = ThemePalette::from_theme(light_theme);

        for pal in [dark_pal, light_pal] {
            for prompt in ["", "@", "/"] {
                state.prompt = prompt.to_string();
                let _ = ctx.run(Default::default(), |ctx| {
                    egui::SidePanel::right("chat_test_panel")
                        .exact_width(360.0)
                        .show(ctx, |ui| {
                            let _ = state.render(
                                ui,
                                ChatRenderCtx {
                                    router_state: &router,
                                    router_port: 25128,
                                    workspace_root: dir.path(),
                                    active_file_info: Some((file.clone(), "fn main() {}\n".into())),
                                    logos: None,
                                    palette: &pal,
                                },
                            );
                        });
                });
            }
        }
    }

    #[test]
    fn composer_popup_guard_only_blocks_matching_slash_and_mentions() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src_demo.rs");
        std::fs::write(&src, "fn x() {}").unwrap();
        let cached = vec![src];
        assert!(is_composer_popup_active("/fix", &cached, dir.path()));
        assert!(!is_composer_popup_active(
            "/unknowncmd",
            &cached,
            dir.path()
        ));
        assert!(is_composer_popup_active("@", &cached, dir.path()));
        assert!(is_composer_popup_active("@git", &cached, dir.path()));
        assert!(is_composer_popup_active("@src_demo", &cached, dir.path()));
        assert!(!is_composer_popup_active(
            "user@example.com",
            &cached,
            dir.path()
        ));
        assert!(!is_composer_popup_active(
            "halo @nonexistent_xyz",
            &cached,
            dir.path()
        ));
    }

    #[test]
    fn grouped_models_includes_opencode_free_and_skips_retired_default() {
        let router = AppState::in_memory();
        router
            .store
            .update_settings(json!({ "defaultModel": "opencode/beam-free" }));
        let models = available_models(&router);
        assert!(models.iter().any(|m| m == "opencode/mimo-v2.6-flash-free"));
        assert!(models.iter().any(|m| m == "opencode/big-pickle"));
        assert!(models.iter().any(|m| m == "opencode/tinsel-alpha-free"));
        assert!(!models.iter().any(|m| m == "opencode/beam-free"));

        let chat = ChatState::new(&router);
        assert_ne!(chat.model, "opencode/beam-free");
        assert!(
            models.contains(&chat.model),
            "initial model '{}' should be in active catalog",
            chat.model
        );
    }

    #[test]
    fn parse_sse_line_and_http_error_extract_details() {
        let parsed = parse_sse_line(r#"data: {"error":{"message":"FreeUsageLimitError"}}"#);
        assert_eq!(parsed.error.as_deref(), Some("FreeUsageLimitError"));
        let msg =
            format_http_status_error(429, r#"{"error":{"message":"Free usage limit reached"}}"#);
        assert_eq!(msg, "HTTP 429: Free usage limit reached");
    }

    #[test]
    fn test_inline_context_mentions_and_hash_refs() {
        let dir = tempfile::tempdir().unwrap();
        let src_dir = dir.path().join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("lib.rs"),
            "line1\nline2\nline3\nline4\nline5\nline6\nline7\n",
        )
        .unwrap();

        let editor_ctx = EditorContextSnapshot {
            selection_text: Some("let x = 42;".into()),
            problems_summary: Some("[Error] main.rs:1:1 bad\n[Warning] main.rs:2:1 warn".into()),
            terminal_output: Some("cargo test ok".into()),
            git_summary: Some("Branch: main".into()),
        };

        let expanded = expand_inline_context_mentions(
            "Check @file:src/lib.rs#L1-L5 and #codebase and @problems:errors and #terminalLastCommand",
            dir.path(),
            &editor_ctx,
            "exit code 0",
        );
        assert!(expanded.contains("line1"));
        assert!(expanded.contains("line5"));
        assert!(!expanded.contains("line7"));
        assert!(expanded.contains("src/lib.rs") || expanded.contains("lib.rs"));
        assert!(expanded.contains("[Error] main.rs:1:1 bad"));
        assert!(!expanded.contains("[Warning] main.rs:2:1 warn"));
        assert!(expanded.contains("exit code 0"));
    }

    #[test]
    fn test_slash_commands_init_and_security_review() {
        let dir = tempfile::tempdir().unwrap();
        let prompts = discover_workspace_prompts(dir.path());
        assert!(prompts.iter().any(|p| p.command == "/init"));
        assert!(prompts.iter().any(|p| p.command == "/plan"));
        assert!(prompts.iter().any(|p| p.command == "/chronicle-standup"));
        assert!(prompts.iter().any(|p| p.command == "/chronicle-tips"));

        let router = AppState::in_memory();
        let mut state = ChatState::new(&router);
        state.cached_prompts = prompts;
        let init_out = state.expand_slash_submission("/init");
        assert!(!init_out.is_empty());
        assert_ne!(init_out.trim(), "/init");

        let sec_out = state.expand_slash_submission("/security-review auth module");
        assert!(sec_out.to_ascii_lowercase().contains("security"));
        assert!(sec_out.contains("auth module"));
    }

    #[test]
    fn test_web_fetch_requires_approval_in_default_mode() {
        assert!(tool_requires_approval(
            PermissionMode::Default,
            "web_fetch",
            false
        ));
        assert!(tool_requires_approval(
            PermissionMode::Default,
            "web_search",
            false
        ));
        assert!(tool_requires_approval(
            PermissionMode::AutoApproveEdits,
            "web_fetch",
            false
        ));
        assert!(!tool_requires_approval(
            PermissionMode::FullAuto,
            "web_fetch",
            false
        ));

        let prefixes = vec!["cargo test".to_string(), "git status".to_string()];
        let empty_set = HashSet::new();
        assert!(!tool_call_requires_approval_with_prefixes(
            PermissionMode::Default,
            "run_command",
            &json!({ "command": "cargo test -p dardcor-editor" }),
            false,
            &empty_set,
            &prefixes,
        ));
        assert!(tool_call_requires_approval_with_prefixes(
            PermissionMode::Default,
            "run_command",
            &json!({ "command": "rm -rf /tmp/foo" }),
            false,
            &empty_set,
            &prefixes,
        ));
    }

    #[test]
    fn test_skill_tool_execution_and_ignore_safety() {
        let dir = tempfile::tempdir().unwrap();
        let skill_dir = dir
            .path()
            .join(".dardcor")
            .join("skills")
            .join("demo-skill");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: demo-skill\ndescription: Demo\n---\nAlways run cargo test.\n",
        )
        .unwrap();
        std::fs::write(dir.path().join(".dardcorignore"), "secret.txt\n").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "top secret").unwrap();

        let cancel = Arc::new(AtomicBool::new(false));
        let mut tracker = SnapshotTracker::new();
        let mut todos = TodoListManager::new();
        let (send_tx, _send_rx) = mpsc::channel();
        let mut rt = AgentToolRuntime {
            root: dir.path(),
            todos: &mut todos,
            snapshots: &mut tracker,
            send: &send_tx,
            cancel: &cancel,
            router_port: 0,
            auth_key: None,
            model: "",
            last_added_lines: 0,
            last_removed_lines: 0,
            last_file_path: None,
        };

        let (ok_skill, out_skill, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "skill",
            &json!({ "name": "demo-skill" }),
        );
        assert!(ok_skill);
        assert!(out_skill.contains("Always run cargo test."));

        let (ok_ignored, out_ignored, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Ask,
            "read_file",
            &json!({ "path": "secret.txt" }),
        );
        assert!(!ok_ignored);
        assert!(out_ignored.to_ascii_lowercase().contains("ignored"));

        let (ok_bin, out_bin, _) = execute_workspace_tool(
            &mut rt,
            ChatMode::Agent,
            "write_file",
            &json!({ "path": "bin.dat", "content": "abc\0def" }),
        );
        assert!(!ok_bin);
        assert!(
            out_bin.to_ascii_lowercase().contains("null")
                || out_bin.to_ascii_lowercase().contains("binary")
        );
    }

    #[test]
    fn test_model_capabilities_fork_feedback_diff_preview_and_voice_toggle() {
        let state_app = AppState::in_memory();
        let mut chat = ChatState::new(&state_app);
        let dir = tempfile::tempdir().unwrap();
        chat.sessions_dir_override = Some(dir.path().to_path_buf());

        let caps_gpt = infer_model_capabilities("openai/gpt-4o", None);
        assert!(caps_gpt.vision);
        assert!(caps_gpt.tools);
        assert!(!caps_gpt.reasoning);

        let caps_r1 = infer_model_capabilities("deepseek/deepseek-r1", None);
        assert!(caps_r1.reasoning);
        assert!(caps_r1.tools);

        chat.populate_model_info_from_json(&json!({
            "data": [{
                "id": "custom/model-x",
                "capabilities": { "vision": true, "tools": false, "reasoning": true }
            }]
        }));
        let caps_cached = infer_model_capabilities(
            "custom/model-x",
            chat.model_info_cache.get("custom/model-x"),
        );
        assert!(caps_cached.vision);
        assert!(!caps_cached.tools);
        assert!(caps_cached.reasoning);

        chat.thread_title = "Main Thread".into();
        chat.messages.push(mk_msg("user", "Q1", "Agent"));
        chat.messages.push(mk_msg("assistant", "A1", "Agent"));
        chat.messages.push(mk_msg("user", "Q2", "Agent"));
        chat.messages.push(mk_msg("assistant", "A2", "Agent"));

        chat.messages[1].feedback = Some(MessageFeedback::Up);
        assert_eq!(chat.messages[1].feedback, Some(MessageFeedback::Up));

        let initial_hist = chat.history_sessions.len();
        assert!(chat.fork_chat_from(1));
        assert_eq!(chat.messages.len(), 2);
        assert!(chat.thread_title.starts_with("Fork: "));
        assert_eq!(chat.history_sessions.len(), initial_hist + 1);
        assert_eq!(chat.history_sessions[0].messages.len(), 4);

        let target_file = dir.path().join("sample.rs");
        std::fs::write(&target_file, "fn old() {}\n").unwrap();
        match build_apply_diff_preview(Some(&target_file), "fn new() {}\n") {
            ChatExtraAction::OpenDiff { title, diff_body } => {
                assert!(title.contains("sample.rs"));
                assert!(diff_body.contains("-fn old() {}"));
                assert!(diff_body.contains("+fn new() {}"));
            }
            _ => panic!("expected OpenDiff"),
        }

        chat.toggle_voice_input();
        assert!(!chat.voice_listening);
        let actions = chat.take_extra_actions();
        assert!(actions
            .iter()
            .any(|a| matches!(a, ChatExtraAction::StatusMessage(_))));
    }

    #[test]
    fn test_v1_parity_scroll_diff_todo_carousel_and_skip() {
        assert!(is_scroll_at_bottom(0.0, 200.0, 400.0));
        assert!(is_scroll_at_bottom(590.0, 1000.0, 400.0));
        assert!(!is_scroll_at_bottom(300.0, 1000.0, 400.0));

        let edit_diff = extract_tool_diff_lines(
            "edit_file",
            r#"{"path":"a.rs","old_string":"let a = 1;\nlet b = 2;","new_string":"let a = 10;"}"#,
            "",
        );
        assert!(edit_diff.contains(&('-', "let a = 1;".to_string())));
        assert!(edit_diff.contains(&('-', "let b = 2;".to_string())));
        assert!(edit_diff.contains(&('+', "let a = 10;".to_string())));

        let write_diff = extract_tool_diff_lines(
            "write_file",
            r#"{"path":"b.rs","content":"fn main() {}\n"}"#,
            "",
        );
        assert!(write_diff.contains(&('+', "fn main() {}".to_string())));

        let patch_diff = extract_tool_diff_lines(
            "apply_patch",
            r#"{"patch":"@@ -1,1 +1,1 @@\n-old\n+new"}"#,
            "",
        );
        assert!(patch_diff.contains(&('@', "@@ -1,1 +1,1 @@".to_string())));
        assert!(patch_diff.contains(&('-', "old".to_string())));
        assert!(patch_diff.contains(&('+', "new".to_string())));

        assert_eq!(
            cycle_todo_status(TodoStatus::NotStarted),
            TodoStatus::InProgress
        );
        assert_eq!(
            cycle_todo_status(TodoStatus::InProgress),
            TodoStatus::Completed
        );
        assert_eq!(
            cycle_todo_status(TodoStatus::Completed),
            TodoStatus::NotStarted
        );

        assert_eq!(approval_decline_label(""), "Skip");
        assert_eq!(approval_decline_label("   "), "Skip");
        assert_eq!(approval_decline_label("Use a safer command"), "Reject");

        let (tx, _rx) = mpsc::channel();
        let mut pq = PendingUserQuestion::from_items(
            "q1".to_string(),
            vec![
                UserQuestionItem {
                    question: "Pick targets".to_string(),
                    options: vec!["Web".to_string(), "CLI".to_string()],
                    multi_select: true,
                },
                UserQuestionItem {
                    question: "Confirm?".to_string(),
                    options: vec!["Yes".to_string(), "No".to_string()],
                    multi_select: false,
                },
            ],
            tx,
        );
        assert_eq!(pq.questions.len(), 2);
        assert_eq!(pq.current_idx, 0);
        pq.toggle_option(0, 0);
        pq.toggle_option(0, 1);
        pq.next_question();
        assert_eq!(pq.current_idx, 1);
        pq.toggle_option(1, 0);
        let formatted = pq.format_answers();
        assert!(formatted.contains("Web, CLI"));
        assert!(formatted.contains("Yes"));
    }

    #[test]
    fn test_v1_parity_sse_usage_context_title_error_and_markdown() {
        let usage_delta = parse_sse_line(
            r#"data: {"choices":[],"usage":{"prompt_tokens":120,"completion_tokens":45,"total_tokens":165}}"#,
        );
        let usage = usage_delta.usage.expect("expected usage telemetry");
        assert_eq!(usage.prompt_tokens, 120);
        assert_eq!(usage.completion_tokens, 45);
        assert_eq!(usage.total_tokens, 165);

        let title =
            generate_semantic_title("please help me fix the authentication bug in login.rs!");
        assert!(!title.is_empty());
        assert_ne!(title, title.to_ascii_uppercase());
        assert!(title.contains("Authentication") || title.contains("authentication"));
        assert!(!title.to_ascii_lowercase().starts_with("please"));

        let router = AppState::in_memory();
        let mut chat = ChatState::new(&router);
        let dir = tempfile::tempdir().unwrap();
        let attached = dir.path().join("extra.rs");
        std::fs::write(
            &attached,
            "pub fn hello_world() { println!(\"hi\"); }\n".repeat(10),
        )
        .unwrap();
        let base_tokens = chat.estimated_context_tokens(0);
        chat.attached_files.push(attached);
        chat.attached_images.push(dir.path().join("img.png"));
        chat.context_chips.push(ContextChip::Git);
        chat.messages.push(ChatMessage {
            role: "assistant".to_string(),
            content: "ok".to_string(),
            tools: vec![ToolRunCard {
                name: "read_file".to_string(),
                args_preview: "a.rs".to_string(),
                args_full: r#"{"path":"a.rs","extra":"long payload here for token count"}"#
                    .to_string(),
                finished: true,
                ok: true,
                summary: "ok".to_string(),
                started_at_ms: 0,
                elapsed_ms: Some(1),
                file_path: None,
                added_lines: 0,
                removed_lines: 0,
            }],
            thinking: String::new(),
            thinking_duration_ms: None,
            parts: Vec::new(),
            mode_tag: "Agent".to_string(),
            handoffs: Vec::new(),
            feedback: None,
        });
        let rich_tokens = chat.estimated_context_tokens(0);
        assert!(rich_tokens > base_tokens + 200);

        chat.last_error_banner = None;
        let (tx, rx) = mpsc::channel();
        chat.stream_rx = Some(rx);
        let _ = tx.send(ChatStreamEvent::Error("HTTP 502: Bad Gateway".to_string()));
        let err = chat.poll();
        assert_eq!(err.as_deref(), Some("HTTP 502: Bad Gateway"));
        assert_eq!(
            chat.last_error_banner.as_deref(),
            Some("HTTP 502: Bad Gateway")
        );
        assert!(!chat.messages.last().unwrap().content.contains("[Error:"));

        let spans =
            parse_markdown_inline_spans("This is __bold__ and _italic_ and snake_case_name");
        assert!(spans.contains(&MdSpan::Bold("bold".to_string())));
        assert!(spans.contains(&MdSpan::Italic("italic".to_string())));
        assert!(spans
            .iter()
            .any(|s| matches!(s, MdSpan::Text(t) if t.contains("snake_case_name"))));
    }

    #[test]
    fn test_tool_card_output_formatting_and_history_pin_clear() {
        let tool = ToolRunCard {
            name: "read_file".to_string(),
            args_preview: "src/lib.rs".to_string(),
            args_full: r#"{"path":"src/lib.rs"}"#.to_string(),
            finished: true,
            ok: true,
            summary: "fn main() {}".to_string(),
            started_at_ms: 0,
            elapsed_ms: Some(12),
            file_path: Some("src/lib.rs".to_string()),
            added_lines: 0,
            removed_lines: 0,
        };
        let formatted = format_tool_card_output(&tool);
        assert!(formatted.contains("read_file"));
        assert!(formatted.contains("src/lib.rs"));
        assert!(formatted.contains("fn main() {}"));

        let router = AppState::in_memory();
        let dir = tempfile::tempdir().unwrap();
        let mut chat = ChatState::new(&router);
        chat.set_sessions_dir_override(Some(dir.path().to_path_buf()));
        chat.history_sessions.clear();

        chat.messages.push(ChatMessage {
            role: "user".to_string(),
            content: "first session".to_string(),
            tools: Vec::new(),
            thinking: String::new(),
            thinking_duration_ms: None,
            parts: Vec::new(),
            mode_tag: "Agent".to_string(),
            handoffs: Vec::new(),
            feedback: None,
        });
        chat.thread_title = "First".to_string();
        chat.new_thread();

        chat.messages.push(ChatMessage {
            role: "user".to_string(),
            content: "second session".to_string(),
            tools: Vec::new(),
            thinking: String::new(),
            thinking_duration_ms: None,
            parts: Vec::new(),
            mode_tag: "Agent".to_string(),
            handoffs: Vec::new(),
            feedback: None,
        });
        chat.thread_title = "Second".to_string();
        chat.new_thread();

        assert_eq!(chat.history_sessions.len(), 2);
        assert!(!chat.history_sessions[0].pinned);
        assert!(chat.toggle_pin_history_session(0));
        assert!(chat.history_sessions[0].pinned);

        let loaded = load_sessions_from_dir(dir.path());
        let first_loaded = loaded.iter().find(|s| s.title == "First").unwrap();
        assert!(first_loaded.pinned);

        let cleared_unpinned = chat.clear_history_sessions(true);
        assert_eq!(cleared_unpinned, 1);
        assert_eq!(chat.history_sessions.len(), 1);
        assert_eq!(chat.history_sessions[0].title, "First");

        let cleared_all = chat.clear_history_sessions(false);
        assert_eq!(cleared_all, 1);
        assert!(chat.history_sessions.is_empty());
    }

    #[test]
    fn test_chat_artifacts_extraction_and_active_thread_rename() {
        let router = AppState::in_memory();
        let dir = tempfile::tempdir().unwrap();
        let mut chat = ChatState::new(&router);
        chat.set_sessions_dir_override(Some(dir.path().to_path_buf()));
        chat.history_sessions.clear();

        chat.attached_images.push(dir.path().join("screen.png"));
        chat.messages.push(ChatMessage {
            role: "assistant".to_string(),
            content: "Started dev server at http://localhost:5173/dashboard\nImplemented step 1."
                .to_string(),
            tools: vec![ToolRunCard {
                name: "write_file".to_string(),
                args_preview: "src/app.rs".to_string(),
                args_full: r#"{"path":"src/app.rs"}"#.to_string(),
                finished: true,
                ok: true,
                summary: "ok".to_string(),
                started_at_ms: 0,
                elapsed_ms: Some(10),
                file_path: Some("src/app.rs".to_string()),
                added_lines: 12,
                removed_lines: 0,
            }],
            thinking: String::new(),
            thinking_duration_ms: None,
            parts: Vec::new(),
            mode_tag: "Plan".to_string(),
            handoffs: Vec::new(),
            feedback: None,
        });

        let artifacts = chat.collect_session_artifacts();
        assert!(artifacts
            .iter()
            .any(|a| a.kind == ChatArtifactKind::Screenshot));
        assert!(artifacts
            .iter()
            .any(|a| a.kind == ChatArtifactKind::DevServer
                && a.uri_or_path.contains("localhost:5173")));
        assert!(artifacts.iter().any(|a| a.kind == ChatArtifactKind::Plan));
        assert!(artifacts
            .iter()
            .any(|a| a.kind == ChatArtifactKind::File && a.uri_or_path == "src/app.rs"));

        assert!(!chat.rename_active_thread("   "));
        assert!(chat.rename_active_thread("Auth & Router Sprint"));
        assert_eq!(chat.thread_title, "Auth & Router Sprint");
    }

    #[test]
    fn session_artifacts_use_workspace_relative_paths_for_edited_files() {
        let router = AppState::in_memory();
        let mut chat = ChatState::new(&router);
        chat.edited_files.push(FileCheckpointEntry {
            abs_path: PathBuf::from("C:/workspace/src/lib.rs"),
            rel_path: "src/lib.rs".to_string(),
            existed_before: true,
            original_content: Some("before".to_string()),
            current_content: Some("after".to_string()),
            added_lines: 1,
            removed_lines: 1,
        });

        let artifacts = chat.collect_session_artifacts();
        assert!(artifacts.iter().any(|artifact| {
            artifact.kind == ChatArtifactKind::File && artifact.uri_or_path == "src/lib.rs"
        }));
    }

    #[test]
    fn expands_doc_slash_command() {
        let router = AppState::in_memory();
        let mut chat = ChatState::new(&router);
        assert!(BUILTIN_SLASH_COMMANDS.iter().any(|(cmd, _)| *cmd == "/doc"));
        let expanded = chat.expand_slash_submission("/doc fn helper()");
        assert!(expanded.contains("documentation comments") && expanded.contains("fn helper()"));
    }
}
