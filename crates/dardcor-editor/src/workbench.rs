/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{
    acp_agents::{add_custom_agent_to, default_agents_dir},
    agents_page::{render_agents_page, AgentsPageAction, AgentsPageState},
    chat_panel::{
        AcpFsWork, AcpTerminalWork, ChatEvent, ChatExtraAction, ChatRenderCtx, ChatState,
        EditorContextSnapshot,
    },
    debug_panel::{
        BreakpointEntry, DebugExtraAction, DebugPanelAction, DebugPanelState, DebugParityAction,
        RunTaskRecord,
    },
    document::Document,
    explorer::{
        canonical_clean, scan_outline, ExplorerEvent, ExplorerExtraEvent, ExplorerParityAction,
        ExplorerState, ExplorerView, OpenEditorEntry, OutlineSymbol,
    },
    extensions_panel::{ExtensionsExtraAction, ExtensionsPanelAction, ExtensionsPanelState},
    icons::{
        draw_activity_icon, draw_title_icon, icon_button, paint_file_icon, paint_ui_icon,
        ui_icon_glyph, ActivityIcon, LogoTextures, TitleIcon, UiIcon,
    },
    overlays::{ExtendedCommand, OverlayMode, OverlayParityCommand, OverlayState, PaletteAction},
    scm::{
        append_to_gitignore, draw_indeterminate_progress_bar, paint_loading_spinner,
        parse_git_commits, parse_git_stashes, parse_porcelain_z_bytes, GitCommitItem,
        GitFileChange, GitSnapshot, GitStashItem, ScmAction, ScmExtraAction, ScmParityAction,
        ScmState, ScmViewCtx, GIT_STATUS_LIMIT,
    },
    search::{self, Hit, SearchOptions},
    search_panel::{SearchExtraAction, SearchPanelAction, SearchPanelState},
    terminal::{
        available_profiles, read_system_clipboard, ShellProfile, Terminal, TerminalFindParams,
        TerminalViewportAction,
    },
    theme::{apply_palette, codicon_font, highlight_code_layout, ThemePalette},
};
use dardcor_agent_engine::{CodeReviewEngine, CommitGenEngine, DiagnosticEngine, DiagnosticLevel};
use portable_pty::{CommandBuilder, PtySize};
use eframe::egui::{
    self,
    text::{CCursor, CCursorRange},
    Align2, Color32, Key, Modifiers, Pos2, Rect, ResizeDirection, RichText, Rounding, ScrollArea,
    Sense, Stroke, TextEdit, Vec2, ViewportCommand,
};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    time::Duration,
};

#[derive(PartialEq, Eq, Hash, Clone, Copy)]
enum Panel {
    Files,
    Search,
    Git,
    Debug,
    Extensions,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum BottomTab {
    Problems,
    Output,
    DebugConsole,
    Ports,
    Terminal,
}

#[derive(PartialEq, Eq, Clone)]
enum CenterTab {
    Doc(usize),
    EditorTerminal(usize),
    Diff(String, String),
    Agents,
    Settings,
}

#[derive(Clone, Copy)]
enum TabMenuTarget {
    Doc(usize),
    EditorTerminal(usize),
    Settings,
    Diff,
    Empty,
}

#[derive(Clone, Copy)]
enum TermRenameTarget {
    Bottom(usize, usize),
    Editor(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TabBarMode {
    Multiple,
    Single,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum EditorActionsPos {
    Title,
    TabBar,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SplitDirection {
    Right,
    Left,
    Down,
    Up,
}

enum TabMenuOutcome {
    CloseDoc(usize),
    CloseOthers(usize),
    CloseRight(usize),
    CloseSaved,
    CloseAll,
    TogglePinDoc(PathBuf),
    KeepOpen(usize),
    SplitAndMoveRight(usize),
    CloseEditorTerm(usize),
    RenameEditorTerm(usize),
    RestartEditorTerm(usize),
    MoveEditorTermToPanel(usize),
    SplitEditorTerm,
    CloseSettings,
    CloseDiff,
    NewFile,
    OpenFile,
    NewEditorTerminal,
    NewBottomTerminal,
    SplitWithDir(Option<usize>, SplitDirection),
    ToggleSplitOff,
    NewWindow,
    SetTabBarMode(TabBarMode),
    SetEditorActionsPos(EditorActionsPos),
    OpenInTerminal(PathBuf),
    CopyText(String),
    RevealInExplorer(PathBuf),
    ConfigureTabs,
}

#[derive(Clone, Copy)]
struct EditorSettings {
    font_size: f32,
    tab_size: usize,
    use_tabs: bool,
    word_wrap: bool,
    show_minimap: bool,
    show_line_numbers: bool,
    show_indent_guides: bool,
    render_whitespace: bool,
    auto_save: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_size: 13.0,
            tab_size: 4,
            use_tabs: false,
            word_wrap: false,
            show_minimap: true,
            show_line_numbers: true,
            show_indent_guides: true,
            render_whitespace: false,
            auto_save: false,
        }
    }
}

#[derive(Clone)]
struct PortForwardEntry {
    port: u16,
    label: String,
    protocol: String,
    active: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct KeybindingEntry {
    command: String,
    keys: String,
    default_keys: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum GutterDiffKind {
    Added,
    Modified,
    Deleted,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ConflictBlock {
    start_line: usize,
    mid_line: usize,
    end_line: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ConflictResolution {
    Current,
    Incoming,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DiagSeverity {
    Error,
    Warning,
    #[allow(dead_code)]
    Info,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum OutputChannel {
    DardcorCode,
    Tasks,
    Git,
    LanguageServer,
    AiAgent,
}

impl OutputChannel {
    fn label(self) -> &'static str {
        match self {
            Self::DardcorCode => "Dardcor Code",
            Self::Tasks => "Tasks",
            Self::Git => "Git",
            Self::LanguageServer => "Language Server",
            Self::AiAgent => "Dardcor AI",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsSubTab {
    General,
    Shortcuts,
    Languages,
    Json,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NotificationLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone)]
struct NotificationItem {
    level: NotificationLevel,
    message: String,
    created_at: f64,
    dismissed_toast: bool,
}

type SyntaxCacheEntry = (
    u64,
    String,
    u32,
    bool,
    usize,
    Arc<egui::text::LayoutJob>,
);

fn user_settings_path() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    Some(home.join(".dardcor-code").join("settings.json"))
}

struct PersistedSettings {
    editor: EditorSettings,
    theme_name: Option<String>,
    layout: Option<(bool, bool, bool)>,
    sidebar_width: Option<f32>,
    recents: Vec<PathBuf>,
}

fn load_persisted_settings() -> PersistedSettings {
    let mut ed = EditorSettings::default();
    let mut theme_name = None;
    let mut layout = None;
    let mut sidebar_width = None;
    let mut recents = Vec::new();
    let Some(path) = user_settings_path() else {
        return PersistedSettings {
            editor: ed,
            theme_name,
            layout,
            sidebar_width: None,
            recents,
        };
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        return PersistedSettings {
            editor: ed,
            theme_name,
            layout,
            sidebar_width: None,
            recents,
        };
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return PersistedSettings {
            editor: ed,
            theme_name,
            layout,
            sidebar_width: None,
            recents,
        };
    };
    if let Some(fs_v) = val.get("editor.fontSize").and_then(|v| v.as_f64()) {
        ed.font_size = (fs_v as f32).clamp(10.0, 24.0);
    }
    if let Some(ts_v) = val.get("editor.tabSize").and_then(|v| v.as_u64()) {
        ed.tab_size = match ts_v {
            2 => 2,
            8 => 8,
            _ => 4,
        };
    }
    if let Some(v) = val.get("editor.insertSpaces").and_then(|v| v.as_bool()) {
        ed.use_tabs = !v;
    }
    if let Some(v) = val.get("editor.wordWrap").and_then(|v| v.as_bool()) {
        ed.word_wrap = v;
    }
    if let Some(v) = val.get("editor.minimap.enabled").and_then(|v| v.as_bool()) {
        ed.show_minimap = v;
    }
    if let Some(v) = val.get("editor.lineNumbers").and_then(|v| v.as_bool()) {
        ed.show_line_numbers = v;
    }
    if let Some(v) = val.get("editor.guides.indentation").and_then(|v| v.as_bool()) {
        ed.show_indent_guides = v;
    }
    if let Some(v) = val.get("editor.renderWhitespace").and_then(|v| v.as_bool()) {
        ed.render_whitespace = v;
    }
    if let Some(v) = val.get("files.autoSave").and_then(|v| v.as_bool()) {
        ed.auto_save = v;
    }
    if let Some(t) = val.get("workbench.colorTheme").and_then(|v| v.as_str()) {
        theme_name = Some(t.to_string());
    }
    if let (Some(sb), Some(ch), Some(bp)) = (
        val.get("workbench.sidebarVisible").and_then(|v| v.as_bool()),
        val.get("workbench.chatVisible").and_then(|v| v.as_bool()),
        val.get("workbench.panelVisible").and_then(|v| v.as_bool()),
    ) {
        layout = Some((sb, ch, bp));
    }
    if let Some(w) = val.get("workbench.sidebarWidth").and_then(|v| v.as_f64()) {
        sidebar_width = Some((w as f32).clamp(170.0, 520.0));
    }
    if let Some(arr) = val.get("workbench.recentWorkspaces").and_then(|v| v.as_array()) {
        for item in arr.iter().take(8) {
            if let Some(s) = item.as_str() {
                let p = PathBuf::from(s);
                if p.exists() && !recents.contains(&p) {
                    recents.push(p);
                }
            }
        }
    }
    PersistedSettings {
        editor: ed,
        theme_name,
        layout,
        sidebar_width,
        recents,
    }
}

#[derive(Clone)]
struct WorkspaceDiagnostic {
    file: PathBuf,
    line: usize,
    col: usize,
    severity: DiagSeverity,
    code: Option<String>,
    message: String,
}

struct TaskRunOutcome {
    title: String,
    ok: bool,
    duration_ms: u64,
    output: String,
}

fn git_head_index_sig(
    root: &Path,
) -> (Option<std::time::SystemTime>, Option<std::time::SystemTime>) {
    let git_dir = root.join(".git");
    let head_m = fs::metadata(git_dir.join("HEAD"))
        .and_then(|m| m.modified())
        .ok();
    let idx_m = fs::metadata(git_dir.join("index"))
        .and_then(|m| m.modified())
        .ok();
    (head_m, idx_m)
}

fn render_editor_tab_context_menu(
    ui: &mut egui::Ui,
    target: TabMenuTarget,
    doc_info: Option<(PathBuf, String, bool, bool)>,
    root: &Path,
    has_split: bool,
    out: &mut Option<TabMenuOutcome>,
) {
    match target {
        TabMenuTarget::Doc(idx) => {
            if ui.button("Close   Ctrl+W").clicked() {
                *out = Some(TabMenuOutcome::CloseDoc(idx));
                ui.close_menu();
            }
            if ui.button("Close Others").clicked() {
                *out = Some(TabMenuOutcome::CloseOthers(idx));
                ui.close_menu();
            }
            if ui.button("Close to the Right").clicked() {
                *out = Some(TabMenuOutcome::CloseRight(idx));
                ui.close_menu();
            }
            if ui.button("Close Saved").clicked() {
                *out = Some(TabMenuOutcome::CloseSaved);
                ui.close_menu();
            }
            if ui.button("Close All").clicked() {
                *out = Some(TabMenuOutcome::CloseAll);
                ui.close_menu();
            }
            ui.separator();
            if let Some((ref path, _, _, pinned)) = doc_info {
                if ui
                    .button(if pinned { "Unpin Tab" } else { "Pin Tab / Keep Open" })
                    .clicked()
                {
                    *out = Some(TabMenuOutcome::TogglePinDoc(path.clone()));
                    ui.close_menu();
                }
                if ui.button("Keep Open   Ctrl+K Enter").clicked() {
                    *out = Some(TabMenuOutcome::KeepOpen(idx));
                    ui.close_menu();
                }
                if ui.button("Split & Move Right").clicked() {
                    *out = Some(TabMenuOutcome::SplitAndMoveRight(idx));
                    ui.close_menu();
                }
                ui.separator();
            }
        }
        TabMenuTarget::EditorTerminal(ti) => {
            if ui.button("Rename Terminal").clicked() {
                *out = Some(TabMenuOutcome::RenameEditorTerm(ti));
                ui.close_menu();
            }
            if ui.button("Split Terminal").clicked() {
                *out = Some(TabMenuOutcome::SplitEditorTerm);
                ui.close_menu();
            }
            if ui.button("Move into Bottom Panel").clicked() {
                *out = Some(TabMenuOutcome::MoveEditorTermToPanel(ti));
                ui.close_menu();
            }
            if ui.button("Restart Terminal").clicked() {
                *out = Some(TabMenuOutcome::RestartEditorTerm(ti));
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Close Terminal Tab").clicked() {
                *out = Some(TabMenuOutcome::CloseEditorTerm(ti));
                ui.close_menu();
            }
            if ui.button("Close All Editors").clicked() {
                *out = Some(TabMenuOutcome::CloseAll);
                ui.close_menu();
            }
            ui.separator();
        }
        TabMenuTarget::Settings => {
            if ui.button("Close Settings Tab").clicked() {
                *out = Some(TabMenuOutcome::CloseSettings);
                ui.close_menu();
            }
            ui.separator();
        }
        TabMenuTarget::Diff => {
            if ui.button("Close Diff Tab").clicked() {
                *out = Some(TabMenuOutcome::CloseDiff);
                ui.close_menu();
            }
            ui.separator();
        }
        TabMenuTarget::Empty => {}
    }

    if ui.button("New Text File   Ctrl+N").clicked() {
        *out = Some(TabMenuOutcome::NewFile);
        ui.close_menu();
    }
    if ui.button("Open File...   Ctrl+P").clicked() {
        *out = Some(TabMenuOutcome::OpenFile);
        ui.close_menu();
    }
    if ui.button("New Terminal").clicked() {
        *out = Some(TabMenuOutcome::NewEditorTerminal);
        ui.close_menu();
    }
    if ui.button("New Terminal in Bottom Panel   Ctrl+`").clicked() {
        *out = Some(TabMenuOutcome::NewBottomTerminal);
        ui.close_menu();
    }
    ui.separator();
    let split_doc_arg = match target {
        TabMenuTarget::Doc(idx) => Some(idx),
        _ => None,
    };
    if ui.button("Split Up   Ctrl+K Ctrl+\\").clicked() {
        *out = Some(TabMenuOutcome::SplitWithDir(split_doc_arg, SplitDirection::Up));
        ui.close_menu();
    }
    if ui.button("Split Down").clicked() {
        *out = Some(TabMenuOutcome::SplitWithDir(split_doc_arg, SplitDirection::Down));
        ui.close_menu();
    }
    if ui.button("Split Left").clicked() {
        *out = Some(TabMenuOutcome::SplitWithDir(split_doc_arg, SplitDirection::Left));
        ui.close_menu();
    }
    if ui.button("Split Right   Ctrl+\\").clicked() {
        *out = Some(TabMenuOutcome::SplitWithDir(split_doc_arg, SplitDirection::Right));
        ui.close_menu();
    }
    if has_split && ui.button("Close Split Editor").clicked() {
        *out = Some(TabMenuOutcome::ToggleSplitOff);
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Move into New Window").clicked() {
        *out = Some(TabMenuOutcome::NewWindow);
        ui.close_menu();
    }
    if ui.button("Copy into New Window").clicked() {
        *out = Some(TabMenuOutcome::NewWindow);
        ui.close_menu();
    }
    ui.separator();
    ui.menu_button("Tab Bar", |ui| {
        if ui.button("Multiple Tabs").clicked() {
            *out = Some(TabMenuOutcome::SetTabBarMode(TabBarMode::Multiple));
            ui.close_menu();
        }
        if ui.button("Single Tab").clicked() {
            *out = Some(TabMenuOutcome::SetTabBarMode(TabBarMode::Single));
            ui.close_menu();
        }
        if ui.button("Hide").clicked() {
            *out = Some(TabMenuOutcome::SetTabBarMode(TabBarMode::Hidden));
            ui.close_menu();
        }
    });
    ui.menu_button("Editor Actions Position", |ui| {
        if ui.button("Title").clicked() {
            *out = Some(TabMenuOutcome::SetEditorActionsPos(EditorActionsPos::Title));
            ui.close_menu();
        }
        if ui.button("Tab Bar").clicked() {
            *out = Some(TabMenuOutcome::SetEditorActionsPos(EditorActionsPos::TabBar));
            ui.close_menu();
        }
        if ui.button("Hidden").clicked() {
            *out = Some(TabMenuOutcome::SetEditorActionsPos(EditorActionsPos::Hidden));
            ui.close_menu();
        }
    });
    if let Some((ref path, ref full_str, _, _)) = doc_info {
        ui.separator();
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| root.to_path_buf());
        if ui.button("Open in Integrated Terminal").clicked() {
            *out = Some(TabMenuOutcome::OpenInTerminal(dir));
            ui.close_menu();
        }
        if ui.button("Reveal in File Explorer").clicked() {
            *out = Some(TabMenuOutcome::RevealInExplorer(path.clone()));
            ui.close_menu();
        }
        if ui.button("Copy Path").clicked() {
            *out = Some(TabMenuOutcome::CopyText(full_str.clone()));
            ui.close_menu();
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if ui.button("Copy Relative Path").clicked() {
            *out = Some(TabMenuOutcome::CopyText(rel));
            ui.close_menu();
        }
    }
    ui.separator();
    if ui.button("Configure Tabs").clicked() {
        *out = Some(TabMenuOutcome::ConfigureTabs);
        ui.close_menu();
    }
}

fn background<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Receiver<Result<T, String>> {
    let (send, recv) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = send.send(work());
        ctx.request_repaint();
    });
    recv
}

fn poll<T>(job: &mut Option<Receiver<Result<T, String>>>) -> Option<Result<T, String>> {
    let result = match job.as_ref()?.try_recv() {
        Ok(value) => value,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err("Background task stopped".into()),
    };
    *job = None;
    Some(result)
}

fn poll_agent_probe(job: &mut Option<(String, Receiver<(String, String)>)>) -> Option<(String, String)> {
    let (id, rx) = job.as_ref()?;
    let id = id.clone();
    let result = match rx.try_recv() {
        Ok(value) => value,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => {
            *job = None;
            return Some((id, "Gagal: probe terputus tanpa hasil".to_string()));
        }
    };
    *job = None;
    Some(result)
}

/// Single shell word, quoted only when it contains characters that a shell
/// would interpret (custom agent ids are user data, never trusted as shell).
fn shell_quote_token(raw: &str) -> String {
    let safe = !raw.is_empty()
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':'));
    if safe {
        return raw.to_string();
    }
    format!("'{}'", raw.replace('\'', "'\\''"))
}

/// Dedicated login command for a registry agent, if one is known.
fn known_login_command(id: &str) -> Option<&'static str> {
    match id {
        "opencode" => Some("opencode auth login"),
        "antigravity" => Some("agy login"),
        "codex" => Some("codex login"),
        "claude-code" => Some("claude auth login"),
        "gemini-cli" => Some("gemini auth login"),
        _ => None,
    }
}

/// Login command shown/run in the integrated terminal for a detected agent.
fn login_command_for(id: &str) -> String {
    known_login_command(id)
        .map(str::to_string)
        .unwrap_or_else(|| format!("{} login", shell_quote_token(id)))
}

struct TerminalGroup {
    panes: Vec<(String, Terminal)>,
    active_pane: usize,
}

fn open_external_url(url: &str) -> io::Result<()> {
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("cmd");
        cmd.args(["/C", "start", "", url]);
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        cmd.spawn()?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(url).spawn()?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(url).spawn()?;
        Ok(())
    }
}

pub(crate) struct Workbench {
    root: PathBuf,
    docs: Vec<Document>,
    active_tab: Option<CenterTab>,
    split_doc: Option<usize>,
    split_direction: SplitDirection,
    tab_bar_mode: TabBarMode,
    editor_actions_pos: EditorActionsPos,
    auto_save_pending_at: Option<f64>,
    closed_files_history: Vec<PathBuf>,
    sticky_scroll_enabled: bool,
    inline_chat_open: bool,
    inline_chat_input: String,
    inline_chat_focus_req: bool,
    active_encoding: String,
    language_override: Option<String>,
    agents_tab_open: bool,
    settings_tab_open: bool,
    settings_subtab: SettingsSubTab,
    settings_search: String,
    settings_json_buf: String,
    editor_settings: EditorSettings,
    diff_tab: Option<(String, String)>,
    diagnostics: Vec<WorkspaceDiagnostic>,
    diagnostics_job: Option<Receiver<Result<Vec<WorkspaceDiagnostic>, String>>>,
    nav_history: Vec<PathBuf>,
    nav_index: usize,
    mru_files: Vec<PathBuf>,
    recent_workspaces: Vec<PathBuf>,
    panel: Panel,
    sidebar: bool,
    sidebar_width: f32,
    chat_visible: bool,
    show_bottom: bool,
    bottom_maximized: bool,
    bottom_tab: BottomTab,
    status: String,
    notifications: Vec<NotificationItem>,
    unread_notifications: usize,
    notifications_open: bool,
    about_dialog_open: bool,
    branch_switcher_open: bool,
    git_branches: Vec<String>,
    new_branch_name: String,
    search_panel_state: SearchPanelState,
    hits: Vec<Hit>,
    searched: bool,
    search_job: Option<Receiver<Result<Vec<Hit>, String>>>,
    cancel: Arc<AtomicBool>,
    selection: Option<(usize, usize)>,
    last_selection_range: Option<(usize, usize)>,
    cursor: usize,
    editor_has_focus: bool,
    editor_prev_text_cache: Option<(PathBuf, u64, String)>,
    editor_layout_cache: HashMap<PathBuf, SyntaxCacheEntry>,
    comparison: Option<(String, String)>,
    extensions: Vec<dardcor_extensions::wasm::WasmExtension>,
    extensions_panel_state: ExtensionsPanelState,
    debug_panel_state: DebugPanelState,
    breakpoints: Vec<BreakpointEntry>,
    breakpoints_enabled: bool,
    run_history: Vec<RunTaskRecord>,
    task_job: Option<Receiver<Result<TaskRunOutcome, String>>>,
    task_cancel: Arc<AtomicBool>,
    diff_side_by_side: bool,
    diff_hunk_cursor: usize,
    diff_scroll_to_hunk: bool,
    find_open: bool,
    find: String,
    replace: String,
    find_offset: usize,
    find_case_sensitive: bool,
    find_whole_word: bool,
    find_use_regex: bool,
    find_preserve_case: bool,
    find_in_selection: bool,
    find_selection_range: Option<(usize, usize)>,
    find_focus_req: bool,
    rename_symbol_open: bool,
    rename_symbol_old: String,
    rename_symbol_new: String,
    rename_symbol_focus_req: bool,
    problems_filter: String,
    problems_show_errors: bool,
    problems_show_warnings: bool,
    debug_console_log: Vec<String>,
    debug_eval_input: String,
    forwarded_ports: Vec<PortForwardEntry>,
    port_add_input: String,
    port_label_input: String,
    keybindings: Vec<KeybindingEntry>,
    rebind_target: Option<String>,
    git_head_text_cache: HashMap<PathBuf, String>,
    git_head_diff_cache: HashMap<PathBuf, (u64, HashMap<usize, GutterDiffKind>)>,
    git_head_pending: HashSet<PathBuf>,
    git_head_job: Option<Receiver<Result<(PathBuf, String), String>>>,
    git_branch: String,
    git_ahead: usize,
    git_behind: usize,
    git_has_upstream: bool,
    git_merge_changes: Vec<GitFileChange>,
    git_staged: Vec<GitFileChange>,
    git_unstaged: Vec<GitFileChange>,
    git_total_changes: usize,
    git_did_hit_limit: bool,
    git_commits: Vec<GitCommitItem>,
    git_commit_limit: usize,
    git_stashes: Vec<GitStashItem>,
    git_status_map: HashMap<PathBuf, String>,
    git_job: Option<Receiver<Result<GitSnapshot, String>>>,
    git_action_job: Option<Receiver<Result<String, String>>>,
    git_diff_job: Option<Receiver<Result<(String, String), String>>>,
    git_ai_msg_job: Option<Receiver<Result<String, String>>>,
    git_busy_label: String,
    git_clear_msg_on_ok: bool,
    scm: ScmState,
    output_log: String,
    output_channel: OutputChannel,
    output_channels: HashMap<OutputChannel, String>,
    timeline: Vec<String>,
    timeline_loaded_path: Option<PathBuf>,
    timeline_job: Option<Receiver<Result<Vec<String>, String>>>,
    pending_ctrl_k: bool,
    pending_ctrl_k_at: f64,
    outline: Vec<OutlineSymbol>,
    language_server: Option<crate::language_server::LanguageServer>,
    language_info: String,
    terminals: Vec<TerminalGroup>,
    editor_terminals: Vec<(String, Terminal)>,
    pinned_docs: HashSet<PathBuf>,
    active_terminal: usize,
    terminal_seq: usize,
    term_canvas_focused: bool,
    editor_term_focused: bool,
    editor_term_find_open: bool,
    term_find_open: bool,
    term_find_query: String,
    term_find_case: bool,
    term_find_match_idx: usize,
    term_find_focus: bool,
    term_sidebar_width: f32,
    term_rename_target: Option<TermRenameTarget>,
    term_rename_buf: String,
    menu_bar_visible: bool,
    activity_bar_visible: bool,
    activity_bar_compact: bool,
    hidden_activity_panels: HashSet<Panel>,
    status_bar_visible: bool,
    last_edit_location: Option<(PathBuf, usize)>,
    license_dialog_open: bool,
    problem_cursor: usize,
    explorer: ExplorerState,
    chat: ChatState,
    agents_page_state: AgentsPageState,
    acp_terminals: HashMap<String, AcpTerminalProc>,
    acp_probe_job: Option<(String, Receiver<(String, String)>)>,
    overlays: OverlayState,
    palette: ThemePalette,
    logos: Option<LogoTextures>,
    theme_applied: bool,
    last_git_poll: f64,
    last_git_sig_check: f64,
    git_sig: (Option<std::time::SystemTime>, Option<std::time::SystemTime>),
    window_was_focused: bool,
    last_frame_time: f64,
}

#[allow(dead_code)]
struct AcpTerminalProc {
    master: Box<dyn portable_pty::MasterPty + Send>,
    writer: Box<dyn std::io::Write + Send>,
    child: Box<dyn portable_pty::Child + Send + Sync>,
    output: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    total_written: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    output_limit: usize,
    exited: Option<(u64, bool)>,
}

impl Workbench {
    pub fn open_with_state(path: &Path) -> io::Result<Self> {
        let path = canonical_clean(path)?;
        let (root, docs) = if path.is_dir() {
            (path, Vec::new())
        } else {
            (
                path.parent()
                    .ok_or_else(|| io::Error::other("Missing workspace directory"))?
                    .into(),
                vec![Document::open(&path)?],
            )
        };
        let explorer = ExplorerState::new(&root);
        let active_tab = if docs.is_empty() {
            None
        } else {
            Some(CenterTab::Doc(0))
        };
        let outline = docs
            .first()
            .map(|d| {
                let id = dardcor_extensions::language(&d.path).map_or("", |l| l.id);
                scan_outline(&d.text, id)
            })
            .unwrap_or_default();
        let nav_history: Vec<PathBuf> = docs.iter().map(|d| d.path.clone()).collect();
        let mru_files = nav_history.clone();
        let chat = ChatState::new();
        let PersistedSettings {
            editor: editor_settings,
            theme_name: saved_theme,
            layout: saved_layout,
            sidebar_width: saved_sidebar_width,
            recents: mut recent_workspaces,
        } = if cfg!(test) {
            PersistedSettings {
                editor: EditorSettings::default(),
                theme_name: None,
                layout: None,
                sidebar_width: None,
                recents: Vec::new(),
            }
        } else {
            load_persisted_settings()
        };
        if !recent_workspaces.contains(&root) {
            recent_workspaces.insert(0, root.clone());
            recent_workspaces.truncate(8);
        }
        let palette = saved_theme
            .as_deref()
            .map(dardcor_extensions::migrate_theme_id)
            .and_then(|name| dardcor_extensions::THEMES.iter().find(|t| t.name == name))
            .map(ThemePalette::from_theme)
            .unwrap_or_else(ThemePalette::dardcor_default);
        let (sidebar, chat_visible, show_bottom) = saved_layout.unwrap_or((true, true, false));
        let sidebar_width = saved_sidebar_width.unwrap_or(250.0).clamp(170.0, 520.0);
        let initial_git_sig = git_head_index_sig(&root);
        let mut wb = Self {
            root,
            docs,
            active_tab,
            split_doc: None,
            split_direction: SplitDirection::Right,
            tab_bar_mode: TabBarMode::Multiple,
            editor_actions_pos: EditorActionsPos::Title,
            auto_save_pending_at: None,
            closed_files_history: Vec::new(),
            sticky_scroll_enabled: true,
            inline_chat_open: false,
            inline_chat_input: String::new(),
            inline_chat_focus_req: false,
            active_encoding: "UTF-8".into(),
            language_override: None,
            agents_tab_open: true,
            settings_tab_open: false,
            settings_subtab: SettingsSubTab::General,
            settings_search: String::new(),
            settings_json_buf: String::new(),
            editor_settings,
            diff_tab: None,
            diagnostics: Vec::new(),
            diagnostics_job: None,
            nav_history,
            nav_index: 0,
            mru_files,
            recent_workspaces,
            panel: Panel::Files,
            sidebar,
            sidebar_width,
            chat_visible,
            show_bottom,
            bottom_maximized: false,
            bottom_tab: BottomTab::Terminal,
            status: String::new(),
            notifications: Vec::new(),
            unread_notifications: 0,
            notifications_open: false,
            about_dialog_open: false,
            branch_switcher_open: false,
            git_branches: Vec::new(),
            new_branch_name: String::new(),
            search_panel_state: SearchPanelState::new(),
            hits: Vec::new(),
            searched: false,
            search_job: None,
            cancel: Default::default(),
            selection: None,
            last_selection_range: None,
            cursor: 0,
            editor_has_focus: false,
            editor_prev_text_cache: None,
            editor_layout_cache: HashMap::new(),
            comparison: None,
            extensions: Vec::new(),
            extensions_panel_state: ExtensionsPanelState::new(),
            debug_panel_state: DebugPanelState::new(),
            breakpoints: Vec::new(),
            breakpoints_enabled: true,
            run_history: Vec::new(),
            task_job: None,
            task_cancel: Arc::new(AtomicBool::new(false)),
            diff_side_by_side: false,
            diff_hunk_cursor: 0,
            diff_scroll_to_hunk: false,
            find_open: false,
            find: String::new(),
            replace: String::new(),
            find_offset: 0,
            find_case_sensitive: false,
            find_whole_word: false,
            find_use_regex: false,
            find_preserve_case: false,
            find_in_selection: false,
            find_selection_range: None,
            find_focus_req: false,
            rename_symbol_open: false,
            rename_symbol_old: String::new(),
            rename_symbol_new: String::new(),
            rename_symbol_focus_req: false,
            problems_filter: String::new(),
            problems_show_errors: true,
            problems_show_warnings: true,
            debug_console_log: vec![
                "Dardcor Code v1.0.1 Debug Console ready. Type 'help' for commands.".into(),
            ],
            debug_eval_input: String::new(),
            forwarded_ports: Vec::new(),
            port_add_input: String::new(),
            port_label_input: String::new(),
            keybindings: load_user_keybindings(),
            rebind_target: None,
            git_head_text_cache: HashMap::new(),
            git_head_diff_cache: HashMap::new(),
            git_head_pending: HashSet::new(),
            git_head_job: None,
            git_branch: "main".into(),
            git_ahead: 0,
            git_behind: 0,
            git_has_upstream: false,
            git_merge_changes: Vec::new(),
            git_staged: Vec::new(),
            git_unstaged: Vec::new(),
            git_total_changes: 0,
            git_did_hit_limit: false,
            git_commits: Vec::new(),
            git_commit_limit: 40,
            git_stashes: Vec::new(),
            git_status_map: HashMap::new(),
            git_job: None,
            git_action_job: None,
            git_diff_job: None,
            git_ai_msg_job: None,
            git_busy_label: String::new(),
            git_clear_msg_on_ok: false,
            scm: ScmState::new(),
            output_log: String::new(),
            output_channel: OutputChannel::DardcorCode,
            output_channels: HashMap::new(),
            timeline: Vec::new(),
            timeline_loaded_path: None,
            timeline_job: None,
            pending_ctrl_k: false,
            pending_ctrl_k_at: 0.0,
            outline,
            language_server: None,
            language_info: String::new(),
            terminals: Vec::new(),
            editor_terminals: Vec::new(),
            pinned_docs: HashSet::new(),
            active_terminal: 0,
            terminal_seq: 1,
            term_canvas_focused: false,
            editor_term_focused: false,
            editor_term_find_open: false,
            term_find_open: false,
            term_find_query: String::new(),
            term_find_case: false,
            term_find_match_idx: 0,
            term_find_focus: false,
            term_sidebar_width: 120.0,
            term_rename_target: None,
            term_rename_buf: String::new(),
            menu_bar_visible: true,
            activity_bar_visible: true,
            activity_bar_compact: false,
            hidden_activity_panels: HashSet::new(),
            status_bar_visible: true,
            last_edit_location: None,
            license_dialog_open: false,
            problem_cursor: 0,
            explorer,
            chat,
            agents_page_state: AgentsPageState::new(),
            acp_terminals: HashMap::new(),
            acp_probe_job: None,
            overlays: OverlayState::new(),
            palette,
            logos: None,
            theme_applied: false,
            last_git_poll: -10.0,
            last_git_sig_check: -10.0,
            git_sig: initial_git_sig,
            window_was_focused: true,
            last_frame_time: 0.0,
        };
        wb.settings_json_buf = wb.serialize_settings_json();
        Ok(wb)
    }

    fn serialize_settings_json(&self) -> String {
        let recents: Vec<String> = self
            .recent_workspaces
            .iter()
            .take(8)
            .map(|p| p.display().to_string())
            .collect();
        let val = serde_json::json!({
            "editor.fontSize": self.editor_settings.font_size,
            "editor.tabSize": self.editor_settings.tab_size,
            "editor.wordWrap": self.editor_settings.word_wrap,
            "editor.minimap.enabled": self.editor_settings.show_minimap,
            "editor.lineNumbers": self.editor_settings.show_line_numbers,
            "editor.guides.indentation": self.editor_settings.show_indent_guides,
            "editor.renderWhitespace": self.editor_settings.render_whitespace,
            "files.autoSave": self.editor_settings.auto_save,
            "workbench.colorTheme": self.palette.name,
            "workbench.sidebarVisible": self.sidebar,
            "workbench.sidebarWidth": self.sidebar_width,
            "workbench.chatVisible": self.chat_visible,
            "workbench.panelVisible": self.show_bottom,
            "workbench.recentWorkspaces": recents,
        });
        serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".into())
    }

    fn persist_settings(&mut self) {
        self.settings_json_buf = self.serialize_settings_json();
        if cfg!(test) {
            return;
        }
        if let Some(path) = user_settings_path() {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(path, &self.settings_json_buf);
        }
    }

    fn push_notification(&mut self, level: NotificationLevel, message: impl Into<String>) {
        let msg = message.into();
        if !msg.contains("http://") && !msg.contains("https://") && msg.chars().count() <= 68 {
            self.status = msg.clone();
        }
        self.append_channel_output(OutputChannel::DardcorCode, &msg);
        self.notifications.push(NotificationItem {
            level,
            message: msg,
            created_at: self.last_frame_time,
            dismissed_toast: false,
        });
        if self.notifications.len() > 60 {
            self.notifications.remove(0);
        }
        self.unread_notifications = self.unread_notifications.saturating_add(1);
    }

    fn append_channel_output(&mut self, ch: OutputChannel, line: &str) {
        let entry = self.output_channels.entry(ch).or_default();
        if !entry.is_empty() && !entry.ends_with('\n') {
            entry.push('\n');
        }
        entry.push_str(line);
        if entry.len() > 160_000 {
            let cut = entry.len() - 120_000;
            if let Some(pos) = entry[cut..].find('\n') {
                entry.drain(..cut + pos + 1);
            }
        }
        if ch == self.output_channel {
            self.output_log = entry.clone();
        }
    }

    fn set_channel_output(&mut self, ch: OutputChannel, content: String) {
        self.output_channel = ch;
        self.output_log = content.clone();
        self.output_channels.insert(ch, content);
    }

    #[cfg(test)]
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::open_with_state(path)
    }

    pub fn init_context(&mut self, ctx: &egui::Context) {
        crate::theme::configure_fonts(ctx);
        apply_palette(ctx, &self.palette);
        self.logos = LogoTextures::load(ctx);
        self.theme_applied = true;
    }

    fn active_doc_index(&self) -> Option<usize> {
        match self.active_tab {
            Some(CenterTab::Doc(idx)) if idx < self.docs.len() => Some(idx),
            _ => None,
        }
    }

    fn activate_doc(&mut self, index: usize) {
        self.active_tab = Some(CenterTab::Doc(index));
        self.term_canvas_focused = false;
        self.editor_term_focused = false;
        self.cursor = 0;
        self.language_info.clear();
        self.comparison = None;
        self.find_offset = 0;
        self.selection = None;
        self.timeline.clear();
        self.timeline_loaded_path = None;
        self.timeline_job = None;
        if let Some(doc) = self.docs.get(index) {
            let id = dardcor_extensions::language(&doc.path).map_or("", |l| l.id);
            self.outline = scan_outline(&doc.text, id);
            self.explorer.selected = Some(doc.path.clone());
            let p = doc.path.clone();
            self.mru_files.retain(|x| x != &p);
            self.mru_files.insert(0, p);
            self.mru_files.truncate(64);
        }
    }

    fn open_file(&mut self, path: &Path) -> io::Result<()> {
        let path = canonical_clean(path)?;
        if let Some(i) = self.docs.iter().position(|d| d.path == path) {
            self.activate_doc(i);
        } else {
            self.docs.push(Document::open(&path)?);
            let idx = self.docs.len() - 1;
            self.activate_doc(idx);
        }
        if self.nav_history.get(self.nav_index) != Some(&path) {
            self.nav_history.truncate(self.nav_index + 1);
            self.nav_history.push(path);
            self.nav_index = self.nav_history.len() - 1;
        }
        self.timeline_job = None;
        Ok(())
    }

    fn dialog(&self) -> FileDialog {
        FileDialog::new().set_directory(&self.root)
    }

    fn pick_file(&mut self) {
        if let Some(path) = self.dialog().pick_file() {
            if let Err(e) = self.open_file(&path) {
                self.status = e.to_string();
            }
        }
    }

    fn new_file(&mut self) {
        if let Some(path) = self.dialog().set_title("New file").save_file() {
            if path.exists() {
                self.status = "This file already exists. Open it to edit it.".into();
                return;
            }
            match Document::new(&path) {
                Ok(doc) => {
                    if let Some(i) = self.docs.iter().position(|d| d.path == doc.path) {
                        self.activate_doc(i);
                    } else {
                        self.docs.push(doc);
                        self.activate_doc(self.docs.len() - 1);
                    }
                    self.explorer.refresh_all(&self.root);
                }
                Err(e) => self.status = e.to_string(),
            }
        }
    }

    fn save(&mut self) {
        if let Some(idx) = self.active_doc_index() {
            match self.docs[idx].save() {
                Ok(()) => {
                    self.status = format!("Saved {}", self.docs[idx].path.display());
                    self.last_git_poll = -100.0;
                    self.explorer.refresh_all(&self.root);
                }
                Err(e) => self.status = e.to_string(),
            }
        }
    }

    fn save_copy(&mut self) {
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        if let Some(path) = self.dialog().set_title("Save a copy").save_file() {
            match self.docs[idx].save_copy(&path) {
                Ok(()) => {
                    self.explorer.refresh_all(&self.root);
                    self.status = format!("Saved copy to {}", path.display());
                }
                Err(e) => self.status = e.to_string(),
            }
        }
    }

    fn can_close_doc(&mut self, i: usize) -> bool {
        let doc = &mut self.docs[i];
        if !doc.dirty {
            return true;
        }
        match MessageDialog::new()
            .set_title("Unsaved changes")
            .set_description(format!("Save changes to {}?", doc.path.display()))
            .set_buttons(MessageButtons::YesNoCancel)
            .show()
        {
            MessageDialogResult::Yes => match doc.save() {
                Ok(()) => true,
                Err(e) => {
                    self.status = e.to_string();
                    false
                }
            },
            MessageDialogResult::No => true,
            _ => false,
        }
    }

    fn close_doc(&mut self, idx: usize) {
        if idx < self.docs.len() && self.can_close_doc(idx) {
            let removed = self.docs.remove(idx);
            self.closed_files_history.push(removed.path.clone());
            if self.closed_files_history.len() > 20 {
                self.closed_files_history.remove(0);
            }
            self.editor_layout_cache.remove(&removed.path);
            if let Some(sp) = self.split_doc {
                if sp == idx {
                    self.split_doc = None;
                } else if sp > idx {
                    self.split_doc = Some(sp - 1);
                }
            }
            if self.docs.is_empty() {
                self.active_tab = None;
                self.outline.clear();
                self.timeline.clear();
            } else {
                self.activate_doc(idx.min(self.docs.len() - 1));
            }
        }
    }

    fn save_all(&mut self) {
        let mut saved = 0usize;
        for doc in &mut self.docs {
            if doc.dirty && doc.save().is_ok() {
                saved += 1;
            }
        }
        if saved > 0 {
            self.last_git_poll = -100.0;
            self.explorer.refresh_all(&self.root);
            self.push_notification(
                NotificationLevel::Success,
                format!("Saved {saved} modified files"),
            );
        }
    }

    fn revert_active_doc(&mut self) {
        if let Some(idx) = self.active_doc_index() {
            match self.docs[idx].reload_from_disk() {
                Ok(()) => {
                    let id =
                        dardcor_extensions::language(&self.docs[idx].path).map_or("", |l| l.id);
                    self.outline = scan_outline(&self.docs[idx].text, id);
                    self.push_notification(NotificationLevel::Info, "Reverted file from disk");
                }
                Err(e) => self.push_notification(NotificationLevel::Error, e.to_string()),
            }
        }
    }

    fn open_branch_switcher(&mut self) {
        let out = git_output(self.root.clone(), &["branch", "--format=%(refname:short)"])
            .unwrap_or_default();
        self.git_branches = out
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        self.new_branch_name.clear();
        self.branch_switcher_open = true;
    }

    fn change_workspace(&mut self, path: &Path) {
        match Self::open_with_state(path) {
            Ok(mut next) if (0..self.docs.len()).all(|i| self.can_close_doc(i)) => {
                self.cancel.store(true, Ordering::Relaxed);
                next.logos = self.logos.take();
                next.palette = self.palette;
                *self = next;
            }
            Ok(_) => (),
            Err(e) => self.status = e.to_string(),
        }
    }

    fn open_agents_tab(&mut self) {
        self.agents_tab_open = true;
        self.active_tab = Some(CenterTab::Agents);
        self.term_canvas_focused = false;
        self.editor_term_focused = false;
    }

    fn handle_acp_fs_work(&mut self, work: AcpFsWork) {
        let result = self.acp_fs_result(&work);
        self.chat.respond_acp_fs(&work, result);
    }

    fn acp_fs_result(&mut self, work: &AcpFsWork) -> Result<serde_json::Value, String> {
        let root = canonical_clean(&self.root).unwrap_or_else(|_| self.root.clone());
        let target = if work.path.is_absolute() {
            work.path.clone()
        } else {
            self.root.join(&work.path)
        };
        let normalized = normalize_lexically(&target);
        if !normalized.starts_with(&root) {
            return Err(format!("path di luar workspace: {}", work.path.display()));
        }
        match work.method.as_str() {
            "fs/read_text_file" => {
                if let Some(pos) = self.docs.iter().position(|d| same_path(&d.path, &normalized)) {
                    let text = slice_lines(&self.docs[pos].text, work.line, work.limit);
                    return Ok(serde_json::json!({ "content": text }));
                }
                let mut params = serde_json::json!({ "path": normalized.to_string_lossy() });
                if let Some(l) = work.line {
                    params["line"] = serde_json::json!(l);
                }
                if let Some(l) = work.limit {
                    params["limit"] = serde_json::json!(l);
                }
                crate::acp_client::handle_fs_disk_request(
                    &self.root,
                    "fs/read_text_file",
                    &params,
                )
            }
            "fs/write_text_file" => {
                let content = work.content.clone().unwrap_or_default();
                if let Some(pos) = self.docs.iter().position(|d| same_path(&d.path, &normalized)) {
                    let before = self.docs[pos].text.clone();
                    self.docs[pos].set_text_with_undo(content.clone());
                    let rel = normalized
                        .strip_prefix(&root)
                        .map(|p| p.to_string_lossy().replace('\\', "/"))
                        .unwrap_or_else(|_| normalized.to_string_lossy().into_owned());
                    self.chat.record_acp_write_checkpoint(
                        normalized.clone(),
                        rel,
                        Some(before),
                        content,
                    );
                    return Ok(serde_json::json!({}));
                }
                let before = std::fs::read_to_string(&normalized).ok();
                let params = serde_json::json!({
                    "path": normalized.to_string_lossy(),
                    "content": content,
                });
                let written = crate::acp_client::handle_fs_disk_request(
                    &self.root,
                    "fs/write_text_file",
                    &params,
                )?;
                let rel = normalized
                    .strip_prefix(&root)
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| normalized.to_string_lossy().into_owned());
                self.chat.record_acp_write_checkpoint(
                    normalized.clone(),
                    rel,
                    before,
                    work.content.clone().unwrap_or_default(),
                );
                self.chat.pending_workspace_refresh = true;
                Ok(written)
            }
            other => Err(format!("unsupported fs method {other}")),
        }
    }

    fn handle_acp_terminal_work(&mut self, work: AcpTerminalWork) {
        let result = self.acp_terminal_result(&work);
        self.chat.respond_acp_terminal(&work, result);
    }

    fn acp_terminal_result(
        &mut self,
        work: &AcpTerminalWork,
    ) -> Result<serde_json::Value, String> {
        match work.method.as_str() {
            "terminal/create" => self.acp_terminal_create(work),
            "terminal/output" => {
                let id = work
                    .params
                    .get("terminalId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let Some(proc) = self.acp_terminals.get_mut(&id) else {
                    return Err(format!("terminal tidak ditemukan: {id}"));
                };
                refresh_acp_terminal_exit(proc);
                let bytes = proc.output.lock().unwrap().clone();
                let total = proc.total_written.load(std::sync::atomic::Ordering::Relaxed);
                let mut result = serde_json::json!({
                    "output": String::from_utf8_lossy(&bytes).to_string(),
                    "truncated": total > proc.output_limit,
                });
                if let Some((code, success)) = proc.exited {
                    result["exitStatus"] = serde_json::json!({
                        "exitCode": code,
                        "signal": serde_json::Value::Null,
                        "success": success,
                    });
                }
                Ok(result)
            }
            "terminal/wait_for_exit" => {
                let id = work
                    .params
                    .get("terminalId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let deadline = std::time::Instant::now() + Duration::from_secs(10);
                loop {
                    let Some(proc) = self.acp_terminals.get_mut(&id) else {
                        return Err(format!("terminal tidak ditemukan: {id}"));
                    };
                    refresh_acp_terminal_exit(proc);
                    if let Some((code, success)) = proc.exited {
                        return Ok(serde_json::json!({
                            "exitCode": code,
                            "signal": serde_json::Value::Null,
                            "success": success,
                        }));
                    }
                    if std::time::Instant::now() >= deadline {
                        return Err("timeout menunggu exit terminal".to_string());
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            "terminal/kill" => {
                let id = work
                    .params
                    .get("terminalId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if let Some(proc) = self.acp_terminals.get_mut(&id) {
                    let _ = proc.child.kill();
                }
                Ok(serde_json::json!({}))
            }
            "terminal/release" => {
                let id = work
                    .params
                    .get("terminalId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if let Some(mut proc) = self.acp_terminals.remove(&id) {
                    let _ = proc.child.kill();
                }
                Ok(serde_json::json!({}))
            }
            other => Err(format!("unsupported terminal method {other}")),
        }
    }

    fn acp_terminal_create(
        &mut self,
        work: &AcpTerminalWork,
    ) -> Result<serde_json::Value, String> {
        let params = &work.params;
        let command = params
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if command.is_empty() {
            return Err("terminal/create: command kosong".to_string());
        }
        let args: Vec<String> = params
            .get("args")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let root = canonical_clean(&self.root).unwrap_or_else(|_| self.root.clone());
        let cwd = match params.get("cwd").and_then(|v| v.as_str()) {
            Some(c) if !c.trim().is_empty() => {
                let joined = if Path::new(c).is_absolute() {
                    PathBuf::from(c)
                } else {
                    self.root.join(c)
                };
                let normalized = normalize_lexically(&joined);
                if !normalized.starts_with(&root) {
                    return Err("terminal cwd di luar workspace".to_string());
                }
                normalized
            }
            _ => root.clone(),
        };
        let limit = params
            .get("outputByteLimit")
            .and_then(|v| v.as_u64())
            .unwrap_or(102_400)
            .clamp(1024, 10 * 1024 * 1024) as usize;
        let pair = portable_pty::native_pty_system()
            .openpty(PtySize {
                rows: 30,
                cols: 120,
                ..Default::default()
            })
            .map_err(|e| e.to_string())?;
        let mut builder = CommandBuilder::new(&command);
        builder.args(&args);
        builder.cwd(&cwd);
        for key in ["PATH", "HOME", "LANG"] {
            if let Ok(v) = std::env::var(key) {
                builder.env(key, v);
            }
        }
        builder.env("TERM", "xterm-256color");
        if let Some(env_obj) = params.get("env").and_then(|v| v.as_object()) {
            for (k, v) in env_obj {
                if let Some(s) = v.as_str() {
                    builder.env(k, s);
                }
            }
        }
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let child = pair.slave.spawn_command(builder).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let output: std::sync::Arc<std::sync::Mutex<Vec<u8>>> =
            std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let total_written =
            std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        {
            let out_thread = std::sync::Arc::clone(&output);
            let total_thread = std::sync::Arc::clone(&total_written);
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            total_thread
                                .fetch_add(n, std::sync::atomic::Ordering::Relaxed);
                            if let Ok(mut guard) = out_thread.lock() {
                                guard.extend_from_slice(&buf[..n]);
                                let excess = guard.len().saturating_sub(limit);
                                if excess > 0 {
                                    guard.drain(..excess);
                                }
                            }
                        }
                    }
                }
            });
        }
        self.terminal_seq += 1;
        let id = format!("acp-term-{}", self.terminal_seq);
        self.acp_terminals.insert(
            id.clone(),
            AcpTerminalProc {
                master: pair.master,
                writer,
                child,
                output,
                total_written,
                output_limit: limit,
                exited: None,
            },
        );
        Ok(serde_json::json!({ "terminalId": id }))
    }

    fn handle_agents_page_action(&mut self, ctx: &egui::Context, action: AgentsPageAction) {
        match action {
            AgentsPageAction::SelectAgent(id) => {
                let root = self.root.clone();
                self.chat.selected_agent_id = id;
                let _ = self.chat.ensure_acp_session(&root);
                let label = self.chat.selected_agent_label();
                self.push_notification(
                    NotificationLevel::Info,
                    format!("Agent aktif: {label}"),
                );
            }
            AgentsPageAction::RefreshDetected => {
                self.chat.refresh_detected_agents();
                let detected = self.chat.detected_agents.len();
                let installed = self
                    .chat
                    .detected_agents
                    .iter()
                    .filter(|a| a.installed())
                    .count();
                self.push_notification(
                    NotificationLevel::Info,
                    format!("Daftar agent diperbarui: {installed} terinstall dari {detected} terdaftar"),
                );
            }
            AgentsPageAction::AddCustomAgent(def) => {
                match add_custom_agent_to(&default_agents_dir(), def) {
                    Ok(saved) => {
                        self.agents_page_state.reset_custom_form();
                        self.chat.refresh_detected_agents();
                        self.push_notification(
                            NotificationLevel::Success,
                            format!("Agent kustom disimpan: {}", saved.name),
                        );
                    }
                    Err(e) => {
                        self.agents_page_state.set_custom_error(e.clone());
                        self.push_notification(
                            NotificationLevel::Error,
                            format!("Gagal menyimpan agent kustom: {e}"),
                        );
                    }
                }
            }
            AgentsPageAction::OpenAgentLogin(id) => {
                let cmd = login_command_for(&id);
                // Writes into the active editor terminal when there is one,
                // otherwise opens the bottom Terminal tab (spawning a shell
                // when none exists) and writes the command there.
                if self.send_command_to_active_terminal(ctx, &cmd) {
                    self.push_notification(
                        NotificationLevel::Info,
                        format!("Menjalankan di terminal: {cmd}"),
                    );
                } else {
                    self.push_notification(
                        NotificationLevel::Error,
                        format!("Gagal membuka terminal untuk: {cmd}"),
                    );
                }
            }
            AgentsPageAction::ProbeAgent(id) => self.start_agent_probe(ctx, &id),
        }
    }

    /// Starts a non-blocking ACP handshake probe. The result travels through
    /// `acp_probe_job` and is consumed by `poll_agent_probe` in `update`.
    fn start_agent_probe(&mut self, ctx: &egui::Context, id: &str) {
        if self.acp_probe_job.is_some() {
            self.push_notification(NotificationLevel::Info, "Pemeriksaan agent masih berjalan");
            return;
        }
        let Some(agent) = self
            .chat
            .detected_agents
            .iter()
            .find(|a| a.def.id == id)
            .cloned()
        else {
            self.agents_page_state
                .set_probe_log(id, "Agent tidak ditemukan di registry".to_string());
            return;
        };
        let Some(binary) = agent.binary_path.clone() else {
            self.agents_page_state.set_probe_log(
                id,
                format!("Biner tidak ditemukan: {}", agent.def.command),
            );
            return;
        };
        self.agents_page_state
            .set_probe_log(id, "Memeriksa koneksi…".to_string());
        let cwd = self.root.clone();
        let agent_id = id.to_string();
        let (sender, receiver) = mpsc::channel();
        self.acp_probe_job = Some((agent_id.clone(), receiver));
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let text = match Self::probe_acp_agent_worker(agent, binary, cwd) {
                Ok(summary) => summary,
                Err(e) => format!("Gagal: {e}"),
            };
            let _ = sender.send((agent_id, text));
            repaint.request_repaint();
        });
    }

    /// Performs the ACP handshake off the UI thread. It never touches `self`.
    fn probe_acp_agent_worker(
        agent: crate::acp_agents::DetectedAgent,
        binary: PathBuf,
        cwd: PathBuf,
    ) -> Result<String, String> {
        let outcome = (|| -> Result<String, String> {
            let mut client =
                crate::acp_client::AcpClientHandle::spawn(&agent.def, &binary, &cwd)?;
            let init_id = client.send_initialize();
            let deadline = std::time::Instant::now() + Duration::from_secs(4);
            let mut init_result = None;
            while std::time::Instant::now() < deadline {
                for ev in client.poll_events() {
                    match ev {
                        crate::acp_client::AcpEvent::Response {
                            id: rid,
                            result,
                            error,
                        } if rid == init_id => {
                            if let Some(e) = error {
                                return Err(format!("initialize error: {e}"));
                            }
                            init_result = result;
                        }
                        crate::acp_client::AcpEvent::Exited(m) => {
                            return Err(format!("agent berhenti: {m}"))
                        }
                        _ => {}
                    }
                }
                if init_result.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let init_result =
                init_result.ok_or_else(|| "timeout menunggu initialize (4s)".to_string())?;
            client.send_initialized();
            let new_id = client.new_session(&cwd);
            let deadline = std::time::Instant::now() + Duration::from_secs(4);
            let mut session_result = None;
            while std::time::Instant::now() < deadline {
                for ev in client.poll_events() {
                    match ev {
                        crate::acp_client::AcpEvent::Response {
                            id: rid,
                            result,
                            error,
                        } if rid == new_id => {
                            if let Some(e) = error {
                                return Err(format!("session/new error: {e}"));
                            }
                            session_result = result;
                        }
                        crate::acp_client::AcpEvent::Exited(m) => {
                            return Err(format!("agent berhenti: {m}"))
                        }
                        _ => {}
                    }
                }
                if session_result.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let session_result =
                session_result.ok_or_else(|| "timeout menunggu session/new (4s)".to_string())?;
            let session_id =
                crate::acp_client::session_id_from_result(&session_result).unwrap_or_default();
            let models = crate::acp_client::models_from_new_result(&session_result);
            let name = init_result
                .pointer("/agentInfo/name")
                .and_then(|v| v.as_str())
                .unwrap_or(&agent.def.name);
            let version = init_result
                .pointer("/agentInfo/version")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let proto = init_result
                .get("protocolVersion")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let text = format!(
                "OK {name} {version} · ACP v{proto} · session {session_id} · {} model",
                models.len()
            );
            client.shutdown();
            Ok(text)
        })();
        outcome
    }

    fn open_settings_tab(&mut self) {
        self.settings_tab_open = true;
        self.active_tab = Some(CenterTab::Settings);
        self.term_canvas_focused = false;
        self.editor_term_focused = false;
    }

    fn undo_active_doc(&mut self) {
        if let Some(idx) = self.active_doc_index() {
            if self.docs[idx].undo() {
                let id = dardcor_extensions::language(&self.docs[idx].path).map_or("", |l| l.id);
                self.outline = scan_outline(&self.docs[idx].text, id);
                self.status = "Undo applied".into();
            }
        }
    }

    fn redo_active_doc(&mut self) {
        if let Some(idx) = self.active_doc_index() {
            if self.docs[idx].redo() {
                let id = dardcor_extensions::language(&self.docs[idx].path).map_or("", |l| l.id);
                self.outline = scan_outline(&self.docs[idx].text, id);
                self.status = "Redo applied".into();
            }
        }
    }

    fn total_terminal_count(&self) -> usize {
        self.terminals.iter().map(|g| g.panes.len()).sum()
    }

    fn active_term(&self) -> Option<&Terminal> {
        let g = self.terminals.get(self.active_terminal)?;
        g.panes.get(g.active_pane).map(|(_, t)| t)
    }

    fn active_term_mut(&mut self) -> Option<&mut Terminal> {
        let g = self.terminals.get_mut(self.active_terminal)?;
        let p = g.active_pane;
        g.panes.get_mut(p).map(|(_, t)| t)
    }

    fn open_new_terminal(&mut self, dir: &Path, ctx: &egui::Context) {
        self.open_new_terminal_with_profile(dir, ShellProfile::Default, ctx);
    }

    fn open_new_terminal_with_profile(
        &mut self,
        dir: &Path,
        profile: ShellProfile,
        ctx: &egui::Context,
    ) {
        if let Ok(term) = Terminal::open_with_profile(dir, profile, ctx.clone()) {
            let label = profile.short_name().to_string();
            self.terminal_seq += 1;
            self.terminals.push(TerminalGroup {
                panes: vec![(label, term)],
                active_pane: 0,
            });
            self.active_terminal = self.terminals.len() - 1;
            self.term_canvas_focused = true;
        }
    }

    fn split_active_terminal_with_profile(
        &mut self,
        dir: &Path,
        profile: ShellProfile,
        ctx: &egui::Context,
    ) {
        if self.terminals.is_empty() {
            self.open_new_terminal_with_profile(dir, profile, ctx);
            return;
        }
        if let Ok(term) = Terminal::open_with_profile(dir, profile, ctx.clone()) {
            let label = profile.short_name().to_string();
            self.terminal_seq += 1;
            if let Some(g) = self.terminals.get_mut(self.active_terminal) {
                g.panes.push((label, term));
                g.active_pane = g.panes.len() - 1;
                self.term_canvas_focused = true;
            }
        }
    }

    fn kill_terminal(&mut self, group_idx: usize, pane_idx: usize) {
        if let Some(g) = self.terminals.get_mut(group_idx) {
            if pane_idx < g.panes.len() {
                g.panes.remove(pane_idx);
                if g.active_pane >= g.panes.len() && !g.panes.is_empty() {
                    g.active_pane = g.panes.len() - 1;
                }
            }
            if g.panes.is_empty() {
                self.terminals.remove(group_idx);
                if self.active_terminal >= self.terminals.len() && !self.terminals.is_empty() {
                    self.active_terminal = self.terminals.len() - 1;
                }
            }
        }
        if self.terminals.is_empty() {
            self.show_bottom = false;
            self.term_canvas_focused = false;
        }
    }

    fn open_editor_terminal(&mut self, dir: &Path, ctx: &egui::Context) {
        self.open_editor_terminal_with_profile(dir, ShellProfile::Default, ctx);
    }

    fn open_editor_terminal_with_profile(
        &mut self,
        dir: &Path,
        profile: ShellProfile,
        ctx: &egui::Context,
    ) {
        if let Ok(term) = Terminal::open_with_profile(dir, profile, ctx.clone()) {
            let label = dir
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| term.profile().short_name().to_string());
            self.editor_terminals.push((label, term));
            self.active_tab = Some(CenterTab::EditorTerminal(self.editor_terminals.len() - 1));
            self.term_canvas_focused = false;
            self.editor_term_focused = true;
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
    }

    fn close_editor_terminal(&mut self, ti: usize) {
        if ti < self.editor_terminals.len() {
            self.editor_terminals.remove(ti);
            match self.active_tab.clone() {
                Some(CenterTab::EditorTerminal(cur)) if cur == ti => {
                    self.active_tab = if !self.editor_terminals.is_empty() {
                        Some(CenterTab::EditorTerminal(
                            ti.min(self.editor_terminals.len() - 1),
                        ))
                    } else if !self.docs.is_empty() {
                        Some(CenterTab::Doc(0))
                    } else if self.settings_tab_open {
                        Some(CenterTab::Settings)
                    } else {
                        None
                    };
                }
                Some(CenterTab::EditorTerminal(cur)) if cur > ti => {
                    self.active_tab = Some(CenterTab::EditorTerminal(cur - 1));
                }
                _ => {}
            }
        }
    }

    fn move_bottom_terminal_to_editor(&mut self, group_idx: usize, pane_idx: usize) {
        let mut extracted: Option<(String, Terminal)> = None;
        if let Some(g) = self.terminals.get_mut(group_idx) {
            if pane_idx < g.panes.len() {
                extracted = Some(g.panes.remove(pane_idx));
                if g.active_pane >= g.panes.len() && !g.panes.is_empty() {
                    g.active_pane = g.panes.len() - 1;
                }
            }
            if g.panes.is_empty() {
                self.terminals.remove(group_idx);
                if self.active_terminal >= self.terminals.len() && !self.terminals.is_empty() {
                    self.active_terminal = self.terminals.len() - 1;
                }
            }
        }
        if self.terminals.is_empty() {
            self.show_bottom = false;
            self.term_canvas_focused = false;
        }
            if let Some((lbl, term)) = extracted {
            let ws_lbl = self
                .root
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or(lbl);
            self.editor_terminals.push((ws_lbl, term));
            self.active_tab = Some(CenterTab::EditorTerminal(self.editor_terminals.len() - 1));
            self.term_canvas_focused = false;
            self.editor_term_focused = true;
        }
    }

    fn close_active_tab(&mut self) {
        match self.active_tab.clone() {
            Some(CenterTab::Doc(idx)) => self.close_doc(idx),
            Some(CenterTab::EditorTerminal(ti)) => self.close_editor_terminal(ti),
            Some(CenterTab::Agents) => {
                self.agents_tab_open = false;
                self.active_tab = (!self.docs.is_empty()).then_some(CenterTab::Doc(0));
            }
            Some(CenterTab::Settings) => {
                self.settings_tab_open = false;
                self.active_tab = (!self.docs.is_empty()).then_some(CenterTab::Doc(0));
            }
            Some(CenterTab::Diff(..)) => {
                self.diff_tab = None;
                self.active_tab = (!self.docs.is_empty()).then_some(CenterTab::Doc(0));
            }
            None => {}
        }
    }

    fn has_any_closable_tab(&self) -> bool {
        self.active_tab.is_some()
    }

    fn open_new_window(&mut self) {
        if let Ok(exe) = std::env::current_exe() {
            let mut cmd = std::process::Command::new(exe);
            cmd.arg(&self.root);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            match cmd.spawn() {
                Ok(_) => self.push_notification(NotificationLevel::Info, "Opened new Dardcor Code window"),
                Err(e) => self.push_notification(NotificationLevel::Error, e.to_string()),
            }
        }
    }

    fn copy_active_editor_text(&mut self, ctx: &egui::Context, cut: bool) {
        if let Some(CenterTab::EditorTerminal(ti)) = self.active_tab {
            if !cut {
                if let Some((_, term)) = self.editor_terminals.get(ti) {
                    let txt = term.selected_text().unwrap_or_else(|| term.visible_text());
                    ctx.copy_text(txt);
                    self.push_notification(NotificationLevel::Info, "Copied terminal text");
                }
            }
            return;
        }
        if self.term_canvas_focused && !cut {
            if let Some(t) = self.active_term() {
                let txt = t.selected_text().unwrap_or_else(|| t.visible_text());
                ctx.copy_text(txt);
                self.push_notification(NotificationLevel::Info, "Copied terminal text");
            }
            return;
        }
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        let (a, b) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
        let chars: Vec<char> = self.docs[idx].text.chars().collect();
        let (start, end) = if a < b && b <= chars.len() {
            (a, b)
        } else {
            let mut ls = a.min(chars.len());
            while ls > 0 && chars[ls - 1] != '\n' {
                ls -= 1;
            }
            let mut le = a.min(chars.len());
            while le < chars.len() && chars[le] != '\n' {
                le += 1;
            }
            if le < chars.len() {
                le += 1;
            }
            (ls, le)
        };
        if start < end {
            let copied: String = chars[start..end].iter().collect();
            ctx.copy_text(copied);
            if cut {
                let mut rebuilt = String::with_capacity(self.docs[idx].text.len());
                rebuilt.extend(chars[..start].iter());
                rebuilt.extend(chars[end..].iter());
                self.docs[idx].set_text_with_undo(rebuilt);
                self.selection = Some((start, start));
                self.cursor = start;
            }
        }
    }

    fn paste_active_target(&mut self) {
        let Some(txt) = read_system_clipboard() else {
            return;
        };
        if self.term_canvas_focused && self.show_bottom && self.bottom_tab == BottomTab::Terminal {
            if let Some(t) = self.active_term_mut() {
                t.send_paste(&txt);
            }
            return;
        }
        if let Some(CenterTab::EditorTerminal(ti)) = self.active_tab {
            if let Some((_, term)) = self.editor_terminals.get_mut(ti) {
                term.send_paste(&txt);
            }
            return;
        }
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        let (a, b) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
        let chars: Vec<char> = self.docs[idx].text.chars().collect();
        let s = a.min(chars.len());
        let e = b.min(chars.len()).max(s);
        let ins_len = txt.chars().count();
        let mut rebuilt = String::with_capacity(self.docs[idx].text.len() + txt.len());
        rebuilt.extend(chars[..s].iter());
        rebuilt.push_str(&txt);
        rebuilt.extend(chars[e..].iter());
        self.docs[idx].set_text_with_undo(rebuilt);
        let nc = s + ins_len;
        self.selection = Some((nc, nc));
        self.cursor = nc;
    }

    fn select_all_active_target(&mut self) {
        if self.term_canvas_focused && self.show_bottom && self.bottom_tab == BottomTab::Terminal {
            if let Some(t) = self.active_term_mut() {
                t.select_all();
            }
            return;
        }
        if let Some(CenterTab::EditorTerminal(ti)) = self.active_tab {
            if let Some((_, term)) = self.editor_terminals.get_mut(ti) {
                term.select_all();
            }
            return;
        }
        if let Some(idx) = self.active_doc_index() {
            let len = self.docs[idx].text.chars().count();
            self.selection = Some((0, len));
            self.last_selection_range = Some((0, len));
            self.cursor = len;
        }
    }

    fn expand_selection_active_doc(&mut self) {
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        let chars: Vec<char> = self.docs[idx].text.chars().collect();
        let len = chars.len();
        let (a, b) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
        let mut s = a.min(len);
        let mut e = b.min(len);
        let is_w = |c: char| c.is_alphanumeric() || c == '_';
        if s == e && s < len {
            while s > 0 && is_w(chars[s - 1]) {
                s -= 1;
            }
            while e < len && is_w(chars[e]) {
                e += 1;
            }
        }
        if s == a && e == b {
            while s > 0 && chars[s - 1] != '\n' {
                s -= 1;
            }
            while e < len && chars[e] != '\n' {
                e += 1;
            }
        }
        if s == a && e == b {
            s = 0;
            e = len;
        }
        self.selection = Some((s, e));
        self.last_selection_range = Some((s, e));
    }

    fn toggle_block_comment_active_doc(&mut self) {
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
        let chars: Vec<char> = self.docs[idx].text.chars().collect();
        let a = s.min(chars.len());
        let b = e.min(chars.len()).max(a);
        let selected: String = chars[a..b].iter().collect();
        let lang = dardcor_extensions::language(&self.docs[idx].path).map_or("", |l| l.id);
        let (open, close) = match lang {
            "html" | "xml" | "markdown" => ("<!--", "-->"),
            "python" => ("\"\"\"", "\"\"\""),
            _ => ("/*", "*/"),
        };
        let trimmed = selected.trim();
        let replacement = if trimmed.starts_with(open) && trimmed.ends_with(close) && trimmed.len() >= open.len() + close.len() {
            trimmed[open.len()..trimmed.len() - close.len()].trim().to_string()
        } else if a < b {
            format!("{open} {selected} {close}")
        } else {
            format!("{open}  {close}")
        };
        let rep_len = replacement.chars().count();
        let mut rebuilt = String::with_capacity(self.docs[idx].text.len() + replacement.len());
        rebuilt.extend(chars[..a].iter());
        rebuilt.push_str(&replacement);
        rebuilt.extend(chars[b..].iter());
        self.docs[idx].set_text_with_undo(rebuilt);
        self.selection = Some((a, a + rep_len));
    }

    fn toggle_breakpoint_at_cursor(&mut self) {
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        let file = self.docs[idx].path.clone();
        let (line, _) = cursor_line_col(&self.docs[idx].text, self.cursor);
        if let Some(pos) = self
            .breakpoints
            .iter()
            .position(|b| b.file == file && b.line == line)
        {
            self.breakpoints.remove(pos);
            self.status = format!("Removed breakpoint at line {line}");
        } else {
            self.breakpoints.push(BreakpointEntry { file, line });
            self.status = format!("Added breakpoint at line {line}");
        }
    }

    fn jump_problem_step(&mut self, forward: bool) {
        if self.diagnostics.is_empty() {
            self.push_notification(NotificationLevel::Info, "No workspace problems found");
            return;
        }
        let len = self.diagnostics.len();
        self.problem_cursor = if forward {
            (self.problem_cursor + 1) % len
        } else if self.problem_cursor == 0 {
            len - 1
        } else {
            self.problem_cursor - 1
        };
        let d = &self.diagnostics[self.problem_cursor];
        let p = d.file.clone();
        let l = d.line;
        let c = d.col;
        let msg = d.message.clone();
        self.jump_to_location(&p, l, c);
        self.status = format!("Problem {}/{}: {}", self.problem_cursor + 1, len, msg);
    }

    /// Writes `cmd_line` plus Enter into the focused editor terminal, or into
    /// the bottom Terminal tab (opening it, and spawning a shell if needed).
    /// Returns false when no terminal could be reached.
    fn send_command_to_active_terminal(&mut self, ctx: &egui::Context, cmd_line: &str) -> bool {
        let line = format!("{cmd_line}\r");
        if let Some(CenterTab::EditorTerminal(ti)) = self.active_tab {
            if let Some((_, term)) = self.editor_terminals.get_mut(ti) {
                return term.send(line.as_bytes()).is_ok();
            }
        }
        self.show_bottom = true;
        self.bottom_tab = BottomTab::Terminal;
        if self.terminals.is_empty() {
            let root = self.root.clone();
            self.open_new_terminal(&root, ctx);
        }
        if let Some(term) = self.active_term_mut() {
            let sent = term.send(line.as_bytes()).is_ok();
            self.term_canvas_focused = true;
            sent
        } else {
            false
        }
    }

    fn run_active_file_in_terminal(&mut self, ctx: &egui::Context) {
        let Some(idx) = self.active_doc_index() else {
            self.push_notification(NotificationLevel::Warning, "Open a file to run in terminal");
            return;
        };
        let path = self.docs[idx].path.clone();
        let _ = self.docs[idx].save();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let rel = path
            .strip_prefix(&self.root)
            .unwrap_or(&path)
            .display()
            .to_string();
        let cmd = match ext.as_str() {
            "py" => format!("python \"{rel}\""),
            "js" | "mjs" | "cjs" => format!("node \"{rel}\""),
            "ts" | "mts" => format!("npx ts-node \"{rel}\""),
            "ps1" => format!("powershell -ExecutionPolicy Bypass -File \"{rel}\""),
            "sh" => format!("bash \"{rel}\""),
            "go" => format!("go run \"{rel}\""),
            "rs" => {
                if self.root.join("Cargo.toml").exists() {
                    "cargo run".to_string()
                } else {
                    format!("rustc \"{rel}\"")
                }
            }
            _ => format!("\"{rel}\""),
        };
        let _ = self.send_command_to_active_terminal(ctx, &cmd);
    }

    fn run_selected_text_in_terminal(&mut self, ctx: &egui::Context) {
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        let (a, b) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
        let chars: Vec<char> = self.docs[idx].text.chars().collect();
        let snippet: String = if a < b && b <= chars.len() {
            chars[a..b].iter().collect()
        } else {
            let (ln, _) = cursor_line_col(&self.docs[idx].text, self.cursor);
            self.docs[idx]
                .text
                .lines()
                .nth(ln.saturating_sub(1))
                .unwrap_or("")
                .to_string()
        };
        let trimmed = snippet.trim();
        if !trimmed.is_empty() {
            let _ = self.send_command_to_active_terminal(ctx, trimmed);
        }
    }

    fn restart_active_terminal(&mut self, ctx: &egui::Context) {
        let prof = self
            .active_term()
            .map(Terminal::profile)
            .unwrap_or(ShellProfile::Default);
        if let Ok(fresh) = Terminal::open_with_profile(&self.root, prof, ctx.clone()) {
            if let Some(g) = self.terminals.get_mut(self.active_terminal) {
                let p = g.active_pane;
                if let Some(slot) = g.panes.get_mut(p) {
                    slot.1 = fresh;
                    self.term_canvas_focused = true;
                    return;
                }
            }
            let root = self.root.clone();
            self.open_new_terminal_with_profile(&root, prof, ctx);
        }
    }

    fn reload_workspace_after_agent(&mut self, ctx: &egui::Context) {
        self.explorer.refresh_all(&self.root);
        for doc in &mut self.docs {
            if !doc.dirty && doc.path.exists() {
                let _ = doc.reload_from_disk();
            }
        }
        if let Some(idx) = self.active_doc_index() {
            let id = dardcor_extensions::language(&self.docs[idx].path).map_or("", |l| l.id);
            self.outline = scan_outline(&self.docs[idx].text, id);
        }
        self.refresh_git(ctx);
        self.scan_open_doc_diagnostics();
    }

    fn scan_open_doc_diagnostics(&mut self) {
        let mut found = Vec::new();
        for doc in &self.docs {
            let path_str = doc.path.to_string_lossy().to_ascii_lowercase();
            if path_str.ends_with(".json") {
                if let Err(err) = serde_json::from_str::<serde_json::Value>(&doc.text) {
                    found.push(WorkspaceDiagnostic {
                        file: doc.path.clone(),
                        line: err.line().max(1),
                        col: err.column().max(1),
                        severity: DiagSeverity::Error,
                        code: Some("JSON".into()),
                        message: err.to_string(),
                    });
                }
            }
            for (li, line) in doc.text.lines().enumerate() {
                if line.starts_with("<<<<<<<") {
                    found.push(WorkspaceDiagnostic {
                        file: doc.path.clone(),
                        line: li + 1,
                        col: 1,
                        severity: DiagSeverity::Warning,
                        code: Some("MERGE".into()),
                        message: "Unresolved Git merge conflict marker".into(),
                    });
                }
            }
        }
        self.diagnostics
            .retain(|d| d.code.as_deref() != Some("JSON") && d.code.as_deref() != Some("MERGE"));
        self.diagnostics.extend(found);
    }

    fn run_cargo_diagnostics(&mut self, ctx: &egui::Context) {
        if self.diagnostics_job.is_some() {
            return;
        }
        self.scan_open_doc_diagnostics();
        if !self.root.join("Cargo.toml").exists() {
            self.status = format!("Scanned {} open documents", self.docs.len());
            return;
        }
        let root = self.root.clone();
        self.status = "Scanning Rust diagnostics (cargo check)...".into();
        self.diagnostics_job = Some(background(ctx, move || {
            let mut cmd = std::process::Command::new("cargo");
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let out = cmd
                .args(["check", "--workspace"])
                .current_dir(&root)
                .output()
                .map_err(|e| e.to_string())?;
            let combined = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            let parsed = DiagnosticEngine::parse_compiler_output(&combined);
            Ok(parsed
                .into_iter()
                .map(|item| {
                    let abs = if Path::new(&item.file_path).is_absolute() {
                        PathBuf::from(&item.file_path)
                    } else {
                        root.join(&item.file_path)
                    };
                    WorkspaceDiagnostic {
                        file: abs,
                        line: item.line.max(1),
                        col: item.column.max(1),
                        severity: match item.level {
                            DiagnosticLevel::Error => DiagSeverity::Error,
                            DiagnosticLevel::Warning | DiagnosticLevel::Note | DiagnosticLevel::Help => {
                                DiagSeverity::Warning
                            }
                        },
                        code: item.code,
                        message: item.message,
                    }
                })
                .collect())
        }));
    }

    fn jump_to_location(&mut self, path: &Path, line: usize, col: usize) {
        if let Err(e) = self.open_file(path) {
            self.status = e.to_string();
            return;
        }
        if let Some(idx) = self.active_doc_index() {
            let line_start: usize = self.docs[idx]
                .text
                .split_inclusive('\n')
                .take(line.saturating_sub(1))
                .map(|s| s.chars().count())
                .sum();
            let target = (line_start + col.saturating_sub(1))
                .min(self.docs[idx].text.chars().count());
            self.selection = Some((target, target));
        }
    }

    fn toggle_theme_mode(&mut self, ctx: &egui::Context) {
        let target_dark = !self.palette.dark;
        if let Some(theme) = dardcor_extensions::THEMES.iter().find(|t| {
            if target_dark {
                t.name == "Dardcor Code Default"
            } else {
                !t.dark
            }
        }) {
            self.palette = ThemePalette::from_theme(theme);
            apply_palette(ctx, &self.palette);
            self.persist_settings();
        }
    }

    fn refresh_git(&mut self, ctx: &egui::Context) {
        if self.git_job.is_some() {
            return;
        }
        let root = self.root.clone();
        let limit = self.git_commit_limit;
        self.git_job = Some(background(ctx, move || load_git_snapshot(root, limit)));
    }

    fn run_shell_preset(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        program: &str,
        args: &[&str],
    ) {
        self.task_cancel.store(true, Ordering::Relaxed);
        self.task_cancel = Arc::new(AtomicBool::new(false));
        let cancel = self.task_cancel.clone();
        self.show_bottom = true;
        self.bottom_tab = BottomTab::Output;
        let root = self.root.clone();
        let prog = program.to_string();
        let label = title.to_string();
        let owned_args: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        self.set_channel_output(OutputChannel::Tasks, format!("Running {title}...\n"));
        self.debug_console_log.push(format!("[task] Started {title}"));
        self.task_job = Some(background(ctx, move || {
            let started = std::time::Instant::now();
            let mut cmd = std::process::Command::new(&prog);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let mut child = cmd
                .args(&owned_args)
                .current_dir(root)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?;
            let stdout_pipe = child.stdout.take();
            let stderr_pipe = child.stderr.take();
            let out_t = std::thread::spawn(move || {
                stdout_pipe
                    .map(read_git_output)
                    .transpose()
                    .unwrap_or(None)
                    .unwrap_or_default()
            });
            let err_t = std::thread::spawn(move || {
                stderr_pipe
                    .map(read_git_output)
                    .transpose()
                    .unwrap_or(None)
                    .unwrap_or_default()
            });
            loop {
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("Cancelled {label}"));
                }
                match child.try_wait() {
                    Ok(Some(status)) => {
                        let ms = started.elapsed().as_millis() as u64;
                        let mut txt = out_t.join().unwrap_or_default();
                        let err = err_t.join().unwrap_or_default();
                        if !err.is_empty() {
                            txt.push_str(&err);
                        }
                        return Ok(TaskRunOutcome {
                            title: label,
                            ok: status.success(),
                            duration_ms: ms,
                            output: txt,
                        });
                    }
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
                    Err(e) => return Err(e.to_string()),
                }
            }
        }));
    }

    fn search_panel(&mut self, ui: &mut egui::Ui) {
        let actions = self.search_panel_state.render(
            ui,
            &self.root,
            &self.hits,
            self.searched,
            self.search_job.is_some(),
            &self.palette,
        );
        for act in actions {
            match act {
                SearchPanelAction::RunSearch => {
                    self.cancel.store(true, Ordering::Relaxed);
                    self.cancel = Default::default();
                    let root = self.root.clone();
                    let query = self.search_panel_state.query.clone();
                    let opts = self.search_panel_state.options.clone();
                    let cancel = self.cancel.clone();
                    self.hits.clear();
                    self.searched = false;
                    self.search_job = Some(background(ui.ctx(), move || {
                        search::search_with_options(&root, &query, &opts, 500, &cancel)
                    }));
                }
                SearchPanelAction::ClearResults => {
                    self.cancel.store(true, Ordering::Relaxed);
                    self.search_job = None;
                    self.hits.clear();
                    self.searched = false;
                }
                SearchPanelAction::ReplaceAll { find, replace } => {
                    let opts = self.search_panel_state.options.clone();
                    match search::replace_in_workspace(&self.hits, &find, &replace, &opts) {
                        Ok((files, count)) => {
                            for doc in &mut self.docs {
                                if doc.dirty {
                                    if let Ok((updated, n)) =
                                        search::replace_text_with_options(&doc.text, &find, &replace, &opts)
                                    {
                                        if n > 0 {
                                            doc.set_text_with_undo(updated);
                                        }
                                    }
                                }
                            }
                            self.push_notification(
                                NotificationLevel::Success,
                                format!("Replaced {count} matches across {files} files"),
                            );
                            self.reload_workspace_after_agent(ui.ctx());
                            let root = self.root.clone();
                            let query = self.search_panel_state.query.clone();
                            let cancel = Default::default();
                            self.cancel = cancel;
                            let c2 = self.cancel.clone();
                            self.search_job = Some(background(ui.ctx(), move || {
                                search::search_with_options(&root, &query, &opts, 500, &c2)
                            }));
                        }
                        Err(e) => self.push_notification(NotificationLevel::Error, e),
                    }
                }
                SearchPanelAction::OpenHit { path, line } => {
                    self.jump_to_location(&path, line as usize, 1);
                }
            }
        }
        for extra in self.search_panel_state.take_extra_actions() {
            match extra {
                SearchExtraAction::DismissFile(path) => {
                    self.hits.retain(|h| h.path != path);
                }
                SearchExtraAction::ReplaceFile {
                    path,
                    find,
                    replace,
                } => {
                    let opts = self.search_panel_state.options.clone();
                    match search::replace_in_file(&path, &find, &replace, &opts) {
                        Ok(n) => {
                            if let Some(doc) = self.docs.iter_mut().find(|d| d.path == path) {
                                if doc.dirty {
                                    if let Ok((updated, _)) = search::replace_text_with_options(
                                        &doc.text, &find, &replace, &opts,
                                    ) {
                                        doc.set_text_with_undo(updated);
                                    }
                                } else {
                                    let _ = doc.reload_from_disk();
                                }
                            }
                            self.hits.retain(|h| h.path != path);
                            self.push_notification(
                                NotificationLevel::Success,
                                format!("Replaced {n} matches in {}", path.display()),
                            );
                        }
                        Err(e) => self.push_notification(NotificationLevel::Error, e),
                    }
                }
            }
        }
    }

    fn git_panel(&mut self, ui: &mut egui::Ui) {
        let repo_name = self
            .root
            .file_name()
            .unwrap_or(self.root.as_os_str())
            .to_string_lossy()
            .into_owned();
        let busy_lbl = if !self.git_busy_label.is_empty() {
            self.git_busy_label.clone()
        } else if self.git_ai_msg_job.is_some() {
            "Generating commit message...".to_string()
        } else if self.git_diff_job.is_some() {
            "Loading diff...".to_string()
        } else if self.git_job.is_some() {
            "Refreshing Git status...".to_string()
        } else {
            String::new()
        };

        let actions = self.scm.render(
            ui,
            ScmViewCtx {
                repo_name: &repo_name,
                branch: &self.git_branch,
                ahead: self.git_ahead,
                behind: self.git_behind,
                has_upstream: self.git_has_upstream,
                merge_changes: &self.git_merge_changes,
                staged: &self.git_staged,
                unstaged: &self.git_unstaged,
                total_changes: self.git_total_changes,
                did_hit_limit: self.git_did_hit_limit,
                commits: &self.git_commits,
                has_more_commits: self.git_commits.len() >= self.git_commit_limit,
                stashes: &self.git_stashes,
                branches: &self.git_branches,
                is_refreshing: self.git_job.is_some() || self.git_diff_job.is_some(),
                is_action_running: self.git_action_job.is_some(),
                is_ai_generating: self.git_ai_msg_job.is_some(),
                busy_label: &busy_lbl,
                palette: &self.palette,
            },
        );

        let ctx = ui.ctx().clone();
        for act in actions {
            match act {
                ScmAction::Refresh => {
                    self.refresh_git(&ctx);
                }
                ScmAction::StageAll => {
                    let root = self.root.clone();
                    self.git_busy_label = "Staging all changes...".into();
                    self.git_action_job =
                        Some(background(&ctx, move || git_output(root, &["add", "-A"])));
                }
                ScmAction::StageAllMerge => {
                    let root = self.root.clone();
                    let paths: Vec<String> = self
                        .git_merge_changes
                        .iter()
                        .map(|c| c.rel_path.clone())
                        .collect();
                    if !paths.is_empty() {
                        self.git_busy_label = "Staging merge changes...".into();
                        self.git_action_job = Some(background(&ctx, move || {
                            let mut args = vec!["--literal-pathspecs".to_string(), "add".to_string(), "--".to_string()];
                            args.extend(paths);
                            git_output(root, &args)
                        }));
                    }
                }
                ScmAction::UnstageAll => {
                    let root = self.root.clone();
                    self.git_busy_label = "Unstaging all changes...".into();
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["reset", "HEAD"])
                    }));
                }
                ScmAction::DiscardAllUnstaged => {
                    let root = self.root.clone();
                    self.git_busy_label = "Discarding unstaged changes...".into();
                    self.git_action_job = Some(background(&ctx, move || {
                        let _ = git_output(root.clone(), &["checkout", "--", "."]);
                        git_output(root, &["clean", "-fd"])
                    }));
                }
                ScmAction::StageFile(rel) => {
                    let root = self.root.clone();
                    self.git_busy_label = format!("Staging {rel}...");
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["--literal-pathspecs", "add", "--", &rel])
                    }));
                }
                ScmAction::UnstageFile(rel) => {
                    let root = self.root.clone();
                    self.git_busy_label = format!("Unstaging {rel}...");
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["--literal-pathspecs", "reset", "HEAD", "--", &rel])
                    }));
                }
                ScmAction::DiscardFile { rel_path, untracked } => {
                    let root = self.root.clone();
                    self.git_busy_label = format!("Discarding {rel_path}...");
                    self.git_action_job = Some(background(&ctx, move || {
                        if untracked {
                            let target = root.join(&rel_path);
                            if target.is_dir() {
                                fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
                            } else if target.exists() {
                                fs::remove_file(&target).map_err(|e| e.to_string())?;
                            }
                            Ok(format!("Removed untracked {rel_path}"))
                        } else {
                            git_output(root, &["checkout", "--", &rel_path])
                        }
                    }));
                }
                ScmAction::OpenDiff { rel_path, staged } => {
                    let root = self.root.clone();
                    self.git_busy_label = format!("Loading diff for {rel_path}...");
                    self.git_diff_job = Some(background(&ctx, move || {
                        let args: Vec<&str> = if staged {
                            vec!["diff", "--cached", "--no-color", "--", &rel_path]
                        } else {
                            vec!["diff", "--no-color", "--", &rel_path]
                        };
                        let mut diff = git_output(root.clone(), &args).unwrap_or_default();
                        if diff.trim().is_empty() {
                            let abs = root.join(&rel_path);
                            if let Ok(text) = fs::read_to_string(&abs) {
                                let preview: String = text
                                    .lines()
                                    .take(400)
                                    .map(|l| format!("+{l}"))
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                diff = format!("--- /dev/null\n+++ b/{rel_path}\n{preview}");
                            } else {
                                diff = format!("No diff content available for {rel_path}");
                            }
                        }
                        Ok((rel_path, diff))
                    }));
                }
                ScmAction::OpenCommitDiff(hash) => {
                    let root = self.root.clone();
                    self.git_busy_label = format!("Loading commit {hash}...");
                    self.git_diff_job = Some(background(&ctx, move || {
                        let body = git_output(root, &["show", "--stat", "--patch", "--no-color", &hash])?;
                        Ok((format!("Commit {hash}"), body))
                    }));
                }
                ScmAction::OpenFile(abs) => {
                    if let Err(e) = self.open_file(&abs) {
                        self.status = e.to_string();
                    }
                }
                ScmAction::CopyText(txt) => {
                    ctx.copy_text(txt);
                    self.status = "Copied path to clipboard".into();
                }
                ScmAction::Commit {
                    message,
                    amend,
                    stage_all,
                    push_after,
                    sync_after,
                    no_verify,
                    signoff,
                } => {
                    let root = self.root.clone();
                    self.git_busy_label = if amend {
                        "Amending last commit...".into()
                    } else if push_after {
                        "Committing and pushing...".into()
                    } else if sync_after {
                        "Committing and syncing...".into()
                    } else {
                        "Committing changes...".into()
                    };
                    self.git_clear_msg_on_ok = true;
                    self.git_action_job = Some(background(&ctx, move || {
                        if stage_all {
                            let _ = git_output(root.clone(), &["add", "-A"])?;
                        }
                        let mut args: Vec<String> = vec!["commit".to_string()];
                        if amend {
                            args.push("--amend".to_string());
                        }
                        if no_verify {
                            args.push("--no-verify".to_string());
                        }
                        if signoff {
                            args.push("--signoff".to_string());
                        }
                        if amend && message.is_empty() {
                            args.push("--no-edit".to_string());
                        } else {
                            args.push("-m".to_string());
                            args.push(message);
                        }
                        let mut out = git_output(root.clone(), &args)?;
                        if sync_after {
                            let pull = git_output(root.clone(), &["pull", "--rebase"])?;
                            let push = git_output(root.clone(), &["push"])?;
                            out.push_str(&format!("\n{pull}\n{push}"));
                        } else if push_after {
                            let push = git_output(root, &["push"])?;
                            out.push_str(&format!("\n{push}"));
                        }
                        Ok(out)
                    }));
                }
                ScmAction::UndoLastCommit => {
                    let root = self.root.clone();
                    self.git_busy_label = "Undoing last commit...".into();
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["reset", "--soft", "HEAD~1"])
                    }));
                }
                ScmAction::CancelAiMessage => {
                    self.git_ai_msg_job = None;
                    self.git_busy_label.clear();
                    self.status = "Cancelled commit message generation".into();
                }
                ScmAction::LoadMoreCommits => {
                    self.git_commit_limit += 40;
                    self.refresh_git(&ctx);
                }
                ScmAction::StashApplyIdx(idx) => {
                    let root = self.root.clone();
                    self.git_busy_label = format!("Applying {idx}...");
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["stash", "apply", &idx])
                    }));
                }
                ScmAction::StashPopIdx(idx) => {
                    let root = self.root.clone();
                    self.git_busy_label = format!("Popping {idx}...");
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["stash", "pop", &idx])
                    }));
                }
                ScmAction::StashDropIdx(idx) => {
                    let root = self.root.clone();
                    self.git_busy_label = format!("Dropping {idx}...");
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["stash", "drop", &idx])
                    }));
                }
                ScmAction::StashShowDiff(idx) => {
                    let root = self.root.clone();
                    self.git_busy_label = format!("Loading {idx} diff...");
                    self.git_diff_job = Some(background(&ctx, move || {
                        let body = git_output(root, &["stash", "show", "-p", "--no-color", &idx])?;
                        Ok((format!("Stash {idx}"), body))
                    }));
                }
                ScmAction::CheckoutBranch(br) => {
                    let root = self.root.clone();
                    self.git_busy_label = format!("Switching to {br}...");
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["checkout", &br])
                    }));
                }
                ScmAction::Pull => {
                    let root = self.root.clone();
                    self.git_busy_label = "Pulling from remote...".into();
                    self.git_action_job = Some(background(&ctx, move || git_output(root, &["pull"])));
                }
                ScmAction::Push => {
                    let root = self.root.clone();
                    let br = self.git_branch.clone();
                    let has_up = self.git_has_upstream;
                    self.git_busy_label = "Pushing to remote...".into();
                    self.git_action_job = Some(background(&ctx, move || {
                        if has_up {
                            git_output(root, &["push"])
                        } else {
                            git_output(root, &["push", "-u", "origin", &br])
                        }
                    }));
                }
                ScmAction::Fetch => {
                    let root = self.root.clone();
                    self.git_busy_label = "Fetching remotes...".into();
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["fetch", "--all", "--prune"])
                    }));
                }
                ScmAction::Sync => {
                    let root = self.root.clone();
                    self.git_busy_label = "Syncing branch...".into();
                    self.git_action_job = Some(background(&ctx, move || {
                        let pull = git_output(root.clone(), &["pull", "--rebase"])?;
                        let push = git_output(root, &["push"])?;
                        Ok(format!("{pull}\n{push}"))
                    }));
                }
                ScmAction::GenerateAiMessage => {
                    let root = self.root.clone();
                    let files: Vec<String> = self
                        .git_staged
                        .iter()
                        .chain(self.git_unstaged.iter())
                        .take(100)
                        .map(|c| c.rel_path.clone())
                        .collect();
                    self.git_busy_label = "Generating commit message...".into();
                    self.git_ai_msg_job = Some(background(&ctx, move || {
                        let diff = git_output(root.clone(), &["diff", "--cached", "--stat"])
                            .ok()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| {
                                git_output(root.clone(), &["diff", "--stat"]).unwrap_or_default()
                            });
                        let proposal = CommitGenEngine::deduce_from_changed_files(&files, &diff);
                        Ok(proposal.to_formatted_message())
                    }));
                }
                ScmAction::AiCodeReview => {
                    let root = self.root.clone();
                    self.git_busy_label = "Running AI Code Review...".into();
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Output;
                    self.set_channel_output(
                        OutputChannel::Git,
                        "Analyzing repository diff with AI Code Review...\n".into(),
                    );
                    self.git_action_job = Some(background(&ctx, move || {
                        let diff = git_output(root, &["diff", "HEAD"]).unwrap_or_default();
                        let rep = CodeReviewEngine::analyze_diff(&diff);
                        Ok(serde_json::to_string_pretty(&rep).unwrap_or_default())
                    }));
                }
            }
        }
        for extra in self.scm.take_extra_actions() {
            match extra {
                ScmExtraAction::OpenBranchSwitcher => self.open_branch_switcher(),
                ScmExtraAction::StashSave => {
                    let root = self.root.clone();
                    self.git_busy_label = "Stashing changes...".into();
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["stash", "push", "-u"])
                    }));
                }
                ScmExtraAction::StashPop => {
                    let root = self.root.clone();
                    self.git_busy_label = "Popping latest stash...".into();
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["stash", "pop"])
                    }));
                }
                ScmExtraAction::StashApply => {
                    let root = self.root.clone();
                    self.git_busy_label = "Applying latest stash...".into();
                    self.git_action_job = Some(background(&ctx, move || {
                        git_output(root, &["stash", "apply"])
                    }));
                }
            }
        }
    }

    fn debug_panel(&mut self, ui: &mut egui::Ui) {
        let lsp_running = self.language_server.is_some();
        let lsp_ready = self.language_server.as_ref().is_some_and(|s| s.ready);
        let has_active = self.active_doc_index().is_some();
        let actions = self.debug_panel_state.render(
            ui,
            &self.root,
            self.task_job.is_some(),
            &self.run_history,
            &self.breakpoints,
            lsp_running,
            lsp_ready,
            has_active,
            &self.language_info,
            &self.palette,
        );
        let ctx = ui.ctx().clone();
        for act in actions {
            match act {
                DebugPanelAction::RunLaunch(target) => {
                    self.run_shell_preset(&ctx, target.label(), target.program(), target.args());
                }
                DebugPanelAction::RunCustom(raw) => {
                    if cfg!(windows) {
                        self.run_shell_preset(&ctx, &raw, "powershell", &["-NoProfile", "-Command", &raw]);
                    } else {
                        self.run_shell_preset(&ctx, &raw, "sh", &["-c", &raw]);
                    }
                }
                DebugPanelAction::ShowOutput => {
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Output;
                }
                DebugPanelAction::JumpToBreakpoint { file, line } => {
                    self.jump_to_location(&file, line, 1);
                }
                DebugPanelAction::RemoveBreakpoint { file, line } => {
                    self.breakpoints
                        .retain(|b| !(b.file == file && b.line == line));
                }
                DebugPanelAction::ClearBreakpoints => {
                    self.breakpoints.clear();
                }
                DebugPanelAction::StartLsp => {
                    match crate::language_server::LanguageServer::start(
                        "rust-analyzer".as_ref(),
                        &self.root,
                        ctx.clone(),
                    ) {
                        Ok(server) => {
                            self.language_server = Some(server);
                            self.status = "Starting rust-analyzer".into();
                        }
                        Err(e) => self.status = e,
                    }
                }
                DebugPanelAction::StopLsp => {
                    self.language_server = None;
                    self.language_info.clear();
                }
                DebugPanelAction::QueryLsp(method) => {
                    if let Some(idx) = self.active_doc_index() {
                        let doc_path = self.docs[idx].path.clone();
                        let doc_text = self.docs[idx].text.clone();
                        let lang =
                            dardcor_extensions::language(&doc_path).map_or("plaintext", |l| l.id);
                        if let Some(srv) = self.language_server.as_mut() {
                            match srv.query(&doc_path, lang, &doc_text, self.cursor, method) {
                                Ok(()) => self.language_info = "Querying language server...".into(),
                                Err(e) => self.status = e,
                            }
                        }
                    }
                }
            }
        }
        for extra in self.debug_panel_state.take_extra_actions() {
            match extra {
                DebugExtraAction::CancelRunningTask => {
                    self.task_cancel.store(true, Ordering::Relaxed);
                    self.push_notification(NotificationLevel::Warning, "Stopping running task...");
                }
            }
        }
    }

    fn extensions_panel(&mut self, ui: &mut egui::Ui) {
        let has_active = self.active_doc_index().is_some();
        let actions = self
            .extensions_panel_state
            .render(ui, &self.extensions, has_active, &self.palette);
        for act in actions {
            match act {
                ExtensionsPanelAction::LoadWasm => self.load_extension(),
                ExtensionsPanelAction::RunBuiltinCommand(cmd_id) => {
                    self.extension_command(cmd_id, None);
                }
                ExtensionsPanelAction::RunWasmCommand { ext_idx, cmd_id } => {
                    self.extension_command(&cmd_id, Some(ext_idx));
                }
                ExtensionsPanelAction::SelectTheme(theme) => {
                    self.palette = ThemePalette::from_theme(theme);
                    apply_palette(ui.ctx(), &self.palette);
                    self.persist_settings();
                }
            }
        }
        for extra in self.extensions_panel_state.take_extra_actions() {
            match extra {
                ExtensionsExtraAction::UnloadWasm(idx) => {
                    if idx < self.extensions.len() {
                        let removed = self.extensions.remove(idx);
                        self.push_notification(
                            NotificationLevel::Info,
                            format!("Unloaded WASM extension {}", removed.manifest.name),
                        );
                    }
                }
            }
        }
    }

    fn find_options(&self) -> SearchOptions {
        SearchOptions {
            case_sensitive: self.find_case_sensitive,
            whole_word: self.find_whole_word,
            use_regex: self.find_use_regex,
            preserve_case: self.find_preserve_case,
            include_filter: String::new(),
            exclude_filter: String::new(),
        }
    }

    fn find_all_offsets(&self, doc_idx: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        if self.find.is_empty() {
            return out;
        }
        let text = &self.docs[doc_idx].text;
        let opts = self.find_options();
        let expr = search::build_regex_pattern(&self.find, &opts);
        let Ok(matcher) = grep_regex::RegexMatcherBuilder::new()
            .case_insensitive(!opts.case_sensitive)
            .build(&expr)
        else {
            return out;
        };
        let sel_byte_range = if self.find_in_selection {
            self.find_selection_range.map(|(cs, ce)| {
                let b0 = text.char_indices().nth(cs).map_or(text.len(), |(i, _)| i);
                let b1 = text.char_indices().nth(ce).map_or(text.len(), |(i, _)| i);
                (b0.min(b1), b0.max(b1))
            })
        } else {
            None
        };
        let _ = grep_matcher::Matcher::find_iter(&matcher, text.as_bytes(), |m| {
            if m.start() < m.end()
                && text.is_char_boundary(m.start())
                && text.is_char_boundary(m.end())
            {
                let in_sel = sel_byte_range
                    .is_none_or(|(s0, s1)| m.start() >= s0 && m.end() <= s1);
                if in_sel {
                    out.push((m.start(), m.end()));
                }
            }
            out.len() < 10_000
        });
        out
    }

    fn open_rename_symbol_bar(&mut self) {
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        if let Some(word) = word_at_char_offset(&self.docs[idx].text, self.cursor) {
            self.rename_symbol_old = word.clone();
            self.rename_symbol_new = word;
            self.rename_symbol_open = true;
            self.rename_symbol_focus_req = true;
        } else {
            self.status = "Place cursor on a symbol to rename".into();
        }
    }

    fn find_next(&mut self) {
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        let matches = self.find_all_offsets(idx);
        if matches.is_empty() {
            self.status = "No matches in this file".into();
            return;
        }
        let &(start, end) = matches
            .iter()
            .find(|&&(s, _)| s >= self.find_offset)
            .unwrap_or(&matches[0]);
        let doc = &self.docs[idx];
        let begin = doc.text[..start].chars().count();
        let finish = doc.text[..end].chars().count();
        self.selection = Some((begin, finish));
        self.find_offset = end;
    }

    fn find_prev(&mut self) {
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        let matches = self.find_all_offsets(idx);
        if matches.is_empty() {
            self.status = "No matches in this file".into();
            return;
        }
        let &(start, end) = matches
            .iter()
            .rev()
            .find(|&&(_, e)| e < self.find_offset)
            .unwrap_or_else(|| matches.last().unwrap());
        let doc = &self.docs[idx];
        let begin = doc.text[..start].chars().count();
        let finish = doc.text[..end].chars().count();
        self.selection = Some((begin, finish));
        self.find_offset = start;
    }

    fn load_extension(&mut self) {
        use dardcor_extensions::wasm::{WasmExtension, MAX_MODULE_BYTES};
        use std::io::Read;
        let Some(path) = self
            .dialog()
            .add_filter("Rust WebAssembly extension", &["wasm"])
            .pick_file()
        else {
            return;
        };
        let result = (|| {
            let mut bytes = Vec::new();
            fs::File::open(path)
                .and_then(|f| f.take(MAX_MODULE_BYTES as u64 + 1).read_to_end(&mut bytes))
                .map_err(|e| e.to_string())?;
            WasmExtension::load(&bytes)
        })();
        match result {
            Ok(plugin) => {
                self.extensions
                    .retain(|e| e.manifest.name != plugin.manifest.name);
                self.status = format!("Loaded {}", plugin.manifest.name);
                self.extensions.push(plugin);
            }
            Err(e) => self.status = e,
        }
    }

    pub(crate) fn extension_command(&mut self, id: &str, external: Option<usize>) {
        use dardcor_extensions::Action;
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        let doc = &mut self.docs[idx];
        let byte = doc
            .text
            .char_indices()
            .nth(self.cursor)
            .map(|(i, _)| i)
            .unwrap_or(doc.text.len());
        let result = match external {
            Some(i) => self.extensions[i].run(id, &doc.text, byte),
            None => dardcor_extensions::execute(id, &doc.text, byte),
        };
        match result {
            Ok(Action::Replace(text)) => {
                if doc.text != text {
                    doc.set_text_with_undo(text);
                }
            }
            Ok(Action::Select(range)) => {
                self.selection = Some((
                    doc.text[..range.start].chars().count(),
                    doc.text[..range.end].chars().count(),
                ));
            }
            Ok(Action::Compare(a, b)) => self.comparison = Some((a, b)),
            Ok(Action::Message(message)) | Err(message) => self.status = message,
        }
    }

    pub(crate) fn editor(&mut self, ui: &mut egui::Ui) {
        let has_any_tab = !self.docs.is_empty()
            || !self.editor_terminals.is_empty()
            || self.agents_tab_open
            || self.settings_tab_open
            || self.diff_tab.is_some();
        if !has_any_tab {
            self.render_watermark(ui);
            return;
        }

        let show_tab_strip = self.tab_bar_mode != TabBarMode::Hidden;
        let show_tab_actions = self.editor_actions_pos != EditorActionsPos::Hidden;
        let tab_bar_rect = ui.available_rect_before_wrap();
        let tab_strip_bg = if show_tab_strip {
            let r = Rect::from_min_size(tab_bar_rect.min, Vec2::new(tab_bar_rect.width(), 34.0));
            ui.painter().rect_filled(r, 0.0, self.palette.sidebar);
            ui.painter().line_segment(
                [r.left_bottom(), r.right_bottom()],
                Stroke::new(1.0_f32, self.palette.border),
            );
            r
        } else {
            Rect::from_min_size(tab_bar_rect.min, Vec2::new(tab_bar_rect.width(), 0.0))
        };

        let ctx_clone = ui.ctx().clone();
        let mut menu_outcome: Option<TabMenuOutcome> = None;
        let mut close_doc_idx = None;
        let mut close_term_idx = None;
        let mut close_agents = false;
        let mut close_settings = false;
        let mut close_diff = false;
        let mut split_right_idx = None;

        let mut basename_counts: HashMap<String, usize> = HashMap::new();
        for d in &self.docs {
            let b = d
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            *basename_counts.entry(b).or_insert(0) += 1;
        }

        let actions_w = if show_tab_strip && show_tab_actions && self.active_doc_index().is_some() {
            34.0
        } else {
            0.0
        };
        let tabs_rect = Rect::from_min_max(
            tab_strip_bg.min,
            Pos2::new(
                (tab_strip_bg.right() - actions_w).max(tab_strip_bg.left() + 60.0),
                tab_strip_bg.max.y,
            ),
        );
        let root_ref = self.root.clone();
        let has_split = self.split_doc.is_some();
        let single_tab_only = self.tab_bar_mode == TabBarMode::Single;

        if show_tab_strip {
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(tabs_rect), |ui| {
            ScrollArea::horizontal()
                .id_salt("editor_tabs_scroll")
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for i in 0..self.docs.len() {
                            let active = self.active_tab == Some(CenterTab::Doc(i));
                            if single_tab_only && !active {
                                continue;
                            }
                            let doc = &self.docs[i];
                            let doc_path = doc.path.clone();
                            let base = doc
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            let is_pinned = self.pinned_docs.contains(&doc_path);
                            let title = if basename_counts.get(&base).copied().unwrap_or(0) > 1 {
                                let parent = doc
                                    .path
                                    .parent()
                                    .and_then(|p| p.file_name())
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                if parent.is_empty() {
                                    base.clone()
                                } else {
                                    format!("{parent}/{base}")
                                }
                            } else {
                                base.clone()
                            };
                            let display_title = if is_pinned {
                                format!("* {title}")
                            } else {
                                title
                            };
                            let full_path = doc.path.display().to_string();
                            let dirty = doc.dirty;
                            let (main_resp, closed) = render_tab(
                                ui,
                                &full_path,
                                &display_title,
                                &base,
                                None,
                                dirty,
                                active,
                                &self.palette,
                            );
                            if main_resp.clicked() {
                                self.activate_doc(i);
                            }
                            if main_resp.middle_clicked() {
                                close_doc_idx = Some(i);
                            }
                            let dinfo = (doc_path, full_path, dirty, is_pinned);
                            main_resp.context_menu(|ui| {
                                render_editor_tab_context_menu(
                                    ui,
                                    TabMenuTarget::Doc(i),
                                    Some(dinfo.clone()),
                                    &root_ref,
                                    has_split,
                                    &mut menu_outcome,
                                );
                            });
                            if closed {
                                close_doc_idx = Some(i);
                            }
                        }

                        for ti in 0..self.editor_terminals.len() {
                            let active = self.active_tab == Some(CenterTab::EditorTerminal(ti));
                            if single_tab_only && !active {
                                continue;
                            }
                            let title = self.editor_terminals[ti].0.clone();
                            let tab_id = format!("__tab_eterm_{ti}__");
                            let (main_resp, closed) = render_tab(
                                ui,
                                &tab_id,
                                &title,
                                &title,
                                Some(UiIcon::TerminalPrompt),
                                false,
                                active,
                                &self.palette,
                            );
                            if main_resp.clicked() {
                                self.active_tab = Some(CenterTab::EditorTerminal(ti));
                                self.term_canvas_focused = false;
                                self.editor_term_focused = true;
                            }
                            if main_resp.middle_clicked() || closed {
                                close_term_idx = Some(ti);
                            }
                            main_resp.context_menu(|ui| {
                                render_editor_tab_context_menu(
                                    ui,
                                    TabMenuTarget::EditorTerminal(ti),
                                    None,
                                    &root_ref,
                                    has_split,
                                    &mut menu_outcome,
                                );
                            });
                        }

                        if self.agents_tab_open && (!single_tab_only || self.active_tab == Some(CenterTab::Agents)) {
                            let active = self.active_tab == Some(CenterTab::Agents);
                            let (main_resp, closed) = render_tab(
                                ui,
                                "__tab_agents__",
                                "Agents",
                                "Agents",
                                Some(UiIcon::Sparkle),
                                false,
                                active,
                                &self.palette,
                            );
                            if main_resp.clicked() {
                                self.active_tab = Some(CenterTab::Agents);
                            }
                            if main_resp.middle_clicked() || closed {
                                close_agents = true;
                            }
                        }

                        if self.settings_tab_open && (!single_tab_only || self.active_tab == Some(CenterTab::Settings)) {
                            let active = self.active_tab == Some(CenterTab::Settings);
                            let (main_resp, closed) = render_tab(
                                ui,
                                "__tab_settings__",
                                "Settings",
                                "Settings",
                                Some(UiIcon::Gear),
                                false,
                                active,
                                &self.palette,
                            );
                            if main_resp.clicked() {
                                self.active_tab = Some(CenterTab::Settings);
                            }
                            if main_resp.middle_clicked() || closed {
                                close_settings = true;
                            }
                            main_resp.context_menu(|ui| {
                                render_editor_tab_context_menu(
                                    ui,
                                    TabMenuTarget::Settings,
                                    None,
                                    &root_ref,
                                    has_split,
                                    &mut menu_outcome,
                                );
                            });
                        }

                        if let Some((diff_name, diff_text)) = self.diff_tab.clone() {
                            let active = matches!(self.active_tab, Some(CenterTab::Diff(..)));
                            if !single_tab_only || active {
                            let title = format!("{diff_name} (Diff)");
                            let (main_resp, closed) = render_tab(
                                ui,
                                "__tab_diff__",
                                &title,
                                &diff_name,
                                Some(UiIcon::GitBranch),
                                false,
                                active,
                                &self.palette,
                            );
                            if main_resp.clicked() {
                                self.active_tab = Some(CenterTab::Diff(diff_name, diff_text));
                            }
                            if main_resp.middle_clicked() || closed {
                                close_diff = true;
                            }
                            main_resp.context_menu(|ui| {
                                render_editor_tab_context_menu(
                                    ui,
                                    TabMenuTarget::Diff,
                                    None,
                                    &root_ref,
                                    has_split,
                                    &mut menu_outcome,
                                );
                            });
                            }
                        }

                        let empty_w = ui.available_width();
                        if empty_w > 12.0 {
                            let (_, empty_resp) =
                                ui.allocate_exact_size(Vec2::new(empty_w, 34.0), Sense::click());
                            empty_resp.context_menu(|ui| {
                                render_editor_tab_context_menu(
                                    ui,
                                    TabMenuTarget::Empty,
                                    None,
                                    &root_ref,
                                    has_split,
                                    &mut menu_outcome,
                                );
                            });
                        }
                    });
                });
        });

        if show_tab_actions {
        if let Some(cur_idx) = self.active_doc_index() {
            let act_rect = Rect::from_min_max(
                Pos2::new(tabs_rect.right(), tab_strip_bg.top()),
                tab_strip_bg.max,
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(act_rect), |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(4.0);
                    let is_split = self.split_doc.is_some();
                    if icon_button(
                        ui,
                        UiIcon::SplitHorizontal,
                        if is_split {
                            self.palette.accent_bright
                        } else {
                            self.palette.muted
                        },
                        self.palette.list_hover,
                        if is_split {
                            "Close Split Editor"
                        } else {
                            "Split Editor Right (Ctrl+\\)"
                        },
                    )
                    .clicked()
                    {
                        if is_split {
                            self.split_doc = None;
                        } else {
                            split_right_idx = Some(cur_idx);
                        }
                    }
                });
            });
        }
        }
        }

        if let Some(sp) = split_right_idx {
            self.split_doc = Some(sp);
        }

        if let Some(outcome) = menu_outcome {
            match outcome {
                TabMenuOutcome::CloseDoc(i) => {
                    close_doc_idx = Some(i);
                }
                TabMenuOutcome::CloseOthers(keep) => {
                    let mut idx = self.docs.len();
                    while idx > 0 {
                        idx -= 1;
                        if idx != keep && !self.pinned_docs.contains(&self.docs[idx].path) {
                            self.close_doc(idx);
                        }
                    }
                    return;
                }
                TabMenuOutcome::CloseRight(pivot) => {
                    let mut idx = self.docs.len();
                    while idx > pivot + 1 {
                        idx -= 1;
                        if !self.pinned_docs.contains(&self.docs[idx].path) {
                            self.close_doc(idx);
                        }
                    }
                    return;
                }
                TabMenuOutcome::CloseSaved => {
                    let mut idx = self.docs.len();
                    while idx > 0 {
                        idx -= 1;
                        if !self.docs[idx].dirty && !self.pinned_docs.contains(&self.docs[idx].path) {
                            self.close_doc(idx);
                        }
                    }
                    return;
                }
                TabMenuOutcome::CloseAll => {
                    while !self.docs.is_empty() {
                        let len_before = self.docs.len();
                        self.close_doc(0);
                        if self.docs.len() == len_before {
                            break;
                        }
                    }
                    self.editor_terminals.clear();
                    return;
                }
                TabMenuOutcome::TogglePinDoc(p) => {
                    if !self.pinned_docs.remove(&p) {
                        self.pinned_docs.insert(p);
                    }
                }
                TabMenuOutcome::KeepOpen(idx) => {
                    if let Some(doc) = self.docs.get(idx) {
                        self.pinned_docs.insert(doc.path.clone());
                        self.status = "Tab kept open".into();
                    }
                }
                TabMenuOutcome::SplitAndMoveRight(idx) => {
                    if idx < self.docs.len() {
                        self.split_direction = SplitDirection::Right;
                        self.split_doc = Some(idx);
                        self.active_tab = Some(CenterTab::Doc(idx));
                    }
                }
                TabMenuOutcome::CloseEditorTerm(ti) => {
                    close_term_idx = Some(ti);
                }
                TabMenuOutcome::RenameEditorTerm(ti) => {
                    if let Some((lbl, _)) = self.editor_terminals.get(ti) {
                        self.term_rename_buf = lbl.clone();
                        self.term_rename_target = Some(TermRenameTarget::Editor(ti));
                    }
                }
                TabMenuOutcome::SplitEditorTerm => {
                    let root = self.root.clone();
                    self.open_editor_terminal(&root, &ctx_clone);
                    return;
                }
                TabMenuOutcome::RestartEditorTerm(ti) => {
                    if let Some((_, term)) = self.editor_terminals.get(ti) {
                        let prof = term.profile();
                        if let Ok(fresh) = Terminal::open_with_profile(&self.root, prof, ctx_clone.clone()) {
                            self.editor_terminals[ti].1 = fresh;
                        }
                    }
                }
                TabMenuOutcome::MoveEditorTermToPanel(ti) => {
                    if ti < self.editor_terminals.len() {
                        let moved = self.editor_terminals.remove(ti);
                        self.terminals.push(TerminalGroup {
                            panes: vec![moved],
                            active_pane: 0,
                        });
                        self.active_terminal = self.terminals.len() - 1;
                        self.show_bottom = true;
                        self.bottom_tab = BottomTab::Terminal;
                        self.term_canvas_focused = true;
                        self.editor_term_focused = false;
                        self.active_tab = if !self.editor_terminals.is_empty() {
                            Some(CenterTab::EditorTerminal(
                                ti.min(self.editor_terminals.len() - 1),
                            ))
                        } else if !self.docs.is_empty() {
                            Some(CenterTab::Doc(0))
                        } else {
                            None
                        };
                    }
                }
                TabMenuOutcome::CloseSettings => close_settings = true,
                TabMenuOutcome::CloseDiff => close_diff = true,
                TabMenuOutcome::NewFile => self.new_file(),
                TabMenuOutcome::OpenFile => {
                    let root = self.root.clone();
                    let mru = self.mru_files.clone();
                    self.overlays.open_quick_open_with_mru(&root, &mru);
                }
                TabMenuOutcome::NewEditorTerminal => {
                    let root = self.root.clone();
                    self.open_editor_terminal(&root, &ctx_clone);
                    return;
                }
                TabMenuOutcome::NewBottomTerminal => {
                    let root = self.root.clone();
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Terminal;
                    self.open_new_terminal(&root, &ctx_clone);
                    return;
                }
                TabMenuOutcome::SplitWithDir(idx_opt, dir) => {
                    self.split_direction = dir;
                    if let Some(i) = idx_opt.or_else(|| self.active_doc_index()) {
                        self.split_doc = Some(i);
                    } else {
                        self.status = "Open a file first to split the editor".into();
                    }
                }
                TabMenuOutcome::ToggleSplitOff => self.split_doc = None,
                TabMenuOutcome::NewWindow => self.open_new_window(),
                TabMenuOutcome::SetTabBarMode(mode) => self.tab_bar_mode = mode,
                TabMenuOutcome::SetEditorActionsPos(pos) => self.editor_actions_pos = pos,
                TabMenuOutcome::OpenInTerminal(dir) => {
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Terminal;
                    self.open_new_terminal(&dir, &ctx_clone);
                    return;
                }
                TabMenuOutcome::CopyText(txt) => {
                    ctx_clone.copy_text(txt);
                    self.status = "Copied to clipboard".into();
                }
                TabMenuOutcome::RevealInExplorer(path) => {
                    if let Some(parent) = path.parent() {
                        self.explorer.expanded.insert(parent.to_path_buf());
                    }
                    self.explorer.selected = Some(path);
                    self.sidebar = true;
                    self.panel = Panel::Files;
                }
                TabMenuOutcome::ConfigureTabs => self.open_settings_tab(),
            }
        }

        if let Some(ti) = close_term_idx {
            self.close_editor_terminal(ti);
            return;
        }
        if let Some(i) = close_doc_idx {
            self.close_doc(i);
            return;
        }
        if close_agents {
            self.agents_tab_open = false;
            if self.active_tab == Some(CenterTab::Agents) {
                self.active_tab = if !self.docs.is_empty() {
                    Some(CenterTab::Doc(0))
                } else if !self.editor_terminals.is_empty() {
                    Some(CenterTab::EditorTerminal(0))
                } else if self.settings_tab_open {
                    Some(CenterTab::Settings)
                } else {
                    None
                };
            }
            return;
        }
        if close_settings {
            self.settings_tab_open = false;
            if self.active_tab == Some(CenterTab::Settings) {
                self.active_tab = if !self.docs.is_empty() {
                    Some(CenterTab::Doc(0))
                } else if !self.editor_terminals.is_empty() {
                    Some(CenterTab::EditorTerminal(0))
                } else {
                    None
                };
            }
            return;
        }
        if close_diff {
            self.diff_tab = None;
            if matches!(self.active_tab, Some(CenterTab::Diff(..))) {
                self.active_tab = if !self.docs.is_empty() {
                    Some(CenterTab::Doc(0))
                } else if !self.editor_terminals.is_empty() {
                    Some(CenterTab::EditorTerminal(0))
                } else {
                    None
                };
            }
            return;
        }

        match self.active_tab.clone() {
            Some(CenterTab::EditorTerminal(ti)) if ti < self.editor_terminals.len() => {
                let mut open_url: Option<String> = None;
                let mut open_file_req: Option<(String, usize, usize)> = None;
                let mut copy_out: Option<String> = None;
                let mut do_new_term = false;
                let mut do_split_term = false;
                let mut do_kill = false;
                let mut do_clear = false;
                let mut do_restart = false;
                let mut do_move_panel = false;
                let mut do_rename = false;
                let mut paste_in: Option<String> = None;

                let full_avail = ui.available_rect_before_wrap();
                let header_h = 28.0_f32;
                let header_rect = Rect::from_min_size(
                    full_avail.min,
                    Vec2::new(full_avail.width().max(120.0), header_h),
                );
                let term_rect = Rect::from_min_max(
                    Pos2::new(full_avail.left(), header_rect.bottom()),
                    Pos2::new(
                        full_avail.right().max(full_avail.left() + 120.0),
                        full_avail.bottom().max(header_rect.bottom() + 64.0),
                    ),
                );
                ui.painter().rect_filled(header_rect, 0.0, self.palette.panel);
                ui.painter().line_segment(
                    [header_rect.left_bottom(), header_rect.right_bottom()],
                    Stroke::new(1.0_f32, self.palette.border),
                );
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(header_rect), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.add_space(10.0);
                        let (lbl, prof_icon, prof_name) = {
                            let (ref name, ref t) = self.editor_terminals[ti];
                            (
                                format!("{name} ({})", t.display_title()),
                                t.profile().icon(),
                                t.profile().label(),
                            )
                        };
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                        paint_ui_icon(
                            &ui.painter_at(ir),
                            ir.center(),
                            prof_icon,
                            self.palette.accent_bright,
                            0.85,
                        );
                        ui.label(
                            RichText::new(lbl)
                                .size(11.5)
                                .color(self.palette.text)
                                .strong(),
                        );
                        ui.label(
                            RichText::new(format!("- {prof_name}"))
                                .size(11.0)
                                .color(self.palette.muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(6.0);
                            if icon_button(
                                ui,
                                UiIcon::Trash,
                                self.palette.muted,
                                self.palette.list_hover,
                                "Kill Terminal",
                            )
                            .clicked()
                            {
                                do_kill = true;
                            }
                            if icon_button(
                                ui,
                                UiIcon::ClearAll,
                                self.palette.muted,
                                self.palette.list_hover,
                                "Clear Terminal (Ctrl+K)",
                            )
                            .clicked()
                            {
                                do_clear = true;
                            }
                            if icon_button(
                                ui,
                                UiIcon::Refresh,
                                self.palette.muted,
                                self.palette.list_hover,
                                "Restart Terminal",
                            )
                            .clicked()
                            {
                                do_restart = true;
                            }
                            if icon_button(
                                ui,
                                UiIcon::Search,
                                if self.editor_term_find_open {
                                    self.palette.accent_bright
                                } else {
                                    self.palette.muted
                                },
                                self.palette.list_hover,
                                "Find in Terminal (Ctrl+F)",
                            )
                            .clicked()
                            {
                                self.editor_term_find_open = !self.editor_term_find_open;
                                self.term_find_focus = self.editor_term_find_open;
                            }
                            if icon_button(
                                ui,
                                UiIcon::SplitHorizontal,
                                self.palette.muted,
                                self.palette.list_hover,
                                "New Terminal in Editor Area",
                            )
                            .clicked()
                            {
                                do_new_term = true;
                            }
                            if ui
                                .small_button("To Panel")
                                .on_hover_text("Move Terminal into Bottom Panel")
                                .clicked()
                            {
                                do_move_panel = true;
                            }
                        });
                    });
                });

                let mut find_total_matches = 0usize;
                let find_open = self.editor_term_find_open;
                let find_q = self.term_find_query.clone();
                let find_case = self.term_find_case;
                let find_idx = self.term_find_match_idx;
                let other_text_focused = ctx_clone.wants_keyboard_input();

                let mut actions = Vec::new();
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(term_rect), |ui| {
                    let (_, term) = &mut self.editor_terminals[ti];
                    let focused = self.editor_term_focused
                        && self.overlays.mode == OverlayMode::None
                        && !self.term_canvas_focused
                        && !find_open
                        && !other_text_focused
                        && !self.branch_switcher_open
                        && !self.about_dialog_open
                        && !self.license_dialog_open;
                    let find_params = find_open.then_some(TerminalFindParams {
                        query: &find_q,
                        case_sensitive: find_case,
                        active_match: find_idx,
                    });
                    let (acts, matches) = term.render_viewport(
                        ui,
                        ("editor_term", ti),
                        &self.palette,
                        focused,
                        true,
                        find_params,
                    );
                    find_total_matches = matches;
                    actions = acts;
                });

                if self.editor_term_find_open {
                    let find_w = 340.0_f32.min(term_rect.width() - 24.0).max(200.0);
                    let find_rect = Rect::from_min_size(
                        Pos2::new(term_rect.right() - find_w - 14.0, term_rect.top() + 6.0),
                        Vec2::new(find_w, 30.0),
                    );
                    let find_bg = if self.palette.dark {
                        Color32::BLACK
                    } else {
                        self.palette.elevated
                    };
                    ui.painter().rect_filled(find_rect, Rounding::same(4.0), find_bg);
                    ui.painter().rect_stroke(
                        find_rect,
                        Rounding::same(4.0),
                        Stroke::new(1.0_f32, self.palette.accent),
                    );
                    ui.allocate_new_ui(
                        egui::UiBuilder::new().max_rect(find_rect.shrink2(Vec2::new(6.0, 3.0))),
                        |ui| {
                            ui.horizontal_centered(|ui| {
                                let resp = ui.add(
                                    TextEdit::singleline(&mut self.term_find_query)
                                        .hint_text("Find in terminal...")
                                        .frame(false)
                                        .desired_width((find_w - 154.0).max(70.0)),
                                );
                                if self.term_find_focus {
                                    resp.request_focus();
                                    self.term_find_focus = false;
                                }
                                if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                                    self.editor_term_find_open = false;
                                    self.editor_term_focused = true;
                                }
                                if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                    if ui.input(|i| i.modifiers.shift) {
                                        self.term_find_match_idx =
                                            self.term_find_match_idx.saturating_sub(1);
                                    } else {
                                        self.term_find_match_idx =
                                            self.term_find_match_idx.saturating_add(1);
                                    }
                                }
                                let count_lbl = if self.term_find_query.is_empty() {
                                    String::new()
                                } else if find_total_matches == 0 {
                                    "No results".to_string()
                                } else {
                                    format!(
                                        "{} of {}",
                                        (self.term_find_match_idx % find_total_matches) + 1,
                                        find_total_matches
                                    )
                                };
                                if !count_lbl.is_empty() {
                                    ui.label(
                                        RichText::new(count_lbl)
                                            .size(10.5)
                                            .color(self.palette.muted),
                                    );
                                }
                                if icon_button(
                                    ui,
                                    UiIcon::CaseSensitive,
                                    if self.term_find_case {
                                        self.palette.accent_bright
                                    } else {
                                        self.palette.muted
                                    },
                                    self.palette.list_hover,
                                    "Match Case",
                                )
                                .clicked()
                                {
                                    self.term_find_case = !self.term_find_case;
                                }
                                if icon_button(
                                    ui,
                                    UiIcon::ArrowUp,
                                    self.palette.muted,
                                    self.palette.list_hover,
                                    "Previous Match",
                                )
                                .clicked()
                                {
                                    self.term_find_match_idx =
                                        self.term_find_match_idx.saturating_sub(1);
                                }
                                if icon_button(
                                    ui,
                                    UiIcon::ArrowDown,
                                    self.palette.muted,
                                    self.palette.list_hover,
                                    "Next Match",
                                )
                                .clicked()
                                {
                                    self.term_find_match_idx =
                                        self.term_find_match_idx.saturating_add(1);
                                }
                                if icon_button(
                                    ui,
                                    UiIcon::Close,
                                    self.palette.muted,
                                    self.palette.list_hover,
                                    "Close (Esc)",
                                )
                                .clicked()
                                {
                                    self.editor_term_find_open = false;
                                    self.editor_term_focused = true;
                                }
                            });
                        },
                    );
                }

                for act in actions {
                    match act {
                        TerminalViewportAction::FocusSelf => {
                            self.term_canvas_focused = false;
                            self.editor_term_focused = true;
                            ctx_clone.memory_mut(|m| {
                                if let Some(id) = m.focused() {
                                    m.surrender_focus(id);
                                }
                            });
                        }
                        TerminalViewportAction::CopyText(s) => copy_out = Some(s),
                        TerminalViewportAction::Paste(txt) => paste_in = Some(txt),
                        TerminalViewportAction::Rename => do_rename = true,
                        TerminalViewportAction::OpenUrl(u) => open_url = Some(u),
                        TerminalViewportAction::OpenFile { path, line, col } => {
                            open_file_req = Some((path, line, col));
                        }
                        TerminalViewportAction::Clear => do_clear = true,
                        TerminalViewportAction::NewTerminal => do_new_term = true,
                        TerminalViewportAction::Split => do_split_term = true,
                        TerminalViewportAction::Restart => do_restart = true,
                        TerminalViewportAction::MoveToEditor
                        | TerminalViewportAction::MoveToPanel => do_move_panel = true,
                        TerminalViewportAction::Kill => do_kill = true,
                        TerminalViewportAction::OpenFind => {
                            self.editor_term_find_open = true;
                            self.term_find_focus = true;
                        }
                    }
                }
                if let Some(txt) = paste_in {
                    self.editor_terminals[ti].1.send_paste(&txt);
                }
                if do_rename {
                    self.term_rename_buf = self.editor_terminals[ti].0.clone();
                    self.term_rename_target = Some(TermRenameTarget::Editor(ti));
                }
                if do_clear {
                    self.editor_terminals[ti].1.clear_buffer();
                }
                if let Some(txt) = copy_out {
                    ctx_clone.copy_text(txt);
                    self.push_notification(NotificationLevel::Info, "Copied terminal selection");
                }
                if let Some(u) = open_url {
                    let _ = open_external_url(&u);
                }
                if let Some((rel, l, c)) = open_file_req {
                    let target = if Path::new(&rel).is_absolute() {
                        PathBuf::from(&rel)
                    } else {
                        self.root.join(&rel)
                    };
                    if target.is_file() {
                        self.jump_to_location(&target, l, c);
                    }
                }
                if do_new_term || do_split_term {
                    let root = self.root.clone();
                    self.open_editor_terminal(&root, &ctx_clone);
                } else if do_restart {
                    let prof = self.editor_terminals[ti].1.profile();
                    if let Ok(fresh) = Terminal::open_with_profile(&self.root, prof, ctx_clone) {
                        self.editor_terminals[ti].1 = fresh;
                    }
                } else if do_move_panel {
                    let moved = self.editor_terminals.remove(ti);
                    self.terminals.push(TerminalGroup {
                        panes: vec![moved],
                        active_pane: 0,
                    });
                    self.active_terminal = self.terminals.len() - 1;
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Terminal;
                    self.term_canvas_focused = true;
                    self.editor_term_focused = false;
                    self.active_tab = if !self.editor_terminals.is_empty() {
                        Some(CenterTab::EditorTerminal(
                            ti.min(self.editor_terminals.len() - 1),
                        ))
                    } else if !self.docs.is_empty() {
                        Some(CenterTab::Doc(0))
                    } else {
                        None
                    };
                } else if do_kill {
                    self.close_editor_terminal(ti);
                }
            }
            Some(CenterTab::Agents) => {
                let detected = self.chat.detected_agents.clone();
                let selected = self.chat.selected_agent_id.clone();
                let mut page_actions = Vec::new();
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        page_actions = render_agents_page(
                            ui,
                            &mut self.agents_page_state,
                            &detected,
                            &selected,
                            &self.palette,
                            self.logos.as_ref(),
                        );
                    });
                for action in page_actions {
                    self.handle_agents_page_action(ui.ctx(), action);
                }
            }
            Some(CenterTab::Settings) => {
                self.render_settings_tab(ui);
            }
            Some(CenterTab::Diff(name, diff_body)) => {
                self.render_diff_viewer(ui, &name, &diff_body);
            }
            Some(CenterTab::Doc(idx)) if idx < self.docs.len() => {
                if let Some(sp_idx) = self.split_doc.filter(|&s| s < self.docs.len()) {
                    let avail = ui.available_size();
                    let mut close_split = false;
                    let mut next_split_doc = None;
                    match self.split_direction {
                        SplitDirection::Right => {
                            let left_w = (avail.x * 0.5).max(180.0);
                            let right_w = (avail.x - left_w - 2.0).max(180.0);
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.allocate_ui(Vec2::new(left_w, avail.y), |ui| {
                                    self.render_code_editor(ui, idx);
                                });
                                let (sep_r, _) = ui.allocate_exact_size(Vec2::new(2.0, avail.y), Sense::hover());
                                ui.painter().rect_filled(sep_r, 0.0, self.palette.border);
                                self.render_split_doc_pane(ui, sp_idx, right_w, avail.y, &mut close_split, &mut next_split_doc);
                            });
                        }
                        SplitDirection::Left => {
                            let left_w = (avail.x * 0.5).max(180.0);
                            let right_w = (avail.x - left_w - 2.0).max(180.0);
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                self.render_split_doc_pane(ui, sp_idx, left_w, avail.y, &mut close_split, &mut next_split_doc);
                                let (sep_r, _) = ui.allocate_exact_size(Vec2::new(2.0, avail.y), Sense::hover());
                                ui.painter().rect_filled(sep_r, 0.0, self.palette.border);
                                ui.allocate_ui(Vec2::new(right_w, avail.y), |ui| {
                                    self.render_code_editor(ui, idx);
                                });
                            });
                        }
                        SplitDirection::Down => {
                            let top_h = (avail.y * 0.5).max(120.0);
                            let bot_h = (avail.y - top_h - 2.0).max(120.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                ui.allocate_ui(Vec2::new(avail.x, top_h), |ui| {
                                    self.render_code_editor(ui, idx);
                                });
                                let (sep_r, _) = ui.allocate_exact_size(Vec2::new(avail.x, 2.0), Sense::hover());
                                ui.painter().rect_filled(sep_r, 0.0, self.palette.border);
                                self.render_split_doc_pane(ui, sp_idx, avail.x, bot_h, &mut close_split, &mut next_split_doc);
                            });
                        }
                        SplitDirection::Up => {
                            let top_h = (avail.y * 0.5).max(120.0);
                            let bot_h = (avail.y - top_h - 2.0).max(120.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                self.render_split_doc_pane(ui, sp_idx, avail.x, top_h, &mut close_split, &mut next_split_doc);
                                let (sep_r, _) = ui.allocate_exact_size(Vec2::new(avail.x, 2.0), Sense::hover());
                                ui.painter().rect_filled(sep_r, 0.0, self.palette.border);
                                ui.allocate_ui(Vec2::new(avail.x, bot_h), |ui| {
                                    self.render_code_editor(ui, idx);
                                });
                            });
                        }
                    }
                    if let Some(n) = next_split_doc {
                        self.split_doc = Some(n);
                    }
                    if close_split {
                        self.split_doc = None;
                    }
                } else {
                    self.render_code_editor(ui, idx);
                }
            }
            _ => self.render_watermark(ui),
        }
    }

    fn render_split_doc_pane(
        &mut self,
        ui: &mut egui::Ui,
        sp_idx: usize,
        pane_w: f32,
        pane_h: f32,
        close_split: &mut bool,
        next_split_doc: &mut Option<usize>,
    ) {
        ui.allocate_ui(Vec2::new(pane_w, pane_h), |ui| {
            ui.vertical(|ui| {
                let sp_name = self.docs[sp_idx]
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    egui::ComboBox::from_id_salt("split_editor_doc_pick")
                        .selected_text(
                            RichText::new(&sp_name)
                                .size(11.5)
                                .color(self.palette.text),
                        )
                        .show_ui(ui, |ui| {
                            for (di, d) in self.docs.iter().enumerate() {
                                let nm = d
                                    .path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy();
                                if ui.selectable_label(di == sp_idx, nm.as_ref()).clicked() {
                                    *next_split_doc = Some(di);
                                }
                            }
                        });
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.add_space(6.0);
                            if icon_button(
                                ui,
                                UiIcon::Close,
                                self.palette.muted,
                                self.palette.list_hover,
                                "Close Split Pane",
                            )
                            .clicked()
                            {
                                *close_split = true;
                            }
                        },
                    );
                });
                ui.separator();
                let sp_path = self.docs[sp_idx].path.clone();
                let ext = sp_path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                let fs_sz = self.editor_settings.font_size;
                let ww = self.editor_settings.word_wrap;
                let pal = self.palette;
                let doc_ref = &mut self.docs[sp_idx];
                let mut sp_layout = |ui: &egui::Ui, code: &str, width: f32| {
                    let w = if ww { width } else { f32::INFINITY };
                    ui.fonts(|f| {
                        f.layout_job(highlight_code_layout(
                            code,
                            ext,
                            fs_sz,
                            w,
                            &pal,
                            &[],
                        ))
                    })
                };
                ScrollArea::both()
                    .id_salt(("split_scroll", &sp_path))
                    .show(ui, |ui| {
                        let res = TextEdit::multiline(&mut doc_ref.text)
                            .code_editor()
                            .frame(false)
                            .id_salt(("split_editor", &sp_path))
                            .desired_width(ui.available_width().max(180.0))
                            .desired_rows(28)
                            .layouter(&mut sp_layout)
                            .show(ui);
                        if res.response.changed() {
                            doc_ref.dirty = true;
                            doc_ref.version = doc_ref.version.wrapping_add(1);
                        }
                    });
            });
        });
    }

    fn render_diff_viewer(&mut self, ui: &mut egui::Ui, name: &str, diff_body: &str) {
        let mut added = 0usize;
        let mut removed = 0usize;
        for line in diff_body.lines() {
            if line.starts_with('+') && !line.starts_with("+++") {
                added += 1;
            } else if line.starts_with('-') && !line.starts_with("---") {
                removed += 1;
            }
        }
        let hunk_count = crate::scm::parse_diff_hunk_offsets(diff_body).len();
        if hunk_count > 0 && self.diff_hunk_cursor >= hunk_count {
            self.diff_hunk_cursor = hunk_count - 1;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new(format!("Diff: {name}"))
                    .size(12.5)
                    .color(if self.palette.dark {
                        Color32::WHITE
                    } else {
                        self.palette.text
                    })
                    .strong(),
            );
            ui.label(
                RichText::new(format!("+{added}"))
                    .monospace()
                    .size(11.5)
                    .color(Color32::from_rgb(74, 222, 128)),
            );
            ui.label(
                RichText::new(format!("-{removed}"))
                    .monospace()
                    .size(11.5)
                    .color(Color32::from_rgb(248, 113, 113)),
            );
            if hunk_count > 0 {
                ui.add_space(6.0);
                if ui.small_button("Prev Change (Shift+F7)").clicked() {
                    self.diff_hunk_cursor =
                        crate::scm::next_hunk_index(self.diff_hunk_cursor, hunk_count, false);
                    self.diff_scroll_to_hunk = true;
                }
                if ui.small_button("Next Change (F7)").clicked() {
                    self.diff_hunk_cursor =
                        crate::scm::next_hunk_index(self.diff_hunk_cursor, hunk_count, true);
                    self.diff_scroll_to_hunk = true;
                }
                ui.label(
                    RichText::new(format!("Hunk {}/{}", self.diff_hunk_cursor + 1, hunk_count))
                        .size(11.0)
                        .color(self.palette.muted),
                );
                if ui.small_button("Stage Hunk").clicked() {
                    if let Some(patch) =
                        crate::scm::extract_diff_hunk_patch(diff_body, self.diff_hunk_cursor)
                    {
                        let root = self.root.clone();
                        let ctx_c = ui.ctx().clone();
                        self.git_busy_label = "Staging hunk...".into();
                        self.git_action_job = Some(background(&ctx_c, move || {
                            git_apply_patch(root, &patch, &["apply", "--cached", "--unidiff-zero", "-"])
                        }));
                    }
                }
                if ui.small_button("Revert Hunk").clicked() {
                    if let Some(patch) =
                        crate::scm::extract_diff_hunk_patch(diff_body, self.diff_hunk_cursor)
                    {
                        let root = self.root.clone();
                        let ctx_c = ui.ctx().clone();
                        self.git_busy_label = "Reverting hunk...".into();
                        self.git_action_job = Some(background(&ctx_c, move || {
                            git_apply_patch(root, &patch, &["apply", "-R", "--unidiff-zero", "-"])
                        }));
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                let candidate = self.root.join(name);
                if candidate.is_file() && ui.small_button("Open File").clicked() {
                    let _ = self.open_file(&candidate);
                }
                ui.selectable_value(&mut self.diff_side_by_side, true, "Side-by-Side");
                ui.selectable_value(&mut self.diff_side_by_side, false, "Unified");
            });
        });
        ui.separator();

        let add_bg = if self.palette.dark {
            Color32::from_rgb(16, 41, 27)
        } else {
            Color32::from_rgb(220, 252, 231)
        };
        let del_bg = if self.palette.dark {
            Color32::from_rgb(50, 18, 24)
        } else {
            Color32::from_rgb(254, 226, 226)
        };
        let hunk_bg = if self.palette.dark {
            Color32::from_rgb(29, 14, 54)
        } else {
            Color32::from_rgb(237, 233, 254)
        };
        let add_fg = Color32::from_rgb(74, 222, 128);
        let del_fg = Color32::from_rgb(248, 113, 113);

        if self.diff_side_by_side {
            type DiffSpanRow = (Option<Color32>, Color32, Vec<(String, Option<Color32>)>);
            let mut left_lines: Vec<DiffSpanRow> = Vec::new();
            let mut right_lines: Vec<DiffSpanRow> = Vec::new();
            let raw_lines: Vec<&str> = diff_body.lines().collect();
            let mut i = 0usize;
            let mut lnum = 1usize;
            let mut rnum = 1usize;
            let del_word_bg = Color32::from_rgba_unmultiplied(248, 113, 113, 60);
            let add_word_bg = Color32::from_rgba_unmultiplied(74, 222, 128, 60);
            while i < raw_lines.len() {
                let line = raw_lines[i];
                if line.starts_with("@@") {
                    if let Some((ls, rs)) = parse_hunk_starts(line) {
                        lnum = ls;
                        rnum = rs;
                    }
                    left_lines.push((
                        Some(hunk_bg),
                        self.palette.accent_bright,
                        vec![(line.to_string(), None)],
                    ));
                    right_lines.push((
                        Some(hunk_bg),
                        self.palette.accent_bright,
                        vec![(line.to_string(), None)],
                    ));
                    i += 1;
                } else if line.starts_with('-') && !line.starts_with("---") {
                    let mut dels = Vec::new();
                    while i < raw_lines.len()
                        && raw_lines[i].starts_with('-')
                        && !raw_lines[i].starts_with("---")
                    {
                        dels.push((lnum, raw_lines[i]));
                        lnum += 1;
                        i += 1;
                    }
                    let mut adds = Vec::new();
                    while i < raw_lines.len()
                        && raw_lines[i].starts_with('+')
                        && !raw_lines[i].starts_with("+++")
                    {
                        adds.push((rnum, raw_lines[i]));
                        rnum += 1;
                        i += 1;
                    }
                    let pairs = dels.len().max(adds.len());
                    for k in 0..pairs {
                        match (dels.get(k), adds.get(k)) {
                            (Some((ln, dl)), Some((rn, al))) => {
                                let ops = dardcor_buffer::FastDiff::inline_word_diff(
                                    dl.strip_prefix('-').unwrap_or(dl),
                                    al.strip_prefix('+').unwrap_or(al),
                                );
                                let mut lspans = vec![(format!("{ln:>4} -"), None)];
                                let mut rspans = vec![(format!("{rn:>4} +"), None)];
                                for op in ops {
                                    match op {
                                        dardcor_buffer::DiffOperation::Equal(t) => {
                                            lspans.push((t.clone(), None));
                                            rspans.push((t, None));
                                        }
                                        dardcor_buffer::DiffOperation::Delete(t) => {
                                            lspans.push((t, Some(del_word_bg)));
                                        }
                                        dardcor_buffer::DiffOperation::Insert(t) => {
                                            rspans.push((t, Some(add_word_bg)));
                                        }
                                    }
                                }
                                left_lines.push((Some(del_bg), del_fg, lspans));
                                right_lines.push((Some(add_bg), add_fg, rspans));
                            }
                            (Some((ln, dl)), None) => {
                                left_lines.push((
                                    Some(del_bg),
                                    del_fg,
                                    vec![(format!("{ln:>4} {dl}"), None)],
                                ));
                                right_lines.push((None, self.palette.muted, Vec::new()));
                            }
                            (None, Some((rn, al))) => {
                                left_lines.push((None, self.palette.muted, Vec::new()));
                                right_lines.push((
                                    Some(add_bg),
                                    add_fg,
                                    vec![(format!("{rn:>4} {al}"), None)],
                                ));
                            }
                            (None, None) => {}
                        }
                    }
                } else if line.starts_with('+') && !line.starts_with("+++") {
                    left_lines.push((None, self.palette.muted, Vec::new()));
                    right_lines.push((
                        Some(add_bg),
                        add_fg,
                        vec![(format!("{rnum:>4} {line}"), None)],
                    ));
                    rnum += 1;
                    i += 1;
                } else {
                    let is_hdr = line.starts_with("---")
                        || line.starts_with("+++")
                        || line.starts_with("diff ")
                        || line.starts_with("index ");
                    if is_hdr {
                        left_lines.push((None, self.palette.muted, vec![(line.to_string(), None)]));
                        right_lines.push((None, self.palette.muted, vec![(line.to_string(), None)]));
                    } else {
                        left_lines.push((
                            None,
                            self.palette.text,
                            vec![(format!("{lnum:>4} {line}"), None)],
                        ));
                        right_lines.push((
                            None,
                            self.palette.text,
                            vec![(format!("{rnum:>4} {line}"), None)],
                        ));
                        lnum += 1;
                        rnum += 1;
                    }
                    i += 1;
                }
            }
            ScrollArea::both().id_salt("diff_sbs_scroll").show(ui, |ui| {
                ui.columns(2, |cols| {
                    for (bg, fg, spans) in &left_lines {
                        paint_diff_line_spans(&mut cols[0], *bg, *fg, spans);
                    }
                    for (bg, fg, spans) in &right_lines {
                        paint_diff_line_spans(&mut cols[1], *bg, *fg, spans);
                    }
                });
            });
        } else {
            ScrollArea::both().id_salt("diff_unified_scroll").show(ui, |ui| {
                for line in diff_body.lines() {
                    let (bg, fg) = if line.starts_with('+') && !line.starts_with("+++") {
                        (Some(add_bg), add_fg)
                    } else if line.starts_with('-') && !line.starts_with("---") {
                        (Some(del_bg), del_fg)
                    } else if line.starts_with("@@") {
                        (Some(hunk_bg), self.palette.accent_bright)
                    } else {
                        (None, self.palette.text)
                    };
                    paint_diff_line(ui, bg, fg, line);
                }
            });
        }
    }

    fn render_settings_tab(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        ScrollArea::vertical().id_salt("settings_tab_scroll").show(ui, |ui| {
            egui::Frame::none()
                .inner_margin(egui::Margin::symmetric(24.0, 18.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Settings")
                                    .size(20.0)
                                    .color(if self.palette.dark {
                                        Color32::WHITE
                                    } else {
                                        self.palette.text
                                    })
                                    .strong(),
                            );
                            ui.label(
                                RichText::new("Persisted automatically to ~/.dardcor-code/settings.json")
                                    .size(11.5)
                                    .color(self.palette.muted),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.selectable_value(
                                &mut self.settings_subtab,
                                SettingsSubTab::Json,
                                "settings.json",
                            );
                            ui.selectable_value(
                                &mut self.settings_subtab,
                                SettingsSubTab::Languages,
                                "Languages",
                            );
                            ui.selectable_value(
                                &mut self.settings_subtab,
                                SettingsSubTab::Shortcuts,
                                "Keyboard Shortcuts",
                            );
                            ui.selectable_value(
                                &mut self.settings_subtab,
                                SettingsSubTab::General,
                                "User Settings",
                            );
                        });
                    });
                    ui.add_space(10.0);

                    ui.add(
                        TextEdit::singleline(&mut self.settings_search)
                            .hint_text("Search settings or keyboard shortcuts...")
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(12.0);
                    let sq = self.settings_search.trim().to_ascii_lowercase();

                    match self.settings_subtab {
                        SettingsSubTab::General => {
                            if sq.is_empty()
                                || "text editor font size tab minimap line numbers word wrap auto save"
                                    .contains(&sq)
                            {
                                egui::Frame::none()
                                    .fill(self.palette.elevated)
                                    .stroke(Stroke::new(1.0_f32, self.palette.border))
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(egui::Margin::same(16.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("TEXT EDITOR")
                                                .size(11.0)
                                                .color(self.palette.accent_bright)
                                                .strong(),
                                        );
                                        ui.add_space(8.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("Font Size")
                                                    .size(12.5)
                                                    .color(self.palette.text),
                                            );
                                            if ui
                                                .add(
                                                    egui::Slider::new(
                                                        &mut self.editor_settings.font_size,
                                                        10.0..=22.0,
                                                    )
                                                    .step_by(1.0)
                                                    .suffix(" px"),
                                                )
                                                .changed()
                                            {
                                                changed = true;
                                            }
                                        });
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new("Tab Size")
                                                    .size(12.5)
                                                    .color(self.palette.text),
                                            );
                                            if ui
                                                .selectable_value(
                                                    &mut self.editor_settings.tab_size,
                                                    2,
                                                    "2 Spaces",
                                                )
                                                .clicked()
                                                || ui
                                                    .selectable_value(
                                                        &mut self.editor_settings.tab_size,
                                                        4,
                                                        "4 Spaces",
                                                    )
                                                    .clicked()
                                            {
                                                changed = true;
                                            }
                                        });
                                        ui.add_space(6.0);
                                        if ui
                                            .checkbox(
                                                &mut self.editor_settings.show_minimap,
                                                "Show Minimap",
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                        if ui
                                            .checkbox(
                                                &mut self.editor_settings.show_line_numbers,
                                                "Show Line Numbers",
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                        if ui
                                            .checkbox(
                                                &mut self.editor_settings.show_indent_guides,
                                                "Show Indent Guides",
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                        if ui
                                            .checkbox(
                                                &mut self.editor_settings.render_whitespace,
                                                "Render Whitespace",
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                        if ui
                                            .checkbox(
                                                &mut self.editor_settings.word_wrap,
                                                "Word Wrap",
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                        if ui
                                            .checkbox(
                                                &mut self.editor_settings.auto_save,
                                                "Auto Save on Edit",
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                    });
                                ui.add_space(12.0);
                            }

                            if sq.is_empty()
                                || "workbench layout sidebar chat panel terminal".contains(&sq)
                            {
                                egui::Frame::none()
                                    .fill(self.palette.elevated)
                                    .stroke(Stroke::new(1.0_f32, self.palette.border))
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(egui::Margin::same(16.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("WORKBENCH LAYOUT")
                                                .size(11.0)
                                                .color(self.palette.accent_bright)
                                                .strong(),
                                        );
                                        ui.add_space(8.0);
                                        if ui
                                            .checkbox(&mut self.sidebar, "Show Primary Side Bar")
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                        if ui
                                            .checkbox(
                                                &mut self.chat_visible,
                                                "Show Secondary Side Bar (Dardcor AI Chat)",
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                        if ui
                                            .checkbox(
                                                &mut self.show_bottom,
                                                "Show Bottom Panel (Terminal / Problems / Output)",
                                            )
                                            .changed()
                                        {
                                            changed = true;
                                        }
                                    });
                                ui.add_space(12.0);
                            }

                            egui::Frame::none()
                                .fill(self.palette.elevated)
                                .stroke(Stroke::new(1.0_f32, self.palette.border))
                                .rounding(Rounding::same(8.0))
                                .inner_margin(egui::Margin::same(16.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "WORKBENCH COLOR THEME ({})",
                                            dardcor_extensions::THEMES.len()
                                        ))
                                        .size(11.0)
                                        .color(self.palette.accent_bright)
                                        .strong(),
                                    );
                                    ui.add_space(8.0);
                                    ui.horizontal_wrapped(|ui| {
                                        for t in dardcor_extensions::THEMES {
                                            if !sq.is_empty()
                                                && !t.name.to_ascii_lowercase().contains(&sq)
                                                && !"theme color".contains(&sq)
                                            {
                                                continue;
                                            }
                                            if ui
                                                .selectable_label(self.palette.name == t.name, t.name)
                                                .clicked()
                                            {
                                                self.palette = ThemePalette::from_theme(t);
                                                apply_palette(ui.ctx(), &self.palette);
                                                changed = true;
                                            }
                                        }
                                    });
                                });
                        }
                        SettingsSubTab::Languages => {
                            ui.label(
                                RichText::new(
                                    "Built-in VS Code language associations. The search box above filters by name, id, suffix, or filename.",
                                )
                                .size(11.5)
                                .color(self.palette.muted),
                            );
                            ui.add_space(8.0);
                            let mut any_shown = false;
                            for lang in dardcor_extensions::LANGUAGES {
                                let matches_query = sq.is_empty()
                                    || lang.id.to_ascii_lowercase().contains(&sq)
                                    || lang.name.to_ascii_lowercase().contains(&sq)
                                    || lang
                                        .suffixes
                                        .iter()
                                        .any(|s| s.to_ascii_lowercase().contains(&sq))
                                    || lang
                                        .filenames
                                        .iter()
                                        .any(|s| s.to_ascii_lowercase().contains(&sq))
                                    || lang
                                        .filename_patterns
                                        .iter()
                                        .any(|s| s.to_ascii_lowercase().contains(&sq));
                                if !matches_query {
                                    continue;
                                }
                                any_shown = true;
                                let lang_ext_id = format!("vscode:{}", lang.id);
                                let enabled = self
                                    .extensions_panel_state
                                    .is_extension_enabled(&lang_ext_id);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let suffix_preview = if lang.suffixes.is_empty() {
                                        String::new()
                                    } else {
                                        let joined = lang.suffixes.join(", ");
                                        if joined.chars().count() > 42 {
                                            format!(
                                                "{}...",
                                                joined.chars().take(41).collect::<String>()
                                            )
                                        } else {
                                            joined
                                        }
                                    };
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(lang.name)
                                                .size(12.0)
                                                .color(self.palette.text)
                                                .strong(),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{} {}",
                                                lang.id, suffix_preview
                                            ))
                                            .size(10.5)
                                            .color(self.palette.muted),
                                        );
                                        if !lang.first_line.is_empty() {
                                            ui.label(
                                                RichText::new(format!(
                                                    "First line: {}",
                                                    lang.first_line
                                                ))
                                                .size(10.0)
                                                .color(self.palette.muted),
                                            );
                                        }
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(if enabled {
                                                            "Disable"
                                                        } else {
                                                            "Enable"
                                                        })
                                                        .size(10.5),
                                                    )
                                                    .min_size(Vec2::new(68.0, 22.0)),
                                                )
                                                .clicked()
                                            {
                                                self.extensions_panel_state
                                                    .toggle_extension_enabled(&lang_ext_id);
                                            }
                                        },
                                    );
                                });
                                ui.separator();
                            }
                            if !any_shown {
                                ui.label(
                                    RichText::new("Tidak ada bahasa yang cocok.")
                                        .size(11.5)
                                        .color(self.palette.muted),
                                );
                            }
                        }
                        SettingsSubTab::Shortcuts => {
                            if let Some(target_cmd) = self.rebind_target.clone() {
                                let captured = ui.ctx().input(|i| {
                                    if i.key_pressed(Key::Escape) {
                                        return Some(String::new());
                                    }
                                    for ev in &i.events {
                                        if let egui::Event::Key {
                                            key,
                                            pressed: true,
                                            modifiers,
                                            ..
                                        } = ev
                                        {
                                            let mut parts = Vec::new();
                                            if modifiers.ctrl || modifiers.command {
                                                parts.push("Ctrl".to_string());
                                            }
                                            if modifiers.shift {
                                                parts.push("Shift".to_string());
                                            }
                                            if modifiers.alt {
                                                parts.push("Alt".to_string());
                                            }
                                            parts.push(format!("{key:?}"));
                                            return Some(parts.join("+"));
                                        }
                                    }
                                    None
                                });
                                if let Some(new_keys) = captured {
                                    if !new_keys.is_empty() {
                                        if let Some(entry) = self
                                            .keybindings
                                            .iter_mut()
                                            .find(|e| e.command == target_cmd)
                                        {
                                            entry.keys = new_keys;
                                        }
                                        persist_user_keybindings(&self.keybindings);
                                    }
                                    self.rebind_target = None;
                                }
                            }
                            egui::Frame::none()
                                .fill(self.palette.elevated)
                                .stroke(Stroke::new(1.0_f32, self.palette.border))
                                .rounding(Rounding::same(8.0))
                                .inner_margin(egui::Margin::same(14.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("Persisted to ~/.dardcor-code/keybindings.json")
                                                .size(11.0)
                                                .color(self.palette.muted),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("Reset All").clicked() {
                                                    self.keybindings = default_keybindings();
                                                    persist_user_keybindings(&self.keybindings);
                                                }
                                            },
                                        );
                                    });
                                    ui.add_space(6.0);
                                    let mut reset_cmd: Option<String> = None;
                                    let mut start_rebind: Option<String> = None;
                                    let snapshot = self.keybindings.clone();
                                    for entry in &snapshot {
                                        if !sq.is_empty()
                                            && !entry.command.to_ascii_lowercase().contains(&sq)
                                            && !entry.keys.to_ascii_lowercase().contains(&sq)
                                        {
                                            continue;
                                        }
                                        let dup_count =
                                            find_duplicate_keybinding(&snapshot, &entry.keys);
                                        let is_rebinding =
                                            self.rebind_target.as_deref() == Some(&entry.command);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(&entry.command)
                                                    .size(12.0)
                                                    .color(self.palette.text),
                                            );
                                            if dup_count > 1 {
                                                ui.label(
                                                    RichText::new("Conflict")
                                                        .size(10.5)
                                                        .color(Color32::from_rgb(245, 158, 11))
                                                        .strong(),
                                                );
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if entry.keys != entry.default_keys
                                                        && ui.small_button("Reset").clicked()
                                                    {
                                                        reset_cmd = Some(entry.command.clone());
                                                    }
                                                    let btn_lbl = if is_rebinding {
                                                        "Press key... (Esc)".to_string()
                                                    } else {
                                                        entry.keys.clone()
                                                    };
                                                    if ui
                                                        .small_button(
                                                            RichText::new(btn_lbl)
                                                                .monospace()
                                                                .size(11.0)
                                                                .color(if is_rebinding {
                                                                    Color32::from_rgb(245, 158, 11)
                                                                } else {
                                                                    self.palette.accent_bright
                                                                }),
                                                        )
                                                        .clicked()
                                                    {
                                                        start_rebind = Some(entry.command.clone());
                                                    }
                                                },
                                            );
                                        });
                                        ui.separator();
                                    }
                                    if let Some(cmd) = reset_cmd {
                                        if let Some(entry) =
                                            self.keybindings.iter_mut().find(|e| e.command == cmd)
                                        {
                                            entry.keys = entry.default_keys.clone();
                                        }
                                        persist_user_keybindings(&self.keybindings);
                                    }
                                    if let Some(cmd) = start_rebind {
                                        self.rebind_target = Some(cmd);
                                    }
                                });
                        }
                        SettingsSubTab::Json => {
                            ui.add(
                                TextEdit::multiline(&mut self.settings_json_buf)
                                    .code_editor()
                                    .desired_rows(16)
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if ui.button("Apply & Save settings.json").clicked() {
                                    match serde_json::from_str::<serde_json::Value>(
                                        &self.settings_json_buf,
                                    ) {
                                        Ok(val) => {
                                            if let Some(fs_v) =
                                                val.get("editor.fontSize").and_then(|v| v.as_f64())
                                            {
                                                self.editor_settings.font_size =
                                                    (fs_v as f32).clamp(10.0, 24.0);
                                            }
                                            if let Some(ts_v) =
                                                val.get("editor.tabSize").and_then(|v| v.as_u64())
                                            {
                                                self.editor_settings.tab_size =
                                                    if ts_v == 2 { 2 } else { 4 };
                                            }
                                            if let Some(v) =
                                                val.get("editor.wordWrap").and_then(|v| v.as_bool())
                                            {
                                                self.editor_settings.word_wrap = v;
                                            }
                                            if let Some(v) = val
                                                .get("editor.minimap.enabled")
                                                .and_then(|v| v.as_bool())
                                            {
                                                self.editor_settings.show_minimap = v;
                                            }
                                            if let Some(v) = val
                                                .get("editor.lineNumbers")
                                                .and_then(|v| v.as_bool())
                                            {
                                                self.editor_settings.show_line_numbers = v;
                                            }
                                            if let Some(v) =
                                                val.get("files.autoSave").and_then(|v| v.as_bool())
                                            {
                                                self.editor_settings.auto_save = v;
                                            }
                                            if let Some(tn) = val
                                                .get("workbench.colorTheme")
                                                .and_then(|v| v.as_str())
                                            {
                                                let migrated = dardcor_extensions::migrate_theme_id(tn);
                                                if let Some(t) = dardcor_extensions::THEMES
                                                    .iter()
                                                    .find(|t| t.name == migrated)
                                                {
                                                    self.palette = ThemePalette::from_theme(t);
                                                    apply_palette(ui.ctx(), &self.palette);
                                                }
                                            }
                                            changed = true;
                                            self.push_notification(
                                                NotificationLevel::Success,
                                                "Applied settings.json",
                                            );
                                        }
                                        Err(e) => self.push_notification(
                                            NotificationLevel::Error,
                                            format!("Invalid JSON: {e}"),
                                        ),
                                    }
                                }
                                if ui.button("Reset to Defaults").clicked() {
                                    self.editor_settings = EditorSettings::default();
                                    self.palette = ThemePalette::dardcor_default();
                                    apply_palette(ui.ctx(), &self.palette);
                                    changed = true;
                                }
                            });
                        }
                    }
                });
        });
        if changed {
            self.persist_settings();
        }
    }

    fn render_watermark(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_size();
        let keycap_bg = self.palette.elevated;
        let keycap_border = self.palette.border;
        let keycap_fg = self.palette.text;
        let mut open_ws: Option<PathBuf> = None;

        let bg_rect = ui.available_rect_before_wrap();
        let bg_resp = ui.interact(
            bg_rect,
            ui.make_persistent_id("editor_watermark_bg"),
            Sense::click(),
        );
        let ctx_w = ui.ctx().clone();
        let root_w = self.root.clone();
        let mut wm_outcome: Option<TabMenuOutcome> = None;
        bg_resp.context_menu(|ui| {
            render_editor_tab_context_menu(
                ui,
                TabMenuTarget::Empty,
                None,
                &root_w,
                false,
                &mut wm_outcome,
            );
        });
        if let Some(outcome) = wm_outcome {
            match outcome {
                TabMenuOutcome::NewFile => self.new_file(),
                TabMenuOutcome::OpenFile => {
                    let mru = self.mru_files.clone();
                    self.overlays.open_quick_open_with_mru(&root_w, &mru);
                }
                TabMenuOutcome::NewEditorTerminal => {
                    self.open_editor_terminal(&root_w, &ctx_w);
                    return;
                }
                TabMenuOutcome::NewBottomTerminal => {
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Terminal;
                    self.open_new_terminal(&root_w, &ctx_w);
                    return;
                }
                TabMenuOutcome::NewWindow => self.open_new_window(),
                TabMenuOutcome::SetTabBarMode(mode) => self.tab_bar_mode = mode,
                TabMenuOutcome::SetEditorActionsPos(pos) => self.editor_actions_pos = pos,
                TabMenuOutcome::SplitWithDir(_, dir) => {
                    self.split_direction = dir;
                }
                TabMenuOutcome::ConfigureTabs => self.open_settings_tab(),
                _ => {}
            }
        }

        ui.vertical_centered(|ui| {
            ui.add_space((avail.y * 0.14).max(16.0));
            if let Some(tex) = &self.logos {
                let logo_sz = avail.x.min(avail.y).mul_add(0.45, 0.0).clamp(110.0, 220.0);
                ui.add(egui::Image::new(&tex.watermark).fit_to_exact_size(Vec2::splat(logo_sz)));
            } else {
                ui.label(
                    RichText::new("DARDCOR CODE")
                        .size(28.0)
                        .color(self.palette.accent_bright)
                        .strong(),
                );
            }
            ui.add_space(24.0);
            for (idx, (action, keys)) in [
                ("Open Chat", &["Ctrl", "Alt", "I"][..]),
                ("Show All Commands", &["Ctrl", "Shift", "P"][..]),
                ("Toggle Terminal", &["Ctrl", "`"][..]),
                ("Open Model Router", &["Ctrl", "Shift", "R"][..]),
            ]
            .iter()
            .enumerate()
            {
                ui.horizontal(|ui| {
                    let row_w = 320.0;
                    let pad = ((ui.available_width() - row_w) * 0.5).max(8.0);
                    ui.add_space(pad);
                    ui.allocate_ui(Vec2::new(150.0, 22.0), |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let lbl_resp = ui.add(
                                egui::Label::new(
                                    RichText::new(*action).size(12.5).color(self.palette.muted),
                                )
                                .sense(Sense::click()),
                            );
                            if lbl_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if lbl_resp.clicked() {
                                match idx {
                                    0 => {
                                        self.chat_visible = true;
                                        self.chat.focus_input = true;
                                    }
                                    1 => {
                                        let root = self.root.clone();
                                        self.overlays.open(OverlayMode::CommandPalette, &root);
                                    }
                                    2 => {
                                        self.show_bottom = true;
                                        self.bottom_tab = BottomTab::Terminal;
                                    }
                                    _ => self.open_agents_tab(),
                                }
                            }
                        });
                    });
                    ui.add_space(12.0);
                    for (ki, k) in keys.iter().enumerate() {
                        if ki > 0 {
                            ui.label(RichText::new("+").size(11.0).color(self.palette.muted));
                        }
                        egui::Frame::none()
                            .fill(keycap_bg)
                            .stroke(Stroke::new(1.0_f32, keycap_border))
                            .rounding(Rounding::same(3.0))
                            .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                            .show(ui, |ui| {
                                ui.label(RichText::new(*k).size(11.0).color(keycap_fg));
                            });
                    }
                });
                ui.add_space(6.0);
            }

            ui.add_space(14.0);
            ui.label(
                RichText::new("START")
                    .size(10.5)
                    .color(self.palette.muted)
                    .strong(),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let row_w = 420.0;
                let pad = ((ui.available_width() - row_w) * 0.5).max(8.0);
                ui.add_space(pad);
                if ui
                    .selectable_label(
                        false,
                        RichText::new("New File...")
                            .size(12.0)
                            .color(self.palette.accent_bright),
                    )
                    .clicked()
                {
                    self.new_file();
                }
                if ui
                    .selectable_label(
                        false,
                        RichText::new("Open File...")
                            .size(12.0)
                            .color(self.palette.accent_bright),
                    )
                    .clicked()
                {
                    let mru = self.mru_files.clone();
                    let root = self.root.clone();
                    self.overlays.open_quick_open_with_mru(&root, &mru);
                }
                if ui
                    .selectable_label(
                        false,
                        RichText::new("Open Folder...")
                            .size(12.0)
                            .color(self.palette.accent_bright),
                    )
                    .clicked()
                {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        open_ws = Some(dir);
                    }
                }
                if ui
                    .selectable_label(
                        false,
                        RichText::new("Clone Git Repository...")
                            .size(12.0)
                            .color(self.palette.accent_bright),
                    )
                    .clicked()
                {
                    let root = self.root.clone();
                    self.overlays.open(OverlayMode::CommandPalette, &root);
                }
            });

            if self.recent_workspaces.len() > 1 {
                ui.add_space(16.0);
                ui.label(
                    RichText::new("RECENT WORKSPACES")
                        .size(10.5)
                        .color(self.palette.muted)
                        .strong(),
                );
                ui.add_space(4.0);
                for ws in self.recent_workspaces.iter().take(4) {
                    if ws == &self.root {
                        continue;
                    }
                    let nm = ws
                        .file_name()
                        .unwrap_or(ws.as_os_str())
                        .to_string_lossy()
                        .into_owned();
                    if ui
                        .selectable_label(
                            false,
                            RichText::new(format!("{nm}  ({})", ws.display()))
                                .size(11.5)
                                .color(self.palette.accent_bright),
                        )
                        .clicked()
                    {
                        open_ws = Some(ws.clone());
                    }
                }
            }
        });

        if let Some(ws) = open_ws {
            self.change_workspace(&ws);
        }
    }

    fn render_code_editor(&mut self, ui: &mut egui::Ui, doc_idx: usize) {
        let doc_path_full = self.docs[doc_idx].path.clone();
        let rel_segments: Vec<String> = doc_path_full
            .strip_prefix(&self.root)
            .unwrap_or(&doc_path_full)
            .iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        let (active_line, _) = cursor_line_col(&self.docs[doc_idx].text, self.cursor);
        let enclosing_sym = self
            .outline
            .iter()
            .rev()
            .find(|s| s.line <= active_line)
            .cloned();

        let mut bc_jump_line: Option<usize> = None;
        let mut bc_expand_dir: Option<PathBuf> = None;

        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            let mut accum = self.root.clone();
            for (si, seg) in rel_segments.iter().enumerate() {
                if si > 0 {
                    let (cr, _) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::hover());
                    paint_ui_icon(
                        &ui.painter_at(cr),
                        cr.center(),
                        UiIcon::ChevronRight,
                        self.palette.muted,
                        0.68,
                    );
                }
                accum = accum.join(seg);
                let is_last = si + 1 == rel_segments.len();
                if is_last {
                    let (fr, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                    paint_file_icon(&ui.painter_at(fr), fr.center(), seg);
                    ui.label(
                        RichText::new(seg)
                            .size(11.5)
                            .color(if self.palette.dark {
                                Color32::WHITE
                            } else {
                                self.palette.text
                            }),
                    );
                } else if ui
                    .selectable_label(
                        false,
                        RichText::new(seg).size(11.5).color(self.palette.muted),
                    )
                    .clicked()
                {
                    bc_expand_dir = Some(accum.clone());
                }
            }
            if !self.outline.is_empty() {
                let (cr, _) = ui.allocate_exact_size(Vec2::splat(11.0), Sense::hover());
                paint_ui_icon(
                    &ui.painter_at(cr),
                    cr.center(),
                    UiIcon::ChevronRight,
                    self.palette.muted,
                    0.68,
                );
                let sym_lbl = enclosing_sym
                    .as_ref()
                    .map(|s| s.name.as_str())
                    .unwrap_or("Symbols");
                ui.menu_button(
                    RichText::new(sym_lbl)
                        .size(11.5)
                        .color(self.palette.accent_bright),
                    |ui| {
                        ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                            for sym in &self.outline {
                                if ui
                                    .button(format!("{}  (Ln {})", sym.name, sym.line))
                                    .clicked()
                                {
                                    bc_jump_line = Some(sym.line);
                                    ui.close_menu();
                                }
                            }
                        });
                    },
                );
            }
        });
        ui.add_space(2.0);

        if let Some(dir) = bc_expand_dir {
            self.sidebar = true;
            self.panel = Panel::Files;
            self.explorer.expanded.insert(dir.clone());
            self.explorer.selected = Some(dir);
            self.explorer.refresh_all(&self.root);
        }
        if let Some(line) = bc_jump_line {
            let offset: usize = self.docs[doc_idx]
                .text
                .split_inclusive('\n')
                .take(line.saturating_sub(1))
                .map(|s| s.chars().count())
                .sum();
            self.selection = Some((offset, offset));
        }

        if self.find_open {
            let matches = self.find_all_offsets(doc_idx);
            let total_matches = matches.len();
            let current_idx = if total_matches == 0 {
                0
            } else {
                matches
                    .iter()
                    .position(|&(s, _)| s >= self.find_offset.saturating_sub(self.find.len()))
                    .map(|i| i + 1)
                    .unwrap_or(1)
            };
            egui::Frame::none()
                .fill(self.palette.elevated)
                .stroke(Stroke::new(1.0_f32, self.palette.accent))
                .rounding(Rounding::same(5.0))
                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                .outer_margin(egui::Margin::symmetric(10.0, 4.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Find").size(11.5).color(self.palette.muted));
                        let find_resp = ui.add(
                            TextEdit::singleline(&mut self.find)
                                .hint_text("Find in file...")
                                .desired_width(150.0),
                        );
                        if self.find_focus_req {
                            find_resp.request_focus();
                            self.find_focus_req = false;
                        }
                        if find_resp.changed() {
                            self.find_offset = 0;
                        }
                        if find_resp.has_focus() || find_resp.lost_focus() {
                            if ui.input(|i| i.key_pressed(Key::Escape)) {
                                self.find_open = false;
                            } else if ui.input(|i| i.key_pressed(Key::Enter)) {
                                if ui.input(|i| i.modifiers.shift) {
                                    self.find_prev();
                                } else {
                                    self.find_next();
                                }
                                find_resp.request_focus();
                            }
                        }
                        if icon_button(
                            ui,
                            UiIcon::CaseSensitive,
                            if self.find_case_sensitive {
                                self.palette.accent_bright
                            } else {
                                self.palette.muted
                            },
                            self.palette.list_hover,
                            "Match Case",
                        )
                        .clicked()
                        {
                            self.find_case_sensitive = !self.find_case_sensitive;
                            self.find_offset = 0;
                        }
                        if icon_button(
                            ui,
                            UiIcon::WholeWord,
                            if self.find_whole_word {
                                self.palette.accent_bright
                            } else {
                                self.palette.muted
                            },
                            self.palette.list_hover,
                            "Match Whole Word",
                        )
                        .clicked()
                        {
                            self.find_whole_word = !self.find_whole_word;
                            self.find_offset = 0;
                        }
                        if icon_button(
                            ui,
                            UiIcon::Regex,
                            if self.find_use_regex {
                                self.palette.accent_bright
                            } else {
                                self.palette.muted
                            },
                            self.palette.list_hover,
                            "Use Regular Expression",
                        )
                        .clicked()
                        {
                            self.find_use_regex = !self.find_use_regex;
                            self.find_offset = 0;
                        }
                        if ui
                            .selectable_label(
                                self.find_preserve_case,
                                RichText::new("AB").size(10.5).monospace(),
                            )
                            .on_hover_text("Preserve Case")
                            .clicked()
                        {
                            self.find_preserve_case = !self.find_preserve_case;
                        }
                        if ui
                            .selectable_label(
                                self.find_in_selection,
                                RichText::new("Sel").size(10.5).monospace(),
                            )
                            .on_hover_text("Find in Selection")
                            .clicked()
                        {
                            self.find_in_selection = !self.find_in_selection;
                            if self.find_in_selection {
                                self.find_selection_range = self.last_selection_range;
                            } else {
                                self.find_selection_range = None;
                            }
                            self.find_offset = 0;
                        }
                        let count_lbl = if self.find.is_empty() {
                            String::new()
                        } else if total_matches == 0 {
                            "No results".to_string()
                        } else {
                            format!("{current_idx} of {total_matches}")
                        };
                        if !count_lbl.is_empty() {
                            ui.label(
                                RichText::new(count_lbl)
                                    .size(11.0)
                                    .color(if total_matches == 0 {
                                        Color32::from_rgb(248, 113, 113)
                                    } else {
                                        self.palette.muted
                                    }),
                            );
                        }
                        if icon_button(
                            ui,
                            UiIcon::ArrowUp,
                            self.palette.text,
                            self.palette.list_hover,
                            "Previous Match (Shift+Enter)",
                        )
                        .clicked()
                        {
                            self.find_prev();
                        }
                        if icon_button(
                            ui,
                            UiIcon::ArrowDown,
                            self.palette.text,
                            self.palette.list_hover,
                            "Next Match (Enter)",
                        )
                        .clicked()
                        {
                            self.find_next();
                        }
                        ui.label(RichText::new("Replace").size(11.5).color(self.palette.muted));
                        ui.add(
                            TextEdit::singleline(&mut self.replace)
                                .hint_text("Replace...")
                                .desired_width(120.0),
                        );
                        if icon_button(
                            ui,
                            UiIcon::Replace,
                            if !self.find.is_empty() && total_matches > 0 {
                                self.palette.accent_bright
                            } else {
                                self.palette.muted
                            },
                            self.palette.list_hover,
                            "Replace Next Occurrence",
                        )
                        .clicked()
                            && !self.find.is_empty()
                        {
                            if let Some(&(s, e)) = matches
                                .iter()
                                .find(|&&(s, _)| {
                                    s >= self.find_offset.saturating_sub(self.find.len())
                                })
                                .or_else(|| matches.first())
                            {
                                let opts = self.find_options();
                                let slice = &self.docs[doc_idx].text[s..e];
                                let rep = match search::replace_text_with_options(
                                    slice,
                                    &self.find,
                                    &self.replace,
                                    &opts,
                                ) {
                                    Ok((replaced, n)) if n > 0 => replaced,
                                    _ => self.replace.clone(),
                                };
                                let mut next = self.docs[doc_idx].text.clone();
                                next.replace_range(s..e, &rep);
                                self.docs[doc_idx].set_text_with_undo(next);
                                self.find_offset = s + rep.len();
                            }
                        }
                        if icon_button(
                            ui,
                            UiIcon::ReplaceAll,
                            if !self.find.is_empty() && total_matches > 0 {
                                self.palette.accent_bright
                            } else {
                                self.palette.muted
                            },
                            self.palette.list_hover,
                            "Replace All in File",
                        )
                        .clicked()
                            && !self.find.is_empty()
                        {
                            let opts = self.find_options();
                            match search::replace_text_with_options(
                                &self.docs[doc_idx].text,
                                &self.find,
                                &self.replace,
                                &opts,
                            ) {
                                Ok((updated, count)) if count > 0 => {
                                    if updated.len() <= crate::document::MAX_FILE_BYTES as usize {
                                        self.docs[doc_idx].set_text_with_undo(updated);
                                        self.find_offset = 0;
                                        self.push_notification(
                                            NotificationLevel::Success,
                                            format!("Replaced {count} matches"),
                                        );
                                    } else {
                                        self.push_notification(
                                            NotificationLevel::Warning,
                                            "Replacement exceeds 4 MiB",
                                        );
                                    }
                                }
                                Ok(_) => self.status = "No matches in this file".into(),
                                Err(e) => self.status = e,
                            }
                        }
                        if icon_button(
                            ui,
                            UiIcon::Close,
                            self.palette.muted,
                            self.palette.list_hover,
                            "Close Find (Esc)",
                        )
                        .clicked()
                        {
                            self.find_open = false;
                        }
                    });
                });
        }

        if self.rename_symbol_open {
            egui::Frame::none()
                .fill(self.palette.elevated)
                .stroke(Stroke::new(1.0_f32, self.palette.accent))
                .rounding(Rounding::same(5.0))
                .inner_margin(egui::Margin::symmetric(10.0, 5.0))
                .outer_margin(egui::Margin::symmetric(10.0, 4.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Rename '{}':", self.rename_symbol_old))
                                .size(11.5)
                                .color(self.palette.accent_bright)
                                .strong(),
                        );
                        let r_resp = ui.add(
                            TextEdit::singleline(&mut self.rename_symbol_new)
                                .desired_width(180.0),
                        );
                        if self.rename_symbol_focus_req {
                            r_resp.request_focus();
                            self.rename_symbol_focus_req = false;
                        }
                        let mut commit_rename = ui.small_button("Rename (Enter)").clicked();
                        if (r_resp.has_focus() || r_resp.lost_focus())
                            && ui.input(|i| i.key_pressed(Key::Enter))
                        {
                            commit_rename = true;
                        }
                        if ui.small_button("Cancel (Esc)").clicked()
                            || ui.input(|i| i.key_pressed(Key::Escape))
                        {
                            self.rename_symbol_open = false;
                        }
                        if commit_rename {
                            let old_id = self.rename_symbol_old.clone();
                            let new_id = self.rename_symbol_new.trim().to_string();
                            if !new_id.is_empty() && new_id != old_id {
                                let (updated, count) =
                                    rename_whole_word(&self.docs[doc_idx].text, &old_id, &new_id);
                                if count > 0 {
                                    self.docs[doc_idx].set_text_with_undo(updated);
                                    self.docs[doc_idx].dirty = true;
                                    self.docs[doc_idx].version =
                                        self.docs[doc_idx].version.wrapping_add(1);
                                    let lid = dardcor_extensions::language(&self.docs[doc_idx].path)
                                        .map_or("", |l| l.id);
                                    self.outline = scan_outline(&self.docs[doc_idx].text, lid);
                                    self.status = format!(
                                        "Renamed '{old_id}' to '{new_id}' ({count} occurrences)"
                                    );
                                } else {
                                    self.status = format!("No occurrences of '{old_id}' found");
                                }
                            }
                            self.rename_symbol_open = false;
                        }
                    });
                });
        }

        let conflicts = find_conflict_blocks(&self.docs[doc_idx].text);
        if !conflicts.is_empty() {
            egui::Frame::none()
                .fill(self.palette.elevated)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(245, 158, 11)))
                .rounding(Rounding::same(4.0))
                .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                .outer_margin(egui::Margin::symmetric(10.0, 3.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Merge Conflict ({} block{}, first at Ln {}):",
                                conflicts.len(),
                                if conflicts.len() == 1 { "" } else { "s" },
                                conflicts[0].start_line + 1
                            ))
                            .size(11.5)
                            .color(Color32::from_rgb(245, 158, 11))
                            .strong(),
                        );
                        if ui.small_button("Accept Current").clicked() {
                            if let Some(next) = resolve_conflict_block(
                                &self.docs[doc_idx].text,
                                0,
                                ConflictResolution::Current,
                            ) {
                                self.docs[doc_idx].set_text_with_undo(next);
                                self.docs[doc_idx].dirty = true;
                                self.docs[doc_idx].version =
                                    self.docs[doc_idx].version.wrapping_add(1);
                            }
                        }
                        if ui.small_button("Accept Incoming").clicked() {
                            if let Some(next) = resolve_conflict_block(
                                &self.docs[doc_idx].text,
                                0,
                                ConflictResolution::Incoming,
                            ) {
                                self.docs[doc_idx].set_text_with_undo(next);
                                self.docs[doc_idx].dirty = true;
                                self.docs[doc_idx].version =
                                    self.docs[doc_idx].version.wrapping_add(1);
                            }
                        }
                        if ui.small_button("Accept Both").clicked() {
                            if let Some(next) = resolve_conflict_block(
                                &self.docs[doc_idx].text,
                                0,
                                ConflictResolution::Both,
                            ) {
                                self.docs[doc_idx].set_text_with_undo(next);
                                self.docs[doc_idx].dirty = true;
                                self.docs[doc_idx].version =
                                    self.docs[doc_idx].version.wrapping_add(1);
                            }
                        }
                    });
                });
        }

        if self.sticky_scroll_enabled {
            if let Some(sym) = sticky_scroll_scope(&self.outline, active_line).cloned() {
                egui::Frame::none()
                    .fill(self.palette.elevated)
                    .stroke(Stroke::new(0.5_f32, self.palette.border))
                    .inner_margin(egui::Margin::symmetric(12.0, 2.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(sym.kind)
                                    .size(10.5)
                                    .monospace()
                                    .color(self.palette.accent_bright),
                            );
                            if ui
                                .selectable_label(
                                    false,
                                    RichText::new(format!("{} (Ln {})", sym.name, sym.line))
                                        .size(11.0)
                                        .color(self.palette.text),
                                )
                                .clicked()
                            {
                                let offset: usize = self.docs[doc_idx]
                                    .text
                                    .split_inclusive('\n')
                                    .take(sym.line.saturating_sub(1))
                                    .map(|s| s.chars().count())
                                    .sum();
                                self.selection = Some((offset, offset));
                            }
                        });
                    });
            }
        }

        if self.inline_chat_open {
            egui::Frame::none()
                .fill(self.palette.elevated)
                .stroke(Stroke::new(1.0_f32, self.palette.accent_bright))
                .rounding(Rounding::same(6.0))
                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                .outer_margin(egui::Margin::symmetric(10.0, 4.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Inline Chat")
                                .size(11.5)
                                .strong()
                                .color(self.palette.accent_bright),
                        );
                        let ic_resp = ui.add(
                            TextEdit::singleline(&mut self.inline_chat_input)
                                .hint_text("Ask AI about this file or selection (Enter to send, Esc to close)")
                                .desired_width((ui.available_width() - 120.0).max(180.0)),
                        );
                        if self.inline_chat_focus_req {
                            ic_resp.request_focus();
                            self.inline_chat_focus_req = false;
                        }
                        let submit = ic_resp.lost_focus()
                            && ui.input(|i| i.key_pressed(Key::Enter))
                            || ui.small_button("Send").clicked();
                        if submit && !self.inline_chat_input.trim().is_empty() {
                            let req = std::mem::take(&mut self.inline_chat_input);
                            let rel = doc_path_full
                                .strip_prefix(&self.root)
                                .unwrap_or(&doc_path_full)
                                .to_string_lossy()
                                .into_owned();
                            let prompt = format!(
                                "Inline request at {rel}:{active_line}: {req}"
                            );
                            self.chat.prompt = prompt;
                            self.chat_visible = true;
                            self.inline_chat_open = false;
                            self.status = "Inline prompt staged in Chat".into();
                        }
                        if ui.input(|i| i.key_pressed(Key::Escape))
                            || ui.small_button("Close").clicked()
                        {
                            self.inline_chat_open = false;
                        }
                    });
                });
        }

        if let Some(ghost) = self.docs[doc_idx].ghost_text.clone() {
            egui::Frame::none()
                .fill(self.palette.elevated)
                .stroke(Stroke::new(0.8_f32, self.palette.accent))
                .rounding(Rounding::same(4.0))
                .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                .outer_margin(egui::Margin::symmetric(10.0, 2.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let preview: String = ghost.1.lines().next().unwrap_or("").chars().take(64).collect();
                        ui.label(
                            RichText::new(format!("AI Suggestion: {preview}"))
                                .size(11.0)
                                .monospace()
                                .color(self.palette.muted),
                        );
                        if ui.small_button("Accept (Tab)").clicked() {
                            if let Some(next_cur) = self.docs[doc_idx].accept_ghost_text() {
                                self.cursor = next_cur;
                                self.selection = Some((next_cur, next_cur));
                            }
                        }
                        if ui.small_button("Dismiss (Esc)").clicked() {
                            self.docs[doc_idx].dismiss_ghost_text();
                        }
                    });
                });
        }

        let line_count = self.docs[doc_idx].text.lines().count().max(1);
        let font_size = self.editor_settings.font_size;
        let show_line_numbers = self.editor_settings.show_line_numbers;
        let tab_size = self.editor_settings.tab_size;
        let auto_save = self.editor_settings.auto_save;
        let word_wrap = self.editor_settings.word_wrap;
        let doc_path_bp = self.docs[doc_idx].path.clone();
        let bp_lines: Vec<usize> = self
            .breakpoints
            .iter()
            .filter(|b| b.file == doc_path_bp)
            .map(|b| b.line)
            .collect();
        let line_diags: Vec<(usize, bool)> = self
            .diagnostics
            .iter()
            .filter(|d| d.file == doc_path_bp)
            .map(|d| (d.line, d.severity == DiagSeverity::Error))
            .collect();
        let diag_sig = line_diags.len();
        let mut toggle_bp_line: Option<usize> = None;
        let mut gutter_job = egui::text::LayoutJob::default();
        if show_line_numbers {
            let gutter_font = egui::FontId::monospace(font_size);
            for n in 1..=line_count {
                let is_bp = bp_lines.contains(&n);
                let has_err = line_diags.iter().any(|&(l, err)| l == n && err);
                let color = if is_bp {
                    Color32::from_rgb(241, 76, 76)
                } else if has_err {
                    Color32::from_rgb(248, 113, 113)
                } else if n == active_line {
                    self.palette.line_number_active
                } else {
                    self.palette.line_number
                };
                let mark = if is_bp { "●" } else { " " };
                gutter_job.append(
                    &format!("{mark}{n:>4}\n"),
                    0.0,
                    egui::TextFormat::simple(gutter_font.clone(), color),
                );
            }
        }
        let line_hl = self.palette.line_highlight;
        let total_editor_w = ui.available_width();
        let show_minimap = self.editor_settings.show_minimap && total_editor_w > 540.0;
        let minimap_w = if show_minimap { 62.0 } else { 0.0 };
        let code_area_w = (total_editor_w - minimap_w).max(200.0);

        let palette_copy = self.palette;
        let minimap_accent = self.palette.accent_bright;
        let minimap_muted = self.palette.line_number;
        let minimap_border = self.palette.border;
        let doc_ver = self.docs[doc_idx].version;
        let path = self.docs[doc_idx].path.clone();
        let language = dardcor_extensions::language(&path);
        let lang_id = language.map_or("", |l| l.id);
        let ext_str = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or(lang_id)
            .to_string();
        let fs_key = (font_size * 10.0) as u32;
        let show_indent_guides = self.editor_settings.show_indent_guides;
        let render_whitespace = self.editor_settings.render_whitespace;
        let mut ctrl_click_jump: Option<(PathBuf, usize, usize)> = None;
        let mut ctrl_click_lsp = false;

        if !self.git_head_text_cache.contains_key(&path)
            && !self.git_head_pending.contains(&path)
            && self.git_head_job.is_none()
        {
            if let Ok(rel) = path.strip_prefix(&self.root) {
                let rel_s = rel.to_string_lossy().replace('\\', "/");
                let root_c = self.root.clone();
                let path_c = path.clone();
                self.git_head_pending.insert(path.clone());
                let ctx_c = ui.ctx().clone();
                self.git_head_job = Some(background(&ctx_c, move || {
                    let arg = format!("HEAD:{rel_s}");
                    let txt = git_output(root_c, &["show", &arg]).unwrap_or_default();
                    Ok((path_c, txt))
                }));
            }
        }
        let gutter_diff_map: HashMap<usize, GutterDiffKind> =
            if let Some(head_txt) = self.git_head_text_cache.get(&path) {
                let cached = self
                    .git_head_diff_cache
                    .get(&path)
                    .and_then(|(v, map)| if *v == doc_ver { Some(map.clone()) } else { None });
                if let Some(m) = cached {
                    m
                } else {
                    let m = compute_gutter_diff(head_txt, &self.docs[doc_idx].text);
                    self.git_head_diff_cache
                        .insert(path.clone(), (doc_ver, m.clone()));
                    m
                }
            } else {
                HashMap::new()
            };

        let needs_prev_refresh = match &self.editor_prev_text_cache {
            Some((p, v, _)) => p != &path || *v != doc_ver,
            None => true,
        };
        if needs_prev_refresh {
            self.editor_prev_text_cache =
                Some((path.clone(), doc_ver, self.docs[doc_idx].text.clone()));
        }

        let use_highlight = self.docs[doc_idx].text.len() < 2 * 1024 * 1024;
        let cached_job_arc = if use_highlight {
            let hit = self.editor_layout_cache.get(&path).and_then(|entry| {
                if entry.0 == doc_ver
                    && entry.1 == palette_copy.name
                    && entry.2 == fs_key
                    && entry.3 == word_wrap
                    && entry.4 == diag_sig
                {
                    Some(entry.5.clone())
                } else {
                    None
                }
            });
            if let Some(job) = hit {
                Some(job)
            } else {
                let wrap_w = if word_wrap {
                    (code_area_w - 72.0).max(220.0)
                } else {
                    f32::INFINITY
                };
                let job = Arc::new(highlight_code_layout(
                    &self.docs[doc_idx].text,
                    &ext_str,
                    font_size,
                    wrap_w,
                    &palette_copy,
                    &line_diags,
                ));
                self.editor_layout_cache.insert(
                    path.clone(),
                    (
                        doc_ver,
                        palette_copy.name.to_string(),
                        fs_key,
                        word_wrap,
                        diag_sig,
                        job.clone(),
                    ),
                );
                Some(job)
            }
        } else {
            None
        };

        let mut changed_now = false;
        let mut ctx_ask_ai = false;
        let mut ctx_split_right = false;
        let mut ctx_format_json = false;
        let mut ctx_toggle_comment = false;
        let mut ctx_goto_def = false;
        let mut ctx_goto_decl = false;
        let mut ctx_goto_type_def = false;
        let mut ctx_goto_impl = false;
        let mut ctx_goto_refs = false;
        let mut ctx_peek_def = false;
        let mut ctx_peek_refs = false;
        let mut ctx_rename = false;
        let mut ctx_change_all = false;
        let mut ctx_format_doc = false;
        let mut ctx_cmd_palette = false;
        let mut ctx_cut = false;
        let mut ctx_copy = false;
        let mut ctx_paste = false;
        let mut ctx_undo = false;
        let mut ctx_redo = false;
        let mut ctx_find = false;

        let doc = &mut self.docs[doc_idx];
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui(Vec2::new(code_area_w, ui.available_height()), |ui| {
                let mut layout = |ui: &egui::Ui, code: &str, width: f32| {
                    if let Some(ref cached) = cached_job_arc {
                        if cached.text.len() == code.len() {
                            return ui.fonts(|f| f.layout_job((**cached).clone()));
                        }
                    }
                    let w = if word_wrap { width } else { f32::INFINITY };
                    let job = highlight_code_layout(
                        code,
                        &ext_str,
                        font_size,
                        w,
                        &palette_copy,
                        &line_diags,
                    );
                    ui.fonts(|f| f.layout_job(job))
                };
                ScrollArea::both().id_salt(("scroll", &path)).show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        if show_line_numbers {
                            ui.add_space(4.0);
                            let g_resp = ui
                                .add(egui::Label::new(gutter_job).sense(Sense::click()))
                                .on_hover_text("Click line number to toggle breakpoint");
                            if g_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if g_resp.clicked() {
                                if let Some(pos) = g_resp.interact_pointer_pos() {
                                    let row_h =
                                        (g_resp.rect.height() / (line_count as f32)).max(12.0);
                                    let clicked_line = (((pos.y - g_resp.rect.top()) / row_h)
                                        as usize
                                        + 1)
                                    .clamp(1, line_count);
                                    toggle_bp_line = Some(clicked_line);
                                }
                            }
                            if !gutter_diff_map.is_empty() {
                                let row_h =
                                    (g_resp.rect.height() / (line_count.max(1) as f32)).max(12.0);
                                let gp = ui.painter();
                                for (&ln, &kind) in &gutter_diff_map {
                                    if ln == 0 || ln > line_count {
                                        continue;
                                    }
                                    let y0 = g_resp.rect.top() + ((ln - 1) as f32) * row_h;
                                    let bar_col = match kind {
                                        GutterDiffKind::Added => Color32::from_rgb(74, 222, 128),
                                        GutterDiffKind::Modified => Color32::from_rgb(96, 165, 250),
                                        GutterDiffKind::Deleted => Color32::from_rgb(248, 113, 113),
                                    };
                                    let bar_h = if kind == GutterDiffKind::Deleted {
                                        3.0
                                    } else {
                                        row_h
                                    };
                                    gp.rect_filled(
                                        Rect::from_min_size(
                                            Pos2::new(g_resp.rect.right() + 2.0, y0),
                                            Vec2::new(3.0, bar_h),
                                        ),
                                        Rounding::ZERO,
                                        bar_col,
                                    );
                                }
                            }
                            ui.add_space(8.0);
                        } else {
                            ui.add_space(10.0);
                        }

                        let bg_shape_idx = ui.painter().add(egui::Shape::Noop);
                        let mut edit = TextEdit::multiline(&mut doc.text)
                            .code_editor()
                            .lock_focus(true)
                            .frame(false)
                            .id_salt(("editor", &path))
                            .desired_width(ui.available_width().max(220.0))
                            .desired_rows(30);
                        if use_highlight {
                            edit = edit.layouter(&mut layout);
                        }
                        let mut out = edit.show(ui);
                        self.editor_has_focus = out.response.has_focus();

                        if let Some(range) = out.cursor_range {
                            let a = range.primary.ccursor.index;
                            let b = range.secondary.ccursor.index;
                            self.cursor = a;
                            self.last_selection_range = Some((a.min(b), a.max(b)));
                        }

                        if out.response.has_focus() {
                            let (sel_start, sel_end) = self
                                .last_selection_range
                                .unwrap_or((self.cursor, self.cursor));
                            if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab)) {
                                let (ns, ne) =
                                    doc.indent_lines(sel_start, sel_end, tab_size, true);
                                self.selection = Some((ns, ne));
                                changed_now = true;
                            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
                                let (ns, ne) =
                                    doc.indent_lines(sel_start, sel_end, tab_size, false);
                                self.selection = Some((ns, ne));
                                changed_now = true;
                            } else if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Slash))
                            {
                                let (ns, ne) = doc.toggle_line_comment(sel_start, sel_end, lang_id);
                                self.selection = Some((ns, ne));
                                changed_now = true;
                            } else if ui.input_mut(|i| {
                                i.consume_key(Modifiers::SHIFT | Modifiers::ALT, Key::ArrowDown)
                            }) {
                                let (ns, ne) = doc.duplicate_lines(sel_start, sel_end);
                                self.selection = Some((ns, ne));
                                changed_now = true;
                            } else if ui.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowUp))
                            {
                                let (ns, ne) = doc.move_lines(sel_start, sel_end, true);
                                self.selection = Some((ns, ne));
                                changed_now = true;
                            } else if ui
                                .input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowDown))
                            {
                                let (ns, ne) = doc.move_lines(sel_start, sel_end, false);
                                self.selection = Some((ns, ne));
                                changed_now = true;
                            } else if ui.input_mut(|i| {
                                i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::K)
                            }) {
                                let nc = doc.delete_lines(sel_start, sel_end);
                                self.selection = Some((nc, nc));
                                changed_now = true;
                            }
                        }

                        out.response.context_menu(|ui| {
                            ui.set_min_width(245.0);
                            if ui.button("Cut   Ctrl+X").clicked() {
                                ctx_cut = true;
                                ui.close_menu();
                            }
                            if ui.button("Copy   Ctrl+C").clicked() {
                                ctx_copy = true;
                                ui.close_menu();
                            }
                            if ui.button("Paste   Ctrl+V").clicked() {
                                ctx_paste = true;
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("Undo   Ctrl+Z").clicked() {
                                ctx_undo = true;
                                ui.close_menu();
                            }
                            if ui.button("Redo   Ctrl+Y").clicked() {
                                ctx_redo = true;
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("Go to Definition   F12").clicked() {
                                ctx_goto_def = true;
                                ui.close_menu();
                            }
                            if ui.button("Go to Declaration").clicked() {
                                ctx_goto_decl = true;
                                ui.close_menu();
                            }
                            if ui.button("Go to Type Definition").clicked() {
                                ctx_goto_type_def = true;
                                ui.close_menu();
                            }
                            if ui.button("Go to Implementations   Ctrl+F12").clicked() {
                                ctx_goto_impl = true;
                                ui.close_menu();
                            }
                            if ui.button("Go to References   Shift+F12").clicked() {
                                ctx_goto_refs = true;
                                ui.close_menu();
                            }
                            ui.menu_button("Peek", |ui| {
                                ui.set_min_width(205.0);
                                if ui.button("Peek Definition   Alt+F12").clicked() {
                                    ctx_peek_def = true;
                                    ui.close_menu();
                                }
                                if ui.button("Peek References   Shift+F12").clicked() {
                                    ctx_peek_refs = true;
                                    ui.close_menu();
                                }
                            });
                            ui.separator();
                            if ui.button("Rename Symbol   F2").clicked() {
                                ctx_rename = true;
                                ui.close_menu();
                            }
                            if ui.button("Change All Occurrences   Ctrl+F2").clicked() {
                                ctx_change_all = true;
                                ui.close_menu();
                            }
                            if ui.button("Format Document   Shift+Alt+F").clicked() {
                                ctx_format_doc = true;
                                ui.close_menu();
                            }
                            if ui.button("Format JSON").clicked() {
                                ctx_format_json = true;
                                ui.close_menu();
                            }
                            if ui.button("Toggle Line Comment   Ctrl+/").clicked() {
                                ctx_toggle_comment = true;
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("Find in File   Ctrl+F").clicked() {
                                ctx_find = true;
                                ui.close_menu();
                            }
                            if ui.button("Split Editor Right   Ctrl+\\").clicked() {
                                ctx_split_right = true;
                                ui.close_menu();
                            }
                            if ui.button("Command Palette...   Ctrl+Shift+P").clicked() {
                                ctx_cmd_palette = true;
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("Ask Dardcor AI").clicked() {
                                ctx_ask_ai = true;
                                ui.close_menu();
                            }
                        });

                        let cursor_pos = out
                            .galley
                            .pos_from_cursor(&out.galley.from_ccursor(CCursor::new(self.cursor)));
                        let row_h = cursor_pos.height().max(font_size * 1.25);
                        let hl_rect = Rect::from_min_size(
                            Pos2::new(out.response.rect.left(), out.galley_pos.y + cursor_pos.top()),
                            Vec2::new(out.response.rect.width(), row_h),
                        );
                        ui.painter().set(
                            bg_shape_idx,
                            egui::Shape::rect_filled(hl_rect, Rounding::ZERO, line_hl),
                        );

                        if show_indent_guides || render_whitespace {
                            let char_w = out
                                .galley
                                .pos_from_cursor(&out.galley.from_ccursor(CCursor::new(1)))
                                .left()
                                .max(font_size * 0.55);
                            let mut byte_off = 0usize;
                            let mut char_off = 0usize;
                            let guide_col = Color32::from_rgba_unmultiplied(
                                self.palette.border.r(),
                                self.palette.border.g(),
                                self.palette.border.b(),
                                110,
                            );
                            let ws_col = Color32::from_rgba_unmultiplied(
                                self.palette.muted.r(),
                                self.palette.muted.g(),
                                self.palette.muted.b(),
                                95,
                            );
                            let ep = ui.painter();
                            for raw_line in doc.text.split_inclusive('\n') {
                                let line_no_nl = raw_line.trim_end_matches(['\r', '\n']);
                                let line_y = out.galley_pos.y
                                    + out
                                        .galley
                                        .pos_from_cursor(
                                            &out.galley.from_ccursor(CCursor::new(char_off)),
                                        )
                                        .top();
                                if show_indent_guides {
                                    let mut cols = 0usize;
                                    for ch in line_no_nl.chars() {
                                        if ch == ' ' {
                                            cols += 1;
                                        } else if ch == '\t' {
                                            cols += tab_size;
                                        } else {
                                            break;
                                        }
                                    }
                                    let levels = cols / tab_size.max(1);
                                    for lvl in 1..=levels {
                                        let gx = out.galley_pos.x
                                            + ((lvl * tab_size) as f32) * char_w;
                                        ep.line_segment(
                                            [
                                                Pos2::new(gx, line_y),
                                                Pos2::new(gx, line_y + row_h),
                                            ],
                                            Stroke::new(1.0_f32, guide_col),
                                        );
                                    }
                                }
                                if render_whitespace {
                                    for (col, ch) in line_no_nl.chars().take(120).enumerate() {
                                        if ch == ' ' {
                                            let cx = out.galley_pos.x
                                                + (col as f32 + 0.5) * char_w;
                                            let cy = line_y + row_h * 0.5;
                                            ep.circle_filled(Pos2::new(cx, cy), 1.1, ws_col);
                                        } else if ch == '\t' {
                                            let cx = out.galley_pos.x + (col as f32) * char_w;
                                            let cy = line_y + row_h * 0.5;
                                            ep.line_segment(
                                                [
                                                    Pos2::new(cx + 2.0, cy),
                                                    Pos2::new(cx + char_w - 2.0, cy),
                                                ],
                                                Stroke::new(1.0_f32, ws_col),
                                            );
                                        }
                                    }
                                }
                                byte_off += raw_line.len();
                                char_off += raw_line.chars().count();
                                if byte_off > 256 * 1024 {
                                    break;
                                }
                            }
                        }

                        if out.response.hovered() {
                            if let Some(ptr) = ui.ctx().pointer_latest_pos() {
                                let rel = ptr - out.galley_pos;
                                let c = out.galley.cursor_from_pos(rel);
                                let cidx = c.ccursor.index;
                                if let Some(word) = word_at_char_offset(&doc.text, cidx) {
                                    let (hover_ln, _) = cursor_line_col(&doc.text, cidx);
                                    let cmd_held = ui.input(|i| i.modifiers.command);
                                    if cmd_held
                                        && find_outline_symbol_line(&self.outline, &word).is_some()
                                    {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    if cmd_held && out.response.clicked() {
                                        if let Some(target_line) =
                                            find_outline_symbol_line(&self.outline, &word)
                                        {
                                            ctrl_click_jump =
                                                Some((path.clone(), target_line, 1));
                                        } else {
                                            ctrl_click_lsp = true;
                                        }
                                    } else if let Some(info) = hover_info_for_word(
                                        &self.outline,
                                        &self.diagnostics,
                                        &path,
                                        &word,
                                        hover_ln,
                                    ) {
                                        egui::show_tooltip_at_pointer(
                                            ui.ctx(),
                                            ui.layer_id(),
                                            egui::Id::new("editor_symbol_hover"),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(info)
                                                        .size(11.5)
                                                        .monospace(),
                                                );
                                            },
                                        );
                                    }
                                }
                            }
                        }

                        if out.response.changed() {
                            if let Some((_, _, prev_txt)) = self.editor_prev_text_cache.take() {
                                doc.record_snapshot(prev_txt);
                            }
                            doc.dirty = true;
                            doc.version = doc.version.wrapping_add(1);
                            self.outline = scan_outline(&doc.text, lang_id);
                            changed_now = true;
                        }
                        if let Some((a, b)) = self.selection.take() {
                            let end = CCursor::new(b);
                            out.state
                                .cursor
                                .set_char_range(Some(CCursorRange::two(CCursor::new(a), end)));
                            out.state.store(ui.ctx(), out.response.id);
                            out.response.request_focus();
                            ui.scroll_to_rect(
                                out.galley
                                    .pos_from_cursor(&out.galley.from_ccursor(end))
                                    .translate(out.galley_pos.to_vec2()),
                                Some(egui::Align::Center),
                            );
                            ui.ctx().request_repaint();
                        }
                    });
                });
            });

            if show_minimap {
                let (mm_rect, mm_resp) = ui.allocate_exact_size(
                    Vec2::new(minimap_w, ui.available_height()),
                    Sense::click_and_drag(),
                );
                if mm_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if (mm_resp.clicked() || mm_resp.dragged()) && mm_rect.height() > 10.0 {
                    if let Some(pos) = mm_resp.interact_pointer_pos() {
                        let frac = ((pos.y - mm_rect.top()) / mm_rect.height()).clamp(0.0, 1.0);
                        let target_line = ((frac * (line_count as f32)) as usize).max(1);
                        let offset: usize = doc
                            .text
                            .split_inclusive('\n')
                            .take(target_line.saturating_sub(1))
                            .map(|s| s.chars().count())
                            .sum();
                        self.selection = Some((offset, offset));
                    }
                }
                let painter = ui.painter_at(mm_rect);
                painter.line_segment(
                    [mm_rect.left_top(), mm_rect.left_bottom()],
                    Stroke::new(1.0_f32, minimap_border),
                );
                let usable_h = (mm_rect.height() - 8.0).max(12.0);
                let max_slots = ((usable_h / 2.2) as usize).max(1);
                let step = (line_count / max_slots).max(1);
                let vp_frac = ((active_line.saturating_sub(1)) as f32) / (line_count as f32);
                let vp_y = mm_rect.top() + 4.0 + vp_frac * usable_h;
                let vp_h = ((32.0 / (line_count.max(32) as f32)) * usable_h).clamp(16.0, 64.0);
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(mm_rect.left() + 1.0, (vp_y - vp_h * 0.5).max(mm_rect.top())),
                        Vec2::new(mm_rect.width() - 2.0, vp_h),
                    ),
                    Rounding::ZERO,
                    Color32::from_rgba_unmultiplied(
                        minimap_accent.r(),
                        minimap_accent.g(),
                        minimap_accent.b(),
                        28,
                    ),
                );
                for (slot, (li, raw_line)) in doc.text.lines().enumerate().step_by(step).enumerate()
                {
                    let y = mm_rect.top() + 4.0 + (slot as f32) * 2.2;
                    if y > mm_rect.bottom() - 4.0 {
                        break;
                    }
                    let trimmed = raw_line.trim_start();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let indent = ((raw_line.len() - trimmed.len()).min(20) as f32) * 0.8;
                    let w = ((trimmed.len().min(60) as f32) * 0.7).max(3.0);
                    let line_no = li + 1;
                    let is_err = line_diags.iter().any(|&(l, e)| l == line_no && e);
                    let col = if is_err {
                        Color32::from_rgb(248, 113, 113)
                    } else if line_no == active_line {
                        minimap_accent
                    } else {
                        Color32::from_rgba_unmultiplied(
                            minimap_muted.r(),
                            minimap_muted.g(),
                            minimap_muted.b(),
                            105,
                        )
                    };
                    painter.line_segment(
                        [
                            Pos2::new(mm_rect.left() + 5.0 + indent, y),
                            Pos2::new(
                                (mm_rect.left() + 5.0 + indent + w).min(mm_rect.right() - 4.0),
                                y,
                            ),
                        ],
                        Stroke::new(1.2_f32, col),
                    );
                }
            }
        });

        if ctx_cut {
            self.copy_active_editor_text(ui.ctx(), true);
        }
        if ctx_copy {
            self.copy_active_editor_text(ui.ctx(), false);
        }
        if ctx_paste {
            self.paste_active_target();
        }
        if ctx_undo {
            self.undo_active_doc();
        }
        if ctx_redo {
            self.redo_active_doc();
        }
        if ctx_toggle_comment {
            let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
            let lid = dardcor_extensions::language(&self.docs[doc_idx].path).map_or("", |l| l.id);
            let (ns, ne) = self.docs[doc_idx].toggle_line_comment(s, e, lid);
            self.selection = Some((ns, ne));
            changed_now = true;
        }
        if ctx_format_doc {
            self.format_active_document();
        }
        if ctx_format_json {
            self.extension_command("json.format", None);
        }
        if ctx_goto_def || ctx_peek_def {
            self.trigger_lsp_query("textDocument/definition");
        }
        if ctx_goto_decl {
            self.trigger_lsp_query("textDocument/declaration");
        }
        if ctx_goto_type_def {
            self.trigger_lsp_query("textDocument/typeDefinition");
        }
        if ctx_goto_impl {
            self.trigger_lsp_query("textDocument/implementation");
        }
        if ctx_goto_refs || ctx_peek_refs {
            self.trigger_lsp_query("textDocument/references");
        }
        if ctx_rename {
            self.open_rename_symbol_bar();
        }
        if let Some((jp, jl, jc)) = ctrl_click_jump {
            self.jump_to_location(&jp, jl, jc);
        } else if ctrl_click_lsp {
            self.trigger_lsp_query("textDocument/definition");
        }
        if ctx_change_all {
            let c = self.cursor;
            self.docs[doc_idx].select_all_occurrences(c, c);
        }
        if ctx_cmd_palette {
            let root = self.root.clone();
            self.overlays.open(OverlayMode::CommandPalette, &root);
        }
        if changed_now {
            self.last_edit_location = Some((self.docs[doc_idx].path.clone(), self.cursor));
        }
        if ctx_find {
            self.find_open = true;
            self.find_focus_req = true;
        }
        if ctx_split_right {
            self.split_doc = Some(doc_idx);
        }
        if ctx_ask_ai {
            self.chat_visible = true;
            let name = self.docs[doc_idx]
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            self.chat.prompt = format!("Explain and review {name}");
        }
        if let Some(line) = toggle_bp_line {
            let entry = BreakpointEntry {
                file: doc_path_bp,
                line,
            };
            if let Some(pos) = self.breakpoints.iter().position(|b| b == &entry) {
                self.breakpoints.remove(pos);
            } else {
                self.breakpoints.push(entry);
            }
        }
        if changed_now {
            if auto_save {
                self.auto_save_pending_at = Some(self.last_frame_time + 1.0);
            }
            self.scan_open_doc_diagnostics();
        }
        if self.editor_has_focus {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }

    fn format_active_document(&mut self) {
        let Some(idx) = self.active_doc_index() else {
            return;
        };
        let path = self.docs[idx].path.clone();
        let lang = dardcor_extensions::language(&path).map_or("", |l| l.id);
        if lang == "json" || lang == "jsonc" {
            self.extension_command("json.format", None);
            return;
        }
        let orig = self.docs[idx].text.clone();
        if lang == "rust" {
            use std::io::Write;
            use std::process::{Command, Stdio};
            let mut cmd = Command::new("rustfmt");
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            if let Ok(mut child) = cmd
                .args(["--edition", "2021"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(orig.as_bytes());
                }
                if let Ok(out) = child.wait_with_output() {
                    if out.status.success() {
                        if let Ok(formatted) = String::from_utf8(out.stdout) {
                            if formatted != orig {
                                self.docs[idx].set_text_with_undo(formatted);
                                self.push_notification(NotificationLevel::Info, "Formatted Rust file with rustfmt");
                            }
                            return;
                        }
                    }
                }
            }
        }
        let mut formatted = orig
            .lines()
            .map(|l| l.trim_end())
            .collect::<Vec<_>>()
            .join("\n");
        if !formatted.ends_with('\n') {
            formatted.push('\n');
        }
        if formatted != orig {
            self.docs[idx].set_text_with_undo(formatted);
            self.push_notification(NotificationLevel::Info, "Formatted document");
        }
    }

    fn trigger_lsp_query(&mut self, method: &'static str) {
        if let Some(idx) = self.active_doc_index() {
            let doc_path = self.docs[idx].path.clone();
            let doc_text = self.docs[idx].text.clone();
            let lang = dardcor_extensions::language(&doc_path).map_or("plaintext", |l| l.id);
            if let Some(srv) = self.language_server.as_mut() {
                match srv.query(&doc_path, lang, &doc_text, self.cursor, method) {
                    Ok(()) => self.language_info = "Querying language server...".into(),
                    Err(e) => self.push_notification(NotificationLevel::Warning, e),
                }
            } else {
                self.push_notification(
                    NotificationLevel::Info,
                    "Start rust-analyzer in Run & Debug panel for LSP navigation",
                );
            }
        }
    }

    fn execute_extended_command(&mut self, ctx: &egui::Context, cmd: ExtendedCommand) {
        match cmd {
            ExtendedCommand::SplitEditorRight => {
                if let Some(idx) = self.active_doc_index() {
                    self.split_doc = if self.split_doc.is_some() {
                        None
                    } else {
                        Some(idx)
                    };
                }
            }
            ExtendedCommand::ToggleComment => {
                if let Some(idx) = self.active_doc_index() {
                    let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
                    let lid =
                        dardcor_extensions::language(&self.docs[idx].path).map_or("", |l| l.id);
                    let (ns, ne) = self.docs[idx].toggle_line_comment(s, e, lid);
                    self.selection = Some((ns, ne));
                }
            }
            ExtendedCommand::FormatDocument => self.format_active_document(),
            ExtendedCommand::DuplicateLine => {
                if let Some(idx) = self.active_doc_index() {
                    let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
                    let (ns, ne) = self.docs[idx].duplicate_lines(s, e);
                    self.selection = Some((ns, ne));
                }
            }
            ExtendedCommand::MoveLineUp => {
                if let Some(idx) = self.active_doc_index() {
                    let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
                    let (ns, ne) = self.docs[idx].move_lines(s, e, true);
                    self.selection = Some((ns, ne));
                }
            }
            ExtendedCommand::MoveLineDown => {
                if let Some(idx) = self.active_doc_index() {
                    let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
                    let (ns, ne) = self.docs[idx].move_lines(s, e, false);
                    self.selection = Some((ns, ne));
                }
            }
            ExtendedCommand::DeleteLine => {
                if let Some(idx) = self.active_doc_index() {
                    let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
                    let nc = self.docs[idx].delete_lines(s, e);
                    self.selection = Some((nc, nc));
                }
            }
            ExtendedCommand::ToggleWordWrap => {
                self.editor_settings.word_wrap = !self.editor_settings.word_wrap;
                self.persist_settings();
            }
            ExtendedCommand::ToggleMinimap => {
                self.editor_settings.show_minimap = !self.editor_settings.show_minimap;
                self.persist_settings();
            }
            ExtendedCommand::ToggleLineEnding => {
                if let Some(idx) = self.active_doc_index() {
                    self.docs[idx].toggle_line_ending();
                    let lbl = self.docs[idx].line_ending_label();
                    self.push_notification(
                        NotificationLevel::Info,
                        format!("Switched line ending to {lbl}"),
                    );
                }
            }
            ExtendedCommand::GoToSymbol => {
                let syms: Vec<(String, usize)> = self
                    .outline
                    .iter()
                    .map(|s| (format!("{} {}", s.kind, s.name), s.line))
                    .collect();
                self.overlays.open_symbols(syms);
            }
            ExtendedCommand::SwitchGitBranch => self.open_branch_switcher(),
            ExtendedCommand::NewTerminalProfile => {
                self.show_bottom = true;
                self.bottom_tab = BottomTab::Terminal;
                let root = self.root.clone();
                self.open_new_terminal(&root, ctx);
            }
            ExtendedCommand::CheckDiagnostics => self.run_cargo_diagnostics(ctx),
            ExtendedCommand::FocusAiChat => self.chat_visible = true,
            ExtendedCommand::OpenKeyboardShortcuts => {
                self.settings_subtab = SettingsSubTab::Shortcuts;
                self.open_settings_tab();
            }
            ExtendedCommand::ReloadFromDisk => self.revert_active_doc(),
            ExtendedCommand::NewTerminalInEditorArea => {
                let root = self.root.clone();
                self.open_editor_terminal(&root, ctx);
            }
            ExtendedCommand::ToggleBlockComment => self.toggle_block_comment_active_doc(),
            ExtendedCommand::SelectAllTarget => self.select_all_active_target(),
            ExtendedCommand::ExpandSelection => self.expand_selection_active_doc(),
            ExtendedCommand::ToggleBreakpoint => self.toggle_breakpoint_at_cursor(),
            ExtendedCommand::NextProblem => self.jump_problem_step(true),
            ExtendedCommand::PreviousProblem => self.jump_problem_step(false),
            ExtendedCommand::NewWindow => self.open_new_window(),
        }
    }

    fn execute_palette_action(&mut self, ctx: &egui::Context, action: PaletteAction) {
        match action {
            PaletteAction::ToggleSidebar => self.sidebar = !self.sidebar,
            PaletteAction::ToggleChat => self.chat_visible = !self.chat_visible,
            PaletteAction::ToggleTerminal => {
                self.show_bottom = !self.show_bottom;
                self.bottom_tab = BottomTab::Terminal;
            }
            PaletteAction::OpenAgentsDashboard => self.open_agents_tab(),
            PaletteAction::OpenFile => self.pick_file(),
            PaletteAction::NewFile => self.new_file(),
            PaletteAction::SaveFile => self.save(),
            PaletteAction::CloseTab => {
                if let Some(idx) = self.active_doc_index() {
                    self.close_doc(idx);
                }
            }
            PaletteAction::FindInFile => self.find_open = !self.find_open,
            PaletteAction::SearchInFiles => {
                self.sidebar = true;
                self.panel = Panel::Search;
            }
            PaletteAction::FocusExplorer => {
                self.sidebar = true;
                self.panel = Panel::Files;
            }
            PaletteAction::FocusSourceControl => {
                self.sidebar = true;
                self.panel = Panel::Git;
                self.refresh_git(ctx);
            }
            PaletteAction::FocusExtensions => {
                self.sidebar = true;
                self.panel = Panel::Extensions;
            }
            PaletteAction::OpenSettings => self.open_settings_tab(),
            PaletteAction::OpenThemePicker => {
                let root = self.root.clone();
                self.overlays.open_theme_picker(&root, self.palette.name);
            }
            PaletteAction::UndoEdit => self.undo_active_doc(),
            PaletteAction::RedoEdit => self.redo_active_doc(),
            PaletteAction::RunCargoCheck => {
                self.run_shell_preset(ctx, "Cargo Check", "cargo", &["check", "--workspace"]);
                self.run_cargo_diagnostics(ctx);
            }
            PaletteAction::RunCargoTest => {
                self.run_shell_preset(ctx, "Cargo Test", "cargo", &["test", "--workspace"]);
            }
            PaletteAction::FormatJson => self.extension_command("json.format", None),
            PaletteAction::CompareConflict => {
                self.extension_command("merge-conflict.compare", None)
            }
            PaletteAction::AcceptConflictCurrent => {
                self.extension_command("merge-conflict.accept.all-current", None);
            }
            PaletteAction::AcceptConflictIncoming => {
                self.extension_command("merge-conflict.accept.all-incoming", None);
            }
            PaletteAction::AcceptConflictBoth => {
                self.extension_command("merge-conflict.accept.all-both", None);
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let editor_term_focus = self.editor_term_focused
            && matches!(self.active_tab, Some(CenterTab::EditorTerminal(_)))
            && !self.editor_term_find_open
            && !ctx.wants_keyboard_input();
        let term_focus = (self.term_canvas_focused
            && self.show_bottom
            && self.bottom_tab == BottomTab::Terminal)
            || editor_term_focus;
        let now_t = ctx.input(|i| i.time);
        if self.pending_ctrl_k && now_t - self.pending_ctrl_k_at > 1.5 {
            self.pending_ctrl_k = false;
        }
        let key = |mods, k| ctx.input_mut(|i| i.consume_key(mods, k));

        if self.pending_ctrl_k {
            if key(Modifiers::COMMAND, Key::S) {
                self.pending_ctrl_k = false;
                self.settings_subtab = SettingsSubTab::Shortcuts;
                self.open_settings_tab();
                return;
            }
            if key(Modifiers::COMMAND, Key::T) {
                self.pending_ctrl_k = false;
                let root = self.root.clone();
                self.overlays.open_theme_picker(&root, self.palette.name);
                return;
            }
            if key(Modifiers::NONE, Key::Z) {
                self.pending_ctrl_k = false;
                let zen = self.sidebar || self.chat_visible || self.show_bottom;
                self.sidebar = !zen;
                self.chat_visible = !zen;
                self.show_bottom = false;
                self.persist_settings();
                return;
            }
            if key(Modifiers::COMMAND, Key::W) {
                self.pending_ctrl_k = false;
                self.docs.clear();
                self.active_tab = None;
                return;
            }
        }
        if !term_focus && key(Modifiers::COMMAND, Key::K) {
            self.pending_ctrl_k = true;
            self.pending_ctrl_k_at = now_t;
            return;
        }
        if !term_focus && key(Modifiers::SHIFT | Modifiers::ALT, Key::F) {
            self.format_active_document();
        }
        if !term_focus && key(Modifiers::NONE, Key::F2) {
            self.open_rename_symbol_bar();
        }
        if matches!(self.active_tab, Some(CenterTab::Diff(_, _))) {
            if key(Modifiers::SHIFT, Key::F7) {
                if let Some(CenterTab::Diff(_, body)) = &self.active_tab {
                    let total = crate::scm::parse_diff_hunk_offsets(body).len();
                    if total > 0 {
                        self.diff_hunk_cursor =
                            crate::scm::next_hunk_index(self.diff_hunk_cursor, total, false);
                        self.diff_scroll_to_hunk = true;
                    }
                }
            } else if key(Modifiers::NONE, Key::F7) {
                if let Some(CenterTab::Diff(_, body)) = &self.active_tab {
                    let total = crate::scm::parse_diff_hunk_offsets(body).len();
                    if total > 0 {
                        self.diff_hunk_cursor =
                            crate::scm::next_hunk_index(self.diff_hunk_cursor, total, true);
                        self.diff_scroll_to_hunk = true;
                    }
                }
            }
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::P) || key(Modifiers::NONE, Key::F1) {
            let root = self.root.clone();
            self.overlays.open(OverlayMode::CommandPalette, &root);
        }
        if !term_focus && key(Modifiers::COMMAND, Key::P) {
            let root = self.root.clone();
            let mru = self.mru_files.clone();
            self.overlays.open_quick_open_with_mru(&root, &mru);
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::O) {
            let syms: Vec<(String, usize)> = self
                .outline
                .iter()
                .map(|s| (format!("{} {}", s.kind, s.name), s.line))
                .collect();
            self.overlays.open_symbols(syms);
        }
        if !term_focus && key(Modifiers::COMMAND, Key::G) {
            let root = self.root.clone();
            self.overlays.open(OverlayMode::GoToLine, &root);
        }
        if key(Modifiers::COMMAND | Modifiers::ALT, Key::I) {
            self.chat_visible = !self.chat_visible;
            self.persist_settings();
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::R) {
            self.open_agents_tab();
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::E) {
            self.sidebar = true;
            self.panel = Panel::Files;
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::G) {
            self.sidebar = true;
            self.panel = Panel::Git;
            self.refresh_git(ctx);
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::D) {
            self.sidebar = true;
            self.panel = Panel::Debug;
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::X) {
            self.sidebar = true;
            self.panel = Panel::Extensions;
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            self.save_all();
        } else if key(Modifiers::COMMAND, Key::S) {
            self.save();
        }
        if !term_focus && key(Modifiers::COMMAND, Key::O) {
            self.pick_file();
        }
        if !term_focus && key(Modifiers::COMMAND, Key::N) {
            self.new_file();
        }
        if !term_focus && key(Modifiers::COMMAND, Key::W) {
            self.close_active_tab();
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::F) {
            self.sidebar = true;
            self.panel = Panel::Search;
        }
        if !term_focus && (key(Modifiers::COMMAND, Key::F) || key(Modifiers::COMMAND, Key::H)) {
            if let Some(idx) = self.active_doc_index() {
                if let Some((a, b)) = self.last_selection_range {
                    if b > a && b - a < 120 {
                        let sel: String = self.docs[idx]
                            .text
                            .chars()
                            .skip(a)
                            .take(b - a)
                            .collect();
                        if !sel.contains('\n') && !sel.is_empty() {
                            self.find = sel;
                        }
                    }
                }
            }
            self.find_open = true;
            self.find_focus_req = true;
        }
        if !term_focus && key(Modifiers::COMMAND, Key::Backslash) {
            if let Some(idx) = self.active_doc_index() {
                self.split_doc = if self.split_doc.is_some() {
                    None
                } else {
                    Some(idx)
                };
            }
        }
        if !term_focus && key(Modifiers::NONE, Key::F12) {
            self.trigger_lsp_query("textDocument/definition");
        }
        if !term_focus && key(Modifiers::COMMAND | Modifiers::SHIFT, Key::T) {
            self.reopen_closed_editor();
        }
        if !term_focus && key(Modifiers::COMMAND | Modifiers::SHIFT, Key::H) {
            self.sidebar = true;
            self.panel = Panel::Search;
            self.search_panel_state.replace_open = true;
        }
        if !term_focus && key(Modifiers::COMMAND, Key::D) {
            if let Some(idx) = self.active_doc_index() {
                let c = self.cursor;
                self.docs[idx].add_cursor_next_occurrence(c, c);
            }
        }
        if !term_focus && key(Modifiers::COMMAND | Modifiers::SHIFT, Key::L) {
            if let Some(idx) = self.active_doc_index() {
                let c = self.cursor;
                self.docs[idx].select_all_occurrences(c, c);
            }
        }
        if !term_focus && key(Modifiers::COMMAND, Key::I) {
            self.inline_chat_open = !self.inline_chat_open;
            if self.inline_chat_open {
                self.inline_chat_focus_req = true;
            }
        }
        if !term_focus {
            if let Some(idx) = self.active_doc_index() {
                if self.docs[idx].ghost_text.is_some() {
                    if key(Modifiers::NONE, Key::Tab) {
                        if let Some(next_cur) = self.docs[idx].accept_ghost_text() {
                            self.cursor = next_cur;
                            self.selection = Some((next_cur, next_cur));
                        }
                    } else if key(Modifiers::NONE, Key::Escape) {
                        self.docs[idx].dismiss_ghost_text();
                    }
                }
            }
        }
        if !term_focus && key(Modifiers::COMMAND | Modifiers::SHIFT, Key::OpenBracket) {
            if let Some(idx) = self.active_doc_index() {
                let (ln, _) = cursor_line_col(&self.docs[idx].text, self.cursor);
                self.docs[idx].toggle_fold_at_line(ln);
            }
        }
        if !term_focus && key(Modifiers::COMMAND | Modifiers::SHIFT, Key::CloseBracket) {
            if let Some(idx) = self.active_doc_index() {
                self.docs[idx].unfold_all();
            }
        }
        if key(Modifiers::COMMAND, Key::Equals) || key(Modifiers::COMMAND, Key::Plus) {
            self.editor_settings.font_size = (self.editor_settings.font_size + 1.0).min(28.0);
            self.persist_settings();
        }
        if key(Modifiers::COMMAND, Key::Minus) {
            self.editor_settings.font_size = (self.editor_settings.font_size - 1.0).max(9.0);
            self.persist_settings();
        }
        if !term_focus && key(Modifiers::COMMAND, Key::B) {
            self.sidebar = !self.sidebar;
            self.persist_settings();
        }
        if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Backtick) {
            self.show_bottom = true;
            self.bottom_tab = BottomTab::Terminal;
            let root = self.root.clone();
            self.open_new_terminal(&root, ctx);
            self.persist_settings();
        } else if key(Modifiers::COMMAND, Key::J) || key(Modifiers::COMMAND, Key::Backtick) {
            self.show_bottom = !self.show_bottom;
            self.bottom_tab = BottomTab::Terminal;
            if self.show_bottom {
                self.term_canvas_focused = true;
            }
            self.persist_settings();
        }
        if term_focus && key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Num5) {
            let root = self.root.clone();
            self.split_active_terminal_with_profile(&root, ShellProfile::Default, ctx);
        }
        if !term_focus && key(Modifiers::NONE, Key::F9) {
            self.toggle_breakpoint_at_cursor();
        }
        if !term_focus && key(Modifiers::SHIFT, Key::F8) {
            self.jump_problem_step(false);
        } else if !term_focus && key(Modifiers::NONE, Key::F8) {
            self.jump_problem_step(true);
        }
        if !term_focus && key(Modifiers::COMMAND | Modifiers::SHIFT, Key::N) {
            self.open_new_window();
        }
        if !term_focus && key(Modifiers::COMMAND | Modifiers::SHIFT, Key::B) {
            self.run_shell_preset(ctx, "Cargo Check", "cargo", &["check", "--workspace"]);
            self.run_cargo_diagnostics(ctx);
        }
        if !term_focus && key(Modifiers::ALT, Key::Z) {
            self.execute_extended_command(ctx, ExtendedCommand::ToggleWordWrap);
        }
        if key(Modifiers::NONE, Key::F11) {
            let is_fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!is_fs));
        }
        if !term_focus && key(Modifiers::COMMAND, Key::Comma) {
            self.open_settings_tab();
        }
        let allow_editor_undo = self.editor_has_focus || (!term_focus && !ctx.wants_keyboard_input());
        if allow_editor_undo {
            if key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || key(Modifiers::COMMAND, Key::Y)
            {
                self.redo_active_doc();
            } else if key(Modifiers::COMMAND, Key::Z) {
                self.undo_active_doc();
            }
        }
    }

    fn render_file_menu_contents(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        open_recent_ws: &mut Option<PathBuf>,
    ) {
        ui.set_min_width(235.0);
        if ui.button("New Text File   Ctrl+N").clicked() {
            ui.close_menu();
            self.new_file();
        }
        if ui.button("New File...   Ctrl+Alt+N").clicked() {
            ui.close_menu();
            self.new_file();
        }
        if ui.button("New Window   Ctrl+Shift+N").clicked() {
            ui.close_menu();
            self.open_new_window();
        }
        ui.separator();
        if ui.button("Open File...   Ctrl+O").clicked() {
            ui.close_menu();
            self.pick_file();
        }
        if ui.button("Open Folder...").clicked() {
            ui.close_menu();
            if let Some(path) = self.dialog().pick_folder() {
                self.change_workspace(&path);
            }
        }
        if ui.button("Open Workspace...").clicked() {
            ui.close_menu();
            if let Some(path) = self.dialog().pick_folder() {
                self.change_workspace(&path);
            }
        }
        if ui.button("Add Folder to Workspace...").clicked() {
            ui.close_menu();
            if let Some(path) = self.dialog().pick_folder() {
                self.change_workspace(&path);
            }
        }
        ui.menu_button("Open Recent", |ui| {
            ui.set_min_width(240.0);
            if self.recent_workspaces.is_empty() && self.mru_files.is_empty() {
                ui.add_enabled(false, egui::Button::new("No recent workspaces or files"));
            }
            for ws in self.recent_workspaces.clone() {
                if ui.button(ws.display().to_string()).clicked() {
                    *open_recent_ws = Some(ws);
                    ui.close_menu();
                }
            }
            if !self.mru_files.is_empty() {
                ui.separator();
                let mut open_file_req = None;
                for f in self.mru_files.iter().take(6) {
                    let lbl = f
                        .strip_prefix(&self.root)
                        .unwrap_or(f)
                        .display()
                        .to_string();
                    if ui.button(lbl).clicked() {
                        open_file_req = Some(f.clone());
                        ui.close_menu();
                    }
                }
                if let Some(p) = open_file_req {
                    let _ = self.open_file(&p);
                }
            }
            if !self.recent_workspaces.is_empty() || !self.mru_files.is_empty() {
                ui.separator();
                if ui.button("Clear Recently Opened").clicked() {
                    self.recent_workspaces.clear();
                    self.mru_files.clear();
                    self.persist_settings();
                    ui.close_menu();
                }
            }
        });
        ui.separator();
        let has_doc = self.active_doc_index().is_some();
        if ui
            .add_enabled(has_doc, egui::Button::new("Save   Ctrl+S"))
            .clicked()
        {
            ui.close_menu();
            self.save();
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Save As..."))
            .clicked()
        {
            ui.close_menu();
            self.save_copy();
        }
        if ui.button("Save All   Ctrl+Shift+S").clicked() {
            ui.close_menu();
            self.save_all();
        }
        ui.separator();
        if ui
            .checkbox(&mut self.editor_settings.auto_save, "Auto Save")
            .changed()
        {
            self.persist_settings();
        }
        ui.separator();
        ui.menu_button("Preferences", |ui| {
            ui.set_min_width(220.0);
            if ui.button("Settings   Ctrl+,").clicked() {
                ui.close_menu();
                self.settings_subtab = SettingsSubTab::General;
                self.open_settings_tab();
            }
            if ui.button("Extensions   Ctrl+Shift+X").clicked() {
                ui.close_menu();
                self.sidebar = true;
                self.panel = Panel::Extensions;
            }
            if ui.button("Keyboard Shortcuts   Ctrl+K Ctrl+S").clicked() {
                ui.close_menu();
                self.settings_subtab = SettingsSubTab::Shortcuts;
                self.open_settings_tab();
            }
            if ui.button("Color Theme   Ctrl+K Ctrl+T").clicked() {
                ui.close_menu();
                let root = self.root.clone();
                self.overlays.open_theme_picker(&root, self.palette.name);
            }
            if ui.button("File Icon Theme").clicked() {
                ui.close_menu();
                let root = self.root.clone();
                self.overlays.open(OverlayMode::IconThemePicker, &root);
            }
        });
        ui.separator();
        if ui
            .add_enabled(has_doc, egui::Button::new("Revert File"))
            .clicked()
        {
            ui.close_menu();
            self.revert_active_doc();
        }
        if ui
            .add_enabled(
                self.has_any_closable_tab(),
                egui::Button::new("Close Editor   Ctrl+W"),
            )
            .clicked()
        {
            ui.close_menu();
            self.close_active_tab();
        }
        if ui.button("Close All Editors").clicked() {
            ui.close_menu();
            while !self.docs.is_empty() {
                let before = self.docs.len();
                self.close_doc(0);
                if self.docs.len() == before {
                    break;
                }
            }
            self.editor_terminals.clear();
            self.settings_tab_open = false;
            self.diff_tab = None;
            self.active_tab = None;
        }
        if ui.button("Close Folder").clicked() {
            ui.close_menu();
            while !self.docs.is_empty() {
                let before = self.docs.len();
                self.close_doc(0);
                if self.docs.len() == before {
                    break;
                }
            }
            self.active_tab = None;
            self.status = "Folder closed".into();
        }
        ui.separator();
        if ui.button("Exit").clicked() {
            ui.close_menu();
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn render_edit_menu_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.set_min_width(235.0);
        let can_undo = self
            .active_doc_index()
            .is_some_and(|i| self.docs[i].can_undo());
        let can_redo = self
            .active_doc_index()
            .is_some_and(|i| self.docs[i].can_redo());
        if ui
            .add_enabled(can_undo, egui::Button::new("Undo   Ctrl+Z"))
            .clicked()
        {
            ui.close_menu();
            self.undo_active_doc();
        }
        if ui
            .add_enabled(can_redo, egui::Button::new("Redo   Ctrl+Y"))
            .clicked()
        {
            ui.close_menu();
            self.redo_active_doc();
        }
        ui.separator();
        let has_doc = self.active_doc_index().is_some();
        let has_copy = has_doc
            || self.term_canvas_focused
            || matches!(self.active_tab, Some(CenterTab::EditorTerminal(_)));
        if ui
            .add_enabled(has_doc, egui::Button::new("Cut   Ctrl+X"))
            .clicked()
        {
            ui.close_menu();
            self.copy_active_editor_text(ctx, true);
        }
        if ui
            .add_enabled(has_copy, egui::Button::new("Copy   Ctrl+C"))
            .clicked()
        {
            ui.close_menu();
            self.copy_active_editor_text(ctx, false);
        }
        ui.menu_button("Copy As", |ui| {
            ui.set_min_width(195.0);
            if ui
                .add_enabled(has_doc, egui::Button::new("Copy Path"))
                .clicked()
            {
                ui.close_menu();
                if let Some(idx) = self.active_doc_index() {
                    ctx.copy_text(self.docs[idx].path.display().to_string());
                }
            }
            if ui
                .add_enabled(has_doc, egui::Button::new("Copy Relative Path"))
                .clicked()
            {
                ui.close_menu();
                if let Some(idx) = self.active_doc_index() {
                    let rel = self.docs[idx]
                        .path
                        .strip_prefix(&self.root)
                        .unwrap_or(&self.docs[idx].path)
                        .display()
                        .to_string();
                    ctx.copy_text(rel);
                }
            }
            if ui
                .add_enabled(has_doc, egui::Button::new("Copy With Syntax"))
                .clicked()
            {
                ui.close_menu();
                if let Some(idx) = self.active_doc_index() {
                    let lid = dardcor_extensions::language(&self.docs[idx].path)
                        .map_or("", |l| l.id);
                    let snippet = if let Some((a, b)) = self.last_selection_range.filter(|(a, b)| b > a) {
                        self.docs[idx]
                            .text
                            .chars()
                            .skip(a)
                            .take(b - a)
                            .collect::<String>()
                    } else {
                        self.docs[idx].text.clone()
                    };
                    ctx.copy_text(format!("```{lid}\n{snippet}\n```"));
                }
            }
        });
        if ui.button("Paste   Ctrl+V").clicked() {
            ui.close_menu();
            self.paste_active_target();
        }
        ui.separator();
        if ui.button("Find   Ctrl+F").clicked() {
            ui.close_menu();
            if matches!(self.active_tab, Some(CenterTab::EditorTerminal(_))) {
                self.editor_term_find_open = true;
                self.term_find_focus = true;
            } else {
                self.find_open = true;
                self.find_focus_req = true;
            }
        }
        if ui.button("Replace   Ctrl+H").clicked() {
            ui.close_menu();
            self.find_open = true;
            self.find_focus_req = true;
        }
        ui.separator();
        if ui.button("Find in Files   Ctrl+Shift+F").clicked() {
            ui.close_menu();
            self.sidebar = true;
            self.panel = Panel::Search;
        }
        if ui.button("Replace in Files   Ctrl+Shift+H").clicked() {
            ui.close_menu();
            self.sidebar = true;
            self.panel = Panel::Search;
            self.search_panel_state.replace_open = true;
        }
        ui.separator();
        if ui
            .add_enabled(has_doc, egui::Button::new("Toggle Line Comment   Ctrl+/"))
            .clicked()
        {
            ui.close_menu();
            self.execute_extended_command(ctx, ExtendedCommand::ToggleComment);
        }
        if ui
            .add_enabled(
                has_doc,
                egui::Button::new("Toggle Block Comment   Shift+Alt+A"),
            )
            .clicked()
        {
            ui.close_menu();
            self.toggle_block_comment_active_doc();
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Format Document   Shift+Alt+F"))
            .clicked()
        {
            ui.close_menu();
            self.format_active_document();
        }
    }

    fn render_selection_menu_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.set_min_width(245.0);
        let has_doc = self.active_doc_index().is_some();
        if ui.button("Select All   Ctrl+A").clicked() {
            ui.close_menu();
            self.select_all_active_target();
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Expand Selection   Shift+Alt+Right"))
            .clicked()
        {
            ui.close_menu();
            self.expand_selection_active_doc();
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Shrink Selection   Shift+Alt+Left"))
            .clicked()
        {
            ui.close_menu();
            self.last_selection_range = None;
            self.selection = Some((self.cursor, self.cursor));
        }
        ui.separator();
        if ui
            .add_enabled(has_doc, egui::Button::new("Copy Line Up   Shift+Alt+Up"))
            .clicked()
        {
            ui.close_menu();
            if let Some(idx) = self.active_doc_index() {
                let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
                let _ = self.docs[idx].duplicate_lines(s, e);
                self.selection = Some((s, s));
            }
        }
        if ui
            .add_enabled(
                has_doc,
                egui::Button::new("Copy Line Down   Shift+Alt+Down"),
            )
            .clicked()
        {
            ui.close_menu();
            self.execute_extended_command(ctx, ExtendedCommand::DuplicateLine);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Move Line Up   Alt+Up"))
            .clicked()
        {
            ui.close_menu();
            self.execute_extended_command(ctx, ExtendedCommand::MoveLineUp);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Move Line Down   Alt+Down"))
            .clicked()
        {
            ui.close_menu();
            self.execute_extended_command(ctx, ExtendedCommand::MoveLineDown);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Delete Line   Ctrl+Shift+K"))
            .clicked()
        {
            ui.close_menu();
            self.execute_extended_command(ctx, ExtendedCommand::DeleteLine);
        }
        ui.separator();
        if ui
            .add_enabled(has_doc, egui::Button::new("Indent Line   Tab"))
            .clicked()
        {
            ui.close_menu();
            if let Some(idx) = self.active_doc_index() {
                let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
                let tab_size = self.editor_settings.tab_size;
                let (ns, ne) = self.docs[idx].indent_lines(s, e, tab_size, false);
                self.selection = Some((ns, ne));
            }
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Outdent Line   Shift+Tab"))
            .clicked()
        {
            ui.close_menu();
            if let Some(idx) = self.active_doc_index() {
                let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
                let tab_size = self.editor_settings.tab_size;
                let (ns, ne) = self.docs[idx].indent_lines(s, e, tab_size, true);
                self.selection = Some((ns, ne));
            }
        }
        ui.separator();
        if ui
            .add_enabled(has_doc, egui::Button::new("Add Cursor Above   Ctrl+Alt+Up"))
            .clicked()
        {
            ui.close_menu();
            if let Some(idx) = self.active_doc_index() {
                let c = self.cursor;
                self.docs[idx].add_cursor_above(c);
            }
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Add Cursor Below   Ctrl+Alt+Down"))
            .clicked()
        {
            ui.close_menu();
            if let Some(idx) = self.active_doc_index() {
                let c = self.cursor;
                self.docs[idx].add_cursor_below(c);
            }
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Add Cursors to Line Ends   Shift+Alt+I"))
            .clicked()
        {
            ui.close_menu();
            if let Some(idx) = self.active_doc_index() {
                let (s, e) = self.last_selection_range.unwrap_or((self.cursor, self.cursor));
                self.docs[idx].add_cursors_to_line_ends(s, e);
            }
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Add Next Occurrence   Ctrl+D"))
            .clicked()
        {
            ui.close_menu();
            self.execute_overlay_parity_command(ctx, OverlayParityCommand::AddNextOccurrence);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Select All Occurrences   Ctrl+Shift+L"))
            .clicked()
        {
            ui.close_menu();
            self.execute_overlay_parity_command(ctx, OverlayParityCommand::SelectAllOccurrences);
        }
    }

    fn render_view_menu_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.set_min_width(245.0);
        if ui.button("Command Palette...   Ctrl+Shift+P").clicked() {
            ui.close_menu();
            let root = self.root.clone();
            self.overlays.open(OverlayMode::CommandPalette, &root);
        }
        if ui.button("Open View...").clicked() {
            ui.close_menu();
            let root = self.root.clone();
            self.overlays.open(OverlayMode::CommandPalette, &root);
        }
        ui.separator();
        ui.menu_button("Appearance", |ui| {
            ui.set_min_width(230.0);
            let is_fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            if ui.button("Full Screen   F11").clicked() {
                ui.close_menu();
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!is_fs));
            }
            if ui.button("Zen Mode   Ctrl+K Z").clicked() {
                ui.close_menu();
                let zen = self.sidebar || self.chat_visible || self.show_bottom;
                self.sidebar = !zen;
                self.chat_visible = !zen;
                self.show_bottom = false;
                self.persist_settings();
            }
            ui.separator();
            let mut changed = false;
            changed |= ui.checkbox(&mut self.menu_bar_visible, "Menu Bar").changed();
            changed |= ui
                .checkbox(&mut self.sidebar, "Primary Side Bar   Ctrl+B")
                .changed();
            changed |= ui
                .checkbox(&mut self.chat_visible, "Secondary Side Bar (Chat)")
                .changed();
            changed |= ui
                .checkbox(&mut self.show_bottom, "Panel   Ctrl+`")
                .changed();
            ui.checkbox(&mut self.activity_bar_visible, "Activity Bar");
            ui.checkbox(&mut self.activity_bar_compact, "Activity Bar Compact Mode");
            ui.checkbox(&mut self.status_bar_visible, "Status Bar");
            ui.separator();
            if ui.button("Zoom In   Ctrl+=").clicked() {
                ui.close_menu();
                self.execute_overlay_parity_command(ctx, OverlayParityCommand::ZoomIn);
            }
            if ui.button("Zoom Out   Ctrl+-").clicked() {
                ui.close_menu();
                self.execute_overlay_parity_command(ctx, OverlayParityCommand::ZoomOut);
            }
            if ui.button("Reset Zoom   Ctrl+0").clicked() {
                ui.close_menu();
                self.execute_overlay_parity_command(ctx, OverlayParityCommand::ZoomReset);
            }
            if changed {
                self.persist_settings();
            }
        });
        ui.menu_button("Editor Layout", |ui| {
            ui.set_min_width(215.0);
            let has_doc = self.active_doc_index().is_some();
            if ui
                .add_enabled(has_doc, egui::Button::new("Split Up"))
                .clicked()
            {
                ui.close_menu();
                self.split_direction = SplitDirection::Up;
                self.split_doc = self.active_doc_index();
            }
            if ui
                .add_enabled(has_doc, egui::Button::new("Split Down"))
                .clicked()
            {
                ui.close_menu();
                self.split_direction = SplitDirection::Down;
                self.split_doc = self.active_doc_index();
            }
            if ui
                .add_enabled(has_doc, egui::Button::new("Split Left"))
                .clicked()
            {
                ui.close_menu();
                self.split_direction = SplitDirection::Left;
                self.split_doc = self.active_doc_index();
            }
            if ui
                .add_enabled(has_doc, egui::Button::new("Split Right   Ctrl+\\"))
                .clicked()
            {
                ui.close_menu();
                self.split_direction = SplitDirection::Right;
                self.execute_extended_command(ctx, ExtendedCommand::SplitEditorRight);
            }
            ui.separator();
            if ui
                .add_enabled(has_doc, egui::Button::new("Two Columns"))
                .clicked()
            {
                ui.close_menu();
                self.split_direction = SplitDirection::Right;
                self.split_doc = self.active_doc_index();
            }
            if ui
                .add_enabled(self.split_doc.is_some(), egui::Button::new("Single"))
                .clicked()
            {
                ui.close_menu();
                self.split_doc = None;
            }
        });
        ui.separator();
        if ui.button("Explorer   Ctrl+Shift+E").clicked() {
            ui.close_menu();
            self.sidebar = true;
            self.panel = Panel::Files;
        }
        if ui.button("Search   Ctrl+Shift+F").clicked() {
            ui.close_menu();
            self.sidebar = true;
            self.panel = Panel::Search;
        }
        if ui.button("Source Control   Ctrl+Shift+G").clicked() {
            ui.close_menu();
            self.sidebar = true;
            self.panel = Panel::Git;
            self.refresh_git(ctx);
        }
        if ui.button("Run and Debug   Ctrl+Shift+D").clicked() {
            ui.close_menu();
            self.sidebar = true;
            self.panel = Panel::Debug;
        }
        if ui.button("Extensions   Ctrl+Shift+X").clicked() {
            ui.close_menu();
            self.sidebar = true;
            self.panel = Panel::Extensions;
        }
        if ui.button("Chat   Ctrl+Alt+I").clicked() {
            ui.close_menu();
            self.chat_visible = !self.chat_visible;
            self.persist_settings();
        }
        if ui.button("Model (Dardcor Router)   Ctrl+Shift+R").clicked() {
            ui.close_menu();
            self.open_agents_tab();
        }
        if ui.button("Agents (ACP)").clicked() {
            ui.close_menu();
            self.open_agents_tab();
        }
        ui.separator();
        if ui.button("Problems").clicked() {
            ui.close_menu();
            self.show_bottom = true;
            self.bottom_tab = BottomTab::Problems;
            self.persist_settings();
        }
        if ui.button("Output").clicked() {
            ui.close_menu();
            self.show_bottom = true;
            self.bottom_tab = BottomTab::Output;
            self.persist_settings();
        }
        if ui.button("Debug Console").clicked() {
            ui.close_menu();
            self.show_bottom = true;
            self.bottom_tab = BottomTab::DebugConsole;
            self.persist_settings();
        }
        if ui.button("Terminal   Ctrl+`").clicked() {
            ui.close_menu();
            self.show_bottom = true;
            self.bottom_tab = BottomTab::Terminal;
            self.term_canvas_focused = true;
            self.persist_settings();
        }
        ui.separator();
        if ui
            .checkbox(&mut self.editor_settings.word_wrap, "Word Wrap   Alt+Z")
            .changed()
        {
            self.persist_settings();
        }
        if ui
            .checkbox(&mut self.editor_settings.show_minimap, "Show Minimap")
            .changed()
        {
            self.persist_settings();
        }
        if ui
            .checkbox(
                &mut self.editor_settings.show_line_numbers,
                "Show Line Numbers",
            )
            .changed()
        {
            self.persist_settings();
        }
        if ui
            .checkbox(
                &mut self.editor_settings.show_indent_guides,
                "Show Indent Guides",
            )
            .changed()
        {
            self.persist_settings();
        }
        if ui
            .checkbox(
                &mut self.editor_settings.render_whitespace,
                "Render Whitespace",
            )
            .changed()
        {
            self.persist_settings();
        }
        ui.checkbox(&mut self.sticky_scroll_enabled, "Sticky Scroll");
    }

    fn render_go_menu_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.set_min_width(245.0);
        let can_back = self.nav_index > 0;
        let can_fwd = self.nav_index + 1 < self.nav_history.len();
        if ui.add_enabled(can_back, egui::Button::new("Back")).clicked() {
            ui.close_menu();
            self.nav_index -= 1;
            if let Some(p) = self.nav_history.get(self.nav_index).cloned() {
                let _ = self.open_file(&p);
            }
        }
        if ui
            .add_enabled(can_fwd, egui::Button::new("Forward"))
            .clicked()
        {
            ui.close_menu();
            self.nav_index += 1;
            if let Some(p) = self.nav_history.get(self.nav_index).cloned() {
                let _ = self.open_file(&p);
            }
        }
        if ui
            .add_enabled(
                self.last_edit_location.is_some(),
                egui::Button::new("Last Edit Location   Ctrl+K Ctrl+Q"),
            )
            .clicked()
        {
            ui.close_menu();
            if let Some((path, pos)) = self.last_edit_location.clone() {
                if self.open_file(&path).is_ok() {
                    self.selection = Some((pos, pos));
                }
            }
        }
        ui.separator();
        if ui.button("Go to File...   Ctrl+P").clicked() {
            ui.close_menu();
            let root = self.root.clone();
            let mru = self.mru_files.clone();
            self.overlays.open_quick_open_with_mru(&root, &mru);
        }
        if ui
            .button("Go to Symbol in Workspace...   Ctrl+T")
            .clicked()
        {
            ui.close_menu();
            let root = self.root.clone();
            self.overlays.open(OverlayMode::GoToSymbol, &root);
        }
        if ui
            .button("Go to Symbol in Editor...   Ctrl+Shift+O")
            .clicked()
        {
            ui.close_menu();
            self.execute_extended_command(ctx, ExtendedCommand::GoToSymbol);
        }
        let has_doc = self.active_doc_index().is_some();
        if ui
            .add_enabled(has_doc, egui::Button::new("Go to Definition   F12"))
            .clicked()
        {
            ui.close_menu();
            self.trigger_lsp_query("textDocument/definition");
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Go to Declaration"))
            .clicked()
        {
            ui.close_menu();
            self.trigger_lsp_query("textDocument/declaration");
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Go to Type Definition"))
            .clicked()
        {
            ui.close_menu();
            self.trigger_lsp_query("textDocument/typeDefinition");
        }
        if ui
            .add_enabled(
                has_doc,
                egui::Button::new("Go to Implementations   Ctrl+F12"),
            )
            .clicked()
        {
            ui.close_menu();
            self.trigger_lsp_query("textDocument/implementation");
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Go to References   Shift+F12"))
            .clicked()
        {
            ui.close_menu();
            self.trigger_lsp_query("textDocument/references");
        }
        if ui.button("Go to Line/Column...   Ctrl+G").clicked() {
            ui.close_menu();
            let root = self.root.clone();
            self.overlays.open(OverlayMode::GoToLine, &root);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Go to Bracket   Ctrl+Shift+\\"))
            .clicked()
        {
            ui.close_menu();
            if let Some(idx) = self.active_doc_index() {
                if let Some((_, target)) =
                    crate::document::find_matching_bracket(&self.docs[idx].text, self.cursor)
                {
                    self.selection = Some((target, target));
                }
            }
        }
        ui.separator();
        if ui.button("Next Problem   F8").clicked() {
            ui.close_menu();
            self.jump_problem_step(true);
        }
        if ui.button("Previous Problem   Shift+F8").clicked() {
            ui.close_menu();
            self.jump_problem_step(false);
        }
        if ui.button("Next Change   Alt+F5").clicked() {
            ui.close_menu();
            if let Some(ch) = self.git_unstaged.first().or(self.git_staged.first()) {
                let p = ch.abs_path.clone();
                let _ = self.open_file(&p);
            }
        }
        if ui.button("Previous Change   Shift+Alt+F5").clicked() {
            ui.close_menu();
            if let Some(ch) = self.git_unstaged.last().or(self.git_staged.last()) {
                let p = ch.abs_path.clone();
                let _ = self.open_file(&p);
            }
        }
        ui.separator();
        if ui.button("Switch Git Branch...").clicked() {
            ui.close_menu();
            self.open_branch_switcher();
        }
    }

    fn render_run_menu_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.set_min_width(245.0);
        if ui.button("Start Debugging   F5").clicked() {
            ui.close_menu();
            self.sidebar = true;
            self.panel = Panel::Debug;
            self.run_shell_preset(ctx, "Cargo Run", "cargo", &["run"]);
        }
        if ui.button("Run Without Debugging   Ctrl+F5").clicked() {
            ui.close_menu();
            self.run_shell_preset(ctx, "Cargo Run", "cargo", &["run"]);
        }
        if ui
            .add_enabled(
                self.task_job.is_some(),
                egui::Button::new("Stop Debugging   Shift+F5"),
            )
            .clicked()
        {
            ui.close_menu();
            self.task_cancel.store(true, Ordering::Relaxed);
            self.push_notification(NotificationLevel::Warning, "Stopping running task...");
        }
        if ui.button("Restart Debugging   Ctrl+Shift+F5").clicked() {
            ui.close_menu();
            self.task_cancel.store(true, Ordering::Relaxed);
            self.run_shell_preset(ctx, "Cargo Run", "cargo", &["run"]);
        }
        ui.separator();
        if ui.button("Continue   F5").clicked() {
            ui.close_menu();
            self.execute_overlay_parity_command(ctx, OverlayParityCommand::DebugContinue);
        }
        if ui.button("Step Over   F10").clicked() {
            ui.close_menu();
            self.execute_overlay_parity_command(ctx, OverlayParityCommand::DebugStepOver);
        }
        if ui.button("Step Into   F11").clicked() {
            ui.close_menu();
            self.execute_overlay_parity_command(ctx, OverlayParityCommand::DebugStepInto);
        }
        if ui.button("Step Out   Shift+F11").clicked() {
            ui.close_menu();
            self.execute_overlay_parity_command(ctx, OverlayParityCommand::DebugStepOut);
        }
        ui.separator();
        if ui.button("Cargo Check Workspace   Ctrl+Shift+B").clicked() {
            ui.close_menu();
            self.run_shell_preset(ctx, "Cargo Check", "cargo", &["check", "--workspace"]);
            self.run_cargo_diagnostics(ctx);
        }
        if ui.button("Cargo Test Workspace").clicked() {
            ui.close_menu();
            self.run_shell_preset(ctx, "Cargo Test", "cargo", &["test", "--workspace"]);
        }
        if ui.button("Cargo Clippy (-D warnings)").clicked() {
            ui.close_menu();
            self.run_shell_preset(
                ctx,
                "Cargo Clippy",
                "cargo",
                &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
            );
        }
        ui.separator();
        if ui
            .add_enabled(
                self.active_doc_index().is_some(),
                egui::Button::new("Toggle Breakpoint   F9"),
            )
            .clicked()
        {
            ui.close_menu();
            self.toggle_breakpoint_at_cursor();
        }
        if ui
            .add_enabled(
                !self.breakpoints.is_empty(),
                egui::Button::new(if self.breakpoints_enabled {
                    "Disable All Breakpoints"
                } else {
                    "Enable All Breakpoints"
                }),
            )
            .clicked()
        {
            ui.close_menu();
            self.breakpoints_enabled = !self.breakpoints_enabled;
            self.status = if self.breakpoints_enabled {
                "All breakpoints enabled".into()
            } else {
                "All breakpoints disabled".into()
            };
        }
        if ui
            .add_enabled(
                !self.breakpoints.is_empty(),
                egui::Button::new("Remove All Breakpoints"),
            )
            .clicked()
        {
            ui.close_menu();
            self.breakpoints.clear();
        }
        ui.separator();
        if ui.button("Open Run & Debug View   Ctrl+Shift+D").clicked() {
            ui.close_menu();
            self.sidebar = true;
            self.panel = Panel::Debug;
        }
    }

    fn render_terminal_menu_contents(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.set_min_width(245.0);
        if ui.button("New Terminal   Ctrl+Shift+`").clicked() {
            ui.close_menu();
            self.show_bottom = true;
            self.bottom_tab = BottomTab::Terminal;
            let root = self.root.clone();
            self.open_new_terminal(&root, ctx);
        }
        if ui.button("New Terminal in Editor Area").clicked() {
            ui.close_menu();
            let root = self.root.clone();
            self.open_editor_terminal(&root, ctx);
        }
        if ui.button("Split Terminal   Ctrl+Shift+5").clicked() {
            ui.close_menu();
            self.show_bottom = true;
            self.bottom_tab = BottomTab::Terminal;
            let root = self.root.clone();
            let prof = self
                .active_term()
                .map(Terminal::profile)
                .unwrap_or(ShellProfile::Default);
            self.split_active_terminal_with_profile(&root, prof, ctx);
        }
        ui.menu_button("New Terminal With Profile", |ui| {
            ui.set_min_width(210.0);
            for prof in available_profiles() {
                if ui.button(format!("{} (Bottom Panel)", prof.label())).clicked() {
                    ui.close_menu();
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Terminal;
                    let root = self.root.clone();
                    self.open_new_terminal_with_profile(&root, prof, ctx);
                }
            }
            ui.separator();
            for prof in available_profiles() {
                if ui.button(format!("{} (Editor Area)", prof.label())).clicked() {
                    ui.close_menu();
                    let root = self.root.clone();
                    self.open_editor_terminal_with_profile(&root, prof, ctx);
                }
            }
        });
        ui.separator();
        let has_doc = self.active_doc_index().is_some();
        if ui
            .add_enabled(has_doc, egui::Button::new("Run Active File"))
            .clicked()
        {
            ui.close_menu();
            self.run_active_file_in_terminal(ctx);
        }
        if ui
            .add_enabled(has_doc, egui::Button::new("Run Selected Text"))
            .clicked()
        {
            ui.close_menu();
            self.run_selected_text_in_terminal(ctx);
        }
        ui.separator();
        if ui.button("Run Task...").clicked() {
            ui.close_menu();
            let root = self.root.clone();
            self.overlays.open(OverlayMode::CommandPalette, &root);
        }
        if ui.button("Run Build Task...   Ctrl+Shift+B").clicked() {
            ui.close_menu();
            self.run_shell_preset(ctx, "Cargo Check", "cargo", &["check", "--workspace"]);
            self.run_cargo_diagnostics(ctx);
        }
        if ui.button("Configure Tasks...").clicked() {
            ui.close_menu();
            let tasks_path = self.root.join(".vscode").join("tasks.json");
            if tasks_path.exists() {
                let _ = self.open_file(&tasks_path);
            } else {
                self.push_notification(
                    NotificationLevel::Info,
                    "No .vscode/tasks.json found; use Cargo presets in Run menu.",
                );
            }
        }
        if ui.button("Clear Terminal   Ctrl+K").clicked() {
            ui.close_menu();
            if let Some(CenterTab::EditorTerminal(ti)) = self.active_tab {
                if let Some((_, t)) = self.editor_terminals.get_mut(ti) {
                    t.clear_buffer();
                }
            } else if let Some(t) = self.active_term_mut() {
                t.clear_buffer();
            }
        }
        if ui.button("Restart Active Terminal").clicked() {
            ui.close_menu();
            if let Some(CenterTab::EditorTerminal(ti)) = self.active_tab {
                if let Some((_, t)) = self.editor_terminals.get(ti) {
                    let prof = t.profile();
                    if let Ok(fresh) = Terminal::open_with_profile(&self.root, prof, ctx.clone()) {
                        self.editor_terminals[ti].1 = fresh;
                    }
                }
            } else {
                self.restart_active_terminal(ctx);
            }
        }
        if ui.button("Kill Active Terminal").clicked() {
            ui.close_menu();
            if let Some(CenterTab::EditorTerminal(ti)) = self.active_tab {
                self.close_editor_terminal(ti);
            } else if let Some(g) = self.terminals.get(self.active_terminal) {
                let p = g.active_pane;
                self.kill_terminal(self.active_terminal, p);
            }
        }
        ui.separator();
        if ui.button("Toggle Terminal Panel   Ctrl+`").clicked() {
            ui.close_menu();
            self.show_bottom = !self.show_bottom;
            self.bottom_tab = BottomTab::Terminal;
            if self.show_bottom {
                self.term_canvas_focused = true;
            }
            self.persist_settings();
        }
        if ui.button("Configure Terminal Settings").clicked() {
            ui.close_menu();
            self.settings_subtab = SettingsSubTab::General;
            self.open_settings_tab();
        }
    }

    fn render_help_menu_contents(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(230.0);
        if ui.button("Welcome").clicked() {
            ui.close_menu();
            self.active_tab = None;
        }
        if ui.button("Show All Commands   Ctrl+Shift+P").clicked() {
            ui.close_menu();
            let root = self.root.clone();
            self.overlays.open(OverlayMode::CommandPalette, &root);
        }
        if ui.button("Documentation").clicked() {
            ui.close_menu();
            let _ = open_external_url("https://github.com/Dardcor/Dardcor-Code");
        }
        if ui.button("Show Release Notes").clicked() {
            ui.close_menu();
            self.push_notification(
                NotificationLevel::Info,
                "Dardcor Code v1.0.1: Workbench parity, responsive status bar, and animations.",
            );
        }
        if ui.button("Tips and Tricks").clicked() {
            ui.close_menu();
            self.push_notification(
                NotificationLevel::Info,
                "Tip: Press Ctrl+Shift+P for Command Palette, Ctrl+P for Quick Open.",
            );
        }
        if ui
            .button("Keyboard Shortcuts Reference   Ctrl+K Ctrl+S")
            .clicked()
        {
            ui.close_menu();
            self.settings_subtab = SettingsSubTab::Shortcuts;
            self.open_settings_tab();
        }
        ui.separator();
        if ui.button("Check for Updates...").clicked() {
            ui.close_menu();
            self.push_notification(
                NotificationLevel::Info,
                "Dardcor Code v1.0.1 is up to date.",
            );
        }
        if ui.button("Open Model (Dardcor Router)   Ctrl+Shift+R").clicked() {
            ui.close_menu();
            self.open_agents_tab();
        }
        if ui.button("View License").clicked() {
            ui.close_menu();
            self.license_dialog_open = true;
        }
        if ui.button("About Dardcor Code").clicked() {
            ui.close_menu();
            self.about_dialog_open = true;
        }
    }

    fn render_title_bar(&mut self, ctx: &egui::Context) {
        let ws_name = self
            .root
            .file_name()
            .unwrap_or(self.root.as_os_str())
            .to_string_lossy()
            .into_owned();
        let os_focused = ctx.input(|i| i.focused);
        let menu_fg = if os_focused {
            self.palette.text
        } else {
            self.palette.muted
        };

        egui::TopBottomPanel::top("custom_titlebar")
            .exact_height(35.0)
            .frame(
                egui::Frame::none()
                    .fill(self.palette.titlebar)
                    .inner_margin(egui::Margin::symmetric(8.0, 0.0)),
            )
            .show(ctx, |ui| {
                let bar_rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        Pos2::new(bar_rect.left() - 8.0, bar_rect.bottom()),
                        Pos2::new(bar_rect.right() + 8.0, bar_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, self.palette.border),
                );
                let drag_resp = ui.interact(
                    bar_rect,
                    egui::Id::new("title_drag_area"),
                    Sense::click_and_drag(),
                );
                if drag_resp.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                if drag_resp.double_clicked() {
                    let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
                }

                let avail_w = bar_rect.width();
                let right_guard = 240.0;
                let logo_w = if self.logos.is_some() { 26.0 } else { 0.0 };
                let min_center_w = 214.0;
                let menu_labels = [
                    "File",
                    "Edit",
                    "Selection",
                    "View",
                    "Go",
                    "Run",
                    "Terminal",
                    "Help",
                ];
                let menu_widths: Vec<f32> = ui.fonts(|f| {
                    menu_labels
                        .iter()
                        .map(|lbl| {
                            f.layout_no_wrap((*lbl).into(), egui::FontId::proportional(12.5), menu_fg)
                                .size()
                                .x
                                + 16.0
                        })
                        .collect()
                });
                let overflow_btn_w = 28.0;
                let avail_for_left = (avail_w - right_guard - min_center_w - logo_w).max(0.0);
                let visible_menu_count = if self.menu_bar_visible {
                    compute_visible_menu_count(avail_for_left, &menu_widths, overflow_btn_w)
                } else {
                    0
                };
                let used_menus_w: f32 = menu_widths.iter().take(visible_menu_count).sum::<f32>()
                    + if visible_menu_count < menu_labels.len() {
                        overflow_btn_w
                    } else {
                        0.0
                    };
                let left_guard = (logo_w + used_menus_w + 16.0).max(64.0);
                let max_center_w = (avail_w - left_guard - right_guard).max(160.0);
                let cmd_w = (avail_w * 0.34).clamp(160.0, (max_center_w - 54.0).max(160.0)).min(560.0);
                let center_group_w = cmd_w + 54.0;
                let ideal_cx = bar_rect.center().x;
                let min_cx = bar_rect.left() + left_guard + center_group_w * 0.5;
                let max_cx = bar_rect.right() - right_guard - center_group_w * 0.5;
                let cx = if min_cx <= max_cx {
                    ideal_cx.clamp(min_cx, max_cx)
                } else {
                    (min_cx + max_cx) * 0.5
                };
                let center_rect = Rect::from_center_size(
                    Pos2::new(cx, bar_rect.center().y),
                    Vec2::new(center_group_w, 26.0),
                );
                let mut open_recent_ws: Option<PathBuf> = None;

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if let Some(tex) = &self.logos {
                        let (logo_r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                        egui::Image::new(&tex.small_icon).paint_at(ui, logo_r);
                        ui.add_space(4.0);
                    }

                    if visible_menu_count == 0 {
                        ui.menu_button(
                            RichText::new(ui_icon_glyph(UiIcon::MoreHorizontal))
                                .font(codicon_font(15.0))
                                .color(menu_fg),
                            |ui| {
                                ui.menu_button("File", |ui| {
                                    self.render_file_menu_contents(ui, ctx, &mut open_recent_ws);
                                });
                                ui.menu_button("Edit", |ui| {
                                    self.render_edit_menu_contents(ui, ctx);
                                });
                                ui.menu_button("Selection", |ui| {
                                    self.render_selection_menu_contents(ui, ctx);
                                });
                                ui.menu_button("View", |ui| {
                                    self.render_view_menu_contents(ui, ctx);
                                });
                                ui.menu_button("Go", |ui| {
                                    self.render_go_menu_contents(ui, ctx);
                                });
                                ui.menu_button("Run", |ui| {
                                    self.render_run_menu_contents(ui, ctx);
                                });
                                ui.menu_button("Terminal", |ui| {
                                    self.render_terminal_menu_contents(ui, ctx);
                                });
                                ui.menu_button("Help", |ui| {
                                    self.render_help_menu_contents(ui);
                                });
                            },
                        );
                    } else {
                        for (idx, label) in menu_labels.iter().take(visible_menu_count).enumerate() {
                            ui.menu_button(
                                RichText::new(*label).size(12.5).color(menu_fg),
                                |ui| match idx {
                                    0 => self.render_file_menu_contents(ui, ctx, &mut open_recent_ws),
                                    1 => self.render_edit_menu_contents(ui, ctx),
                                    2 => self.render_selection_menu_contents(ui, ctx),
                                    3 => self.render_view_menu_contents(ui, ctx),
                                    4 => self.render_go_menu_contents(ui, ctx),
                                    5 => self.render_run_menu_contents(ui, ctx),
                                    6 => self.render_terminal_menu_contents(ui, ctx),
                                    _ => self.render_help_menu_contents(ui),
                                },
                            );
                        }
                        if visible_menu_count < menu_labels.len() {
                            ui.menu_button(
                                RichText::new(ui_icon_glyph(UiIcon::MoreHorizontal))
                                    .font(codicon_font(15.0))
                                    .color(self.palette.muted),
                                |ui| {
                                    for (idx, label) in
                                        menu_labels.iter().enumerate().skip(visible_menu_count)
                                    {
                                        ui.menu_button(*label, |ui| match idx {
                                            0 => self.render_file_menu_contents(
                                                ui,
                                                ctx,
                                                &mut open_recent_ws,
                                            ),
                                            1 => self.render_edit_menu_contents(ui, ctx),
                                            2 => self.render_selection_menu_contents(ui, ctx),
                                            3 => self.render_view_menu_contents(ui, ctx),
                                            4 => self.render_go_menu_contents(ui, ctx),
                                            5 => self.render_run_menu_contents(ui, ctx),
                                            6 => self.render_terminal_menu_contents(ui, ctx),
                                            _ => self.render_help_menu_contents(ui),
                                        });
                                    }
                                },
                            );
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        if draw_title_icon(
                            ui,
                            TitleIcon::Close,
                            self.palette.text,
                            self.palette.text,
                            None,
                            "Close",
                        )
                        .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        if draw_title_icon(
                            ui,
                            if is_max {
                                TitleIcon::Restore
                            } else {
                                TitleIcon::Maximize
                            },
                            self.palette.text,
                            self.palette.text,
                            None,
                            if is_max { "Restore Down" } else { "Maximize" },
                        )
                        .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
                        }
                        if draw_title_icon(
                            ui,
                            TitleIcon::Minimize,
                            self.palette.text,
                            self.palette.text,
                            None,
                            "Minimize",
                        )
                        .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        }

                        ui.add_space(6.0);
                        let active_col = if self.palette.dark {
                            Color32::WHITE
                        } else {
                            self.palette.accent
                        };
                        if draw_title_icon(
                            ui,
                            TitleIcon::LayoutChat,
                            self.palette.text,
                            self.palette.muted,
                            self.chat_visible.then_some(active_col),
                            "Toggle Secondary Side Bar (Chat)",
                        )
                        .clicked()
                        {
                            self.chat_visible = !self.chat_visible;
                            self.persist_settings();
                        }
                        if draw_title_icon(
                            ui,
                            TitleIcon::LayoutPanel,
                            self.palette.text,
                            self.palette.muted,
                            self.show_bottom.then_some(active_col),
                            "Toggle Panel (Ctrl+`)",
                        )
                        .clicked()
                        {
                            self.show_bottom = !self.show_bottom;
                            self.persist_settings();
                        }
                        if draw_title_icon(
                            ui,
                            TitleIcon::LayoutSidebar,
                            self.palette.text,
                            self.palette.muted,
                            self.sidebar.then_some(active_col),
                            "Toggle Primary Side Bar (Ctrl+B)",
                        )
                        .clicked()
                        {
                            self.sidebar = !self.sidebar;
                            self.persist_settings();
                        }
                        let cust_id = ui.make_persistent_id("customize_layout_popup");
                        let cust_resp = draw_title_icon(
                            ui,
                            TitleIcon::LayoutCustomize,
                            self.palette.text,
                            self.palette.muted,
                            None,
                            "Customize Layout...",
                        );
                        if cust_resp.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(cust_id));
                        }
                        egui::popup_above_or_below_widget(
                            ui,
                            cust_id,
                            &cust_resp,
                            egui::AboveOrBelow::Below,
                            egui::PopupCloseBehavior::CloseOnClickOutside,
                            |ui| {
                                ui.set_min_width(210.0);
                                ui.label(
                                    RichText::new("Customize Layout")
                                        .size(11.5)
                                        .color(self.palette.accent_bright)
                                        .strong(),
                                );
                                ui.separator();
                                let mut layout_dirty = false;
                                layout_dirty |= ui
                                    .checkbox(&mut self.sidebar, "Primary Side Bar (Ctrl+B)")
                                    .changed();
                                layout_dirty |= ui
                                    .checkbox(&mut self.chat_visible, "AI Chat Side Bar (Ctrl+Alt+I)")
                                    .changed();
                                layout_dirty |= ui
                                    .checkbox(&mut self.show_bottom, "Bottom Panel (Ctrl+`)")
                                    .changed();
                                ui.separator();
                                layout_dirty |= ui
                                    .checkbox(&mut self.editor_settings.show_minimap, "Editor Minimap")
                                    .changed();
                                layout_dirty |= ui
                                    .checkbox(
                                        &mut self.editor_settings.show_line_numbers,
                                        "Line Numbers",
                                    )
                                    .changed();
                                layout_dirty |= ui
                                    .checkbox(&mut self.editor_settings.word_wrap, "Word Wrap")
                                    .changed();
                                ui.separator();
                                if ui.button("Zen Mode (Focus Editor)").clicked() {
                                    let zen = self.sidebar || self.chat_visible || self.show_bottom;
                                    self.sidebar = !zen;
                                    self.chat_visible = !zen;
                                    self.show_bottom = false;
                                    layout_dirty = true;
                                }
                                if layout_dirty {
                                    self.persist_settings();
                                }
                            },
                        );
                    });
                });

                if let Some(ws) = open_recent_ws {
                    self.change_workspace(&ws);
                }

                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(center_rect), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        let can_back = self.nav_index > 0;
                        let can_fwd = self.nav_index + 1 < self.nav_history.len();
                        if draw_title_icon(
                            ui,
                            TitleIcon::Back,
                            if can_back {
                                self.palette.text
                            } else {
                                self.palette.line_number
                            },
                            if can_back {
                                self.palette.muted
                            } else {
                                self.palette.line_number
                            },
                            None,
                            "Go Back",
                        )
                        .clicked()
                            && can_back
                        {
                            self.nav_index -= 1;
                            if let Some(p) = self.nav_history.get(self.nav_index).cloned() {
                                let _ = self.open_file(&p);
                            }
                        }
                        if draw_title_icon(
                            ui,
                            TitleIcon::Forward,
                            if can_fwd {
                                self.palette.text
                            } else {
                                self.palette.line_number
                            },
                            if can_fwd {
                                self.palette.muted
                            } else {
                                self.palette.line_number
                            },
                            None,
                            "Go Forward",
                        )
                        .clicked()
                            && can_fwd
                        {
                            self.nav_index += 1;
                            if let Some(p) = self.nav_history.get(self.nav_index).cloned() {
                                let _ = self.open_file(&p);
                            }
                        }

                        let box_rect = Rect::from_min_size(
                            Pos2::new(ui.cursor().min.x, bar_rect.center().y - 11.5),
                            Vec2::new(cmd_w, 23.0),
                        );
                        let chev_w = 15.0;
                        let chat_icon_w = 24.0;
                        let right_btn_w = chat_icon_w + chev_w;
                        let search_hit = Rect::from_min_max(
                            box_rect.min,
                            Pos2::new(box_rect.right() - right_btn_w, box_rect.max.y),
                        );
                        let chat_hit = Rect::from_min_max(
                            Pos2::new(box_rect.right() - right_btn_w, box_rect.min.y),
                            Pos2::new(box_rect.right() - chev_w, box_rect.max.y),
                        );
                        let chev_hit = Rect::from_min_max(
                            Pos2::new(box_rect.right() - chev_w, box_rect.min.y),
                            box_rect.max,
                        );
                        let _ = ui.allocate_exact_size(Vec2::new(cmd_w, 23.0), Sense::hover());

                        let s_resp = ui.interact(
                            search_hit,
                            egui::Id::new("cmd_center_search"),
                            Sense::click(),
                        );
                        let c_resp = ui.interact(
                            chat_hit,
                            egui::Id::new("cmd_center_chat"),
                            Sense::click(),
                        );
                        let ch_resp = ui.interact(
                            chev_hit,
                            egui::Id::new("cmd_center_chat_chev"),
                            Sense::click(),
                        );
                        if s_resp.hovered() || c_resp.hovered() || ch_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }

                        let border_col = if s_resp.hovered() || c_resp.hovered() || ch_resp.hovered() {
                            self.palette.accent_bright
                        } else {
                            self.palette.border
                        };
                        let painter = ui.painter();
                        painter.rect_filled(box_rect, Rounding::same(5.0), self.palette.editor);
                        if c_resp.hovered() {
                            painter.rect_filled(chat_hit, Rounding::same(3.0), self.palette.list_hover);
                        }
                        if ch_resp.hovered() {
                            painter.rect_filled(chev_hit, Rounding::same(3.0), self.palette.list_hover);
                        }
                        painter.rect_stroke(
                            box_rect,
                            Rounding::same(5.0),
                            Stroke::new(1.0_f32, border_col),
                        );
                        paint_ui_icon(
                            painter,
                            Pos2::new(box_rect.left() + 14.0, box_rect.center().y),
                            UiIcon::Search,
                            self.palette.muted,
                            0.78,
                        );
                        painter.text(
                            Pos2::new(box_rect.left() + 26.0, box_rect.center().y),
                            Align2::LEFT_CENTER,
                            &ws_name,
                            egui::FontId::proportional(12.0),
                            self.palette.muted,
                        );
                        let div_x = box_rect.right() - right_btn_w;
                        painter.line_segment(
                            [
                                Pos2::new(div_x, box_rect.top() + 4.0),
                                Pos2::new(div_x, box_rect.bottom() - 4.0),
                            ],
                            Stroke::new(1.0_f32, self.palette.border),
                        );
                        painter.text(
                            chat_hit.center(),
                            Align2::CENTER_CENTER,
                            "\u{ec4f}",
                            codicon_font(15.0),
                            if self.chat_visible {
                                self.palette.accent_bright
                            } else {
                                self.palette.text
                            },
                        );
                        paint_ui_icon(
                            painter,
                            chev_hit.center(),
                            UiIcon::ChevronDown,
                            self.palette.muted,
                            0.68,
                        );

                        if s_resp
                            .on_hover_text("Search files by name (Ctrl+P) or Commands (Ctrl+Shift+P)")
                            .clicked()
                        {
                            let root = self.root.clone();
                            let mru = self.mru_files.clone();
                            self.overlays.open_quick_open_with_mru(&root, &mru);
                        }
                        if c_resp.on_hover_text("Toggle AI Chat (Ctrl+Alt+I)").clicked() {
                            self.chat_visible = !self.chat_visible;
                            self.persist_settings();
                        }
                        let ch_popup_id = ui.make_persistent_id("cmd_chat_drop_popup");
                        let ch_resp = ch_resp.on_hover_text("Chat & Model Menu");
                        if ch_resp.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(ch_popup_id));
                        }
                        egui::popup_above_or_below_widget(
                            ui,
                            ch_popup_id,
                            &ch_resp,
                            egui::AboveOrBelow::Below,
                            egui::PopupCloseBehavior::CloseOnClick,
                            |ui| {
                                ui.set_min_width(225.0);
                                if ui.button("Toggle Chat   Ctrl+Alt+I").clicked() {
                                    self.chat_visible = !self.chat_visible;
                                    self.persist_settings();
                                }
                                if ui.button("New Chat Session").clicked() {
                                    self.chat_visible = true;
                                    self.chat.show_history = false;
                                    self.chat.new_thread();
                                }
                                if ui.button("Chat History").clicked() {
                                    self.chat_visible = true;
                                    self.chat.show_history = true;
                                }
                                ui.separator();
                                if ui.button("Agents (ACP)").clicked() {
                                    self.open_agents_tab();
                                }
                                if ui.button("Chat Settings   Ctrl+,").clicked() {
                                    self.open_settings_tab();
                                }
                            },
                        );
                    });
                });
            });
    }

    fn render_activity_bar(&mut self, ctx: &egui::Context) {
        if !self.activity_bar_visible {
            return;
        }
        let bar_w = activity_bar_width(self.activity_bar_compact);
        egui::SidePanel::left("activity_bar")
            .exact_width(bar_w)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(self.palette.activitybar)
                    .inner_margin(egui::Margin::symmetric(0.0, 4.0)),
            )
            .show(ctx, |ui| {
                let ab_rect = ui.max_rect();
                ui.painter().line_segment(
                    [
                        Pos2::new(ab_rect.right(), ab_rect.top() - 4.0),
                        Pos2::new(ab_rect.right(), ab_rect.bottom() + 4.0),
                    ],
                    Stroke::new(1.0_f32, self.palette.border),
                );
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let scm_count = self.git_merge_changes.len()
                        + self.git_staged.len()
                        + self.git_unstaged.len();
                    let top_items = [
                        (
                            ActivityIcon::Explorer,
                            Panel::Files,
                            None,
                            "Explorer (Ctrl+Shift+E)",
                        ),
                        (
                            ActivityIcon::Search,
                            Panel::Search,
                            None,
                            "Search (Ctrl+Shift+F)",
                        ),
                        (
                            ActivityIcon::SourceControl,
                            Panel::Git,
                            (scm_count > 0).then_some(scm_count),
                            "Source Control (Ctrl+Shift+G)",
                        ),
                        (
                            ActivityIcon::Debug,
                            Panel::Debug,
                            None,
                            "Run and Debug (Ctrl+Shift+D)",
                        ),
                        (
                            ActivityIcon::Extensions,
                            Panel::Extensions,
                            None,
                            "Extensions (Ctrl+Shift+X)",
                        ),
                    ];
                    for (icon, target_panel, badge, tip) in top_items {
                        if self.hidden_activity_panels.contains(&target_panel) {
                            continue;
                        }
                        let is_active = self.sidebar && self.panel == target_panel;
                        let resp =
                            draw_activity_icon(ui, icon, is_active, &self.palette, badge, tip);
                        if resp.clicked() {
                            if self.sidebar && self.panel == target_panel {
                                self.sidebar = false;
                            } else {
                                self.sidebar = true;
                                self.panel = target_panel;
                                if target_panel == Panel::Git {
                                    self.refresh_git(ctx);
                                }
                            }
                        }
                        resp.context_menu(|ui| {
                            ui.set_min_width(210.0);
                            ui.checkbox(
                                &mut self.activity_bar_compact,
                                "Compact Activity Bar (36px)",
                            );
                            ui.separator();
                            for (p, label) in [
                                (Panel::Search, "Search"),
                                (Panel::Git, "Source Control"),
                                (Panel::Debug, "Run and Debug"),
                                (Panel::Extensions, "Extensions"),
                            ] {
                                let mut visible = !self.hidden_activity_panels.contains(&p);
                                if ui.checkbox(&mut visible, label).changed() {
                                    if visible {
                                        self.hidden_activity_panels.remove(&p);
                                    } else {
                                        self.hidden_activity_panels.insert(p);
                                    }
                                }
                            }
                        });
                    }

                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                        ui.add_space(4.0);
                        let manage_popup_id = ui.make_persistent_id("activity_manage_popup");
                        let gear_resp = draw_activity_icon(
                            ui,
                            ActivityIcon::Settings,
                            self.active_tab == Some(CenterTab::Settings),
                            &self.palette,
                            None,
                            "Manage (Settings, Themes, Shortcuts)",
                        );
                        if gear_resp.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(manage_popup_id));
                        }
                        egui::popup_above_or_below_widget(
                            ui,
                            manage_popup_id,
                            &gear_resp,
                            egui::AboveOrBelow::Above,
                            egui::PopupCloseBehavior::CloseOnClick,
                            |ui| {
                                ui.set_min_width(220.0);
                                if ui.button("Command Palette...   Ctrl+Shift+P").clicked() {
                                    let root = self.root.clone();
                                    self.overlays.open(OverlayMode::CommandPalette, &root);
                                }
                                if ui.button("Settings   Ctrl+,").clicked() {
                                    self.settings_subtab = SettingsSubTab::General;
                                    self.open_settings_tab();
                                }
                                if ui.button("Keyboard Shortcuts   Ctrl+K Ctrl+S").clicked() {
                                    self.settings_subtab = SettingsSubTab::Shortcuts;
                                    self.open_settings_tab();
                                }
                                if ui.button("Color Theme   Ctrl+K Ctrl+T").clicked() {
                                    let root = self.root.clone();
                                    self.overlays.open_theme_picker(&root, self.palette.name);
                                }
                                ui.separator();
                                if ui.button("Toggle Dark / Light Theme").clicked() {
                                    self.toggle_theme_mode(ctx);
                                }
                            },
                        );
                    });
                });
            });
    }

    fn render_status_bar(&mut self, ctx: &egui::Context) {
        if !self.status_bar_visible {
            return;
        }
        let bar_bg = if self.task_job.is_some() {
            self.palette.statusbar_debug_bg
        } else {
            self.palette.statusbar
        };
        let bar_fg = self.palette.status_bar_fg;
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(22.0)
            .frame(egui::Frame::none().fill(bar_bg))
            .show(ctx, |ui| {
                let sb_rect = ui.max_rect();
                ui.painter().line_segment(
                    [sb_rect.left_top(), sb_rect.right_top()],
                    Stroke::new(1.0_f32, self.palette.border),
                );
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;

                    let (rem_rect, rem_resp) =
                        ui.allocate_exact_size(Vec2::new(34.0, 22.0), Sense::click());
                    let rem_bg = if rem_resp.hovered() {
                        self.palette.button_hover
                    } else {
                        self.palette.statusbar_remote_bg
                    };
                    if rem_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    ui.painter().rect_filled(rem_rect, 0.0, rem_bg);
                    paint_ui_icon(
                        &ui.painter_at(rem_rect),
                        rem_rect.center(),
                        UiIcon::RemoteChevrons,
                        Color32::WHITE,
                        0.85,
                    );
                    let rem_popup_id = ui.make_persistent_id("statusbar_remote_menu");
                    if rem_resp
                        .clone()
                        .on_hover_text("Open Remote / Router Quick Menu")
                        .clicked()
                    {
                        ui.memory_mut(|m| m.toggle_popup(rem_popup_id));
                    }
                    egui::popup_above_or_below_widget(
                        ui,
                        rem_popup_id,
                        &rem_resp,
                        egui::AboveOrBelow::Above,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            ui.set_min_width(210.0);
                            if ui.button("Agents (ACP)").clicked() {
                                self.open_agents_tab();
                            }
                            if ui.button("Switch Workspace Folder...").clicked() {
                                if let Some(path) = self.dialog().pick_folder() {
                                    self.change_workspace(&path);
                                }
                            }
                        },
                    );

                    let dirty_mark = if self.git_staged.is_empty() && self.git_unstaged.is_empty() {
                        ""
                    } else {
                        "*"
                    };
                    let branch_text = format!("{}{}", self.git_branch, dirty_mark);
                    if status_item(
                        ui,
                        Some(UiIcon::GitBranch),
                        &branch_text,
                        bar_fg,
                        &self.palette,
                        "Switch or Create Git Branch",
                    )
                    .clicked()
                    {
                        self.open_branch_switcher();
                    }

                    let git_busy = self.git_job.is_some() || self.git_action_job.is_some();
                    if git_busy {
                        let time = ctx.input(|i| i.time);
                        ctx.request_repaint();
                        let (sr, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        paint_loading_spinner(
                            &ui.painter_at(sr),
                            sr.center(),
                            4.6,
                            time,
                            self.palette.accent_bright,
                        );
                    } else {
                        let sync_lbl = if self.git_ahead > 0 || self.git_behind > 0 {
                            format!("{}↓ {}↑", self.git_behind, self.git_ahead)
                        } else {
                            String::new()
                        };
                        if status_item(
                            ui,
                            Some(if self.git_has_upstream {
                                UiIcon::Sync
                            } else {
                                UiIcon::CloudUpload
                            }),
                            &sync_lbl,
                            bar_fg,
                            &self.palette,
                            "Synchronize Changes (Pull & Push)",
                        )
                        .clicked()
                            && self.git_action_job.is_none()
                        {
                            let root = self.root.clone();
                            let br = self.git_branch.clone();
                            let has_up = self.git_has_upstream;
                            self.git_busy_label = "Syncing branch...".into();
                            self.git_action_job = Some(background(ctx, move || {
                                if has_up {
                                    let pull = git_output(root.clone(), &["pull", "--rebase"])?;
                                    let push = git_output(root, &["push"])?;
                                    Ok(format!("{pull}\n{push}"))
                                } else {
                                    git_output(root, &["push", "-u", "origin", &br])
                                }
                            }));
                        }
                    }

                    ui.add_space(4.0);
                    let err_cnt = self
                        .diagnostics
                        .iter()
                        .filter(|d| d.severity == DiagSeverity::Error)
                        .count();
                    let warn_cnt = self
                        .diagnostics
                        .iter()
                        .filter(|d| d.severity == DiagSeverity::Warning)
                        .count();
                    let err_col = if err_cnt > 0 {
                        Color32::from_rgb(248, 113, 113)
                    } else {
                        bar_fg
                    };
                    let warn_col = if warn_cnt > 0 {
                        Color32::from_rgb(251, 191, 36)
                    } else {
                        bar_fg
                    };
                    let diag_clicked = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let r1 = status_item(
                                ui,
                                Some(UiIcon::ErrorCircle),
                                &err_cnt.to_string(),
                                err_col,
                                &self.palette,
                                "Errors (Click to toggle Problems)",
                            );
                            let r2 = status_item(
                                ui,
                                Some(UiIcon::WarningTriangle),
                                &warn_cnt.to_string(),
                                warn_col,
                                &self.palette,
                                "Warnings (Click to toggle Problems)",
                            );
                            r1.clicked() || r2.clicked()
                        })
                        .inner;
                    if diag_clicked {
                        if self.show_bottom && self.bottom_tab == BottomTab::Problems {
                            self.show_bottom = false;
                        } else {
                            self.show_bottom = true;
                            self.bottom_tab = BottomTab::Problems;
                        }
                    }

                    if !self.status.is_empty() && !self.status.contains("http://") {
                        ui.add_space(8.0);
                        let max_chars = ((sb_rect.width() - 420.0).max(80.0) / 6.8) as usize;
                        let clipped: String = self.status.chars().take(max_chars.clamp(12, 52)).collect();
                        ui.label(
                            RichText::new(clipped)
                                .size(11.0)
                                .color(self.palette.accent_bright),
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(6.0);
                        let bell_ic = if self.unread_notifications > 0 {
                            UiIcon::BellDot
                        } else {
                            UiIcon::Bell
                        };
                        if status_item(
                            ui,
                            Some(bell_ic),
                            "",
                            if self.unread_notifications > 0 {
                                self.palette.accent_bright
                            } else {
                                bar_fg
                            },
                            &self.palette,
                            "Notifications Center",
                        )
                        .clicked()
                        {
                            self.notifications_open = !self.notifications_open;
                            self.unread_notifications = 0;
                        }

                        ui.add_space(2.0);
                        if status_item(
                            ui,
                            Some(UiIcon::HubotModel),
                            &self.chat.selected_agent_label(),
                            bar_fg,
                            &self.palette,
                            "Open Agents (ACP)",
                        )
                        .clicked()
                        {
                            self.open_agents_tab();
                        }

                        if let Some(idx) = self.active_doc_index() {
                            let sb_w = sb_rect.width();
                            let left_used_w = (ui.min_rect().left() - sb_rect.left()).max(210.0);
                            let vis = status_bar_right_visibility(sb_w, left_used_w);
                            let doc_path_ref = self.docs[idx].path.clone();
                            let lang = self.effective_language_name(&doc_path_ref);
                            let eol = self.docs[idx].line_ending_label();
                            let (ln, col) = cursor_line_col(&self.docs[idx].text, self.cursor);
                            let multi_cnt = self.docs[idx].multi_cursors.len();
                            let cursor_extra = if multi_cnt > 0 {
                                format!(" (+{multi_cnt} cursors)")
                            } else {
                                String::new()
                            };
                            let sel_extra = self
                                .last_selection_range
                                .and_then(|(a, b)| (b > a).then_some(b - a))
                                .map(|n| format!(" ({n} sel)"))
                                .unwrap_or_default();
                            if vis.show_language {
                                ui.add_space(4.0);
                                ui.menu_button(
                                    RichText::new(lang).size(12.0).color(bar_fg),
                                    |ui| {
                                        if ui.button("Auto-Detect").clicked() {
                                            self.language_override = None;
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        for name in [
                                            "Rust",
                                            "TypeScript",
                                            "JavaScript",
                                            "Python",
                                            "JSON",
                                            "Markdown",
                                            "HTML",
                                            "CSS",
                                            "TOML",
                                            "Plain Text",
                                        ] {
                                            if ui.button(name).clicked() {
                                                self.language_override = Some(name.to_string());
                                                ui.close_menu();
                                            }
                                        }
                                    },
                                );
                            }
                            if vis.show_eol {
                                ui.add_space(2.0);
                                if status_item(
                                    ui,
                                    None,
                                    eol,
                                    bar_fg,
                                    &self.palette,
                                    "Click to toggle End of Line Sequence (LF / CRLF)",
                                )
                                .clicked()
                                {
                                    self.docs[idx].toggle_line_ending();
                                    let new_eol = self.docs[idx].line_ending_label();
                                    self.push_notification(
                                        NotificationLevel::Info,
                                        format!("Converted line endings to {new_eol}"),
                                    );
                                }
                            }
                            if vis.show_encoding {
                                ui.add_space(2.0);
                                let enc_lbl = self.active_encoding.clone();
                                ui.menu_button(
                                    RichText::new(enc_lbl).size(12.0).color(bar_fg),
                                    |ui| {
                                        for enc in ["UTF-8", "UTF-8 with BOM", "UTF-16 LE", "ISO 8859-1"] {
                                            if ui.button(enc).clicked() {
                                                self.active_encoding = enc.to_string();
                                                self.push_notification(
                                                    NotificationLevel::Info,
                                                    format!("Encoding set to {enc}"),
                                                );
                                                ui.close_menu();
                                            }
                                        }
                                        ui.separator();
                                        if ui.button("Reopen from Disk").clicked() {
                                            self.revert_active_doc();
                                            ui.close_menu();
                                        }
                                    },
                                );
                            }
                            if vis.show_indentation {
                                ui.add_space(2.0);
                                let ind_lbl = self.indent_label();
                                ui.menu_button(
                                    RichText::new(ind_lbl).size(12.0).color(bar_fg),
                                    |ui| {
                                        for sz in [2usize, 4, 8] {
                                            if ui.button(format!("Spaces: {sz}")).clicked() {
                                                self.editor_settings.use_tabs = false;
                                                self.editor_settings.tab_size = sz;
                                                self.persist_settings();
                                                ui.close_menu();
                                            }
                                        }
                                        if ui.button("Indent Using Tabs").clicked() {
                                            self.editor_settings.use_tabs = true;
                                            self.persist_settings();
                                            ui.close_menu();
                                        }
                                    },
                                );
                            }
                            if vis.show_ln_col
                                && status_item(
                                    ui,
                                    None,
                                    &format!("Ln {ln}, Col {col}{cursor_extra}{sel_extra}"),
                                    bar_fg,
                                    &self.palette,
                                    "Go to Line (Ctrl+G)",
                                )
                                .clicked()
                            {
                                let root = self.root.clone();
                                self.overlays.open(OverlayMode::GoToLine, &root);
                            }
                        }
                    });
                });
            });
    }

    fn render_bottom_panel(&mut self, ctx: &egui::Context) {
        if !self.show_bottom {
            return;
        }
        if self.bottom_tab == BottomTab::Terminal && self.terminals.is_empty() {
            let root = self.root.clone();
            self.open_new_terminal(&root, ctx);
        }
        let mut jump_diag: Option<(PathBuf, usize, usize)> = None;
        let mut fix_with_ai_prompt: Option<String> = None;
        let panel_h = if self.bottom_maximized {
            (ctx.screen_rect().height() * 0.62).clamp(280.0, 620.0)
        } else {
            236.0
        };
        egui::TopBottomPanel::bottom("bottom_panel")
            .resizable(!self.bottom_maximized)
            .default_height(panel_h)
            .min_height(if self.bottom_maximized { panel_h } else { 120.0 })
            .frame(egui::Frame::none().fill(self.palette.panel))
            .show(ctx, |ui| {
                let bp_rect = ui.max_rect();
                ui.painter().line_segment(
                    [bp_rect.left_top(), bp_rect.right_top()],
                    Stroke::new(1.0_f32, self.palette.border),
                );
                let (hdr_rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 35.0),
                    Sense::hover(),
                );
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(hdr_rect), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.add_space(12.0);
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let prob_count = self.diagnostics.len();
                        for (tab, lbl) in [
                            (BottomTab::Problems, "PROBLEMS"),
                            (BottomTab::Output, "OUTPUT"),
                            (BottomTab::DebugConsole, "DEBUG CONSOLE"),
                            (BottomTab::Ports, "PORTS"),
                            (BottomTab::Terminal, "TERMINAL"),
                        ] {
                            let active = self.bottom_tab == tab;
                            let show_badge = (tab == BottomTab::Problems && prob_count > 0)
                                || tab == BottomTab::Ports;
                            let badge_txt = if tab == BottomTab::Ports {
                                (1 + self.forwarded_ports.len()).to_string()
                            } else {
                                prob_count.to_string()
                            };
                            let badge_w = if show_badge {
                                ((badge_txt.len() as f32) * 5.6 + 10.0).max(16.0) + 5.0
                            } else {
                                0.0
                            };
                            let text_w = (lbl.len() as f32) * 6.5 + 14.0;
                            let (tr, tresp) = ui.allocate_exact_size(
                                Vec2::new(text_w + badge_w, 34.0),
                                Sense::click(),
                            );
                            if tresp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let fg = if active || tresp.hovered() {
                                if self.palette.dark {
                                    Color32::WHITE
                                } else {
                                    self.palette.text
                                }
                            } else {
                                self.palette.muted
                            };
                            let p = ui.painter_at(tr);
                            p.text(
                                Pos2::new(tr.left() + 7.0, tr.center().y),
                                Align2::LEFT_CENTER,
                                lbl,
                                egui::FontId::proportional(11.0),
                                fg,
                            );
                            if show_badge {
                                let pw = ((badge_txt.len() as f32) * 5.6 + 10.0).max(16.0);
                                let pr = Rect::from_center_size(
                                    Pos2::new(tr.right() - 4.0 - pw * 0.5, tr.center().y),
                                    Vec2::new(pw, 15.0),
                                );
                                p.rect_filled(pr, Rounding::same(7.5), self.palette.accent);
                                p.text(
                                    pr.center(),
                                    Align2::CENTER_CENTER,
                                    &badge_txt,
                                    egui::FontId::proportional(9.5),
                                    Color32::WHITE,
                                );
                            }
                            if active {
                                p.line_segment(
                                    [
                                        Pos2::new(tr.left() + 5.0, tr.bottom() - 1.0),
                                        Pos2::new(tr.right() - 5.0, tr.bottom() - 1.0),
                                    ],
                                    Stroke::new(1.5_f32, self.palette.accent),
                                );
                            }
                            if tresp.clicked() {
                                self.bottom_tab = tab;
                                if tab == BottomTab::Terminal {
                                    self.term_canvas_focused = true;
                                }
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(8.0);
                            if icon_button(
                                ui,
                                UiIcon::Close,
                                self.palette.muted,
                                self.palette.list_hover,
                                "Close Panel (Ctrl+`)",
                            )
                            .clicked()
                            {
                                self.show_bottom = false;
                                self.term_canvas_focused = false;
                                self.persist_settings();
                            }
                            if icon_button(
                                ui,
                                if self.bottom_maximized {
                                    UiIcon::ChevronDown
                                } else {
                                    UiIcon::ChevronUp
                                },
                                self.palette.muted,
                                self.palette.list_hover,
                                if self.bottom_maximized {
                                    "Restore Panel Size"
                                } else {
                                    "Maximize Panel Size"
                                },
                            )
                            .clicked()
                            {
                                self.bottom_maximized = !self.bottom_maximized;
                            }
                            if self.bottom_tab == BottomTab::Problems {
                                if self.diagnostics_job.is_some() {
                                    ui.spinner();
                                } else if ui.small_button("Scan Workspace").clicked() {
                                    self.run_cargo_diagnostics(ctx);
                                }
                                ui.toggle_value(&mut self.problems_show_warnings, "Warn");
                                ui.toggle_value(&mut self.problems_show_errors, "Err");
                                ui.add(
                                    TextEdit::singleline(&mut self.problems_filter)
                                        .hint_text("Filter problems...")
                                        .desired_width(130.0),
                                );
                            }
                            if self.bottom_tab == BottomTab::Output {
                                if icon_button(
                                    ui,
                                    UiIcon::ClearAll,
                                    self.palette.muted,
                                    self.palette.list_hover,
                                    "Clear Output",
                                )
                                .clicked()
                                {
                                    self.output_log.clear();
                                    self.output_channels.insert(self.output_channel, String::new());
                                }
                                if icon_button(
                                    ui,
                                    UiIcon::Copy,
                                    self.palette.muted,
                                    self.palette.list_hover,
                                    "Copy Output",
                                )
                                .clicked()
                                {
                                    ctx.copy_text(self.output_log.clone());
                                }
                                let prev_ch = self.output_channel;
                                egui::ComboBox::from_id_salt("output_channel_combo")
                                    .selected_text(
                                        RichText::new(self.output_channel.label())
                                            .size(11.0)
                                            .color(self.palette.text),
                                    )
                                    .width(120.0)
                                    .show_ui(ui, |ui| {
                                        for ch in [
                                            OutputChannel::DardcorCode,
                                            OutputChannel::Tasks,
                                            OutputChannel::Git,
                                            OutputChannel::LanguageServer,
                                            OutputChannel::AiAgent,
                                        ] {
                                            ui.selectable_value(
                                                &mut self.output_channel,
                                                ch,
                                                ch.label(),
                                            );
                                        }
                                    });
                                if self.output_channel != prev_ch {
                                    self.output_log = self
                                        .output_channels
                                        .get(&self.output_channel)
                                        .cloned()
                                        .unwrap_or_default();
                                }
                            }
                            if self.bottom_tab == BottomTab::DebugConsole
                                && icon_button(
                                    ui,
                                    UiIcon::ClearAll,
                                    self.palette.muted,
                                    self.palette.list_hover,
                                    "Clear Console",
                                )
                                .clicked()
                            {
                                self.debug_console_log.clear();
                            }
                            if self.bottom_tab == BottomTab::Terminal {
                                let total_terms = self.total_terminal_count();
                                let more_id = ui.make_persistent_id("term_more_actions_popup");
                                let more_resp = icon_button(
                                    ui,
                                    UiIcon::MoreHorizontal,
                                    self.palette.muted,
                                    self.palette.list_hover,
                                    "More Terminal Actions...",
                                );
                                if more_resp.clicked() {
                                    ui.memory_mut(|m| m.toggle_popup(more_id));
                                }
                                egui::popup_above_or_below_widget(
                                    ui,
                                    more_id,
                                    &more_resp,
                                    egui::AboveOrBelow::Below,
                                    egui::PopupCloseBehavior::CloseOnClick,
                                    |ui| {
                                        ui.set_min_width(190.0);
                                        if ui.button("Find in Terminal   Ctrl+F").clicked() {
                                            self.term_find_open = true;
                                            self.term_find_focus = true;
                                        }
                                        if ui.button("Clear Terminal   Ctrl+K").clicked() {
                                            if let Some(t) = self.active_term_mut() {
                                                t.clear_buffer();
                                            }
                                        }
                                        if ui.button("Restart Active Terminal").clicked() {
                                            self.restart_active_terminal(ctx);
                                        }
                                        if ui.button("Copy Visible Output").clicked() {
                                            if let Some(t) = self.active_term() {
                                                ctx.copy_text(t.visible_text());
                                                self.push_notification(
                                                    NotificationLevel::Info,
                                                    "Copied terminal output",
                                                );
                                            }
                                        }
                                        if ui.button("Send Ctrl+C (SIGINT)").clicked() {
                                            if let Some(t) = self.active_term_mut() {
                                                let _ = t.send(&[3]);
                                            }
                                        }
                                        ui.separator();
                                        if ui.button("Kill All Terminals").clicked() {
                                            self.terminals.clear();
                                            self.active_terminal = 0;
                                            self.show_bottom = false;
                                            self.term_canvas_focused = false;
                                        }
                                    },
                                );

                                if total_terms <= 1 {
                                    if icon_button(
                                        ui,
                                        UiIcon::Trash,
                                        self.palette.muted,
                                        self.palette.list_hover,
                                        "Kill Terminal",
                                    )
                                    .clicked()
                                    {
                                        if let Some(g) = self.terminals.get(self.active_terminal) {
                                            let p = g.active_pane;
                                            self.kill_terminal(self.active_terminal, p);
                                        }
                                    }
                                    if icon_button(
                                        ui,
                                        UiIcon::SplitHorizontal,
                                        self.palette.muted,
                                        self.palette.list_hover,
                                        "Split Terminal (Ctrl+Shift+5)",
                                    )
                                    .clicked()
                                    {
                                        let root = self.root.clone();
                                        let prof = self
                                            .active_term()
                                            .map(Terminal::profile)
                                            .unwrap_or(ShellProfile::Default);
                                        self.split_active_terminal_with_profile(&root, prof, ctx);
                                    }
                                }

                                let prof_id = ui.make_persistent_id("term_profile_dropdown");
                                let prof_resp = icon_button(
                                    ui,
                                    UiIcon::ChevronDown,
                                    self.palette.muted,
                                    self.palette.list_hover,
                                    "Launch Profile...",
                                );
                                if prof_resp.clicked() {
                                    ui.memory_mut(|m| m.toggle_popup(prof_id));
                                }
                                egui::popup_above_or_below_widget(
                                    ui,
                                    prof_id,
                                    &prof_resp,
                                    egui::AboveOrBelow::Below,
                                    egui::PopupCloseBehavior::CloseOnClick,
                                    |ui| {
                                        ui.set_min_width(185.0);
                                        for prof in available_profiles() {
                                            if ui.button(prof.label()).clicked() {
                                                let root = self.root.clone();
                                                self.open_new_terminal_with_profile(&root, prof, ctx);
                                            }
                                        }
                                        ui.separator();
                                        for prof in available_profiles() {
                                            if ui
                                                .button(format!("Split with {}", prof.label()))
                                                .clicked()
                                            {
                                                let root = self.root.clone();
                                                self.split_active_terminal_with_profile(
                                                    &root, prof, ctx,
                                                );
                                            }
                                        }
                                    },
                                );
                                if icon_button(
                                    ui,
                                    UiIcon::Plus,
                                    self.palette.muted,
                                    self.palette.list_hover,
                                    "New Terminal (Ctrl+Shift+`)",
                                )
                                .clicked()
                                {
                                    let root = self.root.clone();
                                    self.open_new_terminal(&root, ctx);
                                }

                                if total_terms == 1 {
                                    if let Some(t) = self.active_term() {
                                        let title = t.display_title();
                                        let ic = t.profile().icon();
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(title)
                                                .size(11.2)
                                                .color(self.palette.text),
                                        );
                                        let (ir, _) = ui.allocate_exact_size(
                                            Vec2::splat(14.0),
                                            Sense::hover(),
                                        );
                                        paint_ui_icon(
                                            &ui.painter_at(ir),
                                            ir.center(),
                                            ic,
                                            self.palette.muted,
                                            0.88,
                                        );
                                    }
                                }
                            }
                        });
                    });
                });

                if self.diagnostics_job.is_some() || self.task_job.is_some() {
                    let t = ctx.input(|i| i.time);
                    ctx.request_repaint();
                    let (pb_r, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 2.0),
                        Sense::hover(),
                    );
                    draw_indeterminate_progress_bar(ui.painter_at(pb_r), pb_r, t, &self.palette);
                }

                match self.bottom_tab {
                    BottomTab::Problems => {
                        let pq = self.problems_filter.trim().to_ascii_lowercase();
                        let mut grouped: std::collections::BTreeMap<PathBuf, Vec<&WorkspaceDiagnostic>> =
                            std::collections::BTreeMap::new();
                        for d in &self.diagnostics {
                            if d.severity == DiagSeverity::Error && !self.problems_show_errors {
                                continue;
                            }
                            if d.severity == DiagSeverity::Warning && !self.problems_show_warnings {
                                continue;
                            }
                            if !pq.is_empty()
                                && !d.message.to_ascii_lowercase().contains(&pq)
                                && !d.file.to_string_lossy().to_ascii_lowercase().contains(&pq)
                            {
                                continue;
                            }
                            grouped.entry(d.file.clone()).or_default().push(d);
                        }
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                            .show(ui, |ui| {
                                ScrollArea::vertical().id_salt("problems_scroll").show(ui, |ui| {
                                    if grouped.is_empty() {
                                        ui.label(
                                            RichText::new("No problems have been detected in the workspace. Click Scan Workspace to run compiler checks.")
                                                .size(12.0)
                                                .color(self.palette.muted),
                                        );
                                    } else {
                                        for (fpath, items) in grouped {
                                            let rel = fpath
                                                .strip_prefix(&self.root)
                                                .unwrap_or(&fpath)
                                                .display()
                                                .to_string();
                                            ui.horizontal(|ui| {
                                                let (fr, _) =
                                                    ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                                                let fname = fpath
                                                    .file_name()
                                                    .unwrap_or_default()
                                                    .to_string_lossy();
                                                paint_file_icon(&ui.painter_at(fr), fr.center(), &fname);
                                                ui.label(
                                                    RichText::new(format!("{rel} ({})", items.len()))
                                                        .size(11.5)
                                                        .color(if self.palette.dark {
                                                            Color32::WHITE
                                                        } else {
                                                            self.palette.text
                                                        })
                                                        .strong(),
                                                );
                                            });
                                            for diag in items {
                                                let (ic, col) = match diag.severity {
                                                    DiagSeverity::Error => (
                                                        UiIcon::ErrorCircle,
                                                        Color32::from_rgb(248, 113, 113),
                                                    ),
                                                    DiagSeverity::Warning => (
                                                        UiIcon::WarningTriangle,
                                                        Color32::from_rgb(251, 191, 36),
                                                    ),
                                                    DiagSeverity::Info => (
                                                        UiIcon::InfoCircle,
                                                        self.palette.accent_bright,
                                                    ),
                                                };
                                                ui.horizontal(|ui| {
                                                    ui.add_space(16.0);
                                                    let (ir, _) = ui.allocate_exact_size(
                                                        Vec2::splat(14.0),
                                                        Sense::hover(),
                                                    );
                                                    paint_ui_icon(
                                                        &ui.painter_at(ir),
                                                        ir.center(),
                                                        ic,
                                                        col,
                                                        0.85,
                                                    );
                                                    let code_prefix = diag
                                                        .code
                                                        .as_deref()
                                                        .map(|c| format!("[{c}] "))
                                                        .unwrap_or_default();
                                                    let row_txt = format!(
                                                        "{code_prefix}{}  [{}:{}]",
                                                        diag.message, diag.line, diag.col
                                                    );
                                                    if ui
                                                        .selectable_label(
                                                            false,
                                                            RichText::new(row_txt)
                                                                .size(11.5)
                                                                .color(self.palette.text),
                                                        )
                                                        .clicked()
                                                    {
                                                        jump_diag = Some((
                                                            diag.file.clone(),
                                                            diag.line,
                                                            diag.col,
                                                        ));
                                                    }
                                                    if ui
                                                        .small_button("Fix with AI")
                                                        .on_hover_text("Send this diagnostic to Dardcor AI Chat")
                                                        .clicked()
                                                    {
                                                        fix_with_ai_prompt = Some(format!(
                                                            "Fix this diagnostic in {rel}:{}:{}: {}",
                                                            diag.line, diag.col, diag.message
                                                        ));
                                                    }
                                                });
                                            }
                                        }
                                    }
                                });
                            });
                    }
                    BottomTab::Output => {
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                            .show(ui, |ui| {
                                ScrollArea::both().id_salt("output_log_scroll").show(ui, |ui| {
                                    let msg = if self.output_log.is_empty() {
                                        "Ready. Run a task from the Run menu to view output here."
                                    } else {
                                        &self.output_log
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(msg)
                                                .monospace()
                                                .size(12.0)
                                                .color(self.palette.text),
                                        )
                                        .selectable(true),
                                    );
                                });
                            });
                    }
                    BottomTab::DebugConsole => {
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                            .show(ui, |ui| {
                                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(">")
                                                .monospace()
                                                .color(self.palette.accent_bright),
                                        );
                                        let resp = ui.add(
                                            TextEdit::singleline(&mut self.debug_eval_input)
                                                .hint_text(
                                                    "Type command: help, status, breakpoints, router, clear...",
                                                )
                                                .desired_width(ui.available_width() - 56.0),
                                        );
                                        if (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                                            || ui.button("Eval").clicked()
                                        {
                                            let cmd = std::mem::take(&mut self.debug_eval_input)
                                                .trim()
                                                .to_string();
                                            if !cmd.is_empty() {
                                                self.debug_console_log.push(format!("> {cmd}"));
                                                let reply = self.eval_debug_console_expr(&cmd);
                                                if !reply.is_empty() {
                                                    self.debug_console_log.push(reply);
                                                }
                                                resp.request_focus();
                                            }
                                        }
                                    });
                                    ScrollArea::vertical()
                                        .id_salt("debug_console_scroll")
                                        .stick_to_bottom(true)
                                        .show(ui, |ui| {
                                            for line in &self.debug_console_log {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(line)
                                                            .monospace()
                                                            .size(11.5)
                                                            .color(self.palette.text),
                                                    )
                                                    .selectable(true),
                                                );
                                            }
                                        });
                                });
                            });
                    }
                    BottomTab::Ports => {
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add(
                                        TextEdit::singleline(&mut self.port_add_input)
                                            .hint_text("Port (e.g. 3000)")
                                            .desired_width(110.0),
                                    );
                                    ui.add(
                                        TextEdit::singleline(&mut self.port_label_input)
                                            .hint_text("Label (optional)")
                                            .desired_width(140.0),
                                    );
                                    if ui.button("Forward a Port").clicked() {
                                        if let Ok(p) = self.port_add_input.trim().parse::<u16>() {
                                            if p > 0
                                                && !self.forwarded_ports.iter().any(|e| e.port == p)
                                            {
                                                let lbl = if self.port_label_input.trim().is_empty() {
                                                    format!("Local Service :{p}")
                                                } else {
                                                    self.port_label_input.trim().to_string()
                                                };
                                                self.forwarded_ports.push(PortForwardEntry {
                                                    port: p,
                                                    label: lbl,
                                                    protocol: "http".into(),
                                                    active: true,
                                                });
                                            }
                                            self.port_add_input.clear();
                                            self.port_label_input.clear();
                                        }
                                    }
                                });
                                ui.add_space(6.0);
                                ScrollArea::vertical().id_salt("ports_scroll").show(ui, |ui| {
                                    let mut remove_idx: Option<usize> = None;
                                    for (idx, entry) in self.forwarded_ports.iter().enumerate() {
                                        let url = format!("{}://127.0.0.1:{}", entry.protocol, entry.port);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!(":{}", entry.port))
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(if entry.active {
                                                        Color32::from_rgb(74, 222, 128)
                                                    } else {
                                                        self.palette.muted
                                                    })
                                                    .strong(),
                                            );
                                            ui.label(
                                                RichText::new(&entry.label)
                                                    .size(12.0)
                                                    .color(self.palette.text),
                                            );
                                            ui.label(
                                                RichText::new(&url)
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(self.palette.muted),
                                            );
                                            if ui.small_button("Open in Browser").clicked() {
                                                let _ = open_external_url(&url);
                                            }
                                            if ui.small_button("Copy Address").clicked() {
                                                ui.ctx().copy_text(url);
                                                self.status = format!("Copied port {} address", entry.port);
                                            }
                                            if ui.small_button("Stop Forwarding").clicked() {
                                                remove_idx = Some(idx);
                                            }
                                        });
                                        ui.separator();
                                    }
                                    if let Some(idx) = remove_idx {
                                        self.forwarded_ports.remove(idx);
                                    }
                                });
                            });
                    }
                    BottomTab::Terminal => {
                        self.render_terminal_body(ui, ctx, &mut jump_diag);
                    }
                }
            });
        if let Some((path, line, col)) = jump_diag {
            self.jump_to_location(&path, line, col);
        }
        if let Some(prompt) = fix_with_ai_prompt {
            self.chat_visible = true;
            self.chat.prompt = prompt;
        }
    }

    fn render_terminal_body(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        jump_diag: &mut Option<(PathBuf, usize, usize)>,
    ) {
        let total_terms = self.total_terminal_count();
        let show_tabs_sidebar = total_terms > 1;
        let full_rect = ui.available_rect_before_wrap();
        let sidebar_w = if show_tabs_sidebar {
            self.term_sidebar_width.clamp(92.0, 260.0)
        } else {
            0.0
        };
        let canvas_w = (full_rect.width() - sidebar_w).max(100.0);
        let canvas_rect = Rect::from_min_size(full_rect.min, Vec2::new(canvas_w, full_rect.height()));

        let mut pending_new = false;
        let mut pending_split: Option<usize> = None;
        let mut pending_restart: Option<usize> = None;
        let mut pending_move_editor: Option<(usize, usize)> = None;
        let mut pending_kill: Option<(usize, usize)> = None;
        let mut pending_clear = false;
        let mut pending_paste: Option<String> = None;
        let mut pending_rename: Option<(usize, usize)> = None;
        let mut find_total_matches = 0usize;
        let active_g = self.active_terminal;

        if let Some(group) = self.terminals.get_mut(active_g) {
            let pane_count = group.panes.len().max(1);
            let pane_w = canvas_rect.width() / pane_count as f32;
            let active_pane = group.active_pane;
            let find_open = self.term_find_open;
            let find_q = self.term_find_query.clone();
            let find_case = self.term_find_case;
            let find_idx = self.term_find_match_idx;
            let mut new_active_pane = active_pane;
            let mut copy_out: Option<String> = None;
            let mut open_url: Option<String> = None;
            let mut open_file_req: Option<(String, usize, usize)> = None;
            let mut open_find_req = false;

            for (pi, (_, term)) in group.panes.iter_mut().enumerate() {
                let p_rect = Rect::from_min_size(
                    Pos2::new(canvas_rect.left() + (pi as f32) * pane_w, canvas_rect.top()),
                    Vec2::new(pane_w, canvas_rect.height()),
                );
                if pi > 0 {
                    ui.painter().line_segment(
                        [p_rect.left_top(), p_rect.left_bottom()],
                        Stroke::new(1.0_f32, self.palette.accent),
                    );
                }
                let pane_focused = self.term_canvas_focused && !find_open && pi == active_pane;
                let find_params = (find_open && pi == active_pane).then_some(TerminalFindParams {
                    query: &find_q,
                    case_sensitive: find_case,
                    active_match: find_idx,
                });
                let mut pane_actions = Vec::new();
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(p_rect), |ui| {
                    let (acts, matches) = term.render_viewport(
                        ui,
                        ("term_pane", active_g, pi),
                        &self.palette,
                        pane_focused,
                        false,
                        find_params,
                    );
                    if pi == active_pane {
                        find_total_matches = matches;
                    }
                    pane_actions = acts;
                });
                for act in pane_actions {
                    match act {
                        TerminalViewportAction::FocusSelf => {
                            new_active_pane = pi;
                            self.term_canvas_focused = true;
                            self.editor_term_focused = false;
                        }
                        TerminalViewportAction::CopyText(s) => copy_out = Some(s),
                        TerminalViewportAction::Paste(s) => pending_paste = Some(s),
                        TerminalViewportAction::Rename => pending_rename = Some((active_g, pi)),
                        TerminalViewportAction::OpenUrl(u) => open_url = Some(u),
                        TerminalViewportAction::OpenFile { path, line, col } => {
                            open_file_req = Some((path, line, col));
                        }
                        TerminalViewportAction::Clear => pending_clear = true,
                        TerminalViewportAction::NewTerminal => pending_new = true,
                        TerminalViewportAction::Split => pending_split = Some(active_g),
                        TerminalViewportAction::Restart => pending_restart = Some(active_g),
                        TerminalViewportAction::MoveToEditor
                        | TerminalViewportAction::MoveToPanel => {
                            pending_move_editor = Some((active_g, pi));
                        }
                        TerminalViewportAction::Kill => pending_kill = Some((active_g, pi)),
                        TerminalViewportAction::OpenFind => open_find_req = true,
                    }
                }
            }
            group.active_pane = new_active_pane;
            if let Some(txt) = pending_paste {
                if let Some((_, t)) = group.panes.get_mut(group.active_pane) {
                    t.send_paste(&txt);
                }
            }
            if let Some((gi, pi)) = pending_rename {
                if let Some((lbl, _)) = group.panes.get(pi) {
                    self.term_rename_buf = lbl.clone();
                    self.term_rename_target = Some(TermRenameTarget::Bottom(gi, pi));
                }
            }
            if pending_clear {
                if let Some((_, t)) = group.panes.get_mut(group.active_pane) {
                    t.clear_buffer();
                }
            }
            if let Some(txt) = copy_out {
                ctx.copy_text(txt);
                self.push_notification(NotificationLevel::Info, "Copied terminal selection");
            }
            if let Some(url) = open_url {
                let _ = open_external_url(&url);
            }
            if let Some((rel, l, c)) = open_file_req {
                let target = if Path::new(&rel).is_absolute() {
                    PathBuf::from(&rel)
                } else {
                    self.root.join(&rel)
                };
                if target.is_file() {
                    *jump_diag = Some((target, l, c));
                }
            }
            if open_find_req {
                self.term_find_open = true;
                self.term_find_focus = true;
            }
        }

        if self.term_find_open {
            let find_w = 340.0_f32.min(canvas_rect.width() - 24.0).max(200.0);
            let find_rect = Rect::from_min_size(
                Pos2::new(canvas_rect.right() - find_w - 14.0, canvas_rect.top() + 4.0),
                Vec2::new(find_w, 30.0),
            );
            let find_bg = if self.palette.dark {
                Color32::BLACK
            } else {
                self.palette.elevated
            };
            ui.painter().rect_filled(find_rect, Rounding::same(4.0), find_bg);
            ui.painter().rect_stroke(
                find_rect,
                Rounding::same(4.0),
                Stroke::new(1.0_f32, self.palette.accent),
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(find_rect.shrink2(Vec2::new(6.0, 3.0))), |ui| {
                ui.horizontal_centered(|ui| {
                    let resp = ui.add(
                        TextEdit::singleline(&mut self.term_find_query)
                            .hint_text("Find in terminal...")
                            .frame(false)
                            .desired_width((find_w - 154.0).max(70.0)),
                    );
                    if self.term_find_focus {
                        resp.request_focus();
                        self.term_find_focus = false;
                    }
                    if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        self.term_find_open = false;
                        self.term_canvas_focused = true;
                    }
                    if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        if ui.input(|i| i.modifiers.shift) {
                            self.term_find_match_idx = self.term_find_match_idx.saturating_sub(1);
                        } else {
                            self.term_find_match_idx = self.term_find_match_idx.saturating_add(1);
                        }
                    }
                    let count_lbl = if self.term_find_query.is_empty() {
                        String::new()
                    } else if find_total_matches == 0 {
                        "No results".to_string()
                    } else {
                        format!(
                            "{} of {}",
                            (self.term_find_match_idx % find_total_matches) + 1,
                            find_total_matches
                        )
                    };
                    if !count_lbl.is_empty() {
                        ui.label(RichText::new(count_lbl).size(10.5).color(self.palette.muted));
                    }
                    if icon_button(
                        ui,
                        UiIcon::CaseSensitive,
                        if self.term_find_case {
                            self.palette.accent_bright
                        } else {
                            self.palette.muted
                        },
                        self.palette.list_hover,
                        "Match Case",
                    )
                    .clicked()
                    {
                        self.term_find_case = !self.term_find_case;
                    }
                    if icon_button(
                        ui,
                        UiIcon::ArrowUp,
                        self.palette.muted,
                        self.palette.list_hover,
                        "Previous Match",
                    )
                    .clicked()
                    {
                        self.term_find_match_idx = self.term_find_match_idx.saturating_sub(1);
                    }
                    if icon_button(
                        ui,
                        UiIcon::ArrowDown,
                        self.palette.muted,
                        self.palette.list_hover,
                        "Next Match",
                    )
                    .clicked()
                    {
                        self.term_find_match_idx = self.term_find_match_idx.saturating_add(1);
                    }
                    if icon_button(
                        ui,
                        UiIcon::Close,
                        self.palette.muted,
                        self.palette.list_hover,
                        "Close (Esc)",
                    )
                    .clicked()
                    {
                        self.term_find_open = false;
                        self.term_canvas_focused = true;
                    }
                });
            });
        }

        if show_tabs_sidebar {
            let side_rect = Rect::from_min_size(
                Pos2::new(canvas_rect.right(), full_rect.top()),
                Vec2::new(sidebar_w, full_rect.height()),
            );
            ui.painter().rect_filled(side_rect, 0.0, self.palette.panel);
            ui.painter().line_segment(
                [side_rect.left_top(), side_rect.left_bottom()],
                Stroke::new(1.0_f32, self.palette.accent),
            );
            let mut select_req: Option<(usize, usize)> = None;
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(side_rect), |ui| {
                ScrollArea::vertical()
                    .id_salt("term_tabs_right_sidebar")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let icon_fg = if self.palette.dark {
                            Color32::WHITE
                        } else {
                            self.palette.text
                        };
                        for (gi, grp) in self.terminals.iter().enumerate() {
                            let is_split_group = grp.panes.len() > 1;
                            for (pi, (_, t)) in grp.panes.iter().enumerate() {
                                let is_active = gi == self.active_terminal && pi == grp.active_pane;
                                let (rr, rresp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 22.0),
                                    Sense::click(),
                                );
                                let hov = rresp.hovered()
                                    || ui
                                        .ctx()
                                        .pointer_hover_pos()
                                        .is_some_and(|p| rr.contains(p));
                                if hov {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                let p = ui.painter_at(rr);
                                if is_active {
                                    p.rect_filled(rr, 0.0, self.palette.list_active);
                                    p.rect_filled(
                                        Rect::from_min_size(rr.min, Vec2::new(2.0, rr.height())),
                                        0.0,
                                        self.palette.accent,
                                    );
                                } else if hov {
                                    p.rect_filled(rr, 0.0, self.palette.list_hover);
                                }
                                let indent = if is_split_group { 14.0 } else { 8.0 };
                                if is_split_group {
                                    let cx = rr.left() + 7.0;
                                    let top_y = if pi == 0 { rr.center().y } else { rr.top() };
                                    let bot_y = if pi + 1 == grp.panes.len() {
                                        rr.center().y
                                    } else {
                                        rr.bottom()
                                    };
                                    p.line_segment(
                                        [Pos2::new(cx, top_y), Pos2::new(cx, bot_y)],
                                        Stroke::new(1.0_f32, self.palette.muted),
                                    );
                                    p.line_segment(
                                        [Pos2::new(cx, rr.center().y), Pos2::new(cx + 5.0, rr.center().y)],
                                        Stroke::new(1.0_f32, self.palette.muted),
                                    );
                                }
                                paint_ui_icon(
                                    &p,
                                    Pos2::new(rr.left() + indent + 6.0, rr.center().y),
                                    t.profile().icon(),
                                    if is_active {
                                        icon_fg
                                    } else {
                                        self.palette.muted
                                    },
                                    0.85,
                                );
                                let mut act_hit = false;
                                if hov {
                                    let kill_r = Rect::from_center_size(
                                        Pos2::new(rr.right() - 11.0, rr.center().y),
                                        Vec2::splat(16.0),
                                    );
                                    let split_r = Rect::from_center_size(
                                        Pos2::new(rr.right() - 28.0, rr.center().y),
                                        Vec2::splat(16.0),
                                    );
                                    let kr = ui
                                        .interact(
                                            kill_r,
                                            ui.make_persistent_id(("t_kill", gi, pi)),
                                            Sense::click(),
                                        )
                                        .on_hover_text("Kill Terminal");
                                    let sr = ui
                                        .interact(
                                            split_r,
                                            ui.make_persistent_id(("t_split", gi, pi)),
                                            Sense::click(),
                                        )
                                        .on_hover_text("Split Terminal");
                                    if kr.hovered() {
                                        p.rect_filled(kill_r, Rounding::same(3.0), self.palette.list_active);
                                    }
                                    if sr.hovered() {
                                        p.rect_filled(split_r, Rounding::same(3.0), self.palette.list_active);
                                    }
                                    paint_ui_icon(&p, kill_r.center(), UiIcon::Trash, icon_fg, 0.78);
                                    paint_ui_icon(
                                        &p,
                                        split_r.center(),
                                        UiIcon::SplitHorizontal,
                                        icon_fg,
                                        0.78,
                                    );
                                    if kr.clicked() {
                                        pending_kill = Some((gi, pi));
                                        act_hit = true;
                                    }
                                    if sr.clicked() {
                                        pending_split = Some(gi);
                                        act_hit = true;
                                    }
                                }
                                let title = t.display_title();
                                p.text(
                                    Pos2::new(rr.left() + indent + 16.0, rr.center().y),
                                    Align2::LEFT_CENTER,
                                    title,
                                    egui::FontId::proportional(11.3),
                                    if is_active {
                                        icon_fg
                                    } else {
                                        self.palette.text
                                    },
                                );
                                if rresp.clicked() && !act_hit {
                                    select_req = Some((gi, pi));
                                }
                            }
                        }
                    });
            });
            if let Some((gi, pi)) = select_req {
                self.active_terminal = gi;
                if let Some(g) = self.terminals.get_mut(gi) {
                    g.active_pane = pi;
                }
                self.term_canvas_focused = true;
            }
        }

        if pending_new {
            let root = self.root.clone();
            self.open_new_terminal(&root, ctx);
        }
        if let Some(gi) = pending_split {
            self.active_terminal = gi;
            let root = self.root.clone();
            let prof = self
                .active_term()
                .map(Terminal::profile)
                .unwrap_or(ShellProfile::Default);
            self.split_active_terminal_with_profile(&root, prof, ctx);
        }
        if let Some(gi) = pending_restart {
            self.active_terminal = gi;
            self.restart_active_terminal(ctx);
        }
        if let Some((gi, pi)) = pending_move_editor {
            self.move_bottom_terminal_to_editor(gi, pi);
        }
        if let Some((gi, pi)) = pending_kill {
            self.kill_terminal(gi, pi);
        }
    }
}

fn parse_hunk_starts(header: &str) -> Option<(usize, usize)> {
    let inner = header.strip_prefix("@@ ")?;
    let mut parts = inner.split_whitespace();
    let old_part = parts.next()?.strip_prefix('-')?;
    let new_part = parts.next()?.strip_prefix('+')?;
    let ls = old_part.split(',').next()?.parse::<usize>().ok()?;
    let rs = new_part.split(',').next()?.parse::<usize>().ok()?;
    Some((ls.max(1), rs.max(1)))
}

fn paint_diff_line_spans(
    ui: &mut egui::Ui,
    bg: Option<Color32>,
    fg: Color32,
    spans: &[(String, Option<Color32>)],
) {
    let w = ui.available_width().max(240.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::hover());
    let painter = ui.painter_at(rect);
    if let Some(fill) = bg {
        painter.rect_filled(rect, 0.0, fill);
    }
    let font = egui::FontId::monospace(12.0);
    let mut x = rect.left() + 8.0;
    for (text, span_bg) in spans {
        if text.is_empty() {
            continue;
        }
        let galley = painter.layout_no_wrap(text.clone(), font.clone(), fg);
        let tw = galley.size().x;
        if let Some(hl) = span_bg {
            let hl_rect = egui::Rect::from_min_size(
                Pos2::new(x, rect.top() + 1.0),
                Vec2::new(tw, rect.height() - 2.0),
            );
            painter.rect_filled(hl_rect, 2.0, *hl);
        }
        painter.galley(Pos2::new(x, rect.top() + 2.0), galley, fg);
        x += tw;
    }
}

fn paint_diff_line(ui: &mut egui::Ui, bg: Option<Color32>, fg: Color32, line: &str) {
    let w = ui.available_width().max(240.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 18.0), Sense::hover());
    let painter = ui.painter_at(rect);
    if let Some(fill) = bg {
        painter.rect_filled(rect, 0.0, fill);
    }
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        line,
        egui::FontId::monospace(12.0),
        fg,
    );
}

fn status_item(
    ui: &mut egui::Ui,
    icon: Option<UiIcon>,
    text: &str,
    color: Color32,
    palette: &ThemePalette,
    tooltip: &str,
) -> egui::Response {
    let icon_w = if icon.is_some() { 15.0 } else { 0.0 };
    let text_w = if text.is_empty() {
        4.0
    } else {
        (text.chars().count() as f32) * 6.8 + 8.0
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(icon_w + text_w, 20.0), Sense::click());
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("sb_hover"), resp.hovered(), 0.15);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if hover_t > 0.0 {
        ui.painter().rect_filled(
            rect,
            Rounding::same(3.0),
            Color32::from_rgba_unmultiplied(
                palette.accent.r(),
                palette.accent.g(),
                palette.accent.b(),
                (42.0 * hover_t) as u8,
            ),
        );
    }
    let painter = ui.painter_at(rect);
    let fg = if resp.hovered() {
        if palette.dark {
            Color32::WHITE
        } else {
            palette.text
        }
    } else {
        color
    };
    let mut tx = rect.left() + 4.0;
    if let Some(ic) = icon {
        paint_ui_icon(
            &painter,
            Pos2::new(rect.left() + 8.0, rect.center().y),
            ic,
            fg,
            0.82,
        );
        tx += 14.0;
    }
    if !text.is_empty() {
        painter.text(
            Pos2::new(tx, rect.center().y),
            Align2::LEFT_CENTER,
            text,
            egui::FontId::proportional(12.0),
            fg,
        );
    }
    resp.on_hover_text(tooltip)
}

#[allow(clippy::too_many_arguments)]
fn render_tab(
    ui: &mut egui::Ui,
    id_key: &str,
    title: &str,
    icon_name: &str,
    custom_icon: Option<UiIcon>,
    dirty: bool,
    active: bool,
    palette: &ThemePalette,
) -> (egui::Response, bool) {
    let est_w = (title.chars().count() as f32 * 7.2 + 54.0).clamp(100.0, 250.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(est_w, 34.0), Sense::hover());
    let close_rect =
        Rect::from_center_size(Pos2::new(rect.right() - 14.0, rect.center().y), Vec2::splat(16.0));
    let main_rect = Rect::from_min_max(rect.min, Pos2::new(close_rect.left() - 2.0, rect.max.y));

    let main_resp = ui.interact(main_rect, ui.make_persistent_id(("tab_m", id_key)), Sense::click());
    let close_resp =
        ui.interact(close_rect, ui.make_persistent_id(("tab_c", id_key)), Sense::click());
    if main_resp.hovered() || close_resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let bg = if active {
        palette.editor
    } else if main_resp.hovered() {
        palette.list_hover
    } else {
        palette.tab_inactive
    };
    ui.painter().rect_filled(rect, 0.0, bg);
    ui.painter().line_segment(
        [rect.right_top(), rect.right_bottom()],
        Stroke::new(1.0_f32, palette.border),
    );
    if active {
        ui.painter().line_segment(
            [rect.left_top(), rect.right_top()],
            Stroke::new(1.0_f32, palette.accent),
        );
    }

    let painter = ui.painter_at(rect);
    let ic_pos = Pos2::new(rect.left() + 14.0, rect.center().y);
    if let Some(ic) = custom_icon {
        paint_ui_icon(&painter, ic_pos, ic, palette.accent_bright, 0.88);
    } else {
        paint_file_icon(&painter, ic_pos, icon_name);
    }

    painter.text(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(12.0),
        if active {
            if palette.dark {
                Color32::WHITE
            } else {
                palette.text
            }
        } else {
            palette.muted
        },
    );

    if dirty && !close_resp.hovered() {
        painter.circle_filled(close_rect.center(), 3.2, palette.accent_bright);
    } else if close_resp.hovered() || active {
        if close_resp.hovered() {
            painter.rect_filled(close_rect, Rounding::same(3.0), palette.list_hover);
        }
        paint_ui_icon(&painter, close_rect.center(), UiIcon::Close, palette.muted, 0.68);
    }

    (main_resp, close_resp.clicked())
}

impl eframe::App for Workbench {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if !self.theme_applied {
            self.init_context(ctx);
            ctx.request_repaint();
            return;
        }

        handle_window_edges(ctx);
        let now = ctx.input(|i| i.time);
        self.last_frame_time = now;
        let is_focused = ctx.input(|i| i.focused);
        let gained_focus = is_focused && !self.window_was_focused;
        self.window_was_focused = is_focused;
        let mut need_git_refresh = gained_focus || (now - self.last_git_poll > 4.0);
        if !need_git_refresh && now - self.last_git_sig_check > 0.8 {
            self.last_git_sig_check = now;
            let cur_sig = git_head_index_sig(&self.root);
            if cur_sig != self.git_sig {
                self.git_sig = cur_sig;
                need_git_refresh = true;
            }
        }
        if gained_focus {
            self.explorer.refresh_all(&self.root);
            for doc in &mut self.docs {
                if !doc.dirty && doc.path.exists() {
                    let _ = doc.reload_from_disk();
                }
            }
        }
        if need_git_refresh {
            self.last_git_poll = now;
            self.git_sig = git_head_index_sig(&self.root);
            self.refresh_git(ctx);
        }
        ctx.request_repaint_after(Duration::from_secs(4));

        #[cfg(not(test))]
        if self.chat_visible {
            self.chat.kick_acp_model_preload(&self.root);
        }
        self.poll_language_server();
        for work in self.chat.take_acp_fs_pending() {
            self.handle_acp_fs_work(work);
        }
        for work in self.chat.take_acp_terminal_pending() {
            self.handle_acp_terminal_work(work);
        }
        if let Some(err) = self.chat.poll() {
            self.status = err;
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !(0..self.docs.len()).all(|i| self.can_close_doc(i))
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        if let Some(result) = poll(&mut self.search_job) {
            match result {
                Ok(hits) => {
                    self.hits = hits;
                    self.searched = true;
                }
                Err(e) => self.status = e,
            }
        }
        if let Some(Ok(snap)) = poll(&mut self.git_job) {
            self.git_branch = snap.branch;
            self.git_ahead = snap.ahead;
            self.git_behind = snap.behind;
            self.git_has_upstream = snap.has_upstream;
            self.git_merge_changes = snap.merge_changes;
            self.git_staged = snap.staged;
            self.git_unstaged = snap.unstaged;
            self.git_total_changes = snap.total_changes;
            self.git_did_hit_limit = snap.did_hit_limit;
            self.git_commits = snap.commits;
            self.git_stashes = snap.stashes;
            if !snap.branches.is_empty() {
                self.git_branches = snap.branches;
            }
            self.git_status_map = snap.status_map;
            if self.scm.commit_message.trim().is_empty() {
                if let Some(m) = snap.merge_msg {
                    self.scm.commit_message = m;
                }
            }
            if self.git_action_job.is_none()
                && self.git_diff_job.is_none()
                && self.git_ai_msg_job.is_none()
            {
                self.git_busy_label.clear();
            }
        }
        if let Some(result) = poll(&mut self.git_action_job) {
            let should_clear = self.git_clear_msg_on_ok;
            self.git_clear_msg_on_ok = false;
            self.git_busy_label.clear();
            match result {
                Ok(text) => {
                    if should_clear {
                        self.scm.commit_message.clear();
                        self.status = "Commit completed".into();
                    }
                    if !text.trim().is_empty() {
                        self.output_log = text;
                    }
                    self.refresh_git(ctx);
                }
                Err(e) => {
                    self.scm.validation_error = Some(e.clone());
                    self.status = e;
                }
            }
        }
        if let Some(Ok((p, head_txt))) = poll(&mut self.git_head_job) {
            self.git_head_pending.remove(&p);
            self.git_head_text_cache.insert(p.clone(), head_txt);
            self.git_head_diff_cache.remove(&p);
        }
        if let Some(result) = poll(&mut self.git_diff_job) {
            self.git_busy_label.clear();
            match result {
                Ok((name, body)) => {
                    self.diff_tab = Some((name.clone(), body.clone()));
                    self.active_tab = Some(CenterTab::Diff(name, body));
                }
                Err(e) => self.status = e,
            }
        }
        if let Some(result) = poll(&mut self.git_ai_msg_job) {
            self.git_busy_label.clear();
            match result {
                Ok(msg) => {
                    self.scm.commit_message = msg;
                    self.scm.validation_error = None;
                    self.status = "Generated commit message".into();
                }
                Err(e) => self.status = e,
            }
        }
        if let Some(result) = poll(&mut self.task_job) {
            match result {
                Ok(TaskRunOutcome {
                    title,
                    ok,
                    duration_ms,
                    output,
                }) => {
                    self.output_log = output;
                    self.run_history.push(RunTaskRecord {
                        title: title.clone(),
                        ok,
                        duration_ms,
                    });
                    if self.run_history.len() > 20 {
                        self.run_history.remove(0);
                    }
                    self.debug_console_log.push(format!(
                        "[task] {} {} ({}ms)",
                        title,
                        if ok { "PASSED" } else { "FAILED" },
                        duration_ms
                    ));
                    self.status = format!(
                        "{} {} ({}ms)",
                        title,
                        if ok { "succeeded" } else { "failed" },
                        duration_ms
                    );
                }
                Err(e) => {
                    self.debug_console_log.push(format!("[task] Error: {e}"));
                    self.status = e;
                }
            }
        }
        if let Some(Ok(lines)) = poll(&mut self.timeline_job) {
            self.timeline = lines;
        }
        if let Some(result) = poll(&mut self.diagnostics_job) {
            match result {
                Ok(items) => {
                    self.diagnostics = items;
                    self.scan_open_doc_diagnostics();
                    self.status = format!("Diagnostics updated ({} items)", self.diagnostics.len());
                }
                Err(e) => self.status = format!("Diagnostics failed: {e}"),
            }
        }
        if let Some((id, text)) = poll_agent_probe(&mut self.acp_probe_job) {
            let level = if text.starts_with("Gagal:") {
                NotificationLevel::Error
            } else {
                NotificationLevel::Info
            };
            self.agents_page_state.set_probe_log(&id, text.clone());
            self.push_notification(level, text);
        }
        for file in ctx.input(|i| i.raw.dropped_files.clone()) {
            if let Some(path) = file.path {
                if path.is_dir() {
                    self.change_workspace(&path);
                } else if let Err(e) = self.open_file(&path) {
                    self.status = e.to_string();
                }
            }
        }

        if let Some(deadline) = self.auto_save_pending_at {
            if now >= deadline {
                self.auto_save_pending_at = None;
                if self.editor_settings.auto_save {
                    self.save_all();
                }
            }
        }
        self.handle_shortcuts(ctx);

        self.render_title_bar(ctx);
        self.render_status_bar(ctx);
        self.render_activity_bar(ctx);

        if self.sidebar {
            let screen_w = ctx.screen_rect().width().max(480.0);
            let max_left = (screen_w * 0.36).clamp(180.0, 520.0);
            let sidebar_w = self.sidebar_width.clamp(170.0, max_left);
            egui::SidePanel::left("primary_sidebar")
                .exact_width(sidebar_w)
                .resizable(false)
                .frame(egui::Frame::none().fill(self.palette.sidebar))
                .show(ctx, |ui| {
                    let sb_rect = ui.max_rect();
                    ui.painter().line_segment(
                        [sb_rect.right_top(), sb_rect.right_bottom()],
                        Stroke::new(1.0_f32, self.palette.border),
                    );
                    match self.panel {
                    Panel::Files => {
                        let active_file =
                            self.active_doc_index().map(|i| self.docs[i].path.clone());
                        if self.explorer.timeline_open
                            && self.timeline_job.is_none()
                        {
                            if let Some(ref f) = active_file {
                                if self.timeline_loaded_path.as_ref() != Some(f) {
                                    self.timeline_loaded_path = Some(f.clone());
                                    let root = self.root.clone();
                                    let rel = f.strip_prefix(&root).unwrap_or(f).display().to_string();
                                    self.timeline_job = Some(background(ctx, move || {
                                        let out = git_output(
                                            root,
                                            &["log", "-n", "12", "--oneline", "--", &rel],
                                        )?;
                                        Ok(out.lines().map(ToOwned::to_owned).collect())
                                    }));
                                }
                            }
                        }
                        let view = ExplorerView {
                            active_file: active_file.as_deref(),
                            git_statuses: &self.git_status_map,
                            outline: &self.outline,
                            timeline: &self.timeline,
                        };
                        let active_doc_i = self.active_doc_index();
                        let open_names: Vec<String> = self
                            .docs
                            .iter()
                            .map(|d| {
                                d.path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned()
                            })
                            .collect();
                        let open_entries: Vec<OpenEditorEntry<'_>> = self
                            .docs
                            .iter()
                            .enumerate()
                            .map(|(idx, d)| OpenEditorEntry {
                                index: idx,
                                name: open_names[idx].as_str(),
                                dirty: d.dirty,
                                active: active_doc_i == Some(idx),
                            })
                            .collect();
                        let (events, jump) = self.explorer.render_with_open_editors(
                            ui,
                            &self.root,
                            &view,
                            &open_entries,
                            &self.palette,
                        );
                        for ev in events {
                            match ev {
                                ExplorerEvent::OpenFile(p) => {
                                    if let Err(e) = self.open_file(&p) {
                                        self.push_notification(
                                            NotificationLevel::Error,
                                            e.to_string(),
                                        );
                                    }
                                }
                                ExplorerEvent::RevealInTerminal(dir) => {
                                    self.show_bottom = true;
                                    self.bottom_tab = BottomTab::Terminal;
                                    self.open_new_terminal(&dir, ctx);
                                }
                                ExplorerEvent::CopyText(s) => {
                                    ctx.copy_text(s);
                                    self.push_notification(
                                        NotificationLevel::Info,
                                        "Copied to clipboard",
                                    );
                                }
                                ExplorerEvent::Status(msg) => {
                                    self.push_notification(NotificationLevel::Info, msg);
                                }
                            }
                        }
                        for extra in self.explorer.take_extra_events() {
                            match extra {
                                ExplorerExtraEvent::PathDeleted(deleted) => {
                                    let mut idx = self.docs.len();
                                    while idx > 0 {
                                        idx -= 1;
                                        if self.docs[idx].path == deleted
                                            || self.docs[idx].path.starts_with(&deleted)
                                        {
                                            self.docs[idx].dirty = false;
                                            self.close_doc(idx);
                                        }
                                    }
                                    self.refresh_git(ctx);
                                }
                                ExplorerExtraEvent::PathRenamed { old, new } => {
                                    for doc in &mut self.docs {
                                        if doc.path == old {
                                            doc.path = new.clone();
                                        } else if let Ok(rel) = doc.path.strip_prefix(&old) {
                                            doc.path = new.join(rel);
                                        }
                                    }
                                    self.refresh_git(ctx);
                                }
                                ExplorerExtraEvent::FindInFolder(glob) => {
                                    self.sidebar = true;
                                    self.panel = Panel::Search;
                                    self.search_panel_state.details_open = true;
                                    self.search_panel_state.options.include_filter = glob;
                                }
                                ExplorerExtraEvent::OpenCommitDiff(hash) => {
                                    let root = self.root.clone();
                                    self.git_diff_job = Some(background(ctx, move || {
                                        let body = git_output(
                                            root,
                                            &["show", "--stat", "--patch", "--no-color", &hash],
                                        )?;
                                        Ok((format!("Commit {hash}"), body))
                                    }));
                                }
                                ExplorerExtraEvent::ActivateOpenEditor(i) => {
                                    if i < self.docs.len() {
                                        self.activate_doc(i);
                                    }
                                }
                                ExplorerExtraEvent::CloseOpenEditor(i) => {
                                    self.close_doc(i);
                                }
                            }
                        }
                        if let Some(line) = jump {
                            if let Some(idx) = self.active_doc_index() {
                                let pos: usize = self.docs[idx]
                                    .text
                                    .split_inclusive('\n')
                                    .take(line.saturating_sub(1))
                                    .map(|s| s.chars().count())
                                    .sum();
                                self.selection = Some((pos, pos));
                            }
                        }
                    }
                    Panel::Search => self.search_panel(ui),
                    Panel::Git => self.git_panel(ui),
                    Panel::Debug => self.debug_panel(ui),
                    Panel::Extensions => self.extensions_panel(ui),
                }
                    // App-managed resize handle: the width only changes while
                    // this handle is actually being dragged. egui's own panel
                    // resize is disabled above so content/hover repaints can
                    // never widen the sidebar on their own.
                    let handle_rect = Rect::from_x_y_ranges(
                        (sb_rect.right() - 6.0)..=sb_rect.right(),
                        sb_rect.y_range(),
                    );
                    let handle_id =
                        ui.make_persistent_id("primary_sidebar_resize_handle");
                    let handle_resp =
                        ui.interact(handle_rect, handle_id, Sense::drag());
                    if handle_resp.hovered() || handle_resp.dragged() {
                        ui.ctx()
                            .set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        ui.painter().vline(
                            handle_rect.right() - 0.5,
                            handle_rect.y_range(),
                            Stroke::new(1.0_f32, self.palette.accent),
                        );
                    }
                    if handle_resp.dragged() {
                        self.sidebar_width = (self.sidebar_width
                            + handle_resp.drag_delta().x)
                            .clamp(170.0, max_left);
                    }
                    if handle_resp.drag_stopped() {
                        self.persist_settings();
                    }
                });
        }

        if self.chat_visible {
            let active_info = self
                .active_doc_index()
                .map(|i| (self.docs[i].path.clone(), self.docs[i].text.clone()));
            let sel_text = self.active_doc_index().and_then(|idx| {
                let (a, b) = self.last_selection_range?;
                if b > a {
                    Some(
                        self.docs[idx]
                            .text
                            .chars()
                            .skip(a)
                            .take((b - a).min(4000))
                            .collect::<String>(),
                    )
                } else {
                    None
                }
            });
            let problems_summary = if self.diagnostics.is_empty() {
                None
            } else {
                Some(
                    self.diagnostics
                        .iter()
                        .take(30)
                        .map(|d| format!("{}:{}: {}", d.file.display(), d.line, d.message))
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            };
            let terminal_output = self
                .active_term()
                .map(Terminal::visible_text)
                .filter(|s| !s.trim().is_empty());
            let git_summary = Some(format!(
                "branch={} staged={} unstaged={}",
                self.git_branch,
                self.git_staged.len(),
                self.git_unstaged.len()
            ));
            self.chat.set_editor_context(EditorContextSnapshot {
                selection_text: sel_text,
                problems_summary,
                terminal_output,
                git_summary,
            });
            let chat_panel_id = if self.chat.maximized {
                "chat_sidebar_wide"
            } else {
                "chat_sidebar"
            };
            let mut chat_panel = egui::SidePanel::right(chat_panel_id).frame(
                egui::Frame::none().fill(self.palette.sidebar),
            );
            let screen_w = ctx.screen_rect().width().max(480.0);
            let max_right = (screen_w * 0.50).clamp(240.0, 640.0);
            chat_panel = if self.chat.maximized {
                let wide = (screen_w * 0.48)
                    .clamp(320.0, 760.0)
                    .min((screen_w - 140.0).max(240.0));
                chat_panel.exact_width(wide).resizable(false)
            } else {
                chat_panel
                    .default_width(340.0_f32.min(max_right))
                    .width_range(240.0..=max_right)
            };
            chat_panel.show(ctx, |ui| {
                let cs_rect = ui.max_rect();
                ui.painter().line_segment(
                    [cs_rect.left_top(), cs_rect.left_bottom()],
                    Stroke::new(1.0_f32, self.palette.border),
                );
                let events = self.chat.render(
                    ui,
                    ChatRenderCtx {
                        workspace_root: &self.root,
                        active_file_info: active_info,
                        logos: self.logos.as_ref(),
                        palette: &self.palette,
                    },
                );
                for ev in events {
                    match ev {
                        ChatEvent::CloseSidebar => {
                            self.chat_visible = false;
                            self.persist_settings();
                        }
                        ChatEvent::ToggleMaximize => {
                            ctx.request_repaint();
                        }
                        ChatEvent::OpenAgentsPage => self.open_agents_tab(),
                        ChatEvent::CopyText(s) => {
                            ctx.copy_text(s);
                            self.push_notification(NotificationLevel::Info, "Copied to clipboard");
                        }
                        ChatEvent::InsertCode(code) => {
                            if let Some(idx) = self.active_doc_index() {
                                let doc = &mut self.docs[idx];
                                let byte = doc
                                    .text
                                    .char_indices()
                                    .nth(self.cursor)
                                    .map(|(i, _)| i)
                                    .unwrap_or(doc.text.len());
                                let mut next = doc.text.clone();
                                next.insert_str(byte, &code);
                                doc.set_text_with_undo(next);
                            }
                        }
                        ChatEvent::PickContextFile => {
                            if let Some(p) = self.dialog().pick_file() {
                                self.chat.attached_files.push(p);
                            }
                        }
                        ChatEvent::RefreshWorkspace => {
                            self.reload_workspace_after_agent(ctx);
                        }
                    }
                }
                for extra in self.chat.take_extra_actions() {
                    match extra {
                        ChatExtraAction::ApplyCode { code, file_path } => {
                            if let Some(rel) = file_path {
                                let target = if Path::new(&rel).is_absolute() {
                                    PathBuf::from(&rel)
                                } else {
                                    self.root.join(&rel)
                                };
                                if self.open_file(&target).is_ok() {
                                    if let Some(idx) = self.active_doc_index() {
                                        self.docs[idx].set_text_with_undo(code);
                                        self.push_notification(
                                            NotificationLevel::Success,
                                            format!("Applied code to {rel}"),
                                        );
                                    }
                                }
                            } else if let Some(idx) = self.active_doc_index() {
                                self.docs[idx].set_text_with_undo(code);
                                self.push_notification(
                                    NotificationLevel::Success,
                                    "Applied code to active editor",
                                );
                            }
                        }
                        ChatExtraAction::RunTerminalCommand(cmd) => {
                            self.show_bottom = true;
                            self.bottom_tab = BottomTab::Terminal;
                            if self.terminals.is_empty() {
                                let root = self.root.clone();
                                self.open_new_terminal(&root, ctx);
                            }
                            if let Some(term) = self.active_term_mut() {
                                let mut line = cmd;
                                line.push('\r');
                                let _ = term.send(line.as_bytes());
                            }
                        }
                        ChatExtraAction::OpenFile(p) => {
                            if let Err(e) = self.open_file(&p) {
                                self.push_notification(NotificationLevel::Error, e.to_string());
                            }
                        }
                        ChatExtraAction::OpenDiff { title, diff_body } => {
                            self.diff_tab = Some((title.clone(), diff_body.clone()));
                            self.active_tab = Some(CenterTab::Diff(title, diff_body));
                        }
                        ChatExtraAction::OpenPlanDocument { title, markdown } => {
                            self.diff_tab = Some((title.clone(), markdown.clone()));
                            self.active_tab = Some(CenterTab::Diff(title, markdown));
                        }
                        ChatExtraAction::StatusMessage(msg) => {
                            self.append_channel_output(OutputChannel::AiAgent, &msg);
                            self.push_notification(NotificationLevel::Info, msg);
                        }
                    }
                }
            });
        }

        self.render_bottom_panel(ctx);

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(self.palette.editor))
            .show(ctx, |ui| self.editor(ui));

        if let Some((left, right)) = &self.comparison {
            let mut open = true;
            egui::Window::new("Compare conflict")
                .open(&mut open)
                .resizable(true)
                .show(ctx, |ui| {
                    ScrollArea::both().show(ui, |ui| {
                        ui.columns(2, |col| {
                            col[0].strong("Current");
                            col[0].monospace(left);
                            col[1].strong("Incoming");
                            col[1].monospace(right);
                        });
                    });
                });
            if !open {
                self.comparison = None;
            }
        }

        let overlay_open = self.overlays.mode != OverlayMode::None;
        let overlay_fade = ctx.animate_bool_with_time(
            egui::Id::new("overlay_modal_fade"),
            overlay_open,
            0.15,
        );
        if overlay_fade > 0.0 {
            let screen_r = ctx.screen_rect();
            egui::Area::new(egui::Id::new("overlay_scrim_layer"))
                .order(egui::Order::Middle)
                .interactable(false)
                .fixed_pos(screen_r.min)
                .show(ctx, |ui| {
                    ui.painter().rect_filled(
                        screen_r,
                        Rounding::ZERO,
                        Color32::from_rgba_unmultiplied(0, 0, 0, (90.0 * overlay_fade) as u8),
                    );
                });
        }
        let overlay_res = self.overlays.render(ctx, &self.root, &self.palette);
        if let Some(preview_theme) = self.overlays.take_preview_theme() {
            self.palette = ThemePalette::from_theme(preview_theme);
            apply_palette(ctx, &self.palette);
        }
        if let Some(act) = overlay_res.action {
            self.execute_palette_action(ctx, act);
        }
        if let Some(ext_cmd) = overlay_res.extended_command {
            self.execute_extended_command(ctx, ext_cmd);
        }
        if let Some(file) = overlay_res.open_file {
            if let Err(e) = self.open_file(&file) {
                self.push_notification(NotificationLevel::Error, e.to_string());
            }
        }
        if let Some(line) = overlay_res.goto_line {
            if let Some(idx) = self.active_doc_index() {
                let offset: usize = self.docs[idx]
                    .text
                    .split_inclusive('\n')
                    .take(line.saturating_sub(1))
                    .map(|s| s.chars().count())
                    .sum();
                self.selection = Some((offset, offset));
            }
        }
        if let Some(theme) = overlay_res.select_theme {
            self.palette = ThemePalette::from_theme(theme);
            apply_palette(ctx, &self.palette);
            self.persist_settings();
        }
        if let Some(pcmd) = self.overlays.take_parity_command() {
            self.execute_overlay_parity_command(ctx, pcmd);
        }
        if let Some(it) = self.overlays.take_selected_icon_theme() {
            self.push_notification(
                NotificationLevel::Info,
                format!("File Icon Theme set to {}", it.label()),
            );
        }
        for act in self.explorer.take_parity_actions() {
            match act {
                ExplorerParityAction::OpenToSide(p) => {
                    if self.open_file(&p).is_ok() {
                        if let Some(idx) = self.docs.iter().position(|d| d.path == p) {
                            self.split_doc = Some(idx);
                        }
                    }
                }
                ExplorerParityAction::CompareFiles { left, right } => {
                    let a = fs::read_to_string(&left).unwrap_or_default();
                    let b = fs::read_to_string(&right).unwrap_or_default();
                    let diff_text = format!(
                        "--- {}\n+++ {}\n{}",
                        left.display(),
                        right.display(),
                        dardcor_buffer::FastDiff::line_diff(&a, &b)
                            .into_iter()
                            .map(|op| match op {
                                dardcor_buffer::DiffOperation::Equal(l) => format!(" {l}"),
                                dardcor_buffer::DiffOperation::Delete(l) => format!("-{l}"),
                                dardcor_buffer::DiffOperation::Insert(l) => format!("+{l}"),
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    );
                    self.diff_tab = Some((
                        format!(
                            "{} <-> {}",
                            left.file_name().unwrap_or_default().to_string_lossy(),
                            right.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        diff_text.clone(),
                    ));
                    self.active_tab = Some(CenterTab::Diff("Compare".into(), diff_text));
                }
            }
        }
        for sact in self.scm.take_parity_actions() {
            match sact {
                ScmParityAction::CreateBranchFromCommit { hash, name } => {
                    let root = self.root.clone();
                    self.git_action_job = Some(background(ctx, move || {
                        git_output(root, &["checkout", "-b", &name, &hash])
                    }));
                }
                ScmParityAction::CreateTag { hash, name } => {
                    let root = self.root.clone();
                    self.git_action_job = Some(background(ctx, move || {
                        git_output(root, &["tag", &name, &hash])
                    }));
                }
                ScmParityAction::CherryPickCommit(hash) => {
                    let root = self.root.clone();
                    self.git_action_job = Some(background(ctx, move || {
                        git_output(root, &["cherry-pick", &hash])
                    }));
                }
                ScmParityAction::RevertCommit(hash) => {
                    let root = self.root.clone();
                    self.git_action_job = Some(background(ctx, move || {
                        git_output(root, &["revert", "--no-edit", &hash])
                    }));
                }
                ScmParityAction::OpenFileHead(rel) => {
                    let root = self.root.clone();
                    self.git_diff_job = Some(background(ctx, move || {
                        let body = git_output(root, &["show", &format!("HEAD:{rel}")])?;
                        Ok((format!("{rel} (HEAD)"), body))
                    }));
                }
                ScmParityAction::AddToGitignore(rel) => {
                    if let Err(e) = append_to_gitignore(&self.root, &rel) {
                        self.push_notification(NotificationLevel::Error, e.to_string());
                    } else {
                        self.refresh_git(ctx);
                    }
                }
            }
        }
        for dact in self.debug_panel_state.take_parity_actions() {
            match dact {
                DebugParityAction::RunLaunchConfig(cfg) => {
                    let program = cfg.program.clone();
                    let args_vec: Vec<&str> = cfg.args.iter().map(|s| s.as_str()).collect();
                    self.run_shell_preset(ctx, &cfg.name, &program, &args_vec);
                }
                DebugParityAction::Continue => self.status = "Debug: Continue".into(),
                DebugParityAction::Pause => self.status = "Debug: Paused".into(),
                DebugParityAction::StepOver => self.status = "Debug: Step Over".into(),
                DebugParityAction::StepInto => self.status = "Debug: Step Into".into(),
                DebugParityAction::StepOut => self.status = "Debug: Step Out".into(),
                DebugParityAction::Restart => {
                    self.run_shell_preset(ctx, "Restart Run", "cargo", &["run"]);
                }
                DebugParityAction::Stop => {
                    self.task_cancel.store(true, Ordering::Relaxed);
                    self.status = "Debug: Stopped".into();
                }
            }
        }

        if self.branch_switcher_open {
            let mut open = self.branch_switcher_open;
            let mut switch_to: Option<String> = None;
            let mut create_branch: Option<String> = None;
            egui::Window::new("Git Branch Switcher")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(340.0)
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 56.0))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.new_branch_name)
                                .hint_text("New branch name...")
                                .desired_width(210.0),
                        );
                        if ui.button("Create & Checkout").clicked()
                            && !self.new_branch_name.trim().is_empty()
                        {
                            create_branch = Some(self.new_branch_name.trim().to_string());
                        }
                    });
                    ui.separator();
                    ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for br in &self.git_branches {
                            let active = br == &self.git_branch;
                            let lbl = if active {
                                format!("● {br} (current)")
                            } else {
                                format!("  {br}")
                            };
                            if ui
                                .selectable_label(
                                    active,
                                    RichText::new(lbl).size(12.0).color(if active {
                                        self.palette.accent_bright
                                    } else {
                                        self.palette.text
                                    }),
                                )
                                .clicked()
                                && !active
                            {
                                switch_to = Some(br.clone());
                            }
                        }
                    });
                });
            self.branch_switcher_open = open;
            if let Some(br) = switch_to {
                self.branch_switcher_open = false;
                let root = self.root.clone();
                self.git_busy_label = format!("Checking out {br}...");
                self.git_action_job = Some(background(ctx, move || {
                    git_output(root, &["checkout", &br])
                }));
            } else if let Some(br) = create_branch {
                self.branch_switcher_open = false;
                let root = self.root.clone();
                self.git_busy_label = format!("Creating branch {br}...");
                self.git_action_job = Some(background(ctx, move || {
                    git_output(root, &["checkout", "-b", &br])
                }));
            }
        }

        if self.about_dialog_open {
            let mut open = self.about_dialog_open;
            egui::Window::new("About Dardcor Code")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(tex) = &self.logos {
                            ui.add(
                                egui::Image::new(&tex.small_icon)
                                    .fit_to_exact_size(Vec2::splat(42.0)),
                            );
                        }
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Dardcor Code v1.0.1")
                                    .size(16.0)
                                    .strong()
                                    .color(if self.palette.dark {
                                        Color32::WHITE
                                    } else {
                                        self.palette.text
                                    }),
                            );
                            ui.label(
                                RichText::new("Pure Rust Native IDE + Embedded 148-Provider AI Router")
                                    .size(11.5)
                                    .color(self.palette.muted),
                            );
                            ui.label(
                                RichText::new("Copyright (c) Dardcor Corporation. MIT License.")
                                    .size(11.0)
                                    .color(self.palette.muted),
                            );
                        });
                    });
                });
            self.about_dialog_open = open;
        }

        if self.license_dialog_open {
            let mut open = self.license_dialog_open;
            egui::Window::new("MIT License - Dardcor Code")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(440.0)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("Copyright (c) Dardcor Corporation. All rights reserved.")
                            .size(12.5)
                            .color(self.palette.accent_bright)
                            .strong(),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, subject to the MIT License.",
                        )
                        .size(11.5)
                        .color(self.palette.text),
                    );
                });
            self.license_dialog_open = open;
        }

        if let Some(target) = self.term_rename_target {
            let mut open = true;
            let mut commit = false;
            egui::Window::new("Rename Terminal")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(300.0)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("Terminal Display Name")
                            .size(11.5)
                            .color(self.palette.muted),
                    );
                    let resp = ui.add(
                        TextEdit::singleline(&mut self.term_rename_buf)
                            .desired_width(276.0),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        commit = true;
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Rename").clicked() {
                            commit = true;
                        }
                        if ui.button("Cancel").clicked() {
                            self.term_rename_target = None;
                        }
                    });
                });
            if commit {
                let next_name = self.term_rename_buf.trim().to_string();
                if !next_name.is_empty() {
                    match target {
                        TermRenameTarget::Bottom(gi, pi) => {
                            if let Some(g) = self.terminals.get_mut(gi) {
                                if let Some((lbl, _)) = g.panes.get_mut(pi) {
                                    *lbl = next_name;
                                }
                            }
                        }
                        TermRenameTarget::Editor(ti) => {
                            if let Some((lbl, _)) = self.editor_terminals.get_mut(ti) {
                                *lbl = next_name;
                            }
                        }
                    }
                }
                self.term_rename_target = None;
            } else if !open {
                self.term_rename_target = None;
            }
        }

        if self.notifications_open {
            let mut open = self.notifications_open;
            egui::Window::new("Notifications")
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(340.0)
                .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-12.0, -30.0))
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{} notifications", self.notifications.len()))
                                .size(11.5)
                                .color(self.palette.muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Clear All").clicked() {
                                self.notifications.clear();
                            }
                        });
                    });
                    ui.separator();
                    ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                        if self.notifications.is_empty() {
                            ui.label(
                                RichText::new("No notifications")
                                    .size(11.5)
                                    .color(self.palette.muted),
                            );
                        } else {
                            for n in self.notifications.iter().rev().take(20) {
                                let col = match n.level {
                                    NotificationLevel::Error => Color32::from_rgb(248, 113, 113),
                                    NotificationLevel::Warning => Color32::from_rgb(251, 191, 36),
                                    NotificationLevel::Success => Color32::from_rgb(74, 222, 128),
                                    NotificationLevel::Info => self.palette.accent_bright,
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(RichText::new("●").size(10.0).color(col));
                                    ui.label(
                                        RichText::new(&n.message)
                                            .size(11.5)
                                            .color(self.palette.text),
                                    );
                                });
                                ui.separator();
                            }
                        }
                    });
                });
            self.notifications_open = open;
        } else {
            let active_toasts: Vec<usize> = self
                .notifications
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, n)| !n.dismissed_toast && (now - n.created_at) < 4.5)
                .take(3)
                .map(|(i, _)| i)
                .collect();
            if !active_toasts.is_empty() {
                let mut dismiss_idx = None;
                egui::Area::new(egui::Id::new("toast_notifications_area"))
                    .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-12.0, -30.0))
                    .show(ctx, |ui| {
                        ui.vertical(|ui| {
                            for idx in active_toasts {
                                let n = &self.notifications[idx];
                                let toast_t = ctx.animate_bool_with_time(
                                    egui::Id::new("toast_slide_fade").with(idx),
                                    true,
                                    0.3,
                                );
                                let slide_x = (1.0 - toast_t) * 28.0;
                                let alpha_scale = toast_t.clamp(0.05, 1.0);
                                let border_c = match n.level {
                                    NotificationLevel::Error => Color32::from_rgb(248, 113, 113),
                                    NotificationLevel::Warning => Color32::from_rgb(251, 191, 36),
                                    NotificationLevel::Success => Color32::from_rgb(74, 222, 128),
                                    NotificationLevel::Info => self.palette.accent,
                                };
                                let fade_c = |c: Color32| {
                                    Color32::from_rgba_unmultiplied(
                                        c.r(),
                                        c.g(),
                                        c.b(),
                                        ((c.a() as f32) * alpha_scale) as u8,
                                    )
                                };
                                ui.horizontal(|ui| {
                                    ui.add_space(slide_x);
                                    egui::Frame::none()
                                        .fill(fade_c(self.palette.elevated))
                                        .stroke(Stroke::new(1.0_f32, fade_c(border_c)))
                                        .rounding(Rounding::same(5.0))
                                        .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                                        .show(ui, |ui| {
                                            ui.set_max_width(320.0);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(&n.message)
                                                        .size(11.5)
                                                        .color(fade_c(self.palette.text)),
                                                );
                                                if icon_button(
                                                    ui,
                                                    UiIcon::Close,
                                                    fade_c(self.palette.muted),
                                                    self.palette.list_hover,
                                                    "Dismiss",
                                                )
                                                .clicked()
                                                {
                                                    dismiss_idx = Some(idx);
                                                }
                                            });
                                        });
                                });
                                ui.add_space(4.0);
                            }
                        });
                    });
                if let Some(di) = dismiss_idx {
                    if let Some(item) = self.notifications.get_mut(di) {
                        item.dismissed_toast = true;
                    }
                }
            }
        }
    }
}

impl Workbench {
    fn poll_language_server(&mut self) {
        use crate::language_server::{offset, Reply};
        let active_idx = self.active_doc_index();
        let Some(server) = self.language_server.as_mut() else {
            return;
        };
        match server.poll() {
            Ok(events) => {
                for event in events {
                    match event {
                        Reply::Status(message) => {
                            self.append_channel_output(OutputChannel::LanguageServer, &message);
                            self.status = message;
                        }
                        Reply::Information { path, text } => {
                            self.append_channel_output(OutputChannel::LanguageServer, &text);
                            let mut lsp_diags = Vec::new();
                            for raw in text.lines() {
                                if let Some(rest) = raw.strip_prefix("Line ") {
                                    if let Some((ln_s, msg)) = rest.split_once(':') {
                                        if let Ok(ln) = ln_s.trim().parse::<usize>() {
                                            lsp_diags.push(WorkspaceDiagnostic {
                                                file: path.clone(),
                                                line: ln.max(1),
                                                col: 1,
                                                severity: DiagSeverity::Warning,
                                                code: Some("LSP".into()),
                                                message: msg.trim().to_string(),
                                            });
                                        }
                                    }
                                }
                            }
                            if !lsp_diags.is_empty() {
                                self.diagnostics.retain(|d| {
                                    !(d.code.as_deref() == Some("LSP") && d.file == path)
                                });
                                self.diagnostics.extend(lsp_diags);
                            }
                            if let Some(idx) = active_idx {
                                let d = &self.docs[idx];
                                if d.path == path || path.canonicalize().is_ok_and(|p| p == d.path)
                                {
                                    self.language_info = text;
                                }
                            }
                        }
                        Reply::Location {
                            source,
                            target,
                            pos,
                        } => {
                            if let Some(idx) = active_idx {
                                if self.docs[idx].path != source {
                                    continue;
                                }
                            } else {
                                continue;
                            }
                            if let Err(e) = self.open_file(&target) {
                                self.status = e.to_string();
                                continue;
                            }
                            if let Some(idx) = self.active_doc_index() {
                                let text = &self.docs[idx].text;
                                if let Some(byte) = offset(text, &pos) {
                                    let index = text[..byte].chars().count();
                                    self.selection = Some((index, index));
                                }
                            }
                        }
                    }
                }
            }
            Err(e) => {
                self.language_server = None;
                self.push_notification(
                    NotificationLevel::Warning,
                    format!("Language server stopped: {e}"),
                );
            }
        }
    }
}

fn handle_window_edges(ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let edge = 5.0;
    let left = pos.x - screen.left() < edge;
    let right = screen.right() - pos.x < edge;
    let top = pos.y - screen.top() < edge;
    let bottom = screen.bottom() - pos.y < edge;
    let dir = match (left, right, top, bottom) {
        (true, false, true, false) => Some((ResizeDirection::NorthWest, egui::CursorIcon::ResizeNwSe)),
        (false, true, true, false) => Some((ResizeDirection::NorthEast, egui::CursorIcon::ResizeNeSw)),
        (true, false, false, true) => Some((ResizeDirection::SouthWest, egui::CursorIcon::ResizeNeSw)),
        (false, true, false, true) => Some((ResizeDirection::SouthEast, egui::CursorIcon::ResizeNwSe)),
        (true, false, false, false) => Some((ResizeDirection::West, egui::CursorIcon::ResizeHorizontal)),
        (false, true, false, false) => Some((ResizeDirection::East, egui::CursorIcon::ResizeHorizontal)),
        (false, false, true, false) => Some((ResizeDirection::North, egui::CursorIcon::ResizeVertical)),
        (false, false, false, true) => Some((ResizeDirection::South, egui::CursorIcon::ResizeVertical)),
        _ => None,
    };
    if let Some((d, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }
}

fn cursor_line_col(text: &str, char_index: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for ch in text.chars().take(char_index) {
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    (line, col)
}

fn load_git_snapshot(root: PathBuf, commit_limit: usize) -> Result<GitSnapshot, String> {
    let branch = git_output(root.clone(), &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "main".into());
    let (has_upstream, behind, ahead) = match git_output(
        root.clone(),
        &["rev-list", "--left-right", "--count", "@{upstream}...HEAD"],
    ) {
        Ok(counts) => {
            let mut parts = counts.split_whitespace();
            let b = parts
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            let a = parts
                .next()
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            (true, b, a)
        }
        Err(_) => (false, 0, 0),
    };
    let raw_porcelain = git_raw_bytes(
        root.clone(),
        &["-c", "core.quotepath=false", "status", "-z", "-uall"],
    )
    .unwrap_or_default();
    let parsed = parse_porcelain_z_bytes(&root, &raw_porcelain, GIT_STATUS_LIMIT);
    let limit_str = commit_limit.max(25).to_string();
    let log_raw = git_output(
        root.clone(),
        &[
            "log",
            "-n",
            &limit_str,
            "--format=%h%x1f%p%x1f%s%x1f%an%x1f%cr%x1f%D",
        ],
    )
    .unwrap_or_default();
    let commits = parse_git_commits(&log_raw);
    let stash_raw = git_output(
        root.clone(),
        &["stash", "list", "--format=%gd%x1f%gs%x1f%cr"],
    )
    .unwrap_or_default();
    let stashes = parse_git_stashes(&stash_raw);
    let branches: Vec<String> = git_output(root.clone(), &["branch", "--format=%(refname:short)"])
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let merge_msg = fs::read_to_string(root.join(".git").join("MERGE_MSG"))
        .or_else(|_| fs::read_to_string(root.join(".git").join("SQUASH_MSG")))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(GitSnapshot {
        branch,
        ahead,
        behind,
        has_upstream,
        merge_changes: parsed.merge_changes,
        staged: parsed.staged,
        unstaged: parsed.unstaged,
        total_changes: parsed.total_changes,
        did_hit_limit: parsed.did_hit_limit,
        status_map: parsed.status_map,
        commits,
        stashes,
        branches,
        merge_msg,
    })
}

fn git_raw_bytes(root: PathBuf, args: &[impl AsRef<std::ffi::OsStr>]) -> Result<Vec<u8>, String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let output = cmd
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "Git {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

fn git_apply_patch(root: PathBuf, patch: &str, args: &[&str]) -> Result<String, String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args(args)
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(patch.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).into_owned())
    }
}

fn git_output(root: PathBuf, args: &[impl AsRef<std::ffi::OsStr>]) -> Result<String, String> {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stderr = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || read_git_output(stderr));
    let output = read_git_output(child.stdout.take().unwrap());
    let status = child.wait().map_err(|e| e.to_string())?;
    let error = errors
        .join()
        .map_err(|_| "Could not read Git output")?
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("Git {status}: {}", error.trim()));
    }
    output.map_err(|e| e.to_string())
}

fn read_git_output(mut reader: impl std::io::Read) -> io::Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    const LIMIT: usize = 256 * 1024;
    reader
        .by_ref()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    let truncated = bytes.len() > LIMIT;
    if truncated {
        bytes.truncate(LIMIT);
        io::copy(&mut reader, &mut io::sink())?;
    }
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if truncated {
        text.push_str("\nOutput limited to 256 KiB");
    }
    Ok(text)
}

fn compute_visible_menu_count(
    avail_for_left: f32,
    menu_widths: &[f32],
    overflow_btn_w: f32,
) -> usize {
    let total: f32 = menu_widths.iter().sum();
    if total <= avail_for_left {
        return menu_widths.len();
    }
    let mut used = 0.0;
    let mut count = 0;
    for &w in menu_widths {
        if used + w + overflow_btn_w <= avail_for_left {
            used += w;
            count += 1;
        } else {
            break;
        }
    }
    count
}

fn activity_bar_width(compact: bool) -> f32 {
    if compact {
        36.0
    } else {
        48.0
    }
}

struct StatusBarRightVisibility {
    show_ln_col: bool,
    show_indentation: bool,
    show_language: bool,
    show_eol: bool,
    show_encoding: bool,
}

fn status_bar_right_visibility(sb_w: f32, left_used_w: f32) -> StatusBarRightVisibility {
    let fixed_right_w = 105.0;
    let avail = (sb_w - left_used_w - fixed_right_w).max(0.0);
    let mut used = 0.0;
    let show_ln_col = if avail >= used + 70.0 {
        used += 70.0;
        true
    } else {
        false
    };
    let show_indentation = if show_ln_col && avail >= used + 72.0 {
        used += 72.0;
        true
    } else {
        false
    };
    let show_language = if show_indentation && avail >= used + 72.0 {
        used += 72.0;
        true
    } else {
        false
    };
    let show_eol = if show_language && avail >= used + 48.0 {
        used += 48.0;
        true
    } else {
        false
    };
    let show_encoding = show_eol && avail >= used + 68.0;
    StatusBarRightVisibility {
        show_ln_col,
        show_indentation,
        show_language,
        show_eol,
        show_encoding,
    }
}

fn sticky_scroll_scope(outline: &[OutlineSymbol], active_line: usize) -> Option<&OutlineSymbol> {
    outline.iter().rev().find(|s| s.line < active_line)
}

impl Workbench {
    fn indent_label(&self) -> String {
        if self.editor_settings.use_tabs {
            format!("Tab Size: {}", self.editor_settings.tab_size)
        } else {
            format!("Spaces: {}", self.editor_settings.tab_size)
        }
    }

    fn effective_language_name(&self, path: &Path) -> String {
        if let Some(ref ov) = self.language_override {
            return ov.clone();
        }
        dardcor_extensions::language(path)
            .map_or("Plain Text", |l| l.name)
            .to_string()
    }

    fn reopen_closed_editor(&mut self) {
        if let Some(p) = self.closed_files_history.pop() {
            if p.exists() {
                let _ = self.open_file(&p);
            }
        }
    }

    fn execute_overlay_parity_command(&mut self, ctx: &egui::Context, cmd: OverlayParityCommand) {
        match cmd {
            OverlayParityCommand::ZoomIn => {
                self.editor_settings.font_size = (self.editor_settings.font_size + 1.0).min(28.0);
                self.persist_settings();
            }
            OverlayParityCommand::ZoomOut => {
                self.editor_settings.font_size = (self.editor_settings.font_size - 1.0).max(9.0);
                self.persist_settings();
            }
            OverlayParityCommand::ZoomReset => {
                self.editor_settings.font_size = 13.0;
                self.persist_settings();
            }
            OverlayParityCommand::ToggleStickyScroll => {
                self.sticky_scroll_enabled = !self.sticky_scroll_enabled;
            }
            OverlayParityCommand::AddNextOccurrence => {
                if let Some(idx) = self.active_doc_index() {
                    let c = self.cursor;
                    self.docs[idx].add_cursor_next_occurrence(c, c);
                }
            }
            OverlayParityCommand::SelectAllOccurrences => {
                if let Some(idx) = self.active_doc_index() {
                    let c = self.cursor;
                    self.docs[idx].select_all_occurrences(c, c);
                }
            }
            OverlayParityCommand::FoldAll => {
                if let Some(idx) = self.active_doc_index() {
                    self.docs[idx].fold_all();
                }
            }
            OverlayParityCommand::UnfoldAll => {
                if let Some(idx) = self.active_doc_index() {
                    self.docs[idx].unfold_all();
                }
            }
            OverlayParityCommand::GitStageAll => {
                let root = self.root.clone();
                self.git_action_job = Some(background(ctx, move || git_output(root, &["add", "-A"])));
            }
            OverlayParityCommand::GitStash => {
                let root = self.root.clone();
                self.git_action_job = Some(background(ctx, move || git_output(root, &["stash", "push"])));
            }
            OverlayParityCommand::GitCreateBranch => {
                self.branch_switcher_open = true;
            }
            OverlayParityCommand::DebugContinue => self.status = "Debug: Continue".into(),
            OverlayParityCommand::DebugStepOver => self.status = "Debug: Step Over".into(),
            OverlayParityCommand::DebugStepInto => self.status = "Debug: Step Into".into(),
            OverlayParityCommand::DebugStepOut => self.status = "Debug: Step Out".into(),
            OverlayParityCommand::ReopenClosedEditor => self.reopen_closed_editor(),
            OverlayParityCommand::OpenView(view) => match view.to_ascii_lowercase().as_str() {
                "explorer" => {
                    self.sidebar = true;
                    self.panel = Panel::Files;
                }
                "search" => {
                    self.sidebar = true;
                    self.panel = Panel::Search;
                }
                "scm" | "git" => {
                    self.sidebar = true;
                    self.panel = Panel::Git;
                }
                "debug" => {
                    self.sidebar = true;
                    self.panel = Panel::Debug;
                }
                "extensions" => {
                    self.sidebar = true;
                    self.panel = Panel::Extensions;
                }
                "chat" => {
                    self.chat_visible = true;
                }
                "terminal" => {
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Terminal;
                }
                "problems" => {
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Problems;
                }
                "output" => {
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Output;
                }
                "ports" => {
                    self.show_bottom = true;
                    self.bottom_tab = BottomTab::Ports;
                }
                _ => {}
            },
        }
    }

    fn eval_debug_console_expr(&mut self, raw_cmd: &str) -> String {
        let cmd = raw_cmd.trim();
        match cmd.to_ascii_lowercase().as_str() {
            "help" => {
                "Commands: status, vars, stack, breakpoints, router, clear, or any arithmetic/boolean expression".to_string()
            }
            "status" => format!(
                "branch={} | staged={} | unstaged={} | open_docs={} | diagnostics={}",
                self.git_branch,
                self.git_staged.len(),
                self.git_unstaged.len(),
                self.docs.len(),
                self.diagnostics.len()
            ),
            "vars" => {
                let doc_info = self
                    .active_doc_index()
                    .map(|idx| {
                        let d = &self.docs[idx];
                        let (ln, col) = cursor_line_col(&d.text, self.cursor);
                        format!("active={} Ln {}:{}", d.path.display(), ln, col)
                    })
                    .unwrap_or_else(|| "active=none".to_string());
                let syms: Vec<String> = self
                    .outline
                    .iter()
                    .take(10)
                    .map(|s| format!("{} {}@L{}", s.kind, s.name, s.line))
                    .collect();
                format!("docs={} | {doc_info} | symbols=[{}]", self.docs.len(), syms.join(", "))
            }
            "stack" => {
                if let Some(idx) = self.active_doc_index() {
                    let (ln, col) = cursor_line_col(&self.docs[idx].text, self.cursor);
                    let scope = sticky_scroll_scope(&self.outline, ln)
                        .map(|s| format!("{} {} (Ln {})", s.kind, s.name, s.line))
                        .unwrap_or_else(|| "<module>".to_string());
                    format!("frame=0 | file={} | pos={}:{} | scope={scope}", self.docs[idx].path.display(), ln, col)
                } else {
                    "frame=0 | scope=<none>".to_string()
                }
            }
            "breakpoints" => {
                if self.breakpoints.is_empty() {
                    "No active breakpoints.".to_string()
                } else {
                    self.breakpoints
                        .iter()
                        .map(|b| format!("{}:{}", b.file.display(), b.line))
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            }
            "agents" => {
                let label = self.chat.selected_agent_label();
                format!(
                    "agent={} | detected={}",
                    label,
                    self.chat.detected_agents.len()
                )
            }
            "clear" => {
                self.debug_console_log.clear();
                String::new()
            }
            _ => {
                if let Some(val) = eval_math_or_bool(cmd) {
                    return val;
                }
                if let Some(sym) = self.outline.iter().find(|s| s.name == cmd) {
                    return format!("{} {} (line {})", sym.kind, sym.name, sym.line);
                }
                format!("Evaluated '{cmd}': not defined in active scope. Type 'help' for commands.")
            }
        }
    }
}

fn normalize_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn slice_lines(text: &str, line: Option<u64>, limit: Option<u64>) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let start = line
        .map(|l| l.saturating_sub(1) as usize)
        .unwrap_or(0)
        .min(lines.len());
    let count = limit.map(|l| l as usize).unwrap_or(usize::MAX);
    lines[start..]
        .iter()
        .take(count)
        .copied()
        .collect::<Vec<_>>()
        .join("\n")
}

fn refresh_acp_terminal_exit(proc: &mut AcpTerminalProc) {
    if proc.exited.is_some() {
        return;
    }
    if let Ok(Some(status)) = proc.child.try_wait() {
        proc.exited = Some((status.exit_code() as u64, status.success()));
    }
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn word_at_char_offset(text: &str, char_offset: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let mut pos = char_offset.min(chars.len().saturating_sub(1));
    if !is_ident_char(chars[pos]) {
        if pos > 0 && is_ident_char(chars[pos - 1]) {
            pos -= 1;
        } else {
            return None;
        }
    }
    let mut start = pos;
    while start > 0 && is_ident_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = pos + 1;
    while end < chars.len() && is_ident_char(chars[end]) {
        end += 1;
    }
    let word: String = chars[start..end].iter().collect();
    if word.is_empty() {
        None
    } else {
        Some(word)
    }
}

fn rename_whole_word(text: &str, old_ident: &str, new_ident: &str) -> (String, usize) {
    if old_ident.is_empty() || old_ident == new_ident {
        return (text.to_string(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut count = 0usize;
    let mut cursor = 0usize;
    while let Some(rel) = text[cursor..].find(old_ident) {
        let start = cursor + rel;
        let end = start + old_ident.len();
        let prev_ok = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_ident_char(c));
        let next_ok = text[end..]
            .chars()
            .next()
            .is_none_or(|c| !is_ident_char(c));
        if prev_ok && next_ok {
            out.push_str(&text[cursor..start]);
            out.push_str(new_ident);
            count += 1;
            cursor = end;
        } else {
            out.push_str(&text[cursor..start + 1]);
            cursor = start + 1;
        }
    }
    out.push_str(&text[cursor..]);
    (out, count)
}

fn find_outline_symbol_line(outline: &[OutlineSymbol], word: &str) -> Option<usize> {
    if word.is_empty() {
        return None;
    }
    outline
        .iter()
        .find(|s| s.name == word)
        .or_else(|| outline.iter().find(|s| s.name.eq_ignore_ascii_case(word)))
        .map(|s| s.line)
}

fn hover_info_for_word(
    outline: &[OutlineSymbol],
    diagnostics: &[WorkspaceDiagnostic],
    doc_path: &Path,
    word: &str,
    line: usize,
) -> Option<String> {
    if let Some(d) = diagnostics
        .iter()
        .find(|d| d.file == doc_path && d.line == line)
    {
        return Some(format!("{} (Line {})", d.message, d.line));
    }
    outline
        .iter()
        .find(|s| s.name == word)
        .map(|s| format!("{} {} (Line {})", s.kind, s.name, s.line))
}

#[derive(Clone, Copy)]
enum EvalVal {
    Num(f64),
    Bool(bool),
}

impl EvalVal {
    fn as_num(self) -> Option<f64> {
        match self {
            Self::Num(n) => Some(n),
            Self::Bool(b) => Some(if b { 1.0 } else { 0.0 }),
        }
    }
    fn as_bool(self) -> bool {
        match self {
            Self::Bool(b) => b,
            Self::Num(n) => n != 0.0,
        }
    }
}

struct ExprParser<'a> {
    s: &'a [u8],
    i: usize,
}

impl<'a> ExprParser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn starts_with(&mut self, pat: &[u8]) -> bool {
        self.skip_ws();
        self.s[self.i..].starts_with(pat)
    }
    fn parse_or(&mut self) -> Option<EvalVal> {
        let mut lhs = self.parse_and()?;
        while self.starts_with(b"||") {
            self.i += 2;
            let rhs = self.parse_and()?;
            lhs = EvalVal::Bool(lhs.as_bool() || rhs.as_bool());
        }
        Some(lhs)
    }
    fn parse_and(&mut self) -> Option<EvalVal> {
        let mut lhs = self.parse_cmp()?;
        while self.starts_with(b"&&") {
            self.i += 2;
            let rhs = self.parse_cmp()?;
            lhs = EvalVal::Bool(lhs.as_bool() && rhs.as_bool());
        }
        Some(lhs)
    }
    fn parse_cmp(&mut self) -> Option<EvalVal> {
        let lhs = self.parse_add()?;
        self.skip_ws();
        let op = if self.s[self.i..].starts_with(b"==") {
            self.i += 2;
            "=="
        } else if self.s[self.i..].starts_with(b"!=") {
            self.i += 2;
            "!="
        } else if self.s[self.i..].starts_with(b">=") {
            self.i += 2;
            ">="
        } else if self.s[self.i..].starts_with(b"<=") {
            self.i += 2;
            "<="
        } else if self.s[self.i..].starts_with(b">") {
            self.i += 1;
            ">"
        } else if self.s[self.i..].starts_with(b"<") {
            self.i += 1;
            "<"
        } else {
            return Some(lhs);
        };
        let rhs = self.parse_add()?;
        let res = match op {
            "==" => (lhs.as_num()? - rhs.as_num()?).abs() < f64::EPSILON,
            "!=" => (lhs.as_num()? - rhs.as_num()?).abs() >= f64::EPSILON,
            ">=" => lhs.as_num()? >= rhs.as_num()?,
            "<=" => lhs.as_num()? <= rhs.as_num()?,
            ">" => lhs.as_num()? > rhs.as_num()?,
            _ => lhs.as_num()? < rhs.as_num()?,
        };
        Some(EvalVal::Bool(res))
    }
    fn parse_add(&mut self) -> Option<EvalVal> {
        let mut lhs = self.parse_mul()?;
        loop {
            self.skip_ws();
            if self.i < self.s.len() && (self.s[self.i] == b'+' || self.s[self.i] == b'-') {
                let op = self.s[self.i];
                self.i += 1;
                let rhs = self.parse_mul()?;
                let l = lhs.as_num()?;
                let r = rhs.as_num()?;
                lhs = EvalVal::Num(if op == b'+' { l + r } else { l - r });
            } else {
                break;
            }
        }
        Some(lhs)
    }
    fn parse_mul(&mut self) -> Option<EvalVal> {
        let mut lhs = self.parse_unary()?;
        loop {
            self.skip_ws();
            if self.i < self.s.len()
                && (self.s[self.i] == b'*' || self.s[self.i] == b'/' || self.s[self.i] == b'%')
            {
                let op = self.s[self.i];
                self.i += 1;
                let rhs = self.parse_unary()?;
                let l = lhs.as_num()?;
                let r = rhs.as_num()?;
                if (op == b'/' || op == b'%') && r == 0.0 {
                    return None;
                }
                lhs = EvalVal::Num(match op {
                    b'*' => l * r,
                    b'/' => l / r,
                    _ => l % r,
                });
            } else {
                break;
            }
        }
        Some(lhs)
    }
    fn parse_unary(&mut self) -> Option<EvalVal> {
        self.skip_ws();
        if self.i < self.s.len() && self.s[self.i] == b'-' {
            self.i += 1;
            return Some(EvalVal::Num(-self.parse_unary()?.as_num()?));
        }
        if self.i < self.s.len() && self.s[self.i] == b'!' {
            self.i += 1;
            return Some(EvalVal::Bool(!self.parse_unary()?.as_bool()));
        }
        self.parse_primary()
    }
    fn parse_primary(&mut self) -> Option<EvalVal> {
        self.skip_ws();
        if self.i >= self.s.len() {
            return None;
        }
        if self.s[self.i] == b'(' {
            self.i += 1;
            let val = self.parse_or()?;
            self.skip_ws();
            if self.i < self.s.len() && self.s[self.i] == b')' {
                self.i += 1;
                return Some(val);
            }
            return None;
        }
        if self.s[self.i..].starts_with(b"true")
            && self
                .s
                .get(self.i + 4)
                .is_none_or(|b| !b.is_ascii_alphanumeric())
        {
            self.i += 4;
            return Some(EvalVal::Bool(true));
        }
        if self.s[self.i..].starts_with(b"false")
            && self
                .s
                .get(self.i + 5)
                .is_none_or(|b| !b.is_ascii_alphanumeric())
        {
            self.i += 5;
            return Some(EvalVal::Bool(false));
        }
        if self.s[self.i..].starts_with(b"0x") || self.s[self.i..].starts_with(b"0X") {
            let start = self.i + 2;
            self.i = start;
            while self.i < self.s.len() && self.s[self.i].is_ascii_hexdigit() {
                self.i += 1;
            }
            let hex = std::str::from_utf8(&self.s[start..self.i]).ok()?;
            let v = i64::from_str_radix(hex, 16).ok()?;
            return Some(EvalVal::Num(v as f64));
        }
        let start = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.')
        {
            self.i += 1;
        }
        if self.i > start {
            let num_str = std::str::from_utf8(&self.s[start..self.i]).ok()?;
            let n = num_str.parse::<f64>().ok()?;
            return Some(EvalVal::Num(n));
        }
        None
    }
}

fn eval_math_or_bool(expr: &str) -> Option<String> {
    let mut p = ExprParser {
        s: expr.trim().as_bytes(),
        i: 0,
    };
    let val = p.parse_or()?;
    p.skip_ws();
    if p.i != p.s.len() {
        return None;
    }
    match val {
        EvalVal::Bool(b) => Some(b.to_string()),
        EvalVal::Num(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                Some(format!("{}", n as i64))
            } else {
                Some(format!("{n}"))
            }
        }
    }
}

fn default_keybindings() -> Vec<KeybindingEntry> {
    let pairs = [
        ("Show All Commands", "Ctrl+Shift+P"),
        ("Quick Open File", "Ctrl+P"),
        ("Go to Symbol in Editor", "Ctrl+Shift+O"),
        ("Go to Line", "Ctrl+G"),
        ("Go to Definition (LSP)", "F12"),
        ("Rename Symbol", "F2"),
        ("Toggle AI Chat", "Ctrl+Alt+I"),
        ("Open Dardcor Router (Model)", "Ctrl+Shift+R"),
        ("Split Editor Right", "Ctrl+\\"),
        ("Find in File", "Ctrl+F"),
        ("Find and Replace", "Ctrl+H"),
        ("Search Across Workspace", "Ctrl+Shift+F"),
        ("Toggle Line Comment", "Ctrl+/"),
        ("Move Line Up", "Alt+Up"),
        ("Move Line Down", "Alt+Down"),
        ("Duplicate Line Down", "Shift+Alt+Down"),
        ("Delete Line", "Ctrl+Shift+K"),
        ("Indent Line", "Tab"),
        ("Outdent Line", "Shift+Tab"),
        ("Save", "Ctrl+S"),
        ("Save All", "Ctrl+Shift+S"),
        ("Undo", "Ctrl+Z"),
        ("Redo", "Ctrl+Y"),
        ("Toggle Primary Side Bar", "Ctrl+B"),
        ("Toggle Integrated Terminal", "Ctrl+`"),
        ("Focus Explorer", "Ctrl+Shift+E"),
        ("Focus Source Control", "Ctrl+Shift+G"),
        ("Focus Run & Debug", "Ctrl+Shift+D"),
        ("Focus Extensions", "Ctrl+Shift+X"),
        ("Open Settings", "Ctrl+,"),
        ("Close Active Editor Tab", "Ctrl+W"),
        ("Next Diff Change", "F7"),
        ("Previous Diff Change", "Shift+F7"),
    ];
    pairs
        .into_iter()
        .map(|(command, keys)| KeybindingEntry {
            command: command.to_string(),
            keys: keys.to_string(),
            default_keys: keys.to_string(),
        })
        .collect()
}

fn keybindings_json_path() -> Option<PathBuf> {
    user_settings_path().and_then(|p| p.parent().map(|d| d.join("keybindings.json")))
}

fn load_keybindings_from_str(raw: &str, defaults: &[KeybindingEntry]) -> Vec<KeybindingEntry> {
    let mut out = defaults.to_vec();
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return out;
    };
    let Some(arr) = val.as_array() else {
        return out;
    };
    for item in arr {
        let Some(cmd) = item.get("command").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(key) = item.get("key").and_then(|v| v.as_str()) else {
            continue;
        };
        if let Some(entry) = out.iter_mut().find(|e| e.command == cmd) {
            entry.keys = key.to_string();
        }
    }
    out
}

fn save_keybindings_to_str(entries: &[KeybindingEntry]) -> String {
    let arr: Vec<serde_json::Value> = entries
        .iter()
        .map(|e| {
            serde_json::json!({
                "command": e.command,
                "key": e.keys,
            })
        })
        .collect();
    serde_json::to_string_pretty(&arr).unwrap_or_else(|_| "[]".to_string())
}

fn load_user_keybindings() -> Vec<KeybindingEntry> {
    let defaults = default_keybindings();
    if cfg!(test) {
        return defaults;
    }
    if let Some(path) = keybindings_json_path() {
        if let Ok(raw) = fs::read_to_string(path) {
            return load_keybindings_from_str(&raw, &defaults);
        }
    }
    defaults
}

fn persist_user_keybindings(entries: &[KeybindingEntry]) {
    if cfg!(test) {
        return;
    }
    if let Some(path) = keybindings_json_path() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, save_keybindings_to_str(entries));
    }
}

fn find_duplicate_keybinding(entries: &[KeybindingEntry], keys: &str) -> usize {
    let target = keys.trim();
    if target.is_empty() {
        return 0;
    }
    entries
        .iter()
        .filter(|e| e.keys.trim().eq_ignore_ascii_case(target))
        .count()
}

fn compute_gutter_diff(head_text: &str, current_text: &str) -> HashMap<usize, GutterDiffKind> {
    let mut out = HashMap::new();
    let ops = dardcor_buffer::FastDiff::line_diff(head_text, current_text);
    let mut cur_line = 1usize;
    let mut i = 0usize;
    while i < ops.len() {
        match &ops[i] {
            dardcor_buffer::DiffOperation::Equal(_) => {
                cur_line += 1;
                i += 1;
            }
            dardcor_buffer::DiffOperation::Delete(_) => {
                let mut del_count = 0usize;
                while i < ops.len() && matches!(ops[i], dardcor_buffer::DiffOperation::Delete(_)) {
                    del_count += 1;
                    i += 1;
                }
                let mut ins_count = 0usize;
                while i < ops.len() && matches!(ops[i], dardcor_buffer::DiffOperation::Insert(_)) {
                    let kind = if ins_count < del_count {
                        GutterDiffKind::Modified
                    } else {
                        GutterDiffKind::Added
                    };
                    out.insert(cur_line, kind);
                    cur_line += 1;
                    ins_count += 1;
                    i += 1;
                }
                if ins_count == 0 {
                    out.insert(cur_line.max(1), GutterDiffKind::Deleted);
                }
            }
            dardcor_buffer::DiffOperation::Insert(_) => {
                out.insert(cur_line, GutterDiffKind::Added);
                cur_line += 1;
                i += 1;
            }
        }
    }
    out
}

fn find_conflict_blocks(text: &str) -> Vec<ConflictBlock> {
    let mut blocks = Vec::new();
    let mut start: Option<usize> = None;
    let mut mid: Option<usize> = None;
    for (idx, line) in text.lines().enumerate() {
        if line.starts_with("<<<<<<<") {
            start = Some(idx);
            mid = None;
        } else if line.starts_with("=======") && start.is_some() {
            mid = Some(idx);
        } else if line.starts_with(">>>>>>>") {
            if let (Some(s), Some(m)) = (start, mid) {
                blocks.push(ConflictBlock {
                    start_line: s,
                    mid_line: m,
                    end_line: idx,
                });
            }
            start = None;
            mid = None;
        }
    }
    blocks
}

fn resolve_conflict_block(
    text: &str,
    block_idx: usize,
    resolution: ConflictResolution,
) -> Option<String> {
    let blocks = find_conflict_blocks(text);
    let b = *blocks.get(block_idx)?;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = String::with_capacity(text.len());
    for line in &lines[..b.start_line] {
        out.push_str(line);
    }
    match resolution {
        ConflictResolution::Current => {
            for line in &lines[b.start_line + 1..b.mid_line] {
                out.push_str(line);
            }
        }
        ConflictResolution::Incoming => {
            for line in &lines[b.mid_line + 1..b.end_line] {
                out.push_str(line);
            }
        }
        ConflictResolution::Both => {
            for line in &lines[b.start_line + 1..b.mid_line] {
                out.push_str(line);
            }
            for line in &lines[b.mid_line + 1..b.end_line] {
                out.push_str(line);
            }
        }
    }
    if b.end_line + 1 < lines.len() {
        for line in &lines[b.end_line + 1..] {
            out.push_str(line);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_command_maps_known_agents_and_falls_back_to_id_login() {
        assert_eq!(login_command_for("opencode"), "opencode auth login");
        assert_eq!(login_command_for("antigravity"), "agy login");
        assert_eq!(login_command_for("codex"), "codex login");
        assert_eq!(login_command_for("claude-code"), "claude auth login");
        assert_eq!(login_command_for("gemini-cli"), "gemini auth login");
        assert_eq!(
            login_command_for("my-custom-agent"),
            "my-custom-agent login"
        );
        assert_eq!(
            login_command_for("bad id; rm -rf /"),
            "'bad id; rm -rf /' login"
        );
        assert_eq!(login_command_for("it's"), "'it'\\''s' login");

        // Every registry template must have a dedicated mapping.
        for def in crate::acp_agents::builtin_templates() {
            assert!(
                known_login_command(&def.id).is_some(),
                "missing login mapping for registry agent {}",
                def.id
            );
        }
    }

    #[test]
    fn poll_agent_probe_reports_result_and_disconnect() {
        let (tx, rx) = mpsc::channel();
        let mut job = Some(("agent-a".to_string(), rx));
        tx.send(("agent-a".to_string(), "OK probe".to_string())).unwrap();
        assert_eq!(
            poll_agent_probe(&mut job),
            Some(("agent-a".to_string(), "OK probe".to_string()))
        );
        assert!(job.is_none());

        let (_tx, rx) = mpsc::channel::<(String, String)>();
        let mut job = Some(("agent-b".to_string(), rx));
        drop(_tx);
        let result = poll_agent_probe(&mut job);
        assert_eq!(result.map(|(id, text)| (id, text.starts_with("Gagal")),), Some(("agent-b".to_string(), true)));
        assert!(job.is_none());
    }

    #[test]
    fn editor_keeps_separate_tabs_and_saves_extension_edits() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("one.rs");
        let second = root.path().join("two.rs");
        fs::write(
            &file,
            "before\n<<<<<<< A\nleft\n=======\nright\n>>>>>>> B\n",
        )
        .unwrap();
        fs::write(&second, "other").unwrap();
        let mut app = Workbench::open(&file).unwrap();
        app.extension_command("merge-conflict.accept.all-incoming", None);
        assert!(app.docs[0].dirty);
        app.open_file(&second).unwrap();
        app.open_file(&file).unwrap();
        assert_eq!(app.docs.len(), 2);
        let ctx = egui::Context::default();
        app.init_context(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.editor(ui));
        });
        app.save();
        assert!(!app.docs[0].dirty);
        assert_eq!(fs::read_to_string(file).unwrap(), "before\nright\n");
        assert_eq!(fs::read_to_string(second).unwrap(), "other");
    }

    #[test]
    fn full_workbench_renders_all_views_and_router_sections_in_dark_and_light() {
        let root = tempfile::tempdir().unwrap();
        let bad_json = root.path().join("broken.json");
        let rust_file = root.path().join("main.rs");
        fs::write(&bad_json, "{ invalid json").unwrap();
        fs::write(&rust_file, "fn main() {\n    println!(\"hello\");\n}\n").unwrap();

        let mut app = Workbench::open(&rust_file).unwrap();
        app.open_file(&bad_json).unwrap();
        app.scan_open_doc_diagnostics();
        assert!(!app.diagnostics.is_empty());

        app.activate_doc(0);
        let before = app.docs[0].text.clone();
        app.docs[0].text.push_str("fn extra() {}\n");
        app.docs[0].record_snapshot(before);
        app.undo_active_doc();
        assert!(!app.docs[0].text.contains("extra"));
        app.redo_active_doc();
        assert!(app.docs[0].text.contains("extra"));

        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        app.logos = LogoTextures::load(&ctx);
        app.theme_applied = true;
        assert!(app.logos.as_ref().unwrap().provider_icon("antigravity").is_some());
        assert!(app.logos.as_ref().unwrap().provider_icon("chatgpt-web").is_some());
        assert!(app.logos.as_ref().unwrap().provider_icon("deepseek-web").is_some());
        assert!(app.logos.as_ref().unwrap().provider_icon("gemini-web").is_some());
        assert!(app.logos.as_ref().unwrap().provider_icon("codex").is_some());

        for dark_pass in [true, false] {
            if !dark_pass {
                app.toggle_theme_mode(&ctx);
            }
            for tab_mode in [0usize, 1, 2] {
                match tab_mode {
                    0 => app.activate_doc(0),
                    1 => app.open_settings_tab(),
                    _ => app.open_agents_tab(),
                }
                let _ = ctx.run(Default::default(), |ctx| {
                    app.render_title_bar(ctx);
                    app.render_status_bar(ctx);
                    app.render_activity_bar(ctx);
                    egui::CentralPanel::default().show(ctx, |ui| app.editor(ui));
                });
            }
        }

        app.open_agents_tab();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.editor(ui));
        });

        app.git_staged.push(GitFileChange {
            code: "M".into(),
            rel_path: "crates/dardcor-editor/src/scm.rs".into(),
            abs_path: rust_file.clone(),
            staged: true,
            rename_from: None,
            is_conflict: false,
        });
        app.git_unstaged.push(GitFileChange {
            code: "D".into(),
            rel_path: ".dardcor-router/Dockerfile".into(),
            abs_path: root.path().join(".dardcor-router/Dockerfile"),
            staged: false,
            rename_from: None,
            is_conflict: false,
        });
        app.git_commits.push(GitCommitItem {
            hash: "af7bbc3".into(),
            parents: vec!["000111".into()],
            subject: "feat(release): Dardcor Code v1.0.0".into(),
            author: "Dardcor".into(),
            when: "2 days ago".into(),
            refs: "HEAD -> v1.0.1".into(),
        });
        for tree_mode in [false, true] {
            app.scm.tree_view = tree_mode;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::SidePanel::left("scm_test_panel")
                    .exact_width(280.0)
                    .show(ctx, |ui| app.git_panel(ui));
            });
        }

        app.breakpoints.push(BreakpointEntry {
            file: rust_file.clone(),
            line: 2,
        });
        app.diff_tab = Some((
            "main.rs".into(),
            "@@ -1,2 +1,2 @@\n-fn old() {}\n+fn main() {}\n".into(),
        ));
        app.active_tab = Some(CenterTab::Diff(
            "main.rs".into(),
            "@@ -1,2 +1,2 @@\n-fn old() {}\n+fn main() {}\n".into(),
        ));
        for sbs in [false, true] {
            app.diff_side_by_side = sbs;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::SidePanel::left("search_test_panel")
                    .exact_width(260.0)
                    .show(ctx, |ui| app.search_panel(ui));
                egui::SidePanel::right("ext_test_panel")
                    .exact_width(260.0)
                    .show(ctx, |ui| app.extensions_panel(ui));
                egui::CentralPanel::default().show(ctx, |ui| app.editor(ui));
            });
        }
        app.show_bottom = true;
        for bt in [BottomTab::Problems, BottomTab::Output, BottomTab::DebugConsole] {
            app.bottom_tab = bt;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::SidePanel::left("dbg_test_panel")
                    .exact_width(260.0)
                    .show(ctx, |ui| app.debug_panel(ui));
                app.render_bottom_panel(ctx);
            });
        }
        app.open_editor_terminal(root.path(), &ctx);
        assert!(matches!(app.active_tab, Some(CenterTab::EditorTerminal(0))));
        let _ = ctx.run(Default::default(), |ctx| {
            app.render_title_bar(ctx);
            app.render_activity_bar(ctx);
            app.render_status_bar(ctx);
            egui::CentralPanel::default().show(ctx, |ui| app.editor(ui));
        });
        app.close_active_tab();
        assert!(app.editor_terminals.is_empty());
    }

    #[test]
    fn tab_bar_and_split_direction_settings_roundtrip() {
        let root = tempfile::tempdir().unwrap();
        let mut app = Workbench::open_with_state(root.path()).unwrap();
        app.tab_bar_mode = TabBarMode::Single;
        assert_eq!(app.tab_bar_mode, TabBarMode::Single);
        app.editor_actions_pos = EditorActionsPos::Title;
        assert_eq!(app.editor_actions_pos, EditorActionsPos::Title);
        app.split_direction = SplitDirection::Down;
        assert_eq!(app.split_direction, SplitDirection::Down);

        let demo_path = root.path().join("reopen_me.rs");
        std::fs::write(&demo_path, "fn alpha() {}\n").unwrap();
        app.open_file(&demo_path).unwrap();
        assert_eq!(app.docs.len(), 1);
        app.close_doc(0);
        assert!(app.docs.is_empty());
        app.reopen_closed_editor();
        assert_eq!(app.docs.len(), 1);
        assert_eq!(app.docs[0].path, demo_path);
    }

    #[test]
    fn sticky_scroll_inline_chat_and_status_pickers_work() {
        let root = tempfile::tempdir().unwrap();
        let mut app = Workbench::open_with_state(root.path()).unwrap();
        let sym_a = OutlineSymbol {
            name: "alpha".into(),
            kind: "fn",
            line: 10,
            color: Color32::WHITE,
        };
        let sym_b = OutlineSymbol {
            name: "beta".into(),
            kind: "fn",
            line: 30,
            color: Color32::WHITE,
        };
        let outline = vec![sym_a, sym_b];
        assert!(sticky_scroll_scope(&outline, 5).is_none());
        assert_eq!(sticky_scroll_scope(&outline, 10).map(|s| s.name.as_str()), None);
        assert_eq!(sticky_scroll_scope(&outline, 15).map(|s| s.name.as_str()), Some("alpha"));
        assert_eq!(sticky_scroll_scope(&outline, 35).map(|s| s.name.as_str()), Some("beta"));

        assert!(!app.inline_chat_open);
        app.inline_chat_open = true;
        app.inline_chat_input = "Explain this block".into();
        assert!(app.inline_chat_open);

        assert!(!app.editor_settings.use_tabs);
        app.editor_settings.use_tabs = true;
        app.editor_settings.tab_size = 8;
        assert_eq!(app.indent_label(), "Tab Size: 8");
        app.editor_settings.use_tabs = false;
        assert_eq!(app.indent_label(), "Spaces: 8");

        assert_eq!(app.active_encoding, "UTF-8");
        app.active_encoding = "UTF-8 with BOM".into();
        assert_eq!(app.active_encoding, "UTF-8 with BOM");

        let demo_path = root.path().join("sample.txt");
        std::fs::write(&demo_path, "hello").unwrap();
        app.open_file(&demo_path).unwrap();
        assert_eq!(app.effective_language_name(&demo_path), "Plain Text");
        app.language_override = Some("Rust".into());
        assert_eq!(app.effective_language_name(&demo_path), "Rust");
    }

    #[test]
    fn title_bar_menu_overflow_and_responsive_status_bar_work() {
        let widths = [42.0, 42.0, 74.0, 42.0, 30.0, 36.0, 68.0, 42.0];
        assert_eq!(compute_visible_menu_count(420.0, &widths, 28.0), 8);
        assert_eq!(compute_visible_menu_count(360.0, &widths, 28.0), 6);
        assert_eq!(compute_visible_menu_count(240.0, &widths, 28.0), 4);
        assert_eq!(compute_visible_menu_count(100.0, &widths, 28.0), 1);

        let full = status_bar_right_visibility(900.0, 240.0);
        assert!(full.show_ln_col);
        assert!(full.show_indentation);
        assert!(full.show_language);
        assert!(full.show_eol);
        assert!(full.show_encoding);

        let no_enc = status_bar_right_visibility(660.0, 240.0);
        assert!(!no_enc.show_encoding);
        assert!(no_enc.show_eol);

        let no_eol = status_bar_right_visibility(580.0, 240.0);
        assert!(!no_eol.show_encoding);
        assert!(!no_eol.show_eol);
        assert!(no_eol.show_language);

        let no_lang = status_bar_right_visibility(500.0, 240.0);
        assert!(!no_lang.show_language);
        assert!(no_lang.show_indentation);

        let only_ln = status_bar_right_visibility(430.0, 240.0);
        assert!(!only_ln.show_indentation);
        assert!(only_ln.show_ln_col);

        let tight = status_bar_right_visibility(320.0, 240.0);
        assert!(!tight.show_ln_col);
    }

    #[test]
    fn activity_bar_compact_hide_views_and_breakpoints_toggle_work() {
        let root = tempfile::tempdir().unwrap();
        let mut app = Workbench::open_with_state(root.path()).unwrap();
        assert!(!app.activity_bar_compact);
        assert_eq!(activity_bar_width(app.activity_bar_compact), 48.0);
        app.activity_bar_compact = true;
        assert_eq!(activity_bar_width(app.activity_bar_compact), 36.0);

        assert!(app.hidden_activity_panels.is_empty());
        app.hidden_activity_panels.insert(Panel::Extensions);
        assert!(app.hidden_activity_panels.contains(&Panel::Extensions));

        assert!(app.breakpoints_enabled);
        app.breakpoints_enabled = false;
        assert!(!app.breakpoints_enabled);
    }

    #[test]
    fn rename_symbol_and_word_extraction_and_goto_def_work() {
        let text = "fn count_items() {\n    let count = 1;\n    let count_items_2 = count_items();\n}\n";
        assert_eq!(word_at_char_offset(text, 4).as_deref(), Some("count_items"));
        let (renamed, hits) = rename_whole_word(text, "count_items", "total_items");
        assert_eq!(hits, 2);
        assert!(renamed.contains("fn total_items()"));
        assert!(renamed.contains("count_items_2 = total_items()"));

        let outline = vec![OutlineSymbol {
            name: "count_items".into(),
            kind: "fn",
            line: 1,
            color: Color32::WHITE,
        }];
        assert_eq!(find_outline_symbol_line(&outline, "count_items"), Some(1));
        assert_eq!(find_outline_symbol_line(&outline, "missing"), None);
        let hover = hover_info_for_word(&outline, &[], Path::new("lib.rs"), "count_items", 3);
        assert_eq!(hover.as_deref(), Some("fn count_items (Line 1)"));
    }

    #[test]
    fn ports_tab_debug_console_and_keybindings_roundtrip_work() {
        let root = tempfile::tempdir().unwrap();
        let mut app = Workbench::open_with_state(root.path()).unwrap();

        app.bottom_tab = BottomTab::Ports;
        assert!(app.bottom_tab == BottomTab::Ports);
        app.forwarded_ports.push(PortForwardEntry {
            port: 3000,
            label: "Web".into(),
            protocol: "http".into(),
            active: true,
        });
        assert_eq!(app.forwarded_ports.len(), 1);

        assert_eq!(app.eval_debug_console_expr("2 + 3 * 4"), "14");
        assert_eq!(app.eval_debug_console_expr("10 > 3 && true"), "true");
        assert!(app.eval_debug_console_expr("vars").contains("docs="));
        assert!(app.eval_debug_console_expr("stack").contains("scope="));

        let defaults = default_keybindings();
        assert!(!defaults.is_empty());
        let mut custom = defaults.clone();
        custom[0].keys = "Ctrl+Shift+X".into();
        let json = save_keybindings_to_str(&custom);
        let loaded = load_keybindings_from_str(&json, &defaults);
        assert_eq!(loaded[0].keys, "Ctrl+Shift+X");
        assert!(find_duplicate_keybinding(&loaded, "Ctrl+Shift+X") >= 2);
    }

    #[test]
    fn git_gutter_diff_conflict_codelens_and_editor_settings_work() {
        let head = "line1\nline2\nline3\nline4\n";
        let curr = "line1\nline2_mod\nline3\nadded\nline4\n";
        let diff_map = compute_gutter_diff(head, curr);
        assert_eq!(diff_map.get(&2), Some(&GutterDiffKind::Modified));
        assert_eq!(diff_map.get(&4), Some(&GutterDiffKind::Added));

        let conflict_doc = "before\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> branch\nafter\n";
        let blocks = find_conflict_blocks(conflict_doc);
        assert_eq!(blocks.len(), 1);
        assert_eq!(
            resolve_conflict_block(conflict_doc, 0, ConflictResolution::Current).as_deref(),
            Some("before\nours\nafter\n")
        );
        assert_eq!(
            resolve_conflict_block(conflict_doc, 0, ConflictResolution::Incoming).as_deref(),
            Some("before\ntheirs\nafter\n")
        );
        assert_eq!(
            resolve_conflict_block(conflict_doc, 0, ConflictResolution::Both).as_deref(),
            Some("before\nours\ntheirs\nafter\n")
        );

        let root = tempfile::tempdir().unwrap();
        let mut app = Workbench::open_with_state(root.path()).unwrap();
        app.find_preserve_case = true;
        assert!(app.find_options().preserve_case);
        assert!(app.editor_settings.show_indent_guides);
        assert!(!app.editor_settings.render_whitespace);
        app.editor_settings.render_whitespace = true;
        assert!(app.editor_settings.render_whitespace);
    }
}
