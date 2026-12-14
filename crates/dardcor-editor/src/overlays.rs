/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{icons::paint_file_icon, theme::ThemePalette};
use dardcor_extensions::{FileIconTheme, Theme};
use eframe::egui::{
    self, text::LayoutJob, Align2, Color32, FontId, Key, Pos2, Rounding, ScrollArea, Stroke,
    TextFormat, Vec2,
};
use ignore::WalkBuilder;
use std::path::{Path, PathBuf};

#[allow(dead_code)]
pub type ThemeInfo = Theme;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OverlayMode {
    None,
    CommandPalette,
    QuickOpen,
    GoToLine,
    GoToSymbol,
    ThemePicker,
    IconThemePicker,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaletteAction {
    ToggleSidebar,
    ToggleChat,
    ToggleTerminal,
    OpenRouterDashboard,
    OpenFile,
    NewFile,
    SaveFile,
    CloseTab,
    FindInFile,
    SearchInFiles,
    FocusExplorer,
    FocusSourceControl,
    FocusExtensions,
    OpenSettings,
    OpenThemePicker,
    UndoEdit,
    RedoEdit,
    RunCargoCheck,
    RunCargoTest,
    FormatJson,
    CompareConflict,
    AcceptConflictCurrent,
    AcceptConflictIncoming,
    AcceptConflictBoth,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum ExtendedCommand {
    SplitEditorRight,
    ToggleComment,
    FormatDocument,
    DuplicateLine,
    MoveLineUp,
    MoveLineDown,
    DeleteLine,
    ToggleWordWrap,
    ToggleMinimap,
    ToggleLineEnding,
    GoToSymbol,
    SwitchGitBranch,
    NewTerminalProfile,
    CheckDiagnostics,
    FocusAiChat,
    OpenKeyboardShortcuts,
    ReloadFromDisk,
    NewTerminalInEditorArea,
    ToggleBlockComment,
    SelectAllTarget,
    ExpandSelection,
    ToggleBreakpoint,
    NextProblem,
    PreviousProblem,
    NewWindow,
}

#[derive(Clone, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub(crate) enum OverlayParityCommand {
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleStickyScroll,
    AddNextOccurrence,
    SelectAllOccurrences,
    FoldAll,
    UnfoldAll,
    GitStageAll,
    GitStash,
    GitCreateBranch,
    DebugStart,
    DebugRun,
    DebugStop,
    DebugRestart,
    DebugPause,
    DebugContinue,
    DebugStepOver,
    DebugStepInto,
    DebugStepOut,
    ReopenClosedEditor,
    OpenView(String),
    ChatNewThread,
    ChatFind,
    ChatNextPrompt,
    ChatPrevPrompt,
    ChatCompact,
    ChatHistory,
    ViewComments,
    OpenProcessExplorer,
    ShowCallHierarchy,
    ReportIssue,
    StoreEditSession,
    ResumeEditSession,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ParityCommandTag {
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleStickyScroll,
    AddNextOccurrence,
    SelectAllOccurrences,
    FoldAll,
    UnfoldAll,
    GitStageAll,
    GitStash,
    GitCreateBranch,
    DebugStart,
    DebugRun,
    DebugStop,
    DebugRestart,
    DebugPause,
    DebugContinue,
    DebugStepOver,
    DebugStepInto,
    DebugStepOut,
    ReopenClosedEditor,
    ChatNewThread,
    ChatFind,
    ChatNextPrompt,
    ChatPrevPrompt,
    ChatCompact,
    ChatHistory,
    ViewComments,
    OpenProcessExplorer,
    ShowCallHierarchy,
    ReportIssue,
    StoreEditSession,
    ResumeEditSession,
}

impl ParityCommandTag {
    fn into_parity_command(self) -> OverlayParityCommand {
        match self {
            Self::ZoomIn => OverlayParityCommand::ZoomIn,
            Self::ZoomOut => OverlayParityCommand::ZoomOut,
            Self::ZoomReset => OverlayParityCommand::ZoomReset,
            Self::ToggleStickyScroll => OverlayParityCommand::ToggleStickyScroll,
            Self::AddNextOccurrence => OverlayParityCommand::AddNextOccurrence,
            Self::SelectAllOccurrences => OverlayParityCommand::SelectAllOccurrences,
            Self::FoldAll => OverlayParityCommand::FoldAll,
            Self::UnfoldAll => OverlayParityCommand::UnfoldAll,
            Self::GitStageAll => OverlayParityCommand::GitStageAll,
            Self::GitStash => OverlayParityCommand::GitStash,
            Self::GitCreateBranch => OverlayParityCommand::GitCreateBranch,
            Self::DebugStart => OverlayParityCommand::DebugStart,
            Self::DebugRun => OverlayParityCommand::DebugRun,
            Self::DebugStop => OverlayParityCommand::DebugStop,
            Self::DebugRestart => OverlayParityCommand::DebugRestart,
            Self::DebugPause => OverlayParityCommand::DebugPause,
            Self::DebugContinue => OverlayParityCommand::DebugContinue,
            Self::DebugStepOver => OverlayParityCommand::DebugStepOver,
            Self::DebugStepInto => OverlayParityCommand::DebugStepInto,
            Self::DebugStepOut => OverlayParityCommand::DebugStepOut,
            Self::ReopenClosedEditor => OverlayParityCommand::ReopenClosedEditor,
            Self::ChatNewThread => OverlayParityCommand::ChatNewThread,
            Self::ChatFind => OverlayParityCommand::ChatFind,
            Self::ChatNextPrompt => OverlayParityCommand::ChatNextPrompt,
            Self::ChatPrevPrompt => OverlayParityCommand::ChatPrevPrompt,
            Self::ChatCompact => OverlayParityCommand::ChatCompact,
            Self::ChatHistory => OverlayParityCommand::ChatHistory,
            Self::ViewComments => OverlayParityCommand::ViewComments,
            Self::OpenProcessExplorer => OverlayParityCommand::OpenProcessExplorer,
            Self::ShowCallHierarchy => OverlayParityCommand::ShowCallHierarchy,
            Self::ReportIssue => OverlayParityCommand::ReportIssue,
            Self::StoreEditSession => OverlayParityCommand::StoreEditSession,
            Self::ResumeEditSession => OverlayParityCommand::ResumeEditSession,
        }
    }
}

pub struct OverlayResult {
    pub action: Option<PaletteAction>,
    pub open_file: Option<PathBuf>,
    pub goto_line: Option<usize>,
    pub select_theme: Option<&'static Theme>,
    #[allow(dead_code)]
    pub command_id: Option<&'static str>,
    #[allow(dead_code)]
    pub extended_command: Option<ExtendedCommand>,
}

const QUICK_ACCESS_VIEWS: &[&str] = &[
    "Explorer",
    "Search",
    "SCM",
    "Debug",
    "Extensions",
    "Chat",
    "Terminal",
    "Problems",
    "Output",
    "Comments",
];

struct PaletteCommandEntry {
    id: &'static str,
    label: &'static str,
    shortcut: &'static str,
    action: Option<PaletteAction>,
    extended: Option<ExtendedCommand>,
    parity: Option<ParityCommandTag>,
}

const BUILTIN_COMMANDS: &[PaletteCommandEntry] = &[
    PaletteCommandEntry {
        id: "router.openDashboard",
        label: "Open Model (Dardcor Router)",
        shortcut: "Ctrl+Shift+R",
        action: Some(PaletteAction::OpenRouterDashboard),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "chat.toggle",
        label: "Chat: Open Chat",
        shortcut: "Ctrl+Alt+I",
        action: Some(PaletteAction::ToggleChat),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "chat.focus",
        label: "Chat: Focus AI Chat Input",
        shortcut: "Ctrl+L",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::FocusAiChat),
    },
    PaletteCommandEntry {
        id: "chat.newThread",
        label: "Chat: New Chat",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ChatNewThread),
    },
    PaletteCommandEntry {
        id: "chat.find",
        label: "Chat: Find in Chat",
        shortcut: "Ctrl+F",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ChatFind),
    },
    PaletteCommandEntry {
        id: "chat.nextUserPrompt",
        label: "Chat: Next User Prompt",
        shortcut: "Ctrl+Alt+Down",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ChatNextPrompt),
    },
    PaletteCommandEntry {
        id: "chat.previousUserPrompt",
        label: "Chat: Previous User Prompt",
        shortcut: "Ctrl+Alt+Up",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ChatPrevPrompt),
    },
    PaletteCommandEntry {
        id: "chat.compact",
        label: "Chat: Compact Context",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ChatCompact),
    },
    PaletteCommandEntry {
        id: "chat.history",
        label: "Chat: Chat History",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ChatHistory),
    },
    PaletteCommandEntry {
        id: "workbench.panel.comments.view.focus",
        label: "View: Focus on Comments View",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ViewComments),
    },
    PaletteCommandEntry {
        id: "workbench.action.openProcessExplorer",
        label: "Help: Open Process Explorer",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::OpenProcessExplorer),
    },
    PaletteCommandEntry {
        id: "editor.showCallHierarchy",
        label: "Calls: Show Call Hierarchy",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ShowCallHierarchy),
    },
    PaletteCommandEntry {
        id: "workbench.action.openIssueReporter",
        label: "Help: Report Issue...",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ReportIssue),
    },
    PaletteCommandEntry {
        id: "workbench.editSessions.actions.store",
        label: "Edit Sessions: Store Working Changes",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::StoreEditSession),
    },
    PaletteCommandEntry {
        id: "workbench.editSessions.actions.resume",
        label: "Edit Sessions: Resume Edit Session",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ResumeEditSession),
    },
    PaletteCommandEntry {
        id: "terminal.toggle",
        label: "View: Toggle Terminal",
        shortcut: "Ctrl+`",
        action: Some(PaletteAction::ToggleTerminal),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "terminal.newProfile",
        label: "Terminal: Create New Terminal (With Profile)",
        shortcut: "",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::NewTerminalProfile),
    },
    PaletteCommandEntry {
        id: "terminal.createTerminalEditor",
        label: "Terminal: Create New Terminal in Editor Area",
        shortcut: "",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::NewTerminalInEditorArea),
    },
    PaletteCommandEntry {
        id: "window.newWindow",
        label: "File: New Window",
        shortcut: "Ctrl+Shift+N",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::NewWindow),
    },
    PaletteCommandEntry {
        id: "editor.action.selectAll",
        label: "Selection: Select All",
        shortcut: "Ctrl+A",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::SelectAllTarget),
    },
    PaletteCommandEntry {
        id: "editor.action.smartSelect.expand",
        label: "Selection: Expand Selection",
        shortcut: "Shift+Alt+Right",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::ExpandSelection),
    },
    PaletteCommandEntry {
        id: "editor.action.blockComment",
        label: "Edit: Toggle Block Comment",
        shortcut: "Shift+Alt+A",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::ToggleBlockComment),
    },
    PaletteCommandEntry {
        id: "editor.debug.action.toggleBreakpoint",
        label: "Run: Toggle Breakpoint",
        shortcut: "F9",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::ToggleBreakpoint),
    },
    PaletteCommandEntry {
        id: "editor.action.marker.nextInFiles",
        label: "Go: Next Problem",
        shortcut: "F8",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::NextProblem),
    },
    PaletteCommandEntry {
        id: "editor.action.marker.prevInFiles",
        label: "Go: Previous Problem",
        shortcut: "Shift+F8",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::PreviousProblem),
    },
    PaletteCommandEntry {
        id: "view.toggleSidebar",
        label: "View: Toggle Primary Side Bar",
        shortcut: "Ctrl+B",
        action: Some(PaletteAction::ToggleSidebar),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "editor.splitRight",
        label: "View: Split Editor Right",
        shortcut: "Ctrl+\\",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::SplitEditorRight),
    },
    PaletteCommandEntry {
        id: "file.open",
        label: "File: Open File...",
        shortcut: "Ctrl+O",
        action: Some(PaletteAction::OpenFile),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "file.new",
        label: "File: New Text File",
        shortcut: "Ctrl+N",
        action: Some(PaletteAction::NewFile),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "file.save",
        label: "File: Save",
        shortcut: "Ctrl+S",
        action: Some(PaletteAction::SaveFile),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "file.reloadFromDisk",
        label: "File: Revert / Reload From Disk",
        shortcut: "",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::ReloadFromDisk),
    },
    PaletteCommandEntry {
        id: "view.closeTab",
        label: "View: Close Editor",
        shortcut: "Ctrl+W",
        action: Some(PaletteAction::CloseTab),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "editor.find",
        label: "Edit: Find / Replace",
        shortcut: "Ctrl+F",
        action: Some(PaletteAction::FindInFile),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "search.findInFiles",
        label: "Search: Find in Files",
        shortcut: "Ctrl+Shift+F",
        action: Some(PaletteAction::SearchInFiles),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "editor.goToSymbol",
        label: "Go to Symbol in Editor...",
        shortcut: "Ctrl+Shift+O",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::GoToSymbol),
    },
    PaletteCommandEntry {
        id: "editor.toggleComment",
        label: "Edit: Toggle Line Comment",
        shortcut: "Ctrl+/",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::ToggleComment),
    },
    PaletteCommandEntry {
        id: "editor.formatDocument",
        label: "Format Document",
        shortcut: "Shift+Alt+F",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::FormatDocument),
    },
    PaletteCommandEntry {
        id: "editor.duplicateLine",
        label: "Edit: Copy Line Down (Duplicate Line)",
        shortcut: "Shift+Alt+Down",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::DuplicateLine),
    },
    PaletteCommandEntry {
        id: "editor.moveLineUp",
        label: "Edit: Move Line Up",
        shortcut: "Alt+Up",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::MoveLineUp),
    },
    PaletteCommandEntry {
        id: "editor.moveLineDown",
        label: "Edit: Move Line Down",
        shortcut: "Alt+Down",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::MoveLineDown),
    },
    PaletteCommandEntry {
        id: "editor.deleteLine",
        label: "Edit: Delete Line",
        shortcut: "Ctrl+Shift+K",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::DeleteLine),
    },
    PaletteCommandEntry {
        id: "editor.toggleWordWrap",
        label: "View: Toggle Word Wrap",
        shortcut: "Alt+Z",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::ToggleWordWrap),
    },
    PaletteCommandEntry {
        id: "editor.toggleMinimap",
        label: "View: Toggle Minimap",
        shortcut: "",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::ToggleMinimap),
    },
    PaletteCommandEntry {
        id: "editor.toggleLineEnding",
        label: "Change End of Line Sequence (LF / CRLF)",
        shortcut: "",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::ToggleLineEnding),
    },
    PaletteCommandEntry {
        id: "view.explorer",
        label: "View: Show Explorer",
        shortcut: "Ctrl+Shift+E",
        action: Some(PaletteAction::FocusExplorer),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "view.sourceControl",
        label: "View: Show Source Control",
        shortcut: "Ctrl+Shift+G",
        action: Some(PaletteAction::FocusSourceControl),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "git.switchBranch",
        label: "Git: Checkout / Switch Branch...",
        shortcut: "",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::SwitchGitBranch),
    },
    PaletteCommandEntry {
        id: "view.extensions",
        label: "View: Show Extensions",
        shortcut: "Ctrl+Shift+X",
        action: Some(PaletteAction::FocusExtensions),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "preferences.settings",
        label: "Preferences: Open Settings (UI)",
        shortcut: "Ctrl+,",
        action: Some(PaletteAction::OpenSettings),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "preferences.keyboardShortcuts",
        label: "Preferences: Open Keyboard Shortcuts",
        shortcut: "Ctrl+K Ctrl+S",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::OpenKeyboardShortcuts),
    },
    PaletteCommandEntry {
        id: "preferences.colorTheme",
        label: "Preferences: Color Theme",
        shortcut: "Ctrl+K Ctrl+T",
        action: Some(PaletteAction::OpenThemePicker),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "workbench.action.selectIconTheme",
        label: "Preferences: File Icon Theme",
        shortcut: "",
        action: None,
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "edit.undo",
        label: "Edit: Undo",
        shortcut: "Ctrl+Z",
        action: Some(PaletteAction::UndoEdit),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "edit.redo",
        label: "Edit: Redo",
        shortcut: "Ctrl+Y",
        action: Some(PaletteAction::RedoEdit),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "diagnostics.check",
        label: "Diagnostics: Check Workspace Problems",
        shortcut: "Ctrl+Shift+M",
        action: None,
        parity: None,
        extended: Some(ExtendedCommand::CheckDiagnostics),
    },
    PaletteCommandEntry {
        id: "tasks.cargoCheck",
        label: "Tasks: Cargo Check Workspace",
        shortcut: "",
        action: Some(PaletteAction::RunCargoCheck),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "tasks.cargoTest",
        label: "Tasks: Cargo Test Workspace",
        shortcut: "",
        action: Some(PaletteAction::RunCargoTest),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "json.validate",
        label: "JSON: Validate Syntax",
        shortcut: "",
        action: Some(PaletteAction::FormatJson),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "merge-conflict.compare",
        label: "Merge Conflict: Compare Current & Incoming",
        shortcut: "",
        action: Some(PaletteAction::CompareConflict),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "merge-conflict.accept.all-current",
        label: "Merge Conflict: Accept All Current",
        shortcut: "",
        action: Some(PaletteAction::AcceptConflictCurrent),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "merge-conflict.accept.all-incoming",
        label: "Merge Conflict: Accept All Incoming",
        shortcut: "",
        action: Some(PaletteAction::AcceptConflictIncoming),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "merge-conflict.accept.all-both",
        label: "Merge Conflict: Accept All Both",
        shortcut: "",
        action: Some(PaletteAction::AcceptConflictBoth),
        extended: None,
        parity: None,
    },
    PaletteCommandEntry {
        id: "workbench.action.zoomIn",
        label: "View: Zoom In",
        shortcut: "Ctrl+=",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ZoomIn),
    },
    PaletteCommandEntry {
        id: "workbench.action.zoomOut",
        label: "View: Zoom Out",
        shortcut: "Ctrl+-",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ZoomOut),
    },
    PaletteCommandEntry {
        id: "workbench.action.zoomReset",
        label: "View: Reset Zoom",
        shortcut: "Ctrl+Numpad0",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ZoomReset),
    },
    PaletteCommandEntry {
        id: "editor.action.toggleStickyScroll",
        label: "View: Toggle Editor Sticky Scroll",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ToggleStickyScroll),
    },
    PaletteCommandEntry {
        id: "editor.action.addSelectionToNextFindMatch",
        label: "Selection: Add Next Occurrence",
        shortcut: "Ctrl+D",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::AddNextOccurrence),
    },
    PaletteCommandEntry {
        id: "editor.action.selectHighlights",
        label: "Selection: Select All Occurrences",
        shortcut: "Ctrl+Shift+L",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::SelectAllOccurrences),
    },
    PaletteCommandEntry {
        id: "editor.foldAll",
        label: "Fold All",
        shortcut: "Ctrl+K Ctrl+0",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::FoldAll),
    },
    PaletteCommandEntry {
        id: "editor.unfoldAll",
        label: "Unfold All",
        shortcut: "Ctrl+K Ctrl+J",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::UnfoldAll),
    },
    PaletteCommandEntry {
        id: "git.stageAll",
        label: "Git: Stage All Changes",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::GitStageAll),
    },
    PaletteCommandEntry {
        id: "git.stash",
        label: "Git: Stash",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::GitStash),
    },
    PaletteCommandEntry {
        id: "git.branch",
        label: "Git: Create Branch...",
        shortcut: "",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::GitCreateBranch),
    },
    PaletteCommandEntry {
        id: "workbench.action.debug.start",
        label: "Debug: Start Debugging",
        shortcut: "F5",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::DebugStart),
    },
    PaletteCommandEntry {
        id: "workbench.action.debug.run",
        label: "Debug: Run Without Debugging",
        shortcut: "Ctrl+F5",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::DebugRun),
    },
    PaletteCommandEntry {
        id: "workbench.action.debug.stop",
        label: "Debug: Stop",
        shortcut: "Shift+F5",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::DebugStop),
    },
    PaletteCommandEntry {
        id: "workbench.action.debug.restart",
        label: "Debug: Restart",
        shortcut: "Ctrl+Shift+F5",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::DebugRestart),
    },
    PaletteCommandEntry {
        id: "workbench.action.debug.pause",
        label: "Debug: Pause",
        shortcut: "F6",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::DebugPause),
    },
    PaletteCommandEntry {
        id: "workbench.action.debug.continue",
        label: "Debug: Continue",
        shortcut: "F5",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::DebugContinue),
    },
    PaletteCommandEntry {
        id: "workbench.action.debug.stepOver",
        label: "Debug: Step Over",
        shortcut: "F10",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::DebugStepOver),
    },
    PaletteCommandEntry {
        id: "workbench.action.debug.stepInto",
        label: "Debug: Step Into",
        shortcut: "F11",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::DebugStepInto),
    },
    PaletteCommandEntry {
        id: "workbench.action.debug.stepOut",
        label: "Debug: Step Out",
        shortcut: "Shift+F11",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::DebugStepOut),
    },
    PaletteCommandEntry {
        id: "workbench.action.reopenClosedEditor",
        label: "View: Reopen Closed Editor",
        shortcut: "Ctrl+Shift+T",
        action: None,
        extended: None,
        parity: Some(ParityCommandTag::ReopenClosedEditor),
    },
];

pub fn fuzzy_score(haystack: &str, needle: &str) -> Option<(i32, Vec<usize>)> {
    let n_chars: Vec<char> = needle.chars().collect();
    if n_chars.is_empty() {
        return Some((0, Vec::new()));
    }
    let h_chars: Vec<char> = haystack.chars().collect();
    let m = n_chars.len();
    let n = h_chars.len();
    if m > n {
        return None;
    }

    let n_low: Vec<char> = n_chars.iter().map(|c| c.to_ascii_lowercase()).collect();
    let h_low: Vec<char> = h_chars.iter().map(|c| c.to_ascii_lowercase()).collect();

    let mut check = 0usize;
    for &hc in &h_low {
        if hc == n_low[check] {
            check += 1;
            if check == m {
                break;
            }
        }
    }
    if check < m {
        return None;
    }

    let mut basename_start = 0usize;
    for (idx, &ch) in h_chars.iter().enumerate() {
        if ch == '/' || ch == '\\' {
            basename_start = idx + 1;
        }
    }

    let mut is_boundary = vec![false; n];
    for j in 0..n {
        if j == 0 {
            is_boundary[j] = true;
        } else {
            let prev = h_chars[j - 1];
            let cur = h_chars[j];
            if matches!(prev, '/' | '\\' | '_' | '-' | '.' | ':' | ' ')
                || (prev.is_ascii_lowercase() && cur.is_ascii_uppercase())
            {
                is_boundary[j] = true;
            }
        }
    }

    if n > 256 || m > 64 {
        let mut positions = Vec::with_capacity(m);
        let mut score = 0i32;
        let mut ni = 0usize;
        let mut prev_pos: Option<usize> = None;
        for j in 0..n {
            if h_low[j] == n_low[ni] {
                positions.push(j);
                score += 4;
                if is_boundary[j] {
                    score += 18;
                }
                if j >= basename_start {
                    score += 10;
                }
                if prev_pos.is_some_and(|p| p + 1 == j) {
                    score += 16;
                }
                prev_pos = Some(j);
                ni += 1;
                if ni == m {
                    break;
                }
            }
        }
        return Some((score - ((n - m).min(60) as i32), positions));
    }

    const NEG_INF: i32 = i32::MIN / 4;
    let mut dp = vec![vec![NEG_INF; n]; m];
    let mut back = vec![vec![usize::MAX; n]; m];

    let char_bonus = |i: usize, j: usize| -> i32 {
        let mut b = 2i32;
        if j == 0 {
            b += 24;
        }
        if is_boundary[j] {
            b += 20;
        }
        if j >= basename_start {
            b += 14;
        }
        if h_chars[j] == n_chars[i] {
            b += 3;
        }
        b
    };

    for j in 0..n {
        if h_low[j] == n_low[0] {
            let rel_pos = if j >= basename_start {
                j - basename_start
            } else {
                j
            };
            dp[0][j] = char_bonus(0, j) - (rel_pos.min(16) as i32);
        }
    }

    for i in 1..m {
        let mut best_gap_score = NEG_INF;
        let mut best_gap_j = usize::MAX;
        for j in i..n {
            let prev_col = j - 1;
            let prev_direct = dp[i - 1][prev_col];
            if h_low[j] == n_low[i] {
                let bonus = char_bonus(i, j);
                let mut best = NEG_INF;
                let mut chosen = usize::MAX;
                if prev_direct > NEG_INF / 2 {
                    let consec = prev_direct + 22 + bonus;
                    if consec > best {
                        best = consec;
                        chosen = prev_col;
                    }
                }
                if best_gap_score > NEG_INF / 2 && best_gap_j != usize::MAX {
                    let gapped = best_gap_score - 1 + bonus;
                    if gapped > best {
                        best = gapped;
                        chosen = best_gap_j;
                    }
                }
                dp[i][j] = best;
                back[i][j] = chosen;
            }
            if best_gap_score > NEG_INF / 2 {
                best_gap_score -= 1;
            }
            if prev_direct > best_gap_score {
                best_gap_score = prev_direct;
                best_gap_j = prev_col;
            }
        }
    }

    let mut best_end = usize::MAX;
    let mut best_score = NEG_INF;
    for (j, &score) in dp[m - 1].iter().enumerate().take(n).skip(m - 1) {
        if score > best_score {
            best_score = score;
            best_end = j;
        }
    }
    if best_end == usize::MAX || best_score <= NEG_INF / 2 {
        return None;
    }

    let mut indices = vec![0usize; m];
    let mut cur = best_end;
    for i in (0..m).rev() {
        indices[i] = cur;
        cur = back[i][cur];
    }

    let mut final_score = best_score - ((n - m).min(40) as i32);
    let is_contiguous = indices.windows(2).all(|w| w[1] == w[0] + 1);
    if is_contiguous {
        final_score += 24;
        if indices[0] == 0 {
            final_score += 40;
        } else if indices[0] == basename_start {
            final_score += 36;
        }
    }
    if n == m {
        final_score += 50;
    }
    Some((final_score, indices))
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum QuickAccessPrefix<'a> {
    Files(&'a str),
    Commands(&'a str),
    GoToLine {
        line: Option<usize>,
        col: Option<usize>,
        raw: &'a str,
    },
    SymbolInEditor {
        group_by_kind: bool,
        query: &'a str,
    },
    WorkspaceSymbol(&'a str),
    OpenEditors(&'a str),
    OpenView(&'a str),
    Terminals(&'a str),
    Help(&'a str),
}

fn parse_line_and_col(raw: &str) -> (Option<usize>, Option<usize>) {
    let trimmed = raw.trim();
    if let Some((line_part, col_part)) = trimmed.split_once(':') {
        let line = line_part.trim().parse::<usize>().ok().filter(|&n| n > 0);
        let col = col_part.trim().parse::<usize>().ok().filter(|&n| n > 0);
        (line, col)
    } else {
        let line = trimmed.parse::<usize>().ok().filter(|&n| n > 0);
        (line, None)
    }
}

fn parse_quick_open_prefix(raw_query: &str) -> QuickAccessPrefix<'_> {
    if let Some(rest) = raw_query.strip_prefix('>') {
        QuickAccessPrefix::Commands(rest.trim())
    } else if let Some(rest) = raw_query.strip_prefix(':') {
        let trimmed = rest.trim();
        let (line, col) = parse_line_and_col(trimmed);
        QuickAccessPrefix::GoToLine {
            line,
            col,
            raw: trimmed,
        }
    } else if let Some(rest) = raw_query.strip_prefix('@') {
        if let Some(after_colon) = rest.strip_prefix(':') {
            QuickAccessPrefix::SymbolInEditor {
                group_by_kind: true,
                query: after_colon.trim(),
            }
        } else {
            QuickAccessPrefix::SymbolInEditor {
                group_by_kind: false,
                query: rest.trim(),
            }
        }
    } else if let Some(rest) = raw_query.strip_prefix('#') {
        QuickAccessPrefix::WorkspaceSymbol(rest.trim())
    } else if let Some(rest) = raw_query.strip_prefix("edt ") {
        QuickAccessPrefix::OpenEditors(rest.trim())
    } else if let Some(rest) = raw_query.strip_prefix("view ") {
        QuickAccessPrefix::OpenView(rest.trim())
    } else if let Some(rest) = raw_query.strip_prefix("term ") {
        QuickAccessPrefix::Terminals(rest.trim())
    } else if let Some(rest) = raw_query.strip_prefix('?') {
        QuickAccessPrefix::Help(rest.trim())
    } else {
        QuickAccessPrefix::Files(raw_query.trim())
    }
}

fn parse_file_line_col(query: &str) -> (&str, Option<usize>, Option<usize>) {
    if let Some((prefix, num1)) = query.rsplit_once(':') {
        if let Ok(val1) = num1.trim().parse::<usize>() {
            if let Some((file_part, num0)) = prefix.rsplit_once(':') {
                if let Ok(val0) = num0.trim().parse::<usize>() {
                    return (
                        file_part.trim(),
                        (val0 > 0).then_some(val0),
                        (val1 > 0).then_some(val1),
                    );
                }
            }
            return (prefix.trim(), (val1 > 0).then_some(val1), None);
        }
    }
    (query.trim(), None, None)
}

fn symbol_kind_for_name(name: &str) -> (&'static str, u8) {
    let trimmed = name.trim_start();
    if trimmed.starts_with("fn ")
        || trimmed.starts_with("pub fn ")
        || trimmed.starts_with("async fn ")
        || trimmed.starts_with("pub async fn ")
        || trimmed.starts_with("def ")
        || trimmed.starts_with("function ")
    {
        ("Function", 0)
    } else if trimmed.starts_with("struct ")
        || trimmed.starts_with("pub struct ")
        || trimmed.starts_with("class ")
    {
        ("Struct / Class", 1)
    } else if trimmed.starts_with("enum ") || trimmed.starts_with("pub enum ") {
        ("Enum", 2)
    } else if trimmed.starts_with("trait ")
        || trimmed.starts_with("pub trait ")
        || trimmed.starts_with("interface ")
    {
        ("Trait / Interface", 3)
    } else if trimmed.starts_with("impl ") {
        ("Impl", 4)
    } else if trimmed.starts_with("mod ") || trimmed.starts_with("pub mod ") {
        ("Module", 5)
    } else if trimmed.starts_with("const ")
        || trimmed.starts_with("pub const ")
        || trimmed.starts_with("static ")
        || trimmed.starts_with("type ")
    {
        ("Constant / Type", 6)
    } else {
        ("Symbol", 7)
    }
}

fn group_symbols_by_kind<'a>(
    symbols: &'a [(String, usize)],
    query: &str,
) -> Vec<(&'static str, &'a str, usize, Vec<usize>)> {
    type GroupedSymbolItem<'s> = (u8, &'static str, i32, Vec<usize>, &'s str, usize);
    let mut items: Vec<GroupedSymbolItem<'a>> = symbols
        .iter()
        .filter_map(|(name, line)| {
            let (kind, order) = symbol_kind_for_name(name);
            let (score, pos) = fuzzy_score(name, query)?;
            Some((order, kind, score, pos, name.as_str(), *line))
        })
        .collect();
    items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.2.cmp(&a.2)));
    items
        .into_iter()
        .map(|(_, kind, _, pos, name, line)| (kind, name, line, pos))
        .collect()
}

fn rank_commands<'a>(
    commands: &'a [PaletteCommandEntry],
    recent_commands: &[String],
    query: &str,
) -> Vec<(i32, Vec<usize>, &'a PaletteCommandEntry)> {
    let mut scored: Vec<(i32, usize, Vec<usize>, &'a PaletteCommandEntry)> = commands
        .iter()
        .enumerate()
        .filter_map(|(orig_idx, entry)| {
            let (mut score, pos) = fuzzy_score(entry.label, query)?;
            if let Some(rank) = recent_commands.iter().position(|id| id == entry.id) {
                score += 200 - (rank.min(20) as i32) * 5;
            }
            Some((score, orig_idx, pos, entry))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    scored
        .into_iter()
        .map(|(score, _, pos, entry)| (score, pos, entry))
        .collect()
}

fn compute_overlay_size(screen: egui::Rect) -> Vec2 {
    let w = (screen.width() - 32.0).clamp(260.0, 620.0);
    let h = (screen.height() - 64.0).clamp(220.0, 380.0);
    Vec2::new(w, h)
}

fn resolve_effective_mode(base_mode: OverlayMode, raw_query: &str) -> (OverlayMode, &str) {
    if matches!(
        base_mode,
        OverlayMode::ThemePicker | OverlayMode::IconThemePicker | OverlayMode::None
    ) {
        return (base_mode, raw_query.trim());
    }
    match parse_quick_open_prefix(raw_query) {
        QuickAccessPrefix::Commands(q) => (OverlayMode::CommandPalette, q),
        QuickAccessPrefix::GoToLine { raw, .. } => (OverlayMode::GoToLine, raw),
        QuickAccessPrefix::SymbolInEditor { query, .. } => (OverlayMode::GoToSymbol, query),
        QuickAccessPrefix::WorkspaceSymbol(q)
        | QuickAccessPrefix::OpenEditors(q)
        | QuickAccessPrefix::OpenView(q)
        | QuickAccessPrefix::Terminals(q)
        | QuickAccessPrefix::Help(q) => (OverlayMode::QuickOpen, q),
        QuickAccessPrefix::Files(q) => (base_mode, q),
    }
}

pub struct OverlayState {
    pub mode: OverlayMode,
    pub query: String,
    pub selected: usize,
    pub focus: bool,
    pub workspace_files: Vec<PathBuf>,
    pub pending_preview_theme: Option<&'static Theme>,
    pub active_icon_theme: FileIconTheme,
    pub selected_icon_theme: Option<FileIconTheme>,
    base_mode: OverlayMode,
    mru_files: Vec<PathBuf>,
    symbols: Vec<(String, usize)>,
    workspace_symbols: Vec<(String, PathBuf, usize)>,
    recent_commands: Vec<String>,
    pending_parity_command: Option<OverlayParityCommand>,
    preview_original_theme: Option<&'static Theme>,
    last_previewed_theme: Option<&'static str>,
    prev_query: String,
    prev_effective_mode: OverlayMode,
    opened_this_frame: bool,
    index_rx: Option<std::sync::mpsc::Receiver<Vec<PathBuf>>>,
}

impl OverlayState {
    pub fn new() -> Self {
        Self {
            mode: OverlayMode::None,
            query: String::new(),
            selected: 0,
            focus: false,
            workspace_files: Vec::new(),
            pending_preview_theme: None,
            active_icon_theme: FileIconTheme::Seti,
            selected_icon_theme: None,
            base_mode: OverlayMode::None,
            mru_files: Vec::new(),
            symbols: Vec::new(),
            workspace_symbols: Vec::new(),
            recent_commands: Vec::new(),
            pending_parity_command: None,
            preview_original_theme: None,
            last_previewed_theme: None,
            prev_query: String::new(),
            prev_effective_mode: OverlayMode::None,
            opened_this_frame: false,
            index_rx: None,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn take_parity_command(&mut self) -> Option<OverlayParityCommand> {
        self.pending_parity_command.take()
    }

    #[allow(dead_code)]
    pub(crate) fn set_workspace_symbols(&mut self, symbols: Vec<(String, PathBuf, usize)>) {
        self.workspace_symbols = symbols;
    }

    fn record_recent_command(&mut self, id: &str) {
        self.recent_commands.retain(|existing| existing != id);
        self.recent_commands.insert(0, id.to_string());
        self.recent_commands.truncate(20);
    }

    pub fn open(&mut self, mode: OverlayMode, root: &Path) {
        self.mode = mode;
        self.base_mode = mode;
        self.prev_effective_mode = mode;
        self.query.clear();
        self.prev_query.clear();
        self.selected = 0;
        self.focus = true;
        self.opened_this_frame = true;
        self.last_previewed_theme = None;
        if mode != OverlayMode::ThemePicker {
            self.preview_original_theme = None;
        }
        if mode == OverlayMode::QuickOpen {
            self.index_files(root);
        }
    }

    #[allow(dead_code)]
    pub fn open_quick_open_with_mru(&mut self, root: &Path, mru: &[PathBuf]) {
        self.mru_files = mru.to_vec();
        self.open(OverlayMode::QuickOpen, root);
        for path in mru.iter().rev() {
            if path.is_file() && !self.workspace_files.contains(path) {
                self.workspace_files.insert(0, path.clone());
            }
        }
    }

    #[allow(dead_code)]
    pub fn open_symbols(&mut self, symbols: Vec<(String, usize)>) {
        self.symbols = symbols;
        self.mode = OverlayMode::GoToSymbol;
        self.base_mode = OverlayMode::GoToSymbol;
        self.prev_effective_mode = OverlayMode::GoToSymbol;
        self.query.clear();
        self.prev_query.clear();
        self.selected = 0;
        self.focus = true;
        self.opened_this_frame = true;
        self.preview_original_theme = None;
        self.last_previewed_theme = None;
    }

    #[allow(dead_code)]
    pub fn set_symbols(&mut self, symbols: Vec<(String, usize)>) {
        self.symbols = symbols;
    }

    #[allow(dead_code)]
    pub fn open_theme_picker(&mut self, root: &Path, current_theme_name: &str) {
        self.open(OverlayMode::ThemePicker, root);
        self.preview_original_theme = dardcor_extensions::THEMES
            .iter()
            .find(|t| t.name == current_theme_name);
        let flat = grouped_theme_items("")
            .into_iter()
            .flat_map(|(_, items)| items)
            .collect::<Vec<_>>();
        if let Some(idx) = flat
            .iter()
            .position(|(_, _, t)| t.name == current_theme_name)
        {
            self.selected = idx;
        }
        self.last_previewed_theme = Some(self.preview_original_theme.map_or("", |t| t.name));
    }

    #[allow(dead_code)]
    pub fn open_icon_theme_picker(&mut self, root: &Path) {
        self.open(OverlayMode::IconThemePicker, root);
        if let Some(idx) = FileIconTheme::ALL
            .iter()
            .position(|t| *t == self.active_icon_theme)
        {
            self.selected = idx;
        }
    }

    #[allow(dead_code)]
    pub fn take_selected_icon_theme(&mut self) -> Option<FileIconTheme> {
        self.selected_icon_theme.take()
    }

    #[allow(dead_code)]
    pub fn take_preview_theme(&mut self) -> Option<&'static Theme> {
        self.pending_preview_theme.take()
    }

    pub fn close(&mut self) {
        self.mode = OverlayMode::None;
        self.base_mode = OverlayMode::None;
        self.prev_effective_mode = OverlayMode::None;
        self.query.clear();
        self.prev_query.clear();
        self.opened_this_frame = false;
        self.preview_original_theme = None;
        self.last_previewed_theme = None;
    }

    fn cancel_and_close(&mut self) {
        if let Some(orig) = self.preview_original_theme.take() {
            self.pending_preview_theme = Some(orig);
        }
        self.close();
    }

    fn index_files(&mut self, root: &Path) {
        let root_buf = root.to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        self.index_rx = Some(rx);
        std::thread::spawn(move || {
            let mut files = Vec::new();
            let walker = WalkBuilder::new(root_buf)
                .max_depth(Some(12))
                .filter_entry(|e| {
                    !matches!(
                        e.file_name().to_str(),
                        Some(".git" | "target" | "node_modules" | ".next")
                    )
                })
                .build();
            for entry in walker.flatten() {
                if entry.file_type().is_some_and(|t| t.is_file()) {
                    files.push(entry.into_path());
                    if files.len() >= 5000 {
                        break;
                    }
                }
            }
            let _ = tx.send(files);
        });
    }

    pub fn render(
        &mut self,
        ctx: &egui::Context,
        root: &Path,
        palette: &ThemePalette,
    ) -> OverlayResult {
        let mut result = OverlayResult {
            action: None,
            open_file: None,
            goto_line: None,
            select_theme: None,
            command_id: None,
            extended_command: None,
        };
        if let Some(rx) = &self.index_rx {
            if let Ok(files) = rx.try_recv() {
                self.workspace_files = files;
                for path in self.mru_files.iter().rev() {
                    if path.is_file() && !self.workspace_files.contains(path) {
                        self.workspace_files.insert(0, path.clone());
                    }
                }
                self.index_rx = None;
            }
        }
        if self.base_mode == OverlayMode::None && self.mode == OverlayMode::None {
            return result;
        }
        if self.base_mode == OverlayMode::None {
            self.base_mode = self.mode;
        }
        if self.base_mode == OverlayMode::ThemePicker && self.preview_original_theme.is_none() {
            self.preview_original_theme = dardcor_extensions::THEMES
                .iter()
                .find(|t| t.name == palette.name);
            if self.last_previewed_theme.is_none() {
                self.last_previewed_theme = Some(palette.name);
            }
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.cancel_and_close();
            return result;
        }

        let (effective_mode, effective_query_owned) = {
            let (m, q) = resolve_effective_mode(self.base_mode, &self.query);
            (m, q.to_string())
        };
        self.mode = effective_mode;
        if self.query != self.prev_query || effective_mode != self.prev_effective_mode {
            self.selected = 0;
            self.prev_query = self.query.clone();
            self.prev_effective_mode = effective_mode;
        }

        let active_prefix_tag = if matches!(
            self.base_mode,
            OverlayMode::ThemePicker | OverlayMode::IconThemePicker
        ) {
            0u8
        } else {
            match parse_quick_open_prefix(&self.query) {
                QuickAccessPrefix::WorkspaceSymbol(_) => 1,
                QuickAccessPrefix::OpenEditors(_) => 2,
                QuickAccessPrefix::OpenView(_) => 3,
                QuickAccessPrefix::Terminals(_) => 4,
                QuickAccessPrefix::Help(_) => 5,
                QuickAccessPrefix::SymbolInEditor {
                    group_by_kind: true,
                    ..
                } => 6,
                _ => 0,
            }
        };

        let placeholder = match (effective_mode, active_prefix_tag) {
            (_, 1) => "Search symbols in workspace (#)...",
            (_, 2) => "Search open editors (edt )...",
            (_, 3) => "Open view (Explorer, Search, SCM, Debug, Extensions, Chat, Terminal, Problems, Output)...",
            (_, 4) => "Show terminals (term )...",
            (_, 5) => "Quick Access help (?): select a prefix to jump...",
            (_, 6) => "Go to symbol in active file grouped by kind (@:)...",
            (OverlayMode::CommandPalette, _) => "Type the name of a command to run...",
            (OverlayMode::QuickOpen, _) => "Search files (> cmd, : line:col, @ symbol, # ws, edt, view, term, ?)...",
            (OverlayMode::GoToLine, _) => "Type a line number (:line or :line:col) and press Enter...",
            (OverlayMode::GoToSymbol, _) => "Go to symbol in active file (@: to group by kind)...",
            (OverlayMode::ThemePicker, _) => "Select Color Theme (Up/Down/Hover to live preview, Esc to cancel)...",
            (OverlayMode::IconThemePicker, _) => "Select File Icon Theme (Enter to apply, Esc to cancel)...",
            (OverlayMode::None, _) => "",
        };

        let mut close_now = false;
        let mut confirmed_theme = false;
        let mut switch_to_symbols = false;
        let mut switch_to_icon_theme = false;
        let mut record_recent_id: Option<&'static str> = None;
        let mut new_parity_command: Option<OverlayParityCommand> = None;
        let mut replace_query: Option<&'static str> = None;

        let overlay_size = compute_overlay_size(ctx.screen_rect());
        let scroll_max_height = (overlay_size.y - 68.0).max(120.0);

        let win_resp = egui::Window::new("quick_overlay")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, 38.0))
            .fixed_size(overlay_size)
            .frame(
                egui::Frame::none()
                    .fill(palette.elevated)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(8.0)),
            )
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(palette.editor)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .rounding(Rounding::same(4.0))
                    .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                    .show(ui, |ui| {
                        let edit = egui::TextEdit::singleline(&mut self.query)
                            .hint_text(placeholder)
                            .frame(false)
                            .desired_width(f32::INFINITY);
                        let resp = ui.add(edit);
                        if self.focus {
                            resp.request_focus();
                            self.focus = false;
                        }
                    });
                ui.add_space(6.0);

                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                let arrow_down = ui.input(|i| i.key_pressed(Key::ArrowDown));
                let arrow_up = ui.input(|i| i.key_pressed(Key::ArrowUp));
                let nav_moved = arrow_down || arrow_up;
                if arrow_down {
                    self.selected = self.selected.saturating_add(1);
                }
                if arrow_up {
                    self.selected = self.selected.saturating_sub(1);
                }

                let q = effective_query_owned.as_str();
                let query_owned = self.query.clone();
                let parsed_prefix = parse_quick_open_prefix(&query_owned);

                ScrollArea::vertical()
                    .id_salt("quick_overlay_scroll")
                    .max_height(scroll_max_height)
                    .show(ui, |ui| match effective_mode {
                        OverlayMode::CommandPalette => {
                            let scored = rank_commands(BUILTIN_COMMANDS, &self.recent_commands, q);
                            if scored.is_empty() {
                                ui.label(
                                    egui::RichText::new("No matching commands.")
                                        .size(12.0)
                                        .color(palette.muted),
                                );
                            } else {
                                if self.selected >= scored.len() {
                                    self.selected = scored.len() - 1;
                                }
                                for (idx, (_, positions, entry)) in scored.iter().enumerate() {
                                    let is_sel = idx == self.selected;
                                    let right_text = if entry.shortcut.is_empty()
                                        && self.recent_commands.iter().any(|r| r == entry.id)
                                    {
                                        "recently used"
                                    } else {
                                        entry.shortcut
                                    };
                                    if overlay_row(
                                        ui,
                                        entry.label,
                                        right_text,
                                        None,
                                        positions,
                                        is_sel,
                                        is_sel && nav_moved,
                                        palette,
                                    ) || (enter && is_sel)
                                    {
                                        record_recent_id = Some(entry.id);
                                        if entry.extended == Some(ExtendedCommand::GoToSymbol)
                                            && !self.symbols.is_empty()
                                        {
                                            switch_to_symbols = true;
                                        } else if entry.id == "workbench.action.selectIconTheme" {
                                            switch_to_icon_theme = true;
                                        } else {
                                            result.action = entry.action;
                                            result.command_id = Some(entry.id);
                                            result.extended_command = entry.extended;
                                            if let Some(tag) = entry.parity {
                                                new_parity_command =
                                                    Some(tag.into_parity_command());
                                            }
                                            close_now = true;
                                        }
                                    }
                                }
                            }
                        }
                        OverlayMode::QuickOpen => match parsed_prefix {
                            QuickAccessPrefix::WorkspaceSymbol(ws_q) => {
                                let mut scored: Vec<(i32, Vec<usize>, String, String, usize)> =
                                    if !self.workspace_symbols.is_empty() {
                                        self.workspace_symbols
                                            .iter()
                                            .filter_map(|(name, path, line)| {
                                                let (score, pos) = fuzzy_score(name, ws_q)?;
                                                let rel = path
                                                    .strip_prefix(root)
                                                    .unwrap_or(path)
                                                    .display()
                                                    .to_string();
                                                Some((score, pos, name.clone(), rel, *line))
                                            })
                                            .collect()
                                    } else {
                                        self.symbols
                                            .iter()
                                            .filter_map(|(name, line)| {
                                                let (score, pos) = fuzzy_score(name, ws_q)?;
                                                Some((
                                                    score,
                                                    pos,
                                                    name.clone(),
                                                    format!("Line {line}"),
                                                    *line,
                                                ))
                                            })
                                            .collect()
                                    };
                                if !ws_q.is_empty() {
                                    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                                }
                                scored.truncate(80);
                                if scored.is_empty() {
                                    ui.label(
                                        egui::RichText::new("No matching workspace symbols.")
                                            .size(12.0)
                                            .color(palette.muted),
                                    );
                                } else {
                                    if self.selected >= scored.len() {
                                        self.selected = scored.len() - 1;
                                    }
                                    for (idx, (_, positions, name, right, line)) in
                                        scored.iter().enumerate()
                                    {
                                        let is_sel = idx == self.selected;
                                        if overlay_row(
                                            ui,
                                            name,
                                            right,
                                            None,
                                            positions,
                                            is_sel,
                                            is_sel && nav_moved,
                                            palette,
                                        ) || (enter && is_sel)
                                        {
                                            result.goto_line = Some(*line);
                                            close_now = true;
                                        }
                                    }
                                }
                            }
                            QuickAccessPrefix::OpenEditors(edt_q) => {
                                let mut scored: Vec<(i32, Vec<usize>, String, PathBuf)> = self
                                    .mru_files
                                    .iter()
                                    .filter_map(|p| {
                                        let rel =
                                            p.strip_prefix(root).unwrap_or(p).display().to_string();
                                        let (score, pos) = fuzzy_score(&rel, edt_q)?;
                                        Some((score, pos, rel, p.clone()))
                                    })
                                    .collect();
                                if !edt_q.is_empty() {
                                    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                                }
                                if scored.is_empty() {
                                    ui.label(
                                        egui::RichText::new("No matching open editors.")
                                            .size(12.0)
                                            .color(palette.muted),
                                    );
                                } else {
                                    if self.selected >= scored.len() {
                                        self.selected = scored.len() - 1;
                                    }
                                    for (idx, (_, positions, rel, path)) in
                                        scored.iter().enumerate()
                                    {
                                        let fname =
                                            path.file_name().unwrap_or_default().to_string_lossy();
                                        let is_sel = idx == self.selected;
                                        if overlay_row(
                                            ui,
                                            rel,
                                            "open",
                                            Some(&fname),
                                            positions,
                                            is_sel,
                                            is_sel && nav_moved,
                                            palette,
                                        ) || (enter && is_sel)
                                        {
                                            result.open_file = Some(path.clone());
                                            close_now = true;
                                        }
                                    }
                                }
                            }
                            QuickAccessPrefix::OpenView(view_q) => {
                                let mut scored: Vec<(i32, Vec<usize>, &str)> = QUICK_ACCESS_VIEWS
                                    .iter()
                                    .filter_map(|&v| {
                                        fuzzy_score(v, view_q).map(|(score, pos)| (score, pos, v))
                                    })
                                    .collect();
                                if !view_q.is_empty() {
                                    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                                }
                                if scored.is_empty() {
                                    ui.label(
                                        egui::RichText::new("No matching views.")
                                            .size(12.0)
                                            .color(palette.muted),
                                    );
                                } else {
                                    if self.selected >= scored.len() {
                                        self.selected = scored.len() - 1;
                                    }
                                    for (idx, (_, positions, view_name)) in
                                        scored.iter().enumerate()
                                    {
                                        let is_sel = idx == self.selected;
                                        if overlay_row(
                                            ui,
                                            view_name,
                                            "view",
                                            None,
                                            positions,
                                            is_sel,
                                            is_sel && nav_moved,
                                            palette,
                                        ) || (enter && is_sel)
                                        {
                                            new_parity_command =
                                                Some(OverlayParityCommand::OpenView(
                                                    (*view_name).to_string(),
                                                ));
                                            close_now = true;
                                        }
                                    }
                                }
                            }
                            QuickAccessPrefix::Terminals(term_q) => {
                                let term_cmds: [(
                                    &str,
                                    Option<PaletteAction>,
                                    Option<ExtendedCommand>,
                                ); 3] = [
                                    (
                                        "Terminal: Toggle Terminal",
                                        Some(PaletteAction::ToggleTerminal),
                                        None,
                                    ),
                                    (
                                        "Terminal: Create New Terminal (With Profile)",
                                        None,
                                        Some(ExtendedCommand::NewTerminalProfile),
                                    ),
                                    (
                                        "Terminal: Create New Terminal in Editor Area",
                                        None,
                                        Some(ExtendedCommand::NewTerminalInEditorArea),
                                    ),
                                ];
                                type ScoredTermCmd<'s> = (
                                    i32,
                                    Vec<usize>,
                                    &'s str,
                                    Option<PaletteAction>,
                                    Option<ExtendedCommand>,
                                );
                                let mut scored: Vec<ScoredTermCmd<'_>> = term_cmds
                                    .iter()
                                    .filter_map(|&(label, action, extended)| {
                                        fuzzy_score(label, term_q).map(|(score, pos)| {
                                            (score, pos, label, action, extended)
                                        })
                                    })
                                    .collect();
                                if !term_q.is_empty() {
                                    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                                }
                                if scored.is_empty() {
                                    ui.label(
                                        egui::RichText::new("No matching terminal actions.")
                                            .size(12.0)
                                            .color(palette.muted),
                                    );
                                } else {
                                    if self.selected >= scored.len() {
                                        self.selected = scored.len() - 1;
                                    }
                                    for (idx, (_, positions, label, action, extended)) in
                                        scored.iter().enumerate()
                                    {
                                        let is_sel = idx == self.selected;
                                        if overlay_row(
                                            ui,
                                            label,
                                            "terminal",
                                            None,
                                            positions,
                                            is_sel,
                                            is_sel && nav_moved,
                                            palette,
                                        ) || (enter && is_sel)
                                        {
                                            result.action = *action;
                                            result.extended_command = *extended;
                                            close_now = true;
                                        }
                                    }
                                }
                            }
                            QuickAccessPrefix::Help(help_q) => {
                                const HELP_PREFIXES: &[(&str, &str)] = &[
                                    (">", "Show and Run Commands"),
                                    (":", "Go to Line (:line or :line:col)"),
                                    ("@", "Go to Symbol in Editor (@: to group by kind)"),
                                    ("#", "Go to Symbol in Workspace"),
                                    ("edt ", "Search Open Editors"),
                                    ("view ", "Open View (Explorer, Search, SCM, Debug, ...)"),
                                    ("term ", "Show Terminals"),
                                    ("?", "Show Quick Access Help"),
                                ];
                                let mut scored: Vec<(i32, Vec<usize>, &str, &str)> = HELP_PREFIXES
                                    .iter()
                                    .filter_map(|&(prefix, desc)| {
                                        fuzzy_score(desc, help_q)
                                            .or_else(|| fuzzy_score(prefix, help_q))
                                            .map(|(score, pos)| (score, pos, prefix, desc))
                                    })
                                    .collect();
                                if !help_q.is_empty() {
                                    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                                }
                                if scored.is_empty() {
                                    ui.label(
                                        egui::RichText::new("No matching help entries.")
                                            .size(12.0)
                                            .color(palette.muted),
                                    );
                                } else {
                                    if self.selected >= scored.len() {
                                        self.selected = scored.len() - 1;
                                    }
                                    for (idx, (_, positions, prefix, desc)) in
                                        scored.iter().enumerate()
                                    {
                                        let is_sel = idx == self.selected;
                                        if overlay_row(
                                            ui,
                                            desc,
                                            prefix,
                                            None,
                                            positions,
                                            is_sel,
                                            is_sel && nav_moved,
                                            palette,
                                        ) || (enter && is_sel)
                                        {
                                            replace_query = Some(*prefix);
                                        }
                                    }
                                }
                            }
                            _ => {
                                let (file_q, line_part, _col_part) = parse_file_line_col(q);
                                let mut scored: Vec<(i32, bool, Vec<usize>, String, PathBuf)> =
                                    self.workspace_files
                                        .iter()
                                        .filter_map(|p| {
                                            let rel = p
                                                .strip_prefix(root)
                                                .unwrap_or(p)
                                                .display()
                                                .to_string();
                                            let mru_rank =
                                                self.mru_files.iter().position(|m| m == p);
                                            let (mut score, pos) = fuzzy_score(&rel, file_q)?;
                                            if let Some(rank) = mru_rank {
                                                score += 120 - (rank.min(50) as i32) * 2;
                                            }
                                            Some((score, mru_rank.is_some(), pos, rel, p.clone()))
                                        })
                                        .collect();
                                scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                                scored.truncate(80);
                                if scored.is_empty() {
                                    ui.label(
                                        egui::RichText::new("No matching files in workspace.")
                                            .size(12.0)
                                            .color(palette.muted),
                                    );
                                } else {
                                    if self.selected >= scored.len() {
                                        self.selected = scored.len() - 1;
                                    }
                                    for (idx, (_, is_recent, positions, rel, path)) in
                                        scored.iter().enumerate()
                                    {
                                        let fname =
                                            path.file_name().unwrap_or_default().to_string_lossy();
                                        let is_sel = idx == self.selected;
                                        let right_tag = if *is_recent { "recent" } else { "" };
                                        if overlay_row(
                                            ui,
                                            rel,
                                            right_tag,
                                            Some(&fname),
                                            positions,
                                            is_sel,
                                            is_sel && nav_moved,
                                            palette,
                                        ) || (enter && is_sel)
                                        {
                                            result.open_file = Some(path.clone());
                                            result.goto_line = line_part;
                                            close_now = true;
                                        }
                                    }
                                }
                            }
                        },
                        OverlayMode::GoToLine => {
                            let (parsed_line, parsed_col) = parse_line_and_col(q);
                            let hint = match (parsed_line, parsed_col) {
                                (Some(l), Some(c)) => format!("Go to line {l}, column {c}"),
                                (Some(l), None) => format!("Go to line {l}"),
                                (None, _) => {
                                    "Type a line number (:line or :line:col) >= 1 and press Enter"
                                        .into()
                                }
                            };
                            if overlay_row(ui, &hint, "Enter", None, &[], true, false, palette)
                                || enter
                            {
                                if let Some(line) = parsed_line {
                                    result.goto_line = Some(line);
                                    close_now = true;
                                }
                            }
                        }
                        OverlayMode::GoToSymbol => {
                            let group_by_kind = matches!(
                                parsed_prefix,
                                QuickAccessPrefix::SymbolInEditor {
                                    group_by_kind: true,
                                    ..
                                }
                            );
                            if group_by_kind {
                                let grouped = group_symbols_by_kind(&self.symbols, q);
                                if grouped.is_empty() {
                                    ui.label(
                                        egui::RichText::new("No symbols found in active editor.")
                                            .size(12.0)
                                            .color(palette.muted),
                                    );
                                } else {
                                    if self.selected >= grouped.len() {
                                        self.selected = grouped.len() - 1;
                                    }
                                    for (idx, (kind, name, line, positions)) in
                                        grouped.iter().enumerate()
                                    {
                                        let is_sel = idx == self.selected;
                                        let right = format!("{kind} | Line {line}");
                                        if overlay_row(
                                            ui,
                                            name,
                                            &right,
                                            None,
                                            positions,
                                            is_sel,
                                            is_sel && nav_moved,
                                            palette,
                                        ) || (enter && is_sel)
                                        {
                                            result.goto_line = Some(*line);
                                            close_now = true;
                                        }
                                    }
                                }
                            } else {
                                let mut scored: Vec<(i32, Vec<usize>, &str, usize)> = self
                                    .symbols
                                    .iter()
                                    .filter_map(|(name, line)| {
                                        fuzzy_score(name, q)
                                            .map(|(score, pos)| (score, pos, name.as_str(), *line))
                                    })
                                    .collect();
                                if !q.is_empty() {
                                    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                                }
                                if scored.is_empty() {
                                    ui.label(
                                        egui::RichText::new("No symbols found in active editor.")
                                            .size(12.0)
                                            .color(palette.muted),
                                    );
                                } else {
                                    if self.selected >= scored.len() {
                                        self.selected = scored.len() - 1;
                                    }
                                    for (idx, (_, positions, name, line)) in
                                        scored.iter().enumerate()
                                    {
                                        let is_sel = idx == self.selected;
                                        let right = format!("Line {line}");
                                        if overlay_row(
                                            ui,
                                            name,
                                            &right,
                                            None,
                                            positions,
                                            is_sel,
                                            is_sel && nav_moved,
                                            palette,
                                        ) || (enter && is_sel)
                                        {
                                            result.goto_line = Some(*line);
                                            close_now = true;
                                        }
                                    }
                                }
                            }
                        }
                        OverlayMode::ThemePicker => {
                            let groups = grouped_theme_items(q);
                            let flat: Vec<&'static Theme> = groups
                                .iter()
                                .flat_map(|(_, items)| items.iter().map(|(_, _, t)| *t))
                                .collect();
                            if flat.is_empty() {
                                ui.label(
                                    egui::RichText::new("No matching themes.")
                                        .size(12.0)
                                        .color(palette.muted),
                                );
                            } else {
                                if self.selected >= flat.len() {
                                    self.selected = flat.len() - 1;
                                }
                                let mut idx = 0usize;
                                for (group_title, items) in &groups {
                                    if items.is_empty() {
                                        continue;
                                    }
                                    ui.add_space(3.0);
                                    ui.label(
                                        egui::RichText::new(*group_title)
                                            .size(11.0)
                                            .color(palette.muted),
                                    );
                                    for (_, positions, theme) in items {
                                        let is_sel = idx == self.selected;
                                        let (clicked, hovered) = overlay_row_ex(
                                            ui,
                                            theme.label,
                                            "",
                                            None,
                                            positions,
                                            is_sel,
                                            is_sel && nav_moved,
                                            palette,
                                        );
                                        if hovered {
                                            self.selected = idx;
                                        }
                                        if clicked || (enter && self.selected == idx) {
                                            result.select_theme = Some(*theme);
                                            confirmed_theme = true;
                                            close_now = true;
                                        }
                                        idx += 1;
                                    }
                                }
                                let preview_theme = flat[self.selected];
                                if self.last_previewed_theme != Some(preview_theme.name) {
                                    self.last_previewed_theme = Some(preview_theme.name);
                                    self.pending_preview_theme = Some(preview_theme);
                                }
                            }
                        }
                        OverlayMode::IconThemePicker => {
                            let mut scored: Vec<(i32, Vec<usize>, FileIconTheme)> =
                                FileIconTheme::ALL
                                    .iter()
                                    .filter_map(|&t| {
                                        fuzzy_score(t.label(), q)
                                            .or_else(|| fuzzy_score(t.id(), q))
                                            .map(|(score, pos)| (score, pos, t))
                                    })
                                    .collect();
                            if !q.is_empty() {
                                scored.sort_by_key(|a| std::cmp::Reverse(a.0));
                            }
                            if scored.is_empty() {
                                ui.label(
                                    egui::RichText::new("No matching file icon themes.")
                                        .size(12.0)
                                        .color(palette.muted),
                                );
                            } else {
                                if self.selected >= scored.len() {
                                    self.selected = scored.len() - 1;
                                }
                                for (idx, (_, positions, icon_theme)) in scored.iter().enumerate() {
                                    let is_sel = idx == self.selected;
                                    let right_tag = if *icon_theme == self.active_icon_theme {
                                        "active"
                                    } else {
                                        icon_theme.id()
                                    };
                                    if overlay_row(
                                        ui,
                                        icon_theme.label(),
                                        right_tag,
                                        None,
                                        positions,
                                        is_sel,
                                        is_sel && nav_moved,
                                        palette,
                                    ) || (enter && is_sel)
                                    {
                                        self.active_icon_theme = *icon_theme;
                                        self.selected_icon_theme = Some(*icon_theme);
                                        close_now = true;
                                    }
                                }
                            }
                        }
                        OverlayMode::None => {}
                    });
            });

        if let Some(id) = record_recent_id {
            self.record_recent_command(id);
        }

        if let Some(cmd) = new_parity_command {
            self.pending_parity_command = Some(cmd);
        }

        if let Some(next_q) = replace_query {
            self.query = next_q.to_string();
            self.prev_query = self.query.clone();
            self.selected = 0;
            self.focus = true;
            return result;
        }

        if switch_to_symbols {
            self.base_mode = OverlayMode::GoToSymbol;
            self.mode = OverlayMode::GoToSymbol;
            self.prev_effective_mode = OverlayMode::GoToSymbol;
            self.query.clear();
            self.prev_query.clear();
            self.selected = 0;
            self.focus = true;
            return result;
        }

        if switch_to_icon_theme {
            self.open_icon_theme_picker(root);
            return result;
        }

        if close_now {
            if confirmed_theme {
                self.pending_preview_theme = None;
            }
            self.close();
            return result;
        }

        if !self.opened_this_frame {
            if let Some(inner) = win_resp {
                let clicked_outside = ctx.input(|i| {
                    i.pointer.primary_pressed()
                        && i.pointer
                            .interact_pos()
                            .is_some_and(|p| !inner.response.rect.contains(p))
                });
                if clicked_outside {
                    self.cancel_and_close();
                    return result;
                }
            }
        }
        self.opened_this_frame = false;
        result
    }
}

type ThemeGroup<'a> = (&'static str, Vec<(i32, Vec<usize>, &'a Theme)>);

fn grouped_theme_items(query: &str) -> Vec<ThemeGroup<'static>> {
    let mut dark = Vec::new();
    let mut light = Vec::new();
    let mut hc = Vec::new();
    for t in dardcor_extensions::THEMES {
        let Some((score, pos)) = fuzzy_score(t.label, query) else {
            continue;
        };
        if t.hc {
            hc.push((score, pos, t));
        } else if t.dark {
            dark.push((score, pos, t));
        } else {
            light.push((score, pos, t));
        }
    }
    if !query.is_empty() {
        dark.sort_by_key(|a| std::cmp::Reverse(a.0));
        light.sort_by_key(|a| std::cmp::Reverse(a.0));
        hc.sort_by_key(|a| std::cmp::Reverse(a.0));
    }
    vec![
        ("dark themes", dark),
        ("light themes", light),
        ("high contrast themes", hc),
    ]
}

#[allow(clippy::too_many_arguments)]
fn overlay_row(
    ui: &mut egui::Ui,
    label: &str,
    right: &str,
    file_icon_name: Option<&str>,
    matched_indices: &[usize],
    selected: bool,
    scroll_into_view: bool,
    palette: &ThemePalette,
) -> bool {
    overlay_row_ex(
        ui,
        label,
        right,
        file_icon_name,
        matched_indices,
        selected,
        scroll_into_view,
        palette,
    )
    .0
}

#[allow(clippy::too_many_arguments)]
fn overlay_row_ex(
    ui: &mut egui::Ui,
    label: &str,
    right: &str,
    file_icon_name: Option<&str>,
    matched_indices: &[usize],
    selected: bool,
    scroll_into_view: bool,
    palette: &ThemePalette,
) -> (bool, bool) {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 25.0), egui::Sense::click());
    if scroll_into_view {
        resp.scroll_to_me(Some(egui::Align::Center));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if selected {
        ui.painter()
            .rect_filled(rect, Rounding::same(4.0), palette.list_active);
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, Rounding::same(4.0), palette.list_hover);
    }
    let painter = ui.painter_at(rect);
    let text_x = if let Some(fname) = file_icon_name {
        paint_file_icon(
            &painter,
            Pos2::new(rect.left() + 14.0, rect.center().y),
            fname,
        );
        rect.left() + 28.0
    } else {
        rect.left() + 10.0
    };

    let base_color = if selected && palette.dark {
        Color32::WHITE
    } else {
        palette.text
    };
    let highlight_color = palette.accent_bright;
    let font = FontId::proportional(12.5);

    if matched_indices.is_empty() {
        painter.text(
            Pos2::new(text_x, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            base_color,
        );
    } else {
        let mut job = LayoutJob::default();
        let mut match_ptr = 0usize;
        let mut seg = String::new();
        let mut seg_is_match = false;
        for (ci, ch) in label.chars().enumerate() {
            let is_match = matched_indices.get(match_ptr) == Some(&ci);
            if is_match {
                match_ptr += 1;
            }
            if !seg.is_empty() && seg_is_match != is_match {
                let mut fmt = TextFormat::simple(
                    font.clone(),
                    if seg_is_match {
                        highlight_color
                    } else {
                        base_color
                    },
                );
                if seg_is_match {
                    fmt.underline = Stroke::new(1.0_f32, highlight_color);
                }
                job.append(&seg, 0.0, fmt);
                seg.clear();
            }
            seg_is_match = is_match;
            seg.push(ch);
        }
        if !seg.is_empty() {
            let mut fmt = TextFormat::simple(
                font.clone(),
                if seg_is_match {
                    highlight_color
                } else {
                    base_color
                },
            );
            if seg_is_match {
                fmt.underline = Stroke::new(1.0_f32, highlight_color);
            }
            job.append(&seg, 0.0, fmt);
        }
        let galley = ui.fonts(|f| f.layout_job(job));
        let pos = Pos2::new(text_x, rect.center().y - galley.size().y * 0.5);
        painter.galley(pos, galley, base_color);
    }

    if !right.is_empty() {
        painter.text(
            rect.right_center() - Vec2::new(10.0, 0.0),
            Align2::RIGHT_CENTER,
            right,
            FontId::monospace(10.5),
            palette.accent_bright,
        );
    }
    (resp.clicked(), resp.hovered())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_score_ranks_prefix_and_word_boundaries_highest() {
        let (exact_prefix, pos_prefix) = fuzzy_score("theme.rs", "theme").unwrap();
        let (basename_match, pos_base) =
            fuzzy_score("crates/editor/src/theme.rs", "theme").unwrap();
        let (scattered, _) = fuzzy_score("the_mega_engine.rs", "theme").unwrap();
        assert!(exact_prefix > basename_match);
        assert!(basename_match > scattered);
        assert_eq!(pos_prefix, vec![0, 1, 2, 3, 4]);
        assert_eq!(pos_base, vec![18, 19, 20, 21, 22]);

        let (camel_score, camel_pos) = fuzzy_score("openThemePicker", "otp").unwrap();
        let (mid_score, _) = fuzzy_score("not_applicable_xx", "otp").unwrap();
        assert!(camel_score > mid_score);
        assert_eq!(camel_pos, vec![0, 4, 9]);

        assert!(fuzzy_score("main.rs", "xyz").is_none());
        assert_eq!(fuzzy_score("main.rs", ""), Some((0, Vec::new())));
        assert!(fuzzy_score("αβγ_test.rs", "test").is_some());
    }

    #[test]
    fn unified_prefix_switches_modes_cleanly() {
        assert_eq!(
            resolve_effective_mode(OverlayMode::QuickOpen, ">split"),
            (OverlayMode::CommandPalette, "split")
        );
        assert_eq!(
            resolve_effective_mode(OverlayMode::QuickOpen, ":42"),
            (OverlayMode::GoToLine, "42")
        );
        assert_eq!(
            resolve_effective_mode(OverlayMode::QuickOpen, "@render"),
            (OverlayMode::GoToSymbol, "render")
        );
        assert_eq!(
            resolve_effective_mode(OverlayMode::QuickOpen, "theme.rs"),
            (OverlayMode::QuickOpen, "theme.rs")
        );
        assert_eq!(
            resolve_effective_mode(OverlayMode::ThemePicker, ">dark"),
            (OverlayMode::ThemePicker, ">dark")
        );
    }

    #[test]
    fn theme_preview_reverts_on_cancel_and_symbols_open() {
        let mut st = OverlayState::new();
        let dir = tempfile::tempdir().unwrap();
        st.open_theme_picker(dir.path(), "Dardcor Code Default");
        st.pending_preview_theme = dardcor_extensions::THEMES
            .iter()
            .find(|t| t.name == "Monokai");
        st.cancel_and_close();
        let reverted = st.take_preview_theme().unwrap();
        assert_eq!(reverted.name, "Dardcor Code Default");
        assert_eq!(st.mode, OverlayMode::None);

        st.open_symbols(vec![("fn main".into(), 1), ("struct App".into(), 15)]);
        assert_eq!(st.mode, OverlayMode::GoToSymbol);
        assert_eq!(st.symbols.len(), 2);
    }

    #[test]
    fn test_parse_quick_open_prefix_line_and_col() {
        assert_eq!(
            parse_quick_open_prefix(":42"),
            QuickAccessPrefix::GoToLine {
                line: Some(42),
                col: None,
                raw: "42",
            }
        );
        assert_eq!(
            parse_quick_open_prefix(":42:15"),
            QuickAccessPrefix::GoToLine {
                line: Some(42),
                col: Some(15),
                raw: "42:15",
            }
        );
        assert_eq!(
            parse_quick_open_prefix(":0:5"),
            QuickAccessPrefix::GoToLine {
                line: None,
                col: Some(5),
                raw: "0:5",
            }
        );
        assert_eq!(
            parse_file_line_col("src/main.rs:120:8"),
            ("src/main.rs", Some(120), Some(8))
        );
        assert_eq!(
            parse_file_line_col("src/main.rs:120"),
            ("src/main.rs", Some(120), None)
        );
    }

    #[test]
    fn test_parse_quick_open_prefix_all_modes() {
        assert_eq!(
            parse_quick_open_prefix(">format"),
            QuickAccessPrefix::Commands("format")
        );
        assert_eq!(
            parse_quick_open_prefix("@render"),
            QuickAccessPrefix::SymbolInEditor {
                group_by_kind: false,
                query: "render",
            }
        );
        assert_eq!(
            parse_quick_open_prefix("@:fn"),
            QuickAccessPrefix::SymbolInEditor {
                group_by_kind: true,
                query: "fn",
            }
        );
        assert_eq!(
            parse_quick_open_prefix("#OverlayState"),
            QuickAccessPrefix::WorkspaceSymbol("OverlayState")
        );
        assert_eq!(
            parse_quick_open_prefix("edt main.rs"),
            QuickAccessPrefix::OpenEditors("main.rs")
        );
        assert_eq!(
            parse_quick_open_prefix("view Explorer"),
            QuickAccessPrefix::OpenView("Explorer")
        );
        assert_eq!(
            parse_quick_open_prefix("term bash"),
            QuickAccessPrefix::Terminals("bash")
        );
        assert_eq!(parse_quick_open_prefix("?"), QuickAccessPrefix::Help(""));
        assert_eq!(
            parse_quick_open_prefix("overlays.rs"),
            QuickAccessPrefix::Files("overlays.rs")
        );
    }

    #[test]
    fn test_recent_commands_ordering() {
        let mut st = OverlayState::new();
        st.record_recent_command("file.save");
        st.record_recent_command("view.toggleSidebar");
        st.record_recent_command("file.save");
        assert_eq!(st.recent_commands, vec!["file.save", "view.toggleSidebar"]);

        let ranked = rank_commands(BUILTIN_COMMANDS, &st.recent_commands, "");
        assert_eq!(ranked[0].2.id, "file.save");
        assert_eq!(ranked[1].2.id, "view.toggleSidebar");

        let filtered = rank_commands(BUILTIN_COMMANDS, &st.recent_commands, "save");
        assert_eq!(filtered[0].2.id, "file.save");
    }

    #[test]
    fn test_parity_command_hook() {
        let mut st = OverlayState::new();
        assert!(st.take_parity_command().is_none());
        st.pending_parity_command = Some(OverlayParityCommand::ZoomIn);
        assert_eq!(st.take_parity_command(), Some(OverlayParityCommand::ZoomIn));
        assert!(st.take_parity_command().is_none());
    }

    #[test]
    fn test_responsive_overlay_size() {
        let small = compute_overlay_size(egui::Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(200.0, 200.0),
        ));
        assert_eq!(small, Vec2::new(260.0, 220.0));

        let mid = compute_overlay_size(egui::Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(500.0, 400.0),
        ));
        assert_eq!(mid, Vec2::new(468.0, 336.0));

        let large = compute_overlay_size(egui::Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(1920.0, 1080.0),
        ));
        assert_eq!(large, Vec2::new(620.0, 380.0));
    }

    #[test]
    fn test_group_symbols_by_kind() {
        let symbols = vec![
            ("struct AppState".to_string(), 10),
            ("fn render".to_string(), 25),
            ("enum OverlayMode".to_string(), 5),
            ("fn helper".to_string(), 40),
        ];
        let grouped = group_symbols_by_kind(&symbols, "");
        assert_eq!(grouped.len(), 4);
        assert_eq!(grouped[0].0, "Function");
        assert_eq!(grouped[1].0, "Function");
        assert_eq!(grouped[2].0, "Struct / Class");
        assert_eq!(grouped[3].0, "Enum");
    }

    #[test]
    fn theme_picker_groups_by_category_and_icon_theme_picker_works() {
        let groups = grouped_theme_items("");
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].0, "dark themes");
        assert_eq!(groups[1].0, "light themes");
        assert_eq!(groups[2].0, "high contrast themes");
        assert!(groups[2]
            .1
            .iter()
            .any(|(_, _, t)| t.label == "Dark High Contrast"));
        assert!(groups[2]
            .1
            .iter()
            .any(|(_, _, t)| t.label == "Light High Contrast"));

        let mut st = OverlayState::new();
        let dir = tempfile::tempdir().unwrap();
        st.open_icon_theme_picker(dir.path());
        assert_eq!(st.mode, OverlayMode::IconThemePicker);
        assert_eq!(st.active_icon_theme, FileIconTheme::Seti);
        st.selected_icon_theme = Some(FileIconTheme::Modern);
        assert_eq!(st.take_selected_icon_theme(), Some(FileIconTheme::Modern));
        assert!(st.take_selected_icon_theme().is_none());
    }

    #[test]
    fn palette_includes_chat_agent_parity_commands() {
        for expected in [
            "Chat: New Chat",
            "Chat: Find in Chat",
            "Chat: Next User Prompt",
            "Chat: Previous User Prompt",
            "Chat: Compact Context",
            "Chat: Chat History",
            "View: Focus on Comments View",
            "Help: Open Process Explorer",
            "Calls: Show Call Hierarchy",
            "Help: Report Issue...",
            "Edit Sessions: Store Working Changes",
            "Edit Sessions: Resume Edit Session",
        ] {
            assert!(
                BUILTIN_COMMANDS.iter().any(|c| c.label == expected),
                "missing command palette entry: {expected}"
            );
        }
        assert!(QUICK_ACCESS_VIEWS.contains(&"Comments"));
    }
}
