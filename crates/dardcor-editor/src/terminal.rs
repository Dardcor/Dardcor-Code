/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{icons::UiIcon, theme::ThemePalette};
use eframe::egui::{
    self, text::LayoutJob, Align2, Color32, CursorIcon, Event, FontId, Key, Pos2, Rect, Rounding,
    Sense, Stroke, TextFormat, Vec2,
};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

const SCROLLBACK_LINES: usize = 2000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum ShellProfile {
    Default,
    PowerShell,
    Cmd,
    GitBash,
    Bash,
}

impl ShellProfile {
    pub fn label(self) -> &'static str {
        match self {
            ShellProfile::Default => {
                #[cfg(windows)]
                {
                    "PowerShell"
                }
                #[cfg(not(windows))]
                {
                    "Default Shell"
                }
            }
            ShellProfile::PowerShell => "PowerShell",
            ShellProfile::Cmd => "Command Prompt",
            ShellProfile::GitBash => "Git Bash",
            ShellProfile::Bash => "Bash",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            ShellProfile::Default => {
                #[cfg(windows)]
                {
                    "pwsh"
                }
                #[cfg(not(windows))]
                {
                    "sh"
                }
            }
            ShellProfile::PowerShell => "pwsh",
            ShellProfile::Cmd => "cmd",
            ShellProfile::GitBash => "git-bash",
            ShellProfile::Bash => "bash",
        }
    }

    pub fn icon(self) -> UiIcon {
        match self {
            ShellProfile::Default => {
                #[cfg(windows)]
                {
                    UiIcon::TerminalPowershell
                }
                #[cfg(not(windows))]
                {
                    UiIcon::TerminalBash
                }
            }
            ShellProfile::PowerShell => UiIcon::TerminalPowershell,
            ShellProfile::Cmd => UiIcon::TerminalCmd,
            ShellProfile::GitBash => UiIcon::TerminalGitBash,
            ShellProfile::Bash => UiIcon::TerminalBash,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TermCellPos {
    pub row: u16,
    pub col: u16,
}

impl TermCellPos {
    fn ord_key(self) -> (u16, u16) {
        (self.row, self.col)
    }
}

pub enum TerminalViewportAction {
    OpenUrl(String),
    OpenFile {
        path: String,
        line: usize,
        col: usize,
    },
    CopyText(String),
    Paste(String),
    RunCommand(String),
    FreePort(u16),
    Rename,
    Clear,
    NewTerminal,
    Split,
    Restart,
    MoveToEditor,
    MoveToPanel,
    Kill,
    OpenFind,
    FocusSelf,
}

pub fn read_system_clipboard() -> Option<String> {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        const CF_UNICODETEXT: u32 = 13;
        #[link(name = "user32")]
        extern "system" {
            fn OpenClipboard(h_wnd_new_owner: *mut c_void) -> i32;
            fn GetClipboardData(u_format: u32) -> *mut c_void;
            fn CloseClipboard() -> i32;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
            fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        }
        unsafe {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return None;
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            let mut result = None;
            if !handle.is_null() {
                let ptr = GlobalLock(handle) as *const u16;
                if !ptr.is_null() {
                    let mut len = 0usize;
                    while *ptr.add(len) != 0 {
                        len += 1;
                    }
                    let slice = std::slice::from_raw_parts(ptr, len);
                    let txt = String::from_utf16_lossy(slice).replace("\r\n", "\n");
                    if !txt.is_empty() {
                        result = Some(txt);
                    }
                    GlobalUnlock(handle);
                }
            }
            CloseClipboard();
            result
        }
    }
    #[cfg(not(windows))]
    {
        for (prog, args) in [
            ("pbpaste", &[][..]),
            ("wl-paste", &["-n"][..]),
            ("xclip", &["-o", "-selection", "clipboard"][..]),
            ("xsel", &["--clipboard", "--output"][..]),
        ] {
            if let Ok(out) = std::process::Command::new(prog).args(args).output() {
                if out.status.success() {
                    let txt = String::from_utf8_lossy(&out.stdout).into_owned();
                    if !txt.is_empty() {
                        return Some(txt);
                    }
                }
            }
        }
        None
    }
}

pub struct TerminalFindParams<'a> {
    pub query: &'a str,
    pub case_sensitive: bool,
    pub active_match: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct TerminalFindOptions {
    pub case_sensitive: bool,
    pub regex: bool,
    pub whole_word: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TerminalSearchMatch {
    pub abs_row: usize,
    pub col_start: u16,
    pub col_end: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[allow(dead_code)]
pub enum TermCursorStyle {
    #[default]
    Block,
    Line,
    Underline,
    Outline,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CellRunStyle {
    pub fg: Color32,
    pub bold: bool,
    pub italic: bool,
    pub dim: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub hidden: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RowRenderRun {
    pub start_col: u16,
    pub col_span: u16,
    pub text: String,
    pub style: CellRunStyle,
    pub is_wide: bool,
}

fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn find_git_bash() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let mut candidates = vec![
            PathBuf::from("C:\\Program Files\\Git\\bin\\bash.exe"),
            PathBuf::from("C:\\Program Files (x86)\\Git\\bin\\bash.exe"),
        ];
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            candidates.push(PathBuf::from(local).join("Programs\\Git\\bin\\bash.exe"));
        }
        for p in candidates {
            if p.is_file() {
                return Some(p);
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn available_profiles() -> Vec<ShellProfile> {
    let mut profiles = Vec::new();
    #[cfg(windows)]
    {
        if find_in_path(&["pwsh.exe", "powershell.exe"]).is_some() {
            profiles.push(ShellProfile::PowerShell);
        }
        profiles.push(ShellProfile::Cmd);
        if find_git_bash().is_some() {
            profiles.push(ShellProfile::GitBash);
        }
        if find_in_path(&["bash.exe"]).is_some() {
            profiles.push(ShellProfile::Bash);
        }
    }
    #[cfg(not(windows))]
    {
        profiles.push(ShellProfile::Default);
        if Path::new("/bin/bash").is_file()
            || Path::new("/usr/bin/bash").is_file()
            || find_in_path(&["bash"]).is_some()
        {
            profiles.push(ShellProfile::Bash);
        }
        if find_in_path(&["pwsh"]).is_some() {
            profiles.push(ShellProfile::PowerShell);
        }
    }
    if profiles.is_empty() {
        profiles.push(ShellProfile::Default);
    }
    profiles
}

fn command_for_profile(profile: ShellProfile) -> CommandBuilder {
    match profile {
        ShellProfile::Default => {
            #[cfg(windows)]
            {
                if let Some(exe) = find_in_path(&["pwsh.exe", "powershell.exe"]) {
                    let mut cmd = CommandBuilder::new(exe);
                    cmd.arg("-NoLogo");
                    cmd
                } else {
                    CommandBuilder::new("cmd.exe")
                }
            }
            #[cfg(not(windows))]
            {
                CommandBuilder::new_default_prog()
            }
        }
        ShellProfile::PowerShell => {
            #[cfg(windows)]
            {
                let exe = find_in_path(&["pwsh.exe", "powershell.exe"])
                    .unwrap_or_else(|| PathBuf::from("powershell.exe"));
                let mut cmd = CommandBuilder::new(exe);
                cmd.arg("-NoLogo");
                cmd
            }
            #[cfg(not(windows))]
            {
                let mut cmd = CommandBuilder::new("pwsh");
                cmd.arg("-NoLogo");
                cmd
            }
        }
        ShellProfile::Cmd => {
            #[cfg(windows)]
            {
                CommandBuilder::new("cmd.exe")
            }
            #[cfg(not(windows))]
            {
                CommandBuilder::new_default_prog()
            }
        }
        ShellProfile::GitBash => {
            if let Some(path) = find_git_bash() {
                let mut cmd = CommandBuilder::new(path);
                cmd.arg("--login");
                cmd.arg("-i");
                cmd
            } else {
                CommandBuilder::new("bash")
            }
        }
        ShellProfile::Bash => {
            let exe = find_in_path(&["bash", "bash.exe"]).unwrap_or_else(|| PathBuf::from("bash"));
            CommandBuilder::new(exe)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellCommandMarker {
    pub abs_row: usize,
    pub exit_code: Option<i32>,
    pub command_started: bool,
    pub command_line: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalQuickFixAction {
    RunCommand(String),
    OpenUrl(String),
    FreePort(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalQuickFix {
    pub id: &'static str,
    pub label: String,
    pub action: TerminalQuickFixAction,
}

pub fn find_sticky_command(
    markers: &[ShellCommandMarker],
    top_abs_row: usize,
) -> Option<&ShellCommandMarker> {
    markers.iter().rev().find(|m| {
        m.abs_row < top_abs_row
            && m.command_line
                .as_deref()
                .is_some_and(|c| !c.trim().is_empty())
    })
}

fn extract_free_port_number(line: &str) -> Option<u16> {
    let lower = line.to_ascii_lowercase();
    let matches_pattern = lower.contains("address already in use")
        || lower.contains("unable to bind")
        || lower.contains("can't listen on port")
        || lower.contains("eaddrinuse");
    if !matches_pattern {
        return None;
    }
    for token in line.split_whitespace() {
        let candidate = token
            .rsplit(':')
            .next()
            .unwrap_or(token)
            .trim_matches(|c: char| !c.is_ascii_digit());
        if (4..=5).contains(&candidate.len()) {
            if let Ok(port) = candidate.parse::<u16>() {
                if port > 0 {
                    return Some(port);
                }
            }
        }
    }
    None
}

pub fn detect_terminal_quick_fixes(
    command_line: &str,
    output_lines: &[String],
    exit_code: Option<i32>,
) -> Vec<TerminalQuickFix> {
    let mut out = Vec::new();
    let trimmed_cmd = command_line.trim();
    let is_git = trimmed_cmd.contains("git");
    let is_git_push = trimmed_cmd.starts_with("git push") || trimmed_cmd.contains("git push");
    let is_error = exit_code.is_some_and(|c| c != 0);

    if is_git && is_error {
        if let Some(pos) = output_lines
            .iter()
            .position(|l| l.contains("most similar command"))
        {
            for sug in output_lines.iter().skip(pos + 1) {
                let candidate = sug.trim();
                if candidate.is_empty() {
                    continue;
                }
                let mut tokens = trimmed_cmd.split_whitespace();
                let _git = tokens.next();
                let _bad = tokens.next();
                let rest: Vec<&str> = tokens.collect();
                let mut rebuilt = format!("git {candidate}");
                if !rest.is_empty() {
                    rebuilt.push(' ');
                    rebuilt.push_str(&rest.join(" "));
                }
                out.push(TerminalQuickFix {
                    id: "Git Similar",
                    label: format!("Run `{rebuilt}`"),
                    action: TerminalQuickFixAction::RunCommand(rebuilt),
                });
                break;
            }
        }

        for line in output_lines {
            if let Some(start) = line.find("error: did you mean `--") {
                let after = &line[start + "error: did you mean `--".len()..];
                if let Some(end) = after.find('`') {
                    let flag = &after[..end];
                    if !flag.is_empty() {
                        let fixed =
                            trimmed_cmd.replace(&format!(" -{flag}"), &format!(" --{flag}"));
                        out.push(TerminalQuickFix {
                            id: "Git Two Dashes",
                            label: format!("Run `{fixed}`"),
                            action: TerminalQuickFixAction::RunCommand(fixed),
                        });
                        break;
                    }
                }
            }
        }
    }

    if is_git_push && is_error {
        for line in output_lines {
            if let Some(idx) = line.find("git push --set-upstream origin ") {
                let rest = line[idx + "git push --set-upstream origin ".len()..].trim();
                if let Some(branch) = rest.split_whitespace().next() {
                    let cmd = format!("git push --set-upstream origin {branch}");
                    out.push(TerminalQuickFix {
                        id: "Git Push Set Upstream",
                        label: format!("Run `{cmd}`"),
                        action: TerminalQuickFixAction::RunCommand(cmd),
                    });
                    break;
                }
            }
        }
    }

    if is_git
        && !is_error
        && output_lines
            .iter()
            .any(|l| l.contains("and can be fast-forwarded"))
    {
        out.push(TerminalQuickFix {
            id: "Git Fast Forward Pull",
            label: "Run `git pull`".to_string(),
            action: TerminalQuickFixAction::RunCommand("git pull".to_string()),
        });
    }

    if is_git_push && !is_error {
        for line in output_lines {
            if let Some(idx) = line.find("https://github.com/") {
                let candidate = line[idx..].split_whitespace().next().unwrap_or("");
                if candidate.contains("/pull/new/") {
                    out.push(TerminalQuickFix {
                        id: "Git Create Pr",
                        label: format!("Create PR ({candidate})"),
                        action: TerminalQuickFixAction::OpenUrl(candidate.to_string()),
                    });
                    break;
                }
            }
        }
    }

    if is_error {
        for line in output_lines {
            if let Some(port) = extract_free_port_number(line) {
                out.push(TerminalQuickFix {
                    id: "Free Port",
                    label: format!("Free port {port}"),
                    action: TerminalQuickFixAction::FreePort(port),
                });
                break;
            }
        }
    }

    out
}

pub struct Terminal {
    child: Box<dyn Child + Send + Sync>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Box<dyn MasterPty + Send>,
    screen: Arc<Mutex<vt100::Parser>>,
    exited: Arc<AtomicBool>,
    size: (u16, u16),
    scroll_offset: usize,
    profile: ShellProfile,
    selection: Option<(TermCellPos, TermCellPos)>,
    dragging_selection: bool,
    dragging_scrollbar: bool,
    pub cursor_style: TermCursorStyle,
    pub cursor_blinking: bool,
    pub badge_color: Option<Color32>,
    pub custom_icon: Option<String>,
    pub find_regex: bool,
    pub find_whole_word: bool,
    pub font_size: f32,
    pub line_height: f32,
    cursor_state: Arc<Mutex<Option<(TermCursorStyle, bool)>>>,
    command_markers: Arc<Mutex<Vec<ShellCommandMarker>>>,
}

pub fn ansi_color_with_palette(
    color: vt100::Color,
    fallback: Color32,
    ansi16: &[Color32; 16],
    bold: bool,
) -> Color32 {
    match color {
        vt100::Color::Default => fallback,
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(raw_idx) => {
            let idx = if bold && raw_idx < 8 {
                raw_idx + 8
            } else {
                raw_idx
            };
            match idx {
                0..=15 => ansi16[idx as usize],
                16..=231 => {
                    let n = idx - 16;
                    let r = (n / 36) * 51;
                    let g = ((n % 36) / 6) * 51;
                    let b = (n % 6) * 51;
                    Color32::from_rgb(r, g, b)
                }
                232..=255 => {
                    let v = 8 + (idx - 232) * 10;
                    Color32::from_rgb(v, v, v)
                }
            }
        }
    }
}

pub fn ansi_color(color: vt100::Color, fallback: Color32, dark: bool, bold: bool) -> Color32 {
    match color {
        vt100::Color::Default => fallback,
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
        vt100::Color::Idx(raw_idx) => {
            let idx = if bold && raw_idx < 8 {
                raw_idx + 8
            } else {
                raw_idx
            };
            match idx {
                0..=15 => {
                    if dark {
                        match idx {
                            0 => Color32::from_rgb(0, 0, 0),
                            1 => Color32::from_rgb(205, 49, 49),
                            2 => Color32::from_rgb(13, 188, 121),
                            3 => Color32::from_rgb(229, 229, 16),
                            4 => Color32::from_rgb(36, 114, 200),
                            5 => Color32::from_rgb(188, 63, 188),
                            6 => Color32::from_rgb(17, 168, 205),
                            7 => Color32::from_rgb(229, 229, 229),
                            8 => Color32::from_rgb(102, 102, 102),
                            9 => Color32::from_rgb(241, 76, 76),
                            10 => Color32::from_rgb(35, 209, 139),
                            11 => Color32::from_rgb(245, 245, 67),
                            12 => Color32::from_rgb(59, 142, 234),
                            13 => Color32::from_rgb(214, 112, 214),
                            14 => Color32::from_rgb(41, 184, 219),
                            _ => Color32::from_rgb(229, 229, 229),
                        }
                    } else {
                        match idx {
                            0 => Color32::from_rgb(0, 0, 0),
                            1 => Color32::from_rgb(205, 49, 49),
                            2 => Color32::from_rgb(16, 124, 16),
                            3 => Color32::from_rgb(148, 152, 0),
                            4 => Color32::from_rgb(4, 81, 165),
                            5 => Color32::from_rgb(188, 5, 188),
                            6 => Color32::from_rgb(5, 152, 188),
                            7 => Color32::from_rgb(85, 85, 85),
                            8 => Color32::from_rgb(102, 102, 102),
                            9 => Color32::from_rgb(205, 49, 49),
                            10 => Color32::from_rgb(20, 206, 20),
                            11 => Color32::from_rgb(181, 186, 0),
                            12 => Color32::from_rgb(4, 81, 165),
                            13 => Color32::from_rgb(188, 5, 188),
                            14 => Color32::from_rgb(5, 152, 188),
                            _ => Color32::from_rgb(165, 165, 165),
                        }
                    }
                }
                16..=231 => {
                    let n = idx - 16;
                    let r = (n / 36) * 51;
                    let g = ((n % 36) / 6) * 51;
                    let b = (n % 6) * 51;
                    Color32::from_rgb(r, g, b)
                }
                232..=255 => {
                    let v = (idx - 232) * 10 + 8;
                    Color32::from_rgb(v, v, v)
                }
            }
        }
    }
}

fn safe_set_scrollback(parser: &mut vt100::Parser, requested: usize) -> usize {
    parser.set_scrollback(requested.min(SCROLLBACK_LINES));
    parser.screen().scrollback()
}

fn char_display_width(c: char) -> usize {
    let u = c as u32;
    if u == 0
        || (0x0300..=0x036F).contains(&u)
        || (0x1AB0..=0x1AFF).contains(&u)
        || (0x1DC0..=0x1DFF).contains(&u)
        || (0x200B..=0x200D).contains(&u)
        || (0x20D0..=0x20FF).contains(&u)
        || (0xFE00..=0xFE0F).contains(&u)
        || (0xFE20..=0xFE2F).contains(&u)
    {
        return 0;
    }
    if (0x1100..=0x115F).contains(&u)
        || (0x2329..=0x232A).contains(&u)
        || (0x2E80..=0x303E).contains(&u)
        || (0x3040..=0xA4CF).contains(&u)
        || (0xAC00..=0xD7A3).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE10..=0xFE19).contains(&u)
        || (0xFE30..=0xFE6F).contains(&u)
        || (0xFF00..=0xFF60).contains(&u)
        || (0xFFE0..=0xFFE6).contains(&u)
        || (0x1F300..=0x1FAFF).contains(&u)
        || (0x20000..=0x2FFFD).contains(&u)
        || (0x30000..=0x3FFFD).contains(&u)
    {
        return 2;
    }
    1
}

fn str_display_width(s: &str) -> usize {
    s.chars().map(char_display_width).sum()
}

pub fn contrast_fg_for_bg(bg: Color32) -> Color32 {
    let lum = 0.299 * (bg.r() as f32) + 0.587 * (bg.g() as f32) + 0.114 * (bg.b() as f32);
    if lum > 140.0 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

pub fn build_run_text_format(font: FontId, style: CellRunStyle, term_bg: Color32) -> TextFormat {
    let mut fg = style.fg;
    if style.dim {
        let r = ((fg.r() as u16 * 55 + term_bg.r() as u16 * 45) / 100) as u8;
        let g = ((fg.g() as u16 * 55 + term_bg.g() as u16 * 45) / 100) as u8;
        let b = ((fg.b() as u16 * 55 + term_bg.b() as u16 * 45) / 100) as u8;
        fg = Color32::from_rgb(r, g, b);
    }
    if style.hidden {
        fg = Color32::TRANSPARENT;
    }
    let mut fmt = TextFormat::simple(font, fg);
    fmt.italics = style.italic;
    if style.underline {
        fmt.underline = Stroke::new(1.0_f32, fg);
    }
    if style.strikethrough {
        fmt.strikethrough = Stroke::new(1.0_f32, fg);
    }
    fmt
}

pub fn collect_row_runs(
    scr: &vt100::Screen,
    r: u16,
    cols: u16,
    term_fg: Color32,
    term_bg: Color32,
    dark: bool,
    hovered_link: Option<(usize, usize)>,
) -> Vec<RowRenderRun> {
    let default_ansi = if dark {
        [
            Color32::from_rgb(0, 0, 0),
            Color32::from_rgb(205, 49, 49),
            Color32::from_rgb(13, 188, 121),
            Color32::from_rgb(229, 229, 16),
            Color32::from_rgb(36, 114, 200),
            Color32::from_rgb(188, 63, 188),
            Color32::from_rgb(17, 168, 205),
            Color32::from_rgb(229, 229, 229),
            Color32::from_rgb(102, 102, 102),
            Color32::from_rgb(241, 76, 76),
            Color32::from_rgb(35, 209, 139),
            Color32::from_rgb(245, 245, 67),
            Color32::from_rgb(59, 142, 234),
            Color32::from_rgb(214, 112, 214),
            Color32::from_rgb(41, 184, 219),
            Color32::from_rgb(229, 229, 229),
        ]
    } else {
        [
            Color32::from_rgb(0, 0, 0),
            Color32::from_rgb(205, 49, 49),
            Color32::from_rgb(16, 124, 16),
            Color32::from_rgb(148, 152, 0),
            Color32::from_rgb(4, 81, 165),
            Color32::from_rgb(188, 5, 188),
            Color32::from_rgb(5, 152, 188),
            Color32::from_rgb(85, 85, 85),
            Color32::from_rgb(102, 102, 102),
            Color32::from_rgb(205, 49, 49),
            Color32::from_rgb(20, 206, 20),
            Color32::from_rgb(181, 186, 0),
            Color32::from_rgb(4, 81, 165),
            Color32::from_rgb(188, 5, 188),
            Color32::from_rgb(5, 152, 188),
            Color32::from_rgb(165, 165, 165),
        ]
    };
    collect_row_runs_with_palette(scr, r, cols, term_fg, term_bg, &default_ansi, hovered_link)
}

pub fn collect_row_runs_with_palette(
    scr: &vt100::Screen,
    r: u16,
    cols: u16,
    term_fg: Color32,
    term_bg: Color32,
    ansi16: &[Color32; 16],
    hovered_link: Option<(usize, usize)>,
) -> Vec<RowRenderRun> {
    let mut runs = Vec::new();
    let mut cur_start = 0u16;
    let mut cur_span = 0u16;
    let mut cur_text = String::new();
    let mut cur_style: Option<CellRunStyle> = None;

    let flush = |runs: &mut Vec<RowRenderRun>,
                 start: u16,
                 span: &mut u16,
                 txt: &mut String,
                 st: &mut Option<CellRunStyle>| {
        if let Some(style) = st.take() {
            if !style.underline && !style.strikethrough {
                let trimmed_len = txt.trim_end_matches(' ').len();
                if trimmed_len < txt.len() {
                    let removed = txt[trimmed_len..].chars().count() as u16;
                    txt.truncate(trimmed_len);
                    *span = span.saturating_sub(removed);
                }
            }
            if !txt.is_empty() {
                runs.push(RowRenderRun {
                    start_col: start,
                    col_span: *span,
                    text: std::mem::take(txt),
                    style,
                    is_wide: false,
                });
            }
        }
        *span = 0;
        txt.clear();
    };

    for c in 0..cols {
        let Some(cell) = scr.cell(r, c) else {
            flush(
                &mut runs,
                cur_start,
                &mut cur_span,
                &mut cur_text,
                &mut cur_style,
            );
            continue;
        };
        if cell.is_wide_continuation() {
            continue;
        }
        let ch = cell.contents();
        let ul_link = hovered_link.is_some_and(|(ls, le)| (c as usize) >= ls && (c as usize) < le);
        if ch.is_empty() || ch == " " {
            if let Some(st) = cur_style {
                if !cur_text.is_empty() && !st.underline && !st.strikethrough && !ul_link {
                    cur_text.push(' ');
                    cur_span = cur_span.saturating_add(1);
                    continue;
                }
            }
            flush(
                &mut runs,
                cur_start,
                &mut cur_span,
                &mut cur_text,
                &mut cur_style,
            );
            continue;
        }
        let mut fg = ansi_color_with_palette(cell.fgcolor(), term_fg, ansi16, cell.bold());
        if cell.inverse() {
            fg = ansi_color_with_palette(cell.bgcolor(), term_bg, ansi16, false);
        }
        let style = CellRunStyle {
            fg,
            bold: cell.bold(),
            italic: cell.italic(),
            dim: false,
            underline: cell.underline() || ul_link,
            strikethrough: false,
            hidden: false,
        };
        let disp_w = str_display_width(&ch);
        let is_wide = cell.is_wide() || disp_w > 1;
        if is_wide {
            flush(
                &mut runs,
                cur_start,
                &mut cur_span,
                &mut cur_text,
                &mut cur_style,
            );
            let span_cols = if cell.is_wide() {
                2
            } else {
                disp_w.max(1) as u16
            };
            runs.push(RowRenderRun {
                start_col: c,
                col_span: span_cols,
                text: ch,
                style,
                is_wide: true,
            });
            continue;
        }
        if cur_style == Some(style) {
            cur_text.push_str(&ch);
            cur_span = cur_span.saturating_add(1);
        } else {
            flush(
                &mut runs,
                cur_start,
                &mut cur_span,
                &mut cur_text,
                &mut cur_style,
            );
            cur_start = c;
            cur_span = 1;
            cur_text.push_str(&ch);
            cur_style = Some(style);
        }
    }
    flush(
        &mut runs,
        cur_start,
        &mut cur_span,
        &mut cur_text,
        &mut cur_style,
    );
    runs
}

#[allow(clippy::too_many_arguments)]
fn render_screen_layout(
    parser: &mut vt100::Parser,
    scroll_offset: usize,
    default_fg: Color32,
    default_bg: Color32,
    cursor_accent: Color32,
    dark: bool,
    focused: bool,
    blink_on: bool,
) -> LayoutJob {
    let active_scroll = safe_set_scrollback(parser, scroll_offset);
    let scr = parser.screen();
    let (rows, cols) = scr.size();
    let (cur_row, cur_col) = scr.cursor_position();
    let show_cursor = active_scroll == 0 && !scr.hide_cursor();

    let mut job = LayoutJob::default();
    let font = FontId::monospace(13.5);
    let [ar, ag, ab, _] = cursor_accent.to_srgba_unmultiplied();
    let cursor_solid = Color32::from_rgb(ar, ag, ab);
    let cursor_dim = Color32::from_rgba_unmultiplied(ar, ag, ab, 72);

    for r in 0..rows {
        let mut line_empty_tail = cols;
        while line_empty_tail > 0 {
            if let Some(cell) = scr.cell(r, line_empty_tail - 1) {
                let plain_empty = (cell.contents().is_empty() || cell.contents() == " ")
                    && cell.bgcolor() == vt100::Color::Default
                    && !cell.inverse()
                    && !cell.underline();
                if plain_empty {
                    line_empty_tail -= 1;
                    continue;
                }
            }
            break;
        }
        if show_cursor && r == cur_row {
            line_empty_tail = line_empty_tail.max((cur_col + 1).min(cols));
        }

        for c in 0..line_empty_tail {
            let is_cursor_cell = show_cursor && r == cur_row && c == cur_col;
            if let Some(cell) = scr.cell(r, c) {
                if cell.is_wide_continuation() {
                    continue;
                }
                let ch = cell.contents();
                let text = if ch.is_empty() { " " } else { ch.as_str() };
                let mut fg = ansi_color(cell.fgcolor(), default_fg, dark, cell.bold());
                let mut has_bg = cell.bgcolor() != vt100::Color::Default;
                let mut bg = if has_bg {
                    ansi_color(cell.bgcolor(), default_bg, dark, false)
                } else {
                    default_bg
                };

                if cell.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                    has_bg = true;
                }

                let mut fmt = TextFormat::simple(font.clone(), fg);
                if has_bg {
                    fmt.background = bg;
                }
                if cell.italic() {
                    fmt.italics = true;
                }
                if cell.underline() {
                    fmt.underline = Stroke::new(1.0_f32, fg);
                }
                if is_cursor_cell {
                    if focused && blink_on {
                        fmt.background = cursor_solid;
                        fmt.color = contrast_fg_for_bg(cursor_solid);
                    } else {
                        fmt.background = cursor_dim;
                        fmt.underline = Stroke::new(1.2_f32, cursor_solid);
                    }
                }
                job.append(text, 0.0, fmt);
            } else if is_cursor_cell {
                let mut fmt = TextFormat::simple(font.clone(), contrast_fg_for_bg(cursor_solid));
                fmt.background = if focused && blink_on {
                    cursor_solid
                } else {
                    cursor_dim
                };
                job.append(" ", 0.0, fmt);
            }
        }
        if r + 1 < rows {
            job.append("\n", 0.0, TextFormat::simple(font.clone(), default_fg));
        }
    }
    job
}

fn screen_visible_text(parser: &mut vt100::Parser, scroll_offset: usize) -> String {
    let clamped = safe_set_scrollback(parser, scroll_offset);
    let (rows, cols) = parser.screen().size();
    let expanded = clamped > rows as usize;
    if expanded {
        parser.set_size(clamped.min(u16::MAX as usize) as u16, cols);
        let _ = safe_set_scrollback(parser, clamped);
    }
    let scr = parser.screen();
    let mut lines: Vec<String> = Vec::with_capacity(rows as usize);
    for r in 0..rows {
        lines.push(row_plain_text(scr, r, cols));
    }
    if expanded {
        parser.set_size(rows, cols);
        let _ = safe_set_scrollback(parser, clamped);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

fn row_plain_text(scr: &vt100::Screen, row: u16, cols: u16) -> String {
    let mut row_str = String::with_capacity(cols as usize);
    for c in 0..cols {
        if let Some(cell) = scr.cell(row, c) {
            if cell.is_wide_continuation() {
                continue;
            }
            let ch = cell.contents();
            if ch.is_empty() {
                row_str.push(' ');
            } else {
                row_str.push_str(&ch);
            }
        } else {
            row_str.push(' ');
        }
    }
    row_str.trim_end().to_string()
}

#[allow(dead_code)]
pub fn encode_key_event(event: &Event) -> Option<Vec<u8>> {
    encode_key_event_ext(event, false, false)
}

fn alt_char_for_key(key: Key, shift: bool) -> Option<u8> {
    let ch = match key {
        Key::A => b'a',
        Key::B => b'b',
        Key::C => b'c',
        Key::D => b'd',
        Key::E => b'e',
        Key::F => b'f',
        Key::G => b'g',
        Key::H => b'h',
        Key::I => b'i',
        Key::J => b'j',
        Key::K => b'k',
        Key::L => b'l',
        Key::M => b'm',
        Key::N => b'n',
        Key::O => b'o',
        Key::P => b'p',
        Key::Q => b'q',
        Key::R => b'r',
        Key::S => b's',
        Key::T => b't',
        Key::U => b'u',
        Key::V => b'v',
        Key::W => b'w',
        Key::X => b'x',
        Key::Y => b'y',
        Key::Z => b'z',
        Key::Num0 => b'0',
        Key::Num1 => b'1',
        Key::Num2 => b'2',
        Key::Num3 => b'3',
        Key::Num4 => b'4',
        Key::Num5 => b'5',
        Key::Num6 => b'6',
        Key::Num7 => b'7',
        Key::Num8 => b'8',
        Key::Num9 => b'9',
        Key::Space => b' ',
        Key::Minus => b'-',
        Key::Equals => b'=',
        Key::OpenBracket => b'[',
        Key::CloseBracket => b']',
        Key::Backslash => b'\\',
        Key::Semicolon => b';',
        Key::Quote => b'\'',
        Key::Comma => b',',
        Key::Period => b'.',
        Key::Slash => b'/',
        Key::Backtick => b'`',
        _ => return None,
    };
    if shift && ch.is_ascii_lowercase() {
        Some(ch.to_ascii_uppercase())
    } else {
        Some(ch)
    }
}

fn encode_modified_fn_key(key: Key, modifiers: &egui::Modifiers) -> Option<Vec<u8>> {
    let mod_code = 1
        + usize::from(modifiers.shift)
        + if modifiers.alt { 2 } else { 0 }
        + if modifiers.ctrl { 4 } else { 0 };
    if mod_code == 1 {
        return None;
    }
    let seq = match key {
        Key::F1 => format!("\x1b[1;{mod_code}P"),
        Key::F2 => format!("\x1b[1;{mod_code}Q"),
        Key::F3 => format!("\x1b[1;{mod_code}R"),
        Key::F4 => format!("\x1b[1;{mod_code}S"),
        Key::F5 => format!("\x1b[15;{mod_code}~"),
        Key::F6 => format!("\x1b[17;{mod_code}~"),
        Key::F7 => format!("\x1b[18;{mod_code}~"),
        Key::F8 => format!("\x1b[19;{mod_code}~"),
        Key::F9 => format!("\x1b[20;{mod_code}~"),
        Key::F10 => format!("\x1b[21;{mod_code}~"),
        Key::F11 => format!("\x1b[23;{mod_code}~"),
        Key::F12 => format!("\x1b[24;{mod_code}~"),
        _ => return None,
    };
    Some(seq.into_bytes())
}

pub fn encode_sgr_mouse(button: u8, col: u16, row: u16, pressed: bool) -> Vec<u8> {
    let suffix = if pressed { 'M' } else { 'm' };
    format!("\x1b[<{};{};{}{}", button, col + 1, row + 1, suffix).into_bytes()
}

pub fn parse_decscusr(seq: &[u8]) -> Option<(TermCursorStyle, bool)> {
    if !seq.starts_with(b"\x1b[") || !seq.ends_with(b" q") {
        return None;
    }
    let mid = &seq[2..seq.len() - 2];
    let code = if mid.is_empty() {
        1u8
    } else {
        std::str::from_utf8(mid).ok()?.parse::<u8>().ok()?
    };
    match code {
        0 | 1 => Some((TermCursorStyle::Block, true)),
        2 => Some((TermCursorStyle::Block, false)),
        3 => Some((TermCursorStyle::Underline, true)),
        4 => Some((TermCursorStyle::Underline, false)),
        5 => Some((TermCursorStyle::Line, true)),
        6 => Some((TermCursorStyle::Line, false)),
        _ => None,
    }
}

fn scan_decscusr_in_stream(buf: &[u8]) -> Option<(TermCursorStyle, bool)> {
    let mut found = None;
    let mut i = 0;
    while i + 3 < buf.len() {
        if buf[i] == 0x1b && buf[i + 1] == b'[' {
            let mut j = i + 2;
            while j < buf.len() && buf[j].is_ascii_digit() {
                j += 1;
            }
            if j + 1 < buf.len() && buf[j] == b' ' && buf[j + 1] == b'q' {
                if let Some(parsed) = parse_decscusr(&buf[i..=j + 1]) {
                    found = Some(parsed);
                }
                i = j + 2;
                continue;
            }
        }
        i += 1;
    }
    found
}

pub fn encode_key_event_ext(
    event: &Event,
    app_cursor: bool,
    bracketed_paste: bool,
) -> Option<Vec<u8>> {
    match event {
        Event::Paste(text) => {
            if text.is_empty() {
                None
            } else if bracketed_paste {
                let mut out = Vec::with_capacity(text.len() + 12);
                out.extend_from_slice(b"\x1b[200~");
                out.extend_from_slice(text.as_bytes());
                out.extend_from_slice(b"\x1b[201~");
                Some(out)
            } else {
                Some(text.as_bytes().to_vec())
            }
        }
        Event::Text(text) => {
            if text.is_empty() || text.bytes().all(|b| b < 0x20 || b == 0x7f) {
                None
            } else {
                Some(text.as_bytes().to_vec())
            }
        }
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            if let Some(fn_bytes) = encode_modified_fn_key(*key, modifiers) {
                return Some(fn_bytes);
            }
            if modifiers.ctrl && !modifiers.alt {
                if modifiers.shift && matches!(key, Key::C | Key::V) {
                    return None;
                }
                if !modifiers.shift && matches!(key, Key::V) {
                    return None;
                }
                if matches!(key, Key::Backspace) {
                    return Some(vec![0x17]);
                }
                if matches!(key, Key::Space) {
                    return Some(vec![0x00]);
                }
                let ctrl_byte = match key {
                    Key::A => Some(0x01),
                    Key::B => Some(0x02),
                    Key::C => Some(0x03),
                    Key::D => Some(0x04),
                    Key::E => Some(0x05),
                    Key::F => Some(0x06),
                    Key::G => Some(0x07),
                    Key::H => Some(0x08),
                    Key::I => Some(0x09),
                    Key::J => Some(0x0a),
                    Key::K => Some(0x0b),
                    Key::L => Some(0x0c),
                    Key::M => Some(0x0d),
                    Key::N => Some(0x0e),
                    Key::O => Some(0x0f),
                    Key::P => Some(0x10),
                    Key::Q => Some(0x11),
                    Key::R => Some(0x12),
                    Key::S => Some(0x13),
                    Key::T => Some(0x14),
                    Key::U => Some(0x15),
                    Key::W => Some(0x17),
                    Key::X => Some(0x18),
                    Key::Y => Some(0x19),
                    Key::Z => Some(0x1a),
                    Key::OpenBracket => Some(0x1b),
                    Key::Backslash => Some(0x1c),
                    Key::CloseBracket => Some(0x1d),
                    _ => None,
                };
                if let Some(b) = ctrl_byte {
                    return Some(vec![b]);
                }
                match key {
                    Key::ArrowUp => return Some(b"\x1b[1;5A".to_vec()),
                    Key::ArrowDown => return Some(b"\x1b[1;5B".to_vec()),
                    Key::ArrowRight => return Some(b"\x1b[1;5C".to_vec()),
                    Key::ArrowLeft => return Some(b"\x1b[1;5D".to_vec()),
                    _ => {}
                }
            }
            if modifiers.alt && !modifiers.ctrl {
                match key {
                    Key::ArrowLeft => return Some(b"\x1bb".to_vec()),
                    Key::ArrowRight => return Some(b"\x1bf".to_vec()),
                    Key::ArrowUp => return Some(b"\x1b[1;3A".to_vec()),
                    Key::ArrowDown => return Some(b"\x1b[1;3B".to_vec()),
                    Key::Home => return Some(b"\x1b[1;3H".to_vec()),
                    Key::End => return Some(b"\x1b[1;3F".to_vec()),
                    Key::Delete => return Some(b"\x1b[3;3~".to_vec()),
                    Key::Backspace => return Some(vec![0x1b, 0x7f]),
                    _ => {
                        if let Some(ch) = alt_char_for_key(*key, modifiers.shift) {
                            return Some(vec![0x1b, ch]);
                        }
                    }
                }
            }
            if modifiers.shift && !modifiers.ctrl && !modifiers.alt {
                match key {
                    Key::ArrowUp => return Some(b"\x1b[1;2A".to_vec()),
                    Key::ArrowDown => return Some(b"\x1b[1;2B".to_vec()),
                    Key::ArrowRight => return Some(b"\x1b[1;2C".to_vec()),
                    Key::ArrowLeft => return Some(b"\x1b[1;2D".to_vec()),
                    _ => {}
                }
            }
            match key {
                Key::Tab => {
                    if modifiers.shift {
                        Some(b"\x1b[Z".to_vec())
                    } else {
                        Some(b"\t".to_vec())
                    }
                }
                Key::Enter => Some(b"\r".to_vec()),
                Key::Backspace => Some(vec![0x7f]),
                Key::Escape => Some(vec![0x1b]),
                Key::ArrowUp => Some(if app_cursor { b"\x1bOA" } else { b"\x1b[A" }.to_vec()),
                Key::ArrowDown => Some(if app_cursor { b"\x1bOB" } else { b"\x1b[B" }.to_vec()),
                Key::ArrowRight => Some(if app_cursor { b"\x1bOC" } else { b"\x1b[C" }.to_vec()),
                Key::ArrowLeft => Some(if app_cursor { b"\x1bOD" } else { b"\x1b[D" }.to_vec()),
                Key::Home => Some(if app_cursor { b"\x1bOH" } else { b"\x1b[H" }.to_vec()),
                Key::End => Some(if app_cursor { b"\x1bOF" } else { b"\x1b[F" }.to_vec()),
                Key::PageUp => Some(b"\x1b[5~".to_vec()),
                Key::PageDown => Some(b"\x1b[6~".to_vec()),
                Key::Insert => Some(b"\x1b[2~".to_vec()),
                Key::Delete => Some(b"\x1b[3~".to_vec()),
                Key::F1 => Some(b"\x1bOP".to_vec()),
                Key::F2 => Some(b"\x1bOQ".to_vec()),
                Key::F3 => Some(b"\x1bOR".to_vec()),
                Key::F4 => Some(b"\x1bOS".to_vec()),
                Key::F5 => Some(b"\x1b[15~".to_vec()),
                Key::F6 => Some(b"\x1b[17~".to_vec()),
                Key::F7 => Some(b"\x1b[18~".to_vec()),
                Key::F8 => Some(b"\x1b[19~".to_vec()),
                Key::F9 => Some(b"\x1b[20~".to_vec()),
                Key::F10 => Some(b"\x1b[21~".to_vec()),
                Key::F11 => Some(b"\x1b[23~".to_vec()),
                Key::F12 => Some(b"\x1b[24~".to_vec()),
                _ => None,
            }
        }
        _ => None,
    }
}

fn is_extensionless_filename(name: &str) -> bool {
    matches!(
        name,
        "Makefile"
            | "GNUmakefile"
            | "Dockerfile"
            | "Containerfile"
            | "Rakefile"
            | "Gemfile"
            | "Procfile"
            | "Justfile"
            | "Vagrantfile"
            | "Jenkinsfile"
            | "Brewfile"
            | "README"
            | "LICENSE"
            | "CHANGELOG"
    )
}

fn is_path_like_token(token: &str) -> bool {
    if token.len() < 2 {
        return false;
    }
    if token.starts_with("http://") || token.starts_with("https://") || token.starts_with("file://")
    {
        return false;
    }
    let (base, _, _) = split_path_line_col(token);
    let file_name = base.rsplit(['/', '\\']).next().unwrap_or(base.as_str());
    if is_extensionless_filename(file_name) {
        return true;
    }
    if (base.contains('/') || base.contains('\\'))
        && !base
            .chars()
            .all(|c| c.is_ascii_digit() || c == '/' || c == '\\')
        && !base.ends_with('/')
        && !base.ends_with('\\')
    {
        return base.contains('.')
            || base.split(['/', '\\']).filter(|s| !s.is_empty()).count() >= 2;
    }
    false
}

fn find_link_at_col(line: &str, col: usize) -> Option<(usize, usize, String, bool)> {
    let mut chars: Vec<(usize, usize, char)> = Vec::new();
    let mut disp_col = 0usize;
    for (byte_idx, ch) in line.char_indices() {
        chars.push((byte_idx, disp_col, ch));
        disp_col += char_display_width(ch);
    }
    if chars.is_empty() || col >= disp_col {
        return None;
    }
    let mut hit_idx = None;
    for (i, &(_, dc, ch)) in chars.iter().enumerate() {
        let w = char_display_width(ch);
        if col >= dc && col < dc + w.max(1) {
            hit_idx = Some(i);
            break;
        }
    }
    let idx = hit_idx?;
    let is_sep = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '[' | ']');
    if is_sep(chars[idx].2) {
        return None;
    }
    let mut start_i = idx;
    while start_i > 0 && !is_sep(chars[start_i - 1].2) {
        start_i -= 1;
    }
    let mut end_i = idx + 1;
    while end_i < chars.len() && !is_sep(chars[end_i].2) {
        end_i += 1;
    }
    let b_start = chars[start_i].0;
    let b_end = if end_i < chars.len() {
        chars[end_i].0
    } else {
        line.len()
    };
    let mut token = &line[b_start..b_end];
    let mut start_col = chars[start_i].1;
    while let Some(first) = token.chars().next() {
        if matches!(first, '(' | '[' | '"' | '\'' | '<') {
            start_col += char_display_width(first);
            token = &token[first.len_utf8()..];
        } else {
            break;
        }
    }
    while let Some(last) = token.chars().next_back() {
        if matches!(last, ',' | '.' | ';' | '"' | '\'' | '>' | ']') {
            token = &token[..token.len() - last.len_utf8()];
        } else if last == ')' {
            let prefix = &token[..token.len() - 1];
            if !prefix.contains('(') {
                token = prefix;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    if token.is_empty() {
        return None;
    }
    let end_col = start_col + str_display_width(token);
    if col < start_col || col >= end_col {
        return None;
    }
    if token.starts_with("http://") || token.starts_with("https://") || token.starts_with("file://")
    {
        return Some((start_col, end_col, token.to_string(), true));
    }
    if is_path_like_token(token) {
        return Some((start_col, end_col, token.to_string(), false));
    }
    None
}

fn split_path_line_col(token: &str) -> (String, usize, usize) {
    if let Some(stripped) = token.strip_suffix(')') {
        if let Some(open_idx) = stripped.rfind('(') {
            let base = &stripped[..open_idx];
            let inside = &stripped[open_idx + 1..];
            if let Some((l_str, c_str)) = inside.split_once(',') {
                if let (Ok(l), Ok(c)) =
                    (l_str.trim().parse::<usize>(), c_str.trim().parse::<usize>())
                {
                    if !base.is_empty() {
                        return (base.to_string(), l, c);
                    }
                }
            } else if let Ok(l) = inside.trim().parse::<usize>() {
                if !base.is_empty() {
                    return (base.to_string(), l, 1);
                }
            }
        }
    }
    let mut parts = token.rsplitn(3, ':');
    let p1 = parts.next().unwrap_or("");
    let p2 = parts.next();
    let p3 = parts.next();
    if let (Ok(c), Some(l_str), Some(rest)) = (p1.parse::<usize>(), p2, p3) {
        if let Ok(l) = l_str.parse::<usize>() {
            return (rest.to_string(), l, c);
        }
    }
    if let (Ok(l), Some(rest)) = (p1.parse::<usize>(), p2) {
        let base = if let Some(prefix) = p3 {
            format!("{prefix}:{rest}")
        } else {
            rest.to_string()
        };
        return (base, l, 1);
    }
    (token.to_string(), 1, 1)
}

fn escape_regex_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for c in s.chars() {
        if matches!(
            c,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub fn find_matches_in_parser(
    parser: &mut vt100::Parser,
    query: &str,
    opts: TerminalFindOptions,
) -> Vec<TerminalSearchMatch> {
    let mut out = Vec::new();
    if query.is_empty() {
        return out;
    }
    let base = if opts.regex {
        query.to_string()
    } else {
        escape_regex_literal(query)
    };
    let pattern = if opts.whole_word {
        format!(r"\b(?:{base})\b")
    } else {
        base
    };
    let Ok(matcher) = grep_regex::RegexMatcherBuilder::new()
        .case_insensitive(!opts.case_sensitive)
        .build(&pattern)
    else {
        return out;
    };

    let prev_scroll = parser.screen().scrollback();
    let max_sb = safe_set_scrollback(parser, SCROLLBACK_LINES);
    let (orig_rows, cols) = parser.screen().size();
    let total_rows = max_sb + orig_rows as usize;
    let expanded_rows = total_rows.min(u16::MAX as usize) as u16;
    if max_sb > orig_rows as usize {
        parser.set_size(expanded_rows, cols);
    }
    let _ = safe_set_scrollback(parser, max_sb);

    for abs_row in 0..total_rows.min(expanded_rows as usize) {
        let line = row_plain_text(parser.screen(), abs_row as u16, cols);
        if line.is_empty() {
            continue;
        }
        let _ = grep_matcher::Matcher::find_iter(&matcher, line.as_bytes(), |m| {
            if m.start() < m.end()
                && line.is_char_boundary(m.start())
                && line.is_char_boundary(m.end())
            {
                let col_start = str_display_width(&line[..m.start()]) as u16;
                let col_end = str_display_width(&line[..m.end()]) as u16;
                out.push(TerminalSearchMatch {
                    abs_row,
                    col_start,
                    col_end,
                });
            }
            out.len() < 10_000
        });
    }
    if max_sb > orig_rows as usize {
        parser.set_size(orig_rows, cols);
    }
    let _ = safe_set_scrollback(parser, prev_scroll);
    out
}

#[allow(dead_code)]
fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

#[allow(dead_code)]
pub fn screen_visible_html(
    parser: &mut vt100::Parser,
    scroll_offset: usize,
    default_fg: Color32,
    default_bg: Color32,
    dark: bool,
) -> String {
    let clamped = safe_set_scrollback(parser, scroll_offset);
    let (rows, cols) = parser.screen().size();
    let expanded = clamped > rows as usize;
    if expanded {
        parser.set_size(clamped.min(u16::MAX as usize) as u16, cols);
        let _ = safe_set_scrollback(parser, clamped);
    }
    let scr = parser.screen();
    let mut out = String::from("<pre style=\"font-family:monospace;white-space:pre;\">");
    for r in 0..rows {
        let runs = collect_row_runs(scr, r, cols, default_fg, default_bg, dark, None);
        let mut cur_col = 0u16;
        for run in runs {
            while cur_col < run.start_col {
                out.push(' ');
                cur_col += 1;
            }
            let st = run.style;
            let mut css = format!(
                "color:#{:02x}{:02x}{:02x};",
                st.fg.r(),
                st.fg.g(),
                st.fg.b()
            );
            if st.bold {
                css.push_str("font-weight:bold;");
            }
            if st.italic {
                css.push_str("font-style:italic;");
            }
            if st.underline {
                css.push_str("text-decoration:underline;");
            }
            out.push_str(&format!(
                "<span style=\"{css}\">{}</span>",
                html_escape(&run.text)
            ));
            cur_col = run.start_col.saturating_add(run.col_span);
        }
        if r + 1 < rows {
            out.push('\n');
        }
    }
    if expanded {
        parser.set_size(rows, cols);
        let _ = safe_set_scrollback(parser, clamped);
    }
    out.push_str("</pre>");
    out
}

fn respond_terminal_queries(
    window_buf: &[u8],
    cursor_pos: (u16, u16),
    writer: &Arc<Mutex<Box<dyn Write + Send>>>,
) {
    let mut reply_buf = String::new();
    let mut scan_from = 0usize;
    while scan_from < window_buf.len() {
        let Some(pos) = window_buf[scan_from..]
            .windows(3)
            .position(|w| w.starts_with(b"\x1b["))
        else {
            break;
        };
        let abs = scan_from + pos;
        let tail = &window_buf[abs..];
        if tail.starts_with(b"\x1b[6n") || tail.starts_with(b"\x1b[?6n") {
            let (row, col) = cursor_pos;
            reply_buf.push_str(&format!("\x1b[{};{}R", row + 1, col + 1));
            scan_from = abs + 4;
        } else if tail.starts_with(b"\x1b[5n") {
            reply_buf.push_str("\x1b[0n");
            scan_from = abs + 4;
        } else if tail.starts_with(b"\x1b[>0c") || tail.starts_with(b"\x1b[>c") {
            reply_buf.push_str("\x1b[>0;10;1c");
            scan_from = abs + 4;
        } else if tail.starts_with(b"\x1b[0c") || tail.starts_with(b"\x1b[c") {
            reply_buf.push_str("\x1b[?64;1;2;4;6;9;15;18;21;22c");
            scan_from = abs + 3;
        } else {
            scan_from = abs + 2;
        }
    }
    if !reply_buf.is_empty() {
        if let Ok(mut w) = writer.lock() {
            let _ = w.write_all(reply_buf.as_bytes());
            let _ = w.flush();
        }
    }
}

fn current_abs_row(parser: &mut vt100::Parser) -> usize {
    let prev_sb = parser.screen().scrollback();
    let max_sb = safe_set_scrollback(parser, SCROLLBACK_LINES);
    let _ = safe_set_scrollback(parser, prev_sb);
    let (cur_row, _) = parser.screen().cursor_position();
    max_sb + cur_row as usize
}

fn apply_osc633_payload(payload: &[u8], abs_row: usize, markers: &mut Vec<ShellCommandMarker>) {
    let text = String::from_utf8_lossy(payload);
    let mut parts = text.split(';');
    let Some(cmd) = parts.next() else {
        return;
    };
    match cmd {
        "A" => {
            if let Some(last) = markers.last_mut() {
                if last.abs_row == abs_row && last.exit_code.is_none() {
                    return;
                }
            }
            markers.push(ShellCommandMarker {
                abs_row,
                exit_code: None,
                command_started: false,
                command_line: None,
            });
            if markers.len() > 500 {
                let excess = markers.len() - 500;
                markers.drain(..excess);
            }
        }
        "B" | "C" => {
            if let Some(last) = markers.last_mut() {
                last.command_started = true;
            }
        }
        "E" => {
            let cmd_line = parts
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if let Some(last) = markers.last_mut() {
                if cmd_line.is_some() {
                    last.command_line = cmd_line;
                }
            } else if cmd_line.is_some() {
                markers.push(ShellCommandMarker {
                    abs_row,
                    exit_code: None,
                    command_started: true,
                    command_line: cmd_line,
                });
            }
        }
        "D" => {
            let code = parts.next().and_then(|s| s.trim().parse::<i32>().ok());
            if let Some(last) = markers.iter_mut().rev().find(|m| m.exit_code.is_none()) {
                last.exit_code = code;
            } else if let Some(last) = markers.last_mut() {
                last.exit_code = code;
            }
        }
        _ => {}
    }
}

pub fn process_chunk_with_osc633(
    parser: &mut vt100::Parser,
    chunk: &[u8],
    osc_tail: &mut Vec<u8>,
    markers: &mut Vec<ShellCommandMarker>,
) {
    const PREFIX: &[u8] = b"\x1b]633;";
    let mut processed_until = 0usize;
    for (i, &b) in chunk.iter().enumerate() {
        if osc_tail.is_empty() {
            if b == 0x1b {
                osc_tail.push(b);
            }
            continue;
        }
        if osc_tail.len() < PREFIX.len() {
            if b == PREFIX[osc_tail.len()] {
                osc_tail.push(b);
            } else {
                osc_tail.clear();
                if b == 0x1b {
                    osc_tail.push(b);
                }
            }
            continue;
        }
        osc_tail.push(b);
        let terminated_bel = b == 0x07;
        let terminated_st = osc_tail.len() >= PREFIX.len() + 2
            && osc_tail[osc_tail.len() - 2] == 0x1b
            && b == b'\\';
        if terminated_bel || terminated_st {
            parser.process(&chunk[processed_until..=i]);
            processed_until = i + 1;
            let end = if terminated_st {
                osc_tail.len() - 2
            } else {
                osc_tail.len() - 1
            };
            let payload = &osc_tail[PREFIX.len()..end];
            let abs_row = current_abs_row(parser);
            apply_osc633_payload(payload, abs_row, markers);
            osc_tail.clear();
        } else if osc_tail.len() > 512 {
            osc_tail.clear();
        }
    }
    if processed_until < chunk.len() {
        parser.process(&chunk[processed_until..]);
    }
}

fn collect_command_rows(
    parser: &mut vt100::Parser,
    command_markers: &Arc<Mutex<Vec<ShellCommandMarker>>>,
) -> Vec<usize> {
    if let Ok(m) = command_markers.lock() {
        if !m.is_empty() {
            let mut rows: Vec<usize> = m.iter().map(|entry| entry.abs_row).collect();
            rows.sort_unstable();
            rows.dedup();
            return rows;
        }
    }
    let prev_scroll = parser.screen().scrollback();
    let max_sb = safe_set_scrollback(parser, SCROLLBACK_LINES);
    let (orig_rows, cols) = parser.screen().size();
    let total_rows = max_sb + orig_rows as usize;
    let expanded_rows = total_rows.min(u16::MAX as usize) as u16;
    if max_sb > orig_rows as usize {
        parser.set_size(expanded_rows, cols);
    }
    let _ = safe_set_scrollback(parser, max_sb);
    let mut rows = Vec::new();
    for abs_row in 0..total_rows.min(expanded_rows as usize) {
        let preview = row_plain_text(parser.screen(), abs_row as u16, cols.min(24));
        let trimmed = preview.trim_start();
        if trimmed.starts_with("PS ") || trimmed.starts_with("C:\\") || trimmed.starts_with("$ ") {
            rows.push(abs_row);
        }
    }
    if max_sb > orig_rows as usize {
        parser.set_size(orig_rows, cols);
    }
    let _ = safe_set_scrollback(parser, prev_scroll);
    rows
}

impl Terminal {
    pub fn open_with_profile(
        root: &Path,
        profile: ShellProfile,
        ctx: egui::Context,
    ) -> Result<Self, String> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 20,
                cols: 110,
                ..Default::default()
            })
            .map_err(|e| e.to_string())?;
        let mut cmd = command_for_profile(profile);
        cmd.cwd(root);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "DardcorCode");
        cmd.env("TERM_PROGRAM_VERSION", "1.0.1");
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let screen = Arc::new(Mutex::new(vt100::Parser::new(20, 110, SCROLLBACK_LINES)));
        let exited = Arc::new(AtomicBool::new(false));
        let cursor_state = Arc::new(Mutex::new(None));
        let command_markers = Arc::new(Mutex::new(Vec::new()));
        let parser = Arc::clone(&screen);
        let exited_flag = Arc::clone(&exited);
        let cursor_state_writer = Arc::clone(&cursor_state);
        let markers_writer = Arc::clone(&command_markers);
        let reply_writer = Arc::new(Mutex::new(writer));
        let reader_writer = Arc::clone(&reply_writer);
        std::thread::spawn(move || {
            let mut bytes = [0; 8192];
            let mut query_tail: Vec<u8> = Vec::with_capacity(16);
            let mut osc_tail: Vec<u8> = Vec::with_capacity(64);
            while let Ok(n) = reader.read(&mut bytes) {
                if n == 0 {
                    break;
                }
                let chunk = &bytes[..n];
                let cursor_pos = {
                    let mut g = parser.lock().unwrap();
                    let mut local_markers = markers_writer.lock().ok();
                    if let Some(ref mut m) = local_markers {
                        process_chunk_with_osc633(&mut g, chunk, &mut osc_tail, m);
                    } else {
                        g.process(chunk);
                    }
                    g.screen().cursor_position()
                };
                let prev_tail_len = query_tail.len();
                let mut combined = Vec::with_capacity(prev_tail_len + n);
                combined.extend_from_slice(&query_tail);
                combined.extend_from_slice(chunk);
                if let Some(parsed_cursor) = scan_decscusr_in_stream(&combined) {
                    if let Ok(mut cs) = cursor_state_writer.lock() {
                        *cs = Some(parsed_cursor);
                    }
                }
                respond_terminal_queries(&combined, cursor_pos, &reader_writer);
                let keep = combined.len().min(8);
                query_tail.clear();
                query_tail.extend_from_slice(&combined[combined.len() - keep..]);
                ctx.request_repaint();
            }
            exited_flag.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        });
        Ok(Self {
            child,
            writer: reply_writer,
            master: pair.master,
            screen,
            exited,
            size: (20, 110),
            scroll_offset: 0,
            profile,
            selection: None,
            dragging_selection: false,
            dragging_scrollbar: false,
            cursor_style: TermCursorStyle::Block,
            cursor_blinking: true,
            badge_color: None,
            custom_icon: None,
            find_regex: false,
            find_whole_word: false,
            font_size: 13.5,
            line_height: 1.2,
            cursor_state,
            command_markers,
        })
    }

    pub fn profile(&self) -> ShellProfile {
        self.profile
    }

    pub fn has_exited(&self) -> bool {
        self.exited.load(Ordering::Relaxed)
    }

    pub fn display_title(&self) -> String {
        let guard = self.screen.lock().unwrap();
        let t = guard.screen().title().trim().to_string();
        if !t.is_empty() && t.len() <= 36 {
            t
        } else {
            self.profile.short_name().to_string()
        }
    }

    pub fn resize(&mut self, rows: u16, cols: u16) {
        if self.size != (rows, cols)
            && self
                .master
                .resize(PtySize {
                    rows,
                    cols,
                    ..Default::default()
                })
                .is_ok()
        {
            self.screen.lock().unwrap().set_size(rows, cols);
            self.size = (rows, cols);
        }
    }

    pub fn clear_buffer(&mut self) {
        let (rows, cols) = self.size;
        {
            let mut guard = self.screen.lock().unwrap();
            *guard = vt100::Parser::new(rows, cols, SCROLLBACK_LINES);
        }
        if let Ok(mut m) = self.command_markers.lock() {
            m.clear();
        }
        self.scroll_offset = 0;
        self.selection = None;
        let _ = self.send(b"\x0c");
    }

    pub fn command_markers(&self) -> Vec<ShellCommandMarker> {
        self.command_markers
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default()
    }

    pub fn scroll_to_prev_command(&mut self) {
        let mut guard = self.screen.lock().unwrap();
        let max_sb = safe_set_scrollback(&mut guard, SCROLLBACK_LINES);
        let cur_offset = self.scroll_offset.min(max_sb);
        let top_abs_row = max_sb.saturating_sub(cur_offset);
        let rows = collect_command_rows(&mut guard, &self.command_markers);
        if let Some(cmd_row) = rows.into_iter().rfind(|&r| r < top_abs_row) {
            let next_off = max_sb.saturating_sub(cmd_row);
            self.scroll_offset = safe_set_scrollback(&mut guard, next_off);
        } else {
            let _ = safe_set_scrollback(&mut guard, cur_offset);
        }
    }

    pub fn scroll_to_next_command(&mut self) {
        let mut guard = self.screen.lock().unwrap();
        let max_sb = safe_set_scrollback(&mut guard, SCROLLBACK_LINES);
        let cur_offset = self.scroll_offset.min(max_sb);
        let top_abs_row = max_sb.saturating_sub(cur_offset);
        let rows = collect_command_rows(&mut guard, &self.command_markers);
        if let Some(cmd_row) = rows.into_iter().find(|&r| r > top_abs_row) {
            let next_off = max_sb.saturating_sub(cmd_row);
            self.scroll_offset = safe_set_scrollback(&mut guard, next_off);
        } else {
            self.scroll_offset = safe_set_scrollback(&mut guard, 0);
        }
    }

    pub fn render_find_option_toggles(&mut self, ui: &mut egui::Ui, palette: &ThemePalette) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let ww_btn = egui::Button::new(egui::RichText::new("ab").size(10.5).monospace().color(
                if self.find_whole_word {
                    palette.accent_bright
                } else {
                    palette.muted
                },
            ))
            .fill(if self.find_whole_word {
                palette.list_active
            } else {
                palette.elevated
            })
            .stroke(Stroke::new(
                1.0_f32,
                if self.find_whole_word {
                    palette.accent
                } else {
                    palette.border
                },
            ))
            .min_size(Vec2::new(22.0, 18.0));
            if ui.add(ww_btn).on_hover_text("Match Whole Word").clicked() {
                self.find_whole_word = !self.find_whole_word;
            }
            let rx_btn = egui::Button::new(egui::RichText::new(".*").size(10.5).monospace().color(
                if self.find_regex {
                    palette.accent_bright
                } else {
                    palette.muted
                },
            ))
            .fill(if self.find_regex {
                palette.list_active
            } else {
                palette.elevated
            })
            .stroke(Stroke::new(
                1.0_f32,
                if self.find_regex {
                    palette.accent
                } else {
                    palette.border
                },
            ))
            .min_size(Vec2::new(22.0, 18.0));
            if ui
                .add(rx_btn)
                .on_hover_text("Use Regular Expression")
                .clicked()
            {
                self.find_regex = !self.find_regex;
            }
        });
    }

    pub fn scroll_lines(&mut self, delta: isize) {
        let next = if delta >= 0 {
            self.scroll_offset.saturating_add(delta as usize)
        } else {
            self.scroll_offset.saturating_sub(delta.unsigned_abs())
        };
        let mut guard = self.screen.lock().unwrap();
        self.scroll_offset = safe_set_scrollback(&mut guard, next);
    }

    pub fn scroll_to_bottom(&mut self) {
        self.scroll_offset = 0;
        self.screen.lock().unwrap().set_scrollback(0);
    }

    #[allow(dead_code)]
    pub fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    pub fn visible_text(&self) -> String {
        let mut guard = self.screen.lock().unwrap();
        screen_visible_text(&mut guard, self.scroll_offset)
    }

    #[allow(dead_code)]
    pub fn copy_visible_as_html(&self) -> String {
        let mut guard = self.screen.lock().unwrap();
        screen_visible_html(
            &mut guard,
            self.scroll_offset,
            Color32::from_rgb(204, 204, 204),
            Color32::BLACK,
            true,
        )
    }

    #[allow(dead_code)]
    pub fn find_matches_in_scrollback(
        &self,
        query: &str,
        opts: TerminalFindOptions,
    ) -> Vec<TerminalSearchMatch> {
        let mut guard = self.screen.lock().unwrap();
        find_matches_in_parser(&mut guard, query, opts)
    }

    #[allow(dead_code)]
    pub fn scroll_to_abs_row(&mut self, abs_row: usize) {
        let mut guard = self.screen.lock().unwrap();
        let max_sb = safe_set_scrollback(&mut guard, SCROLLBACK_LINES);
        let rows = guard.screen().size().0 as usize;
        let target = if abs_row < max_sb {
            (max_sb + rows / 2).saturating_sub(abs_row).min(max_sb)
        } else {
            0
        };
        self.scroll_offset = safe_set_scrollback(&mut guard, target);
    }

    pub fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection?;
        let (start, end) = if a.ord_key() <= b.ord_key() {
            (a, b)
        } else {
            (b, a)
        };
        let mut guard = self.screen.lock().unwrap();
        let _ = safe_set_scrollback(&mut guard, self.scroll_offset);
        let scr = guard.screen();
        let (rows, cols) = scr.size();
        let mut out = Vec::new();
        for r in start.row..=end.row.min(rows.saturating_sub(1)) {
            let c0 = if r == start.row { start.col } else { 0 };
            let c1 = if r == end.row {
                end.col.min(cols.saturating_sub(1))
            } else {
                cols.saturating_sub(1)
            };
            let mut line = String::new();
            for c in c0..=c1 {
                if let Some(cell) = scr.cell(r, c) {
                    if cell.is_wide_continuation() {
                        continue;
                    }
                    let ch = cell.contents();
                    if ch.is_empty() {
                        line.push(' ');
                    } else {
                        line.push_str(&ch);
                    }
                }
            }
            out.push(line.trim_end().to_string());
        }
        let joined = out.join("\n");
        if joined.is_empty() {
            None
        } else {
            Some(joined)
        }
    }

    pub fn select_all(&mut self) {
        let (rows, cols) = self.size;
        if rows > 0 && cols > 0 {
            self.selection = Some((
                TermCellPos { row: 0, col: 0 },
                TermCellPos {
                    row: rows - 1,
                    col: cols - 1,
                },
            ));
        }
    }

    #[allow(dead_code)]
    pub fn layout_job(&self, default_fg: Color32) -> LayoutJob {
        let mut guard = self.screen.lock().unwrap();
        render_screen_layout(
            &mut guard,
            self.scroll_offset,
            default_fg,
            Color32::BLACK,
            Color32::from_rgb(124, 77, 255),
            true,
            true,
            true,
        )
    }

    pub fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if self.scroll_offset > 0 {
            self.scroll_to_bottom();
        }
        let mut w = self.writer.lock().unwrap();
        w.write_all(bytes)?;
        w.flush()
    }

    pub fn send_paste(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let normalized = text.replace('\n', "\r");
        let bracketed = self.screen.lock().unwrap().screen().bracketed_paste();
        if bracketed {
            let mut out = Vec::with_capacity(normalized.len() + 12);
            out.extend_from_slice(b"\x1b[200~");
            out.extend_from_slice(normalized.as_bytes());
            out.extend_from_slice(b"\x1b[201~");
            let _ = self.send(&out);
        } else {
            let _ = self.send(normalized.as_bytes());
        }
        self.selection = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_viewport(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: impl std::hash::Hash,
        palette: &ThemePalette,
        focused: bool,
        in_editor_area: bool,
        find: Option<TerminalFindParams<'_>>,
    ) -> (Vec<TerminalViewportAction>, usize) {
        let mut actions = Vec::new();
        let avail = ui.available_size();
        let (rect, resp) = ui.allocate_exact_size(
            Vec2::new(avail.x.max(80.0), avail.y.max(48.0)),
            Sense::click_and_drag(),
        );

        let term_bg = palette.panel;
        let term_fg = if palette.dark {
            Color32::from_rgb(204, 204, 204)
        } else {
            Color32::from_rgb(51, 51, 51)
        };
        let font = FontId::monospace(self.font_size.clamp(8.0, 32.0));
        let (cell_w, cell_h) = ui.fonts(|f| {
            let cw = f.glyph_width(&font, 'M').max(6.5);
            let ch = (f.row_height(&font) * (self.line_height.clamp(0.8, 2.5) / 1.2)).max(12.0);
            (cw, ch)
        });

        let gutter_w = 20.0_f32;
        let scrollbar_w = 10.0_f32;
        let grid_left = rect.left() + gutter_w;
        let grid_top = rect.top() + 2.0;
        let grid_w = (rect.width() - gutter_w - scrollbar_w).max(cell_w * 20.0);
        let grid_h = (rect.height() - 4.0).max(cell_h * 4.0);

        let cols = (grid_w / cell_w).floor().clamp(20.0, 300.0) as u16;
        let rows = (grid_h / cell_h).floor().clamp(4.0, 200.0) as u16;
        self.resize(rows, cols);

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, term_bg);

        let sb_rect = Rect::from_min_max(
            Pos2::new(rect.right() - scrollbar_w, rect.top() + 2.0),
            Pos2::new(rect.right() - 2.0, rect.bottom() - 2.0),
        );

        let cell_at_pos = |pos: Pos2| -> TermCellPos {
            let c = ((pos.x - grid_left) / cell_w)
                .floor()
                .clamp(0.0, (cols.saturating_sub(1)) as f32) as u16;
            let r = ((pos.y - grid_top) / cell_h)
                .floor()
                .clamp(0.0, (rows.saturating_sub(1)) as f32) as u16;
            TermCellPos { row: r, col: c }
        };

        if let Ok(mut cs) = self.cursor_state.lock() {
            if let Some((st, blink)) = cs.take() {
                self.cursor_style = st;
                self.cursor_blinking = blink;
            }
        }

        let mut guard = self.screen.lock().unwrap();
        let max_scrollback = safe_set_scrollback(&mut guard, SCROLLBACK_LINES);
        let clamped_offset =
            safe_set_scrollback(&mut guard, self.scroll_offset.min(max_scrollback));
        self.scroll_offset = clamped_offset;

        let mut match_spans: Vec<(u16, u16, u16)> = Vec::new();
        let mut total_matches = 0usize;
        let top_abs_row = max_scrollback.saturating_sub(clamped_offset);
        if let Some(fp) = &find {
            if !fp.query.is_empty() {
                let all_matches = find_matches_in_parser(
                    &mut guard,
                    fp.query,
                    TerminalFindOptions {
                        case_sensitive: fp.case_sensitive,
                        regex: self.find_regex,
                        whole_word: self.find_whole_word,
                    },
                );
                total_matches = all_matches.len();
                let bot_abs_row = top_abs_row + rows as usize;
                for m in all_matches {
                    if m.abs_row >= top_abs_row && m.abs_row < bot_abs_row {
                        match_spans.push((
                            (m.abs_row - top_abs_row) as u16,
                            m.col_start,
                            m.col_end,
                        ));
                    }
                }
            }
        }
        let expanded_for_scroll = clamped_offset > rows as usize;
        if expanded_for_scroll {
            guard.set_size(clamped_offset.min(u16::MAX as usize) as u16, cols);
        }
        let _ = safe_set_scrollback(&mut guard, clamped_offset);

        let scr = guard.screen();
        let alt_screen = scr.alternate_screen();
        let app_cursor = scr.application_cursor();
        let bracketed_paste = scr.bracketed_paste();
        let mouse_mode = scr.mouse_protocol_mode();
        let (cur_row, cur_col) = scr.cursor_position();
        let show_cursor = clamped_offset == 0 && !scr.hide_cursor() && !self.has_exited();

        let ctrl_held = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
        let hovered_link: Option<(u16, usize, usize, String, bool)> = if ctrl_held {
            ui.ctx()
                .pointer_hover_pos()
                .filter(|p| rect.contains(*p) && !sb_rect.contains(*p))
                .and_then(|pos| {
                    let cp = cell_at_pos(pos);
                    let line = row_plain_text(scr, cp.row, cols);
                    find_link_at_col(&line, cp.col as usize)
                        .map(|(s, e, tok, is_url)| (cp.row, s, e, tok, is_url))
                })
        } else {
            None
        };

        let sel_norm = self.selection.map(|(a, b)| {
            if a.ord_key() <= b.ord_key() {
                (a, b)
            } else {
                (b, a)
            }
        });
        let sel_bg = if focused {
            Color32::from_rgba_unmultiplied(
                palette.accent.r(),
                palette.accent.g(),
                palette.accent.b(),
                102,
            )
        } else {
            Color32::from_rgba_unmultiplied(
                palette.accent.r(),
                palette.accent.g(),
                palette.accent.b(),
                51,
            )
        };

        let active_match_idx = find
            .as_ref()
            .map(|fp| {
                if total_matches == 0 {
                    0
                } else {
                    fp.active_match % total_matches
                }
            })
            .unwrap_or(0);

        let cmd_markers = self.command_markers();
        let has_osc633 = !cmd_markers.is_empty();
        for r in 0..rows {
            let y = grid_top + (r as f32) * cell_h;
            let row_abs = top_abs_row + r as usize;
            if has_osc633 {
                if let Some(marker) = cmd_markers.iter().rev().find(|m| m.abs_row == row_abs) {
                    let dec_col = match marker.exit_code {
                        Some(0) => Color32::from_rgb(35, 209, 139),
                        Some(_) => Color32::from_rgb(241, 76, 76),
                        None => Color32::from_rgba_unmultiplied(255, 255, 255, 96),
                    };
                    painter.circle_filled(
                        Pos2::new(rect.left() + 10.0, y + cell_h * 0.5),
                        2.8,
                        dec_col,
                    );
                }
            } else {
                let row_text_preview = row_plain_text(scr, r, cols.min(24));
                let trimmed_prev = row_text_preview.trim_start();
                if trimmed_prev.starts_with("PS ")
                    || trimmed_prev.starts_with("C:\\")
                    || trimmed_prev.starts_with("$ ")
                {
                    let dec_col = Color32::from_rgba_unmultiplied(255, 255, 255, 72);
                    painter.circle_filled(
                        Pos2::new(rect.left() + 10.0, y + cell_h * 0.5),
                        2.6,
                        dec_col,
                    );
                }
            }

            let mut bg_run_start: Option<(u16, Color32)> = None;
            for c in 0..cols {
                let mut cell_bg = None;
                if let Some(cell) = scr.cell(r, c) {
                    let has_bg = cell.bgcolor() != vt100::Color::Default;
                    if cell.inverse() {
                        cell_bg = Some(ansi_color_with_palette(
                            cell.fgcolor(),
                            term_fg,
                            &palette.terminal_ansi,
                            cell.bold(),
                        ));
                    } else if has_bg {
                        cell_bg = Some(ansi_color_with_palette(
                            cell.bgcolor(),
                            term_bg,
                            &palette.terminal_ansi,
                            false,
                        ));
                    }
                }
                if let Some((s, e)) = sel_norm {
                    let key = (r, c);
                    if key >= s.ord_key() && key <= e.ord_key() {
                        cell_bg = Some(sel_bg);
                    }
                }
                match (bg_run_start, cell_bg) {
                    (Some((sc, col)), Some(next_col)) if col == next_col => {
                        let _ = sc;
                    }
                    (Some((sc, col)), next) => {
                        let x0 = grid_left + (sc as f32) * cell_w;
                        let x1 = grid_left + (c as f32) * cell_w;
                        painter.rect_filled(
                            Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, y + cell_h)),
                            0.0,
                            col,
                        );
                        bg_run_start = next.map(|nc| (c, nc));
                    }
                    (None, Some(nc)) => {
                        bg_run_start = Some((c, nc));
                    }
                    (None, None) => {}
                }
            }
            if let Some((sc, col)) = bg_run_start {
                let x0 = grid_left + (sc as f32) * cell_w;
                let x1 = grid_left + (cols as f32) * cell_w;
                painter.rect_filled(
                    Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, y + cell_h)),
                    0.0,
                    col,
                );
            }

            for (mi, &(mr, mc0, mc1)) in match_spans.iter().enumerate() {
                if mr == r {
                    let mrect = Rect::from_min_max(
                        Pos2::new(grid_left + (mc0 as f32) * cell_w, y),
                        Pos2::new(grid_left + (mc1 as f32) * cell_w, y + cell_h),
                    );
                    if mi == active_match_idx {
                        painter.rect_filled(
                            mrect,
                            Rounding::same(2.0),
                            Color32::from_rgba_unmultiplied(124, 77, 255, 130),
                        );
                        painter.rect_stroke(
                            mrect,
                            Rounding::same(2.0),
                            Stroke::new(1.5_f32, palette.accent_bright),
                        );
                    } else {
                        painter.rect_filled(
                            mrect,
                            Rounding::same(2.0),
                            Color32::from_rgba_unmultiplied(229, 229, 16, 72),
                        );
                    }
                }
            }

            let row_link = hovered_link
                .as_ref()
                .filter(|(lr, _, _, _, _)| *lr == r)
                .map(|(_, ls, le, _, _)| (*ls, *le));
            let runs = collect_row_runs_with_palette(
                scr,
                r,
                cols,
                term_fg,
                term_bg,
                &palette.terminal_ansi,
                row_link,
            );
            for run in runs {
                if run.style.hidden {
                    continue;
                }
                let x = grid_left + (run.start_col as f32) * cell_w;
                let mut job = LayoutJob::default();
                let fmt = build_run_text_format(font.clone(), run.style, term_bg);
                job.append(&run.text, 0.0, fmt);
                let g = ui.fonts(|f| f.layout_job(job));
                painter.galley(Pos2::new(x, y), g.clone(), run.style.fg);
                if run.style.bold {
                    painter.galley(Pos2::new(x + 0.55, y), g, run.style.fg);
                }
            }
        }

        if show_cursor && cur_row < rows && cur_col < cols {
            let cx = grid_left + (cur_col as f32) * cell_w;
            let cy = grid_top + (cur_row as f32) * cell_h;
            let cur_rect = Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(cell_w, cell_h));
            if focused {
                let blink_on = if self.cursor_blinking {
                    let t = ui.ctx().input(|i| i.time);
                    ui.ctx().request_repaint_after(Duration::from_millis(530));
                    ((t / 0.53) as u64).is_multiple_of(2)
                } else {
                    true
                };
                if blink_on {
                    match self.cursor_style {
                        TermCursorStyle::Block => {
                            painter.rect_filled(cur_rect, 0.0, palette.accent);
                            if let Some(cell) = scr.cell(cur_row, cur_col) {
                                let ch = cell.contents();
                                if !ch.is_empty() && ch != " " {
                                    painter.text(
                                        Pos2::new(cx, cy),
                                        Align2::LEFT_TOP,
                                        ch,
                                        font.clone(),
                                        contrast_fg_for_bg(palette.accent),
                                    );
                                }
                            }
                        }
                        TermCursorStyle::Line => {
                            let line_rect =
                                Rect::from_min_size(Pos2::new(cx, cy), Vec2::new(2.0, cell_h));
                            painter.rect_filled(line_rect, 0.0, palette.accent);
                        }
                        TermCursorStyle::Underline => {
                            let ul_rect = Rect::from_min_size(
                                Pos2::new(cx, cy + cell_h - 2.0),
                                Vec2::new(cell_w, 2.0),
                            );
                            painter.rect_filled(ul_rect, 0.0, palette.accent);
                        }
                        TermCursorStyle::Outline => {
                            painter.rect_stroke(
                                cur_rect,
                                0.0,
                                Stroke::new(1.2_f32, palette.accent),
                            );
                        }
                    }
                } else if self.cursor_style == TermCursorStyle::Block {
                    painter.rect_stroke(cur_rect, 0.0, Stroke::new(1.0_f32, palette.accent));
                }
            } else {
                painter.rect_stroke(cur_rect, 0.0, Stroke::new(1.0_f32, palette.accent));
            }
        }

        if self.has_exited() {
            let banner = Rect::from_min_size(
                Pos2::new(grid_left, rect.bottom() - 22.0),
                Vec2::new((grid_w).min(340.0), 20.0),
            );
            painter.rect_filled(banner, Rounding::same(3.0), palette.elevated);
            painter.text(
                Pos2::new(banner.left() + 8.0, banner.center().y),
                Align2::LEFT_CENTER,
                "Terminal process exited. Click Restart or Kill.",
                FontId::proportional(11.0),
                palette.muted,
            );
        }

        if max_scrollback > 0 {
            let total_lines = (max_scrollback + rows as usize) as f32;
            let thumb_h =
                ((rows as f32 / total_lines) * sb_rect.height()).clamp(20.0, sb_rect.height());
            let frac = 1.0 - (clamped_offset as f32 / max_scrollback as f32);
            let thumb_y = sb_rect.top() + frac * (sb_rect.height() - thumb_h);
            let thumb_rect = Rect::from_min_size(
                Pos2::new(sb_rect.left() + 1.0, thumb_y),
                Vec2::new(sb_rect.width() - 1.0, thumb_h),
            );
            let sb_hover = ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| sb_rect.contains(p));
            let thumb_col = if self.dragging_scrollbar {
                Color32::from_rgba_unmultiplied(100, 100, 100, 224)
            } else if sb_hover {
                Color32::from_rgba_unmultiplied(100, 100, 100, 176)
            } else {
                Color32::from_rgba_unmultiplied(100, 100, 100, 128)
            };
            painter.rect_filled(thumb_rect, Rounding::same(3.0), thumb_col);
        }

        let mut link_hover_tip = false;
        if let Some((_, _, _, ref tok, is_url)) = hovered_link {
            link_hover_tip = true;
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if resp.clicked() {
                if is_url {
                    actions.push(TerminalViewportAction::OpenUrl(tok.clone()));
                } else {
                    let (p, l, c) = split_path_line_col(tok);
                    actions.push(TerminalViewportAction::OpenFile {
                        path: p,
                        line: l,
                        col: c,
                    });
                }
            }
        } else if resp.hovered() {
            let on_sb = ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| sb_rect.contains(p));
            ui.ctx().set_cursor_icon(if on_sb {
                CursorIcon::Default
            } else {
                CursorIcon::Text
            });
        }

        let mut pending_scroll_offset: Option<usize> = None;
        if resp.drag_started() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if max_scrollback > 0 && sb_rect.contains(pos) {
                    self.dragging_scrollbar = true;
                } else {
                    actions.push(TerminalViewportAction::FocusSelf);
                    let cell = cell_at_pos(pos);
                    self.selection = Some((cell, cell));
                    self.dragging_selection = true;
                }
            }
        }
        if resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if self.dragging_scrollbar && max_scrollback > 0 {
                    let frac =
                        ((pos.y - sb_rect.top()) / sb_rect.height().max(1.0)).clamp(0.0, 1.0);
                    pending_scroll_offset =
                        Some(((1.0 - frac) * max_scrollback as f32).round() as usize);
                } else if self.dragging_selection {
                    let cell = cell_at_pos(pos);
                    if let Some((start, _)) = self.selection {
                        self.selection = Some((start, cell));
                    }
                }
            }
        }
        if resp.drag_stopped() {
            self.dragging_selection = false;
            self.dragging_scrollbar = false;
        }

        if resp.triple_clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let cp = cell_at_pos(pos);
                self.selection = Some((
                    TermCellPos {
                        row: cp.row,
                        col: 0,
                    },
                    TermCellPos {
                        row: cp.row,
                        col: cols.saturating_sub(1),
                    },
                ));
                actions.push(TerminalViewportAction::FocusSelf);
            }
        } else if resp.double_clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let cp = cell_at_pos(pos);
                let line = row_plain_text(scr, cp.row, cols);
                let chars: Vec<char> = line.chars().collect();
                let idx = (cp.col as usize).min(chars.len().saturating_sub(1));
                if !chars.is_empty() {
                    let is_w = |c: char| c.is_alphanumeric() || c == '_' || c == '-' || c == '.';
                    let mut s = idx;
                    while s > 0 && is_w(chars[s - 1]) {
                        s -= 1;
                    }
                    let mut e = idx;
                    while e + 1 < chars.len() && is_w(chars[e + 1]) {
                        e += 1;
                    }
                    self.selection = Some((
                        TermCellPos {
                            row: cp.row,
                            col: s as u16,
                        },
                        TermCellPos {
                            row: cp.row,
                            col: e as u16,
                        },
                    ));
                }
                actions.push(TerminalViewportAction::FocusSelf);
            }
        } else if resp.clicked() && !link_hover_tip {
            if let Some(pos) = resp.interact_pointer_pos() {
                if max_scrollback > 0 && sb_rect.contains(pos) {
                    let frac =
                        ((pos.y - sb_rect.top()) / sb_rect.height().max(1.0)).clamp(0.0, 1.0);
                    pending_scroll_offset =
                        Some(((1.0 - frac) * max_scrollback as f32).round() as usize);
                } else if ui.input(|i| i.modifiers.shift) {
                    let cp = cell_at_pos(pos);
                    if let Some((anchor, _)) = self.selection {
                        self.selection = Some((anchor, cp));
                    } else {
                        self.selection = Some((cp, cp));
                    }
                    actions.push(TerminalViewportAction::FocusSelf);
                } else {
                    self.selection = None;
                    actions.push(TerminalViewportAction::FocusSelf);
                }
            }
        }

        let sticky_cmd = if clamped_offset > 0 {
            find_sticky_command(&cmd_markers, top_abs_row)
                .and_then(|m| m.command_line.clone().map(|cmd| (m.abs_row, cmd)))
        } else {
            None
        };
        let tail_lines: Vec<String> = (0..rows)
            .map(|r| row_plain_text(scr, r, cols))
            .filter(|l| !l.trim().is_empty())
            .collect();
        let last_marker = cmd_markers.last().cloned();
        let last_cmd_line = last_marker
            .as_ref()
            .and_then(|m| m.command_line.clone())
            .unwrap_or_default();
        let quick_fixes = detect_terminal_quick_fixes(
            &last_cmd_line,
            &tail_lines,
            last_marker.as_ref().and_then(|m| m.exit_code),
        );

        if let Some(next_off) = pending_scroll_offset {
            self.scroll_offset = safe_set_scrollback(&mut guard, next_off);
        }

        if expanded_for_scroll {
            guard.set_size(rows, cols);
            let _ = safe_set_scrollback(&mut guard, self.scroll_offset);
        }
        drop(guard);

        if let Some((sticky_row, ref sticky_text)) = sticky_cmd {
            let sticky_rect = Rect::from_min_size(
                Pos2::new(grid_left, rect.top() + 1.0),
                Vec2::new(grid_w.max(80.0), cell_h + 4.0),
            );
            painter.rect_filled(sticky_rect, Rounding::same(2.0), palette.elevated);
            painter.line_segment(
                [sticky_rect.left_bottom(), sticky_rect.right_bottom()],
                Stroke::new(1.0_f32, palette.border),
            );
            let clipped: String = sticky_text.chars().take(72).collect();
            painter.text(
                Pos2::new(sticky_rect.left() + 6.0, sticky_rect.center().y),
                Align2::LEFT_CENTER,
                format!("> {clipped}"),
                FontId::monospace((self.font_size - 1.5).max(9.5)),
                palette.accent_bright,
            );
            if resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    if sticky_rect.contains(pos) {
                        let next_off = max_scrollback.saturating_sub(sticky_row);
                        let mut g = self.screen.lock().unwrap();
                        self.scroll_offset = safe_set_scrollback(&mut g, next_off);
                    }
                }
            }
        }

        let shift_held = ui.input(|i| i.modifiers.shift);
        if mouse_mode != vt100::MouseProtocolMode::None && !shift_held {
            let pointer_events = ui.input(|i| i.events.clone());
            for ev in &pointer_events {
                if let Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                } = ev
                {
                    if rect.contains(*pos)
                        && !sb_rect.contains(*pos)
                        && (*pressed || !matches!(mouse_mode, vt100::MouseProtocolMode::Press))
                    {
                        let cp = cell_at_pos(*pos);
                        let mut btn_code: u8 = match button {
                            egui::PointerButton::Primary => 0,
                            egui::PointerButton::Middle => 1,
                            egui::PointerButton::Secondary => 2,
                            _ => 0,
                        };
                        if modifiers.alt {
                            btn_code |= 8;
                        }
                        if modifiers.ctrl {
                            btn_code |= 16;
                        }
                        let seq = encode_sgr_mouse(btn_code, cp.col, cp.row, *pressed);
                        let _ = self.send(&seq);
                    }
                } else if let Event::PointerMoved(pos) = ev {
                    if rect.contains(*pos) && !sb_rect.contains(*pos) {
                        let down = ui.input(|i| i.pointer.any_down());
                        let send_motion = match mouse_mode {
                            vt100::MouseProtocolMode::ButtonMotion => down,
                            vt100::MouseProtocolMode::AnyMotion => true,
                            _ => false,
                        };
                        if send_motion {
                            let cp = cell_at_pos(*pos);
                            let btn_code = if down { 32 } else { 35 };
                            let seq = encode_sgr_mouse(btn_code, cp.col, cp.row, true);
                            let _ = self.send(&seq);
                        }
                    }
                }
            }
        }

        let id_ctx = ui.make_persistent_id(id_salt);
        let _ = id_ctx;
        let has_sel = self.selection.is_some();
        let resp = if link_hover_tip {
            resp.on_hover_text("Follow link (Ctrl + click)")
        } else {
            resp
        };
        resp.context_menu(|ui| {
            if ui.button("New Terminal   Ctrl+Shift+`").clicked() {
                actions.push(TerminalViewportAction::NewTerminal);
                ui.close_menu();
            }
            if ui.button("Split Terminal   Ctrl+Shift+5").clicked() {
                actions.push(TerminalViewportAction::Split);
                ui.close_menu();
            }
            if in_editor_area {
                if ui.button("Move Terminal into Panel").clicked() {
                    actions.push(TerminalViewportAction::MoveToPanel);
                    ui.close_menu();
                }
            } else if ui.button("Move Terminal into Editor Area").clicked() {
                actions.push(TerminalViewportAction::MoveToEditor);
                ui.close_menu();
            }
            ui.separator();
            if ui
                .add_enabled(has_sel, egui::Button::new("Copy   Ctrl+Shift+C"))
                .clicked()
            {
                if let Some(txt) = self.selected_text() {
                    actions.push(TerminalViewportAction::CopyText(txt));
                }
                ui.close_menu();
            }
            if ui.button("Paste   Ctrl+V").clicked() {
                if let Some(txt) = read_system_clipboard() {
                    actions.push(TerminalViewportAction::Paste(txt));
                }
                ui.close_menu();
            }
            if ui.button("Copy Visible Output").clicked() {
                actions.push(TerminalViewportAction::CopyText(self.visible_text()));
                ui.close_menu();
            }
            if ui.button("Copy as HTML").clicked() {
                actions.push(TerminalViewportAction::CopyText(
                    self.copy_visible_as_html(),
                ));
                ui.close_menu();
            }
            if ui.button("Select All").clicked() {
                self.select_all();
                ui.close_menu();
            }
            ui.separator();
            ui.menu_button("Change Color...", |ui| {
                let presets: [(&str, Option<Color32>); 7] = [
                    ("Default", None),
                    ("Blue", Some(Color32::from_rgb(59, 142, 234))),
                    ("Green", Some(Color32::from_rgb(35, 209, 139))),
                    ("Amber", Some(Color32::from_rgb(229, 192, 123))),
                    ("Red", Some(Color32::from_rgb(241, 76, 76))),
                    ("Purple", Some(Color32::from_rgb(188, 63, 188))),
                    ("Cyan", Some(Color32::from_rgb(41, 184, 219))),
                ];
                for (label, col) in presets {
                    let selected = self.badge_color == col;
                    if ui.selectable_label(selected, label).clicked() {
                        self.badge_color = col;
                        ui.close_menu();
                    }
                }
            });
            ui.menu_button("Change Icon...", |ui| {
                let presets: [(&str, Option<&str>); 7] = [
                    ("Default", None),
                    ("Terminal", Some("terminal")),
                    ("Code", Some("code")),
                    ("Bug", Some("bug")),
                    ("Gear", Some("gear")),
                    ("Rocket", Some("rocket")),
                    ("Database", Some("database")),
                ];
                for (label, icon) in presets {
                    let selected = self.custom_icon.as_deref() == icon;
                    if ui.selectable_label(selected, label).clicked() {
                        self.custom_icon = icon.map(str::to_string);
                        ui.close_menu();
                    }
                }
            });
            ui.separator();
            if !last_cmd_line.is_empty() {
                let preview: String = last_cmd_line.chars().take(36).collect();
                if ui.button(format!("Rerun Command: {preview}")).clicked() {
                    actions.push(TerminalViewportAction::RunCommand(last_cmd_line.clone()));
                    ui.close_menu();
                }
            }
            for qf in &quick_fixes {
                if ui.button(format!("Quick Fix: {}", qf.label)).clicked() {
                    match &qf.action {
                        TerminalQuickFixAction::RunCommand(cmd) => {
                            actions.push(TerminalViewportAction::RunCommand(cmd.clone()));
                        }
                        TerminalQuickFixAction::OpenUrl(url) => {
                            actions.push(TerminalViewportAction::OpenUrl(url.clone()));
                        }
                        TerminalQuickFixAction::FreePort(port) => {
                            actions.push(TerminalViewportAction::FreePort(*port));
                        }
                    }
                    ui.close_menu();
                }
            }
            if !last_cmd_line.is_empty() || !quick_fixes.is_empty() {
                ui.separator();
            }
            if ui.button("Find...   Ctrl+F").clicked() {
                actions.push(TerminalViewportAction::OpenFind);
                ui.close_menu();
            }
            if ui.button("Rename...").clicked() {
                actions.push(TerminalViewportAction::Rename);
                ui.close_menu();
            }
            if ui.button("Clear Terminal   Ctrl+K").clicked() {
                actions.push(TerminalViewportAction::Clear);
                ui.close_menu();
            }
            if ui.button("Restart Terminal").clicked() {
                actions.push(TerminalViewportAction::Restart);
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Kill Terminal").clicked() {
                actions.push(TerminalViewportAction::Kill);
                ui.close_menu();
            }
        });

        if resp.hovered() {
            let wheel_y = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel_y.abs() > 2.0 {
                let lines = (wheel_y / 14.0).round() as isize;
                if lines != 0 {
                    if mouse_mode != vt100::MouseProtocolMode::None && !shift_held {
                        let cp = ui
                            .ctx()
                            .pointer_hover_pos()
                            .map(cell_at_pos)
                            .unwrap_or(TermCellPos { row: 0, col: 0 });
                        let btn = if lines > 0 { 64 } else { 65 };
                        let seq = encode_sgr_mouse(btn, cp.col, cp.row, true);
                        for _ in 0..lines.unsigned_abs().min(5) {
                            let _ = self.send(&seq);
                        }
                    } else if alt_screen {
                        let seq: &[u8] = if lines > 0 { b"\x1b[A" } else { b"\x1b[B" };
                        for _ in 0..lines.unsigned_abs().min(5) {
                            let _ = self.send(seq);
                        }
                    } else {
                        self.scroll_lines(lines);
                    }
                }
            }
        }

        if focused {
            let events = ui.input(|i| i.events.clone());
            let has_paste_event = events.iter().any(|e| matches!(e, Event::Paste(_)));
            for ev in events {
                if let Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = &ev
                {
                    if *key == Key::PageUp && modifiers.shift {
                        self.scroll_lines(rows as isize / 2);
                        continue;
                    }
                    if *key == Key::PageDown && modifiers.shift {
                        self.scroll_lines(-(rows as isize / 2));
                        continue;
                    }
                    if *key == Key::ArrowUp
                        && (modifiers.ctrl || modifiers.command)
                        && !modifiers.alt
                    {
                        self.scroll_to_prev_command();
                        continue;
                    }
                    if *key == Key::ArrowDown
                        && (modifiers.ctrl || modifiers.command)
                        && !modifiers.alt
                    {
                        self.scroll_to_next_command();
                        continue;
                    }
                    if *key == Key::V && (modifiers.ctrl || modifiers.command) && !modifiers.alt {
                        if !has_paste_event {
                            if let Some(txt) = read_system_clipboard() {
                                self.send_paste(&txt);
                            }
                        }
                        continue;
                    }
                    if *key == Key::C && (modifiers.ctrl || modifiers.command) {
                        if modifiers.shift {
                            if let Some(txt) = self.selected_text() {
                                actions.push(TerminalViewportAction::CopyText(txt));
                            }
                            continue;
                        } else if let Some(txt) = self.selected_text() {
                            actions.push(TerminalViewportAction::CopyText(txt));
                            self.selection = None;
                            continue;
                        }
                    }
                    if *key == Key::K && (modifiers.ctrl || modifiers.command) && !modifiers.shift {
                        actions.push(TerminalViewportAction::Clear);
                        continue;
                    }
                    if *key == Key::F && (modifiers.ctrl || modifiers.command) && !modifiers.shift {
                        actions.push(TerminalViewportAction::OpenFind);
                        continue;
                    }
                }
                if let Some(bytes) = encode_key_event_ext(&ev, app_cursor, bracketed_paste) {
                    self.selection = None;
                    let _ = self.send(&bytes);
                }
            }
        }

        if find.is_some() {
            let toggle_rect = Rect::from_min_size(
                Pos2::new(
                    (rect.right() - scrollbar_w - 58.0).max(rect.left()),
                    rect.top() + 4.0,
                ),
                Vec2::new(54.0, 22.0),
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(toggle_rect), |ui| {
                self.render_find_option_toggles(ui, palette);
            });
        }

        (actions, total_matches)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    fn key_event(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn encodes_vt100_keys_and_ctrl_sequences() {
        assert_eq!(
            encode_key_event(&key_event(Key::Tab, Modifiers::NONE)),
            Some(b"\t".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::Tab, Modifiers::SHIFT)),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::ArrowUp, Modifiers::NONE)),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_key_event_ext(&key_event(Key::ArrowUp, Modifiers::NONE), true, false),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::ArrowDown, Modifiers::NONE)),
            Some(b"\x1b[B".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::ArrowRight, Modifiers::NONE)),
            Some(b"\x1b[C".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::ArrowLeft, Modifiers::NONE)),
            Some(b"\x1b[D".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::Home, Modifiers::NONE)),
            Some(b"\x1b[H".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::End, Modifiers::NONE)),
            Some(b"\x1b[F".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::PageUp, Modifiers::NONE)),
            Some(b"\x1b[5~".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::PageDown, Modifiers::NONE)),
            Some(b"\x1b[6~".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::Insert, Modifiers::NONE)),
            Some(b"\x1b[2~".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::Delete, Modifiers::NONE)),
            Some(b"\x1b[3~".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::C, Modifiers::CTRL)),
            Some(vec![0x03])
        );
        assert_eq!(encode_key_event(&key_event(Key::V, Modifiers::CTRL)), None);
        assert_eq!(
            encode_key_event_ext(&Event::Paste("echo hi".into()), false, true),
            Some(b"\x1b[200~echo hi\x1b[201~".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::D, Modifiers::CTRL)),
            Some(vec![0x04])
        );
        assert_eq!(
            encode_key_event(&Event::Text("ls -la".into())),
            Some(b"ls -la".to_vec())
        );
    }

    #[test]
    fn renders_ansi_inverse_italic_underline_cursor_and_scrollback() {
        let mut parser = vt100::Parser::new(4, 24, 100);
        for i in 0..8 {
            parser.process(format!("line {i}\r\n").as_bytes());
        }
        parser.process(b"\x1b[3;4;7mstyled\x1b[0m\x1b[38;2;124;77;255mpurple");
        let job = render_screen_layout(
            &mut parser,
            0,
            Color32::LIGHT_GRAY,
            Color32::BLACK,
            Color32::from_rgb(124, 77, 255),
            true,
            true,
            true,
        );
        assert!(job.text.contains("styled"));
        assert!(job.text.contains("purple"));
        assert!(job.sections.iter().any(|s| s.format.italics));
        assert!(job.sections.iter().any(|s| s.format.underline.width > 0.0));
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::from_rgb(124, 77, 255)));

        let scrolled = screen_visible_text(&mut parser, 4);
        assert!(scrolled.contains("line 1"));
        assert_eq!(
            ansi_color(vt100::Color::Idx(2), Color32::WHITE, true, false),
            Color32::from_rgb(13, 188, 121)
        );
        assert_eq!(
            ansi_color(vt100::Color::Idx(7), Color32::BLACK, false, false),
            Color32::from_rgb(85, 85, 85)
        );
    }

    #[test]
    fn spawns_real_shell_and_emits_initial_output_after_resize() {
        let term = Terminal::open_with_profile(
            Path::new("."),
            ShellProfile::Default,
            egui::Context::default(),
        );
        let mut term = term.expect("default terminal shell should spawn cleanly");
        term.resize(40, 100);
        let _ = term.send(b"echo DARDCOR_TERM_READY\r");
        let deadline = std::time::Instant::now() + Duration::from_secs(6);
        let mut saw_output = false;
        while std::time::Instant::now() < deadline {
            if term.visible_text().contains("DARDCOR_TERM_READY") {
                saw_output = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let text = term.visible_text();
        assert!(
            saw_output,
            "expected resized terminal to display output, exited={}, contents={:?}",
            term.has_exited(),
            text
        );
    }

    #[test]
    fn test_safe_set_scrollback_allows_up_to_scrollback_lines() {
        let mut parser = vt100::Parser::new(5, 40, SCROLLBACK_LINES);
        for i in 0..100 {
            parser.process(format!("line {i}\r\n").as_bytes());
        }
        let actual = safe_set_scrollback(&mut parser, 50);
        assert_eq!(actual, 50);
    }

    #[test]
    fn test_find_link_at_col_wide_chars_file_uri_extensionless_and_paren_line_col() {
        assert_eq!(
            find_link_at_col("中文 https://example.com", 5),
            Some((5, 24, "https://example.com".to_string(), true))
        );
        assert_eq!(
            find_link_at_col("open file:///tmp/test.rs", 6),
            Some((5, 24, "file:///tmp/test.rs".to_string(), true))
        );
        assert_eq!(
            find_link_at_col("edit Makefile now", 6),
            Some((5, 13, "Makefile".to_string(), false))
        );
        assert_eq!(
            find_link_at_col("check src/Dockerfile", 8),
            Some((6, 20, "src/Dockerfile".to_string(), false))
        );
        assert_eq!(
            find_link_at_col("at src/main.rs(42,10) error", 5),
            Some((3, 21, "src/main.rs(42,10)".to_string(), false))
        );
        assert_eq!(
            split_path_line_col("src/main.rs(42,10)"),
            ("src/main.rs".to_string(), 42, 10)
        );
        assert_eq!(
            split_path_line_col("src/lib.rs(7)"),
            ("src/lib.rs".to_string(), 7, 1)
        );
    }

    #[test]
    fn test_find_matches_in_scrollback_regex_whole_word_and_abs_row() {
        let mut parser = vt100::Parser::new(4, 40, SCROLLBACK_LINES);
        for i in 0..20 {
            if i == 2 {
                parser.process(b"foo_bar foo\r\n");
            } else if i == 18 {
                parser.process(b"FOO baz\r\n");
            } else {
                parser.process(format!("row {i}\r\n").as_bytes());
            }
        }
        let whole_word_opts = TerminalFindOptions {
            case_sensitive: false,
            regex: false,
            whole_word: true,
        };
        let matches = find_matches_in_parser(&mut parser, "foo", whole_word_opts);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].abs_row, 2);
        assert_eq!(matches[0].col_start, 8);
        assert_eq!(matches[0].col_end, 11);
        assert_eq!(matches[1].abs_row, 18);

        let regex_opts = TerminalFindOptions {
            case_sensitive: true,
            regex: true,
            whole_word: false,
        };
        let rx_matches = find_matches_in_parser(&mut parser, r"foo_\w+", regex_opts);
        assert_eq!(rx_matches.len(), 1);
        assert_eq!(rx_matches[0].abs_row, 2);
        assert_eq!(rx_matches[0].col_start, 0);
        assert_eq!(rx_matches[0].col_end, 7);
    }

    #[test]
    fn test_decscusr_parsing_and_cursor_contrast() {
        assert_eq!(
            parse_decscusr(b"\x1b[1 q"),
            Some((TermCursorStyle::Block, true))
        );
        assert_eq!(
            parse_decscusr(b"\x1b[2 q"),
            Some((TermCursorStyle::Block, false))
        );
        assert_eq!(
            parse_decscusr(b"\x1b[3 q"),
            Some((TermCursorStyle::Underline, true))
        );
        assert_eq!(
            parse_decscusr(b"\x1b[4 q"),
            Some((TermCursorStyle::Underline, false))
        );
        assert_eq!(
            parse_decscusr(b"\x1b[5 q"),
            Some((TermCursorStyle::Line, true))
        );
        assert_eq!(
            parse_decscusr(b"\x1b[6 q"),
            Some((TermCursorStyle::Line, false))
        );
        assert_eq!(
            contrast_fg_for_bg(Color32::from_rgb(240, 240, 100)),
            Color32::BLACK
        );
        assert_eq!(
            contrast_fg_for_bg(Color32::from_rgb(20, 20, 40)),
            Color32::WHITE
        );
    }

    #[test]
    fn test_sgr_mouse_and_extended_key_encodings_and_html_export() {
        assert_eq!(encode_sgr_mouse(0, 9, 4, true), b"\x1b[<0;10;5M".to_vec());
        assert_eq!(encode_sgr_mouse(0, 9, 4, false), b"\x1b[<0;10;5m".to_vec());
        assert_eq!(encode_sgr_mouse(64, 0, 0, true), b"\x1b[<64;1;1M".to_vec());

        assert_eq!(
            encode_key_event(&key_event(Key::Space, Modifiers::CTRL)),
            Some(vec![0x00])
        );
        assert_eq!(
            encode_key_event(&key_event(Key::A, Modifiers::ALT)),
            Some(b"\x1ba".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::ArrowUp, Modifiers::ALT)),
            Some(b"\x1b[1;3A".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::ArrowDown, Modifiers::ALT)),
            Some(b"\x1b[1;3B".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::Home, Modifiers::ALT)),
            Some(b"\x1b[1;3H".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::End, Modifiers::ALT)),
            Some(b"\x1b[1;3F".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::Delete, Modifiers::ALT)),
            Some(b"\x1b[3;3~".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::F1, Modifiers::SHIFT)),
            Some(b"\x1b[1;2P".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::F5, Modifiers::CTRL)),
            Some(b"\x1b[15;5~".to_vec())
        );
        assert_eq!(
            encode_key_event(&key_event(Key::F12, Modifiers::SHIFT)),
            Some(b"\x1b[24;2~".to_vec())
        );

        let mut parser = vt100::Parser::new(4, 30, 100);
        parser.process(b"\x1b[31ma<b&c\x1b[0m");
        let html = screen_visible_html(&mut parser, 0, Color32::LIGHT_GRAY, Color32::BLACK, true);
        assert!(html.starts_with("<pre"));
        assert!(html.contains("a&lt;b&amp;c"));
        assert!(html.ends_with("</pre>"));
    }

    #[test]
    fn test_wide_char_run_splitting_and_text_attributes() {
        let mut parser = vt100::Parser::new(4, 24, 100);
        parser.process("a中b".as_bytes());
        let runs = collect_row_runs(
            parser.screen(),
            0,
            24,
            Color32::LIGHT_GRAY,
            Color32::BLACK,
            true,
            None,
        );
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].start_col, 0);
        assert_eq!(runs[0].text, "a");
        assert_eq!(runs[1].start_col, 1);
        assert_eq!(runs[1].text, "中");
        assert_eq!(runs[1].col_span, 2);
        assert_eq!(runs[2].start_col, 3);
        assert_eq!(runs[2].text, "b");

        let style = CellRunStyle {
            fg: Color32::WHITE,
            bold: true,
            italic: true,
            dim: true,
            underline: true,
            strikethrough: true,
            hidden: false,
        };
        let fmt = build_run_text_format(FontId::monospace(13.5), style, Color32::BLACK);
        assert!(fmt.italics);
        assert!(fmt.underline.width > 0.0);
        assert!(fmt.strikethrough.width > 0.0);
        assert!(fmt.color.r() < 255);
    }

    #[test]
    fn test_osc633_shell_integration_markers_and_split_chunks() {
        let mut parser = vt100::Parser::new(6, 40, 100);
        let mut osc_tail = Vec::new();
        let mut markers = Vec::new();

        process_chunk_with_osc633(
            &mut parser,
            b"\x1b]633;A\x07PS > \x1b]633;B\x07echo ok\r\n\x1b]633;C\x07ok\r\n\x1b]633;D;0\x07",
            &mut osc_tail,
            &mut markers,
        );
        assert_eq!(markers.len(), 1);
        assert_eq!(markers[0].abs_row, 0);
        assert!(markers[0].command_started);
        assert_eq!(markers[0].exit_code, Some(0));

        process_chunk_with_osc633(
            &mut parser,
            b"\x1b]633;A\x07PS > \x1b]633;B\x07false\r\n\x1b]633;D;1",
            &mut osc_tail,
            &mut markers,
        );
        process_chunk_with_osc633(
            &mut parser,
            b"\x07\x1b]633;A\x1b\\$ ",
            &mut osc_tail,
            &mut markers,
        );
        assert_eq!(markers.len(), 3);
        assert_eq!(markers[1].exit_code, Some(1));
        assert_eq!(markers[2].exit_code, None);
    }

    #[test]
    fn test_collect_command_rows_osc633_and_heuristic_fallback() {
        let mut parser = vt100::Parser::new(4, 40, 100);
        parser.process(b"PS > cmd1\r\nout1\r\n$ cmd2\r\nout2\r\nline5\r\n");
        let empty_markers = Arc::new(Mutex::new(Vec::new()));
        let heuristic_rows = collect_command_rows(&mut parser, &empty_markers);
        assert_eq!(heuristic_rows, vec![0, 2]);

        let osc_markers = Arc::new(Mutex::new(vec![
            ShellCommandMarker {
                abs_row: 1,
                exit_code: Some(0),
                command_started: true,
                command_line: Some("echo 1".to_string()),
            },
            ShellCommandMarker {
                abs_row: 4,
                exit_code: Some(2),
                command_started: true,
                command_line: Some("false".to_string()),
            },
        ]));
        let osc_rows = collect_command_rows(&mut parser, &osc_markers);
        assert_eq!(osc_rows, vec![1, 4]);
    }

    #[test]
    fn test_terminal_quick_fixes_sticky_and_osc633_command_line() {
        let mut parser = vt100::Parser::new(6, 60, 100);
        let mut osc_tail = Vec::new();
        let mut markers = Vec::new();
        process_chunk_with_osc633(
            &mut parser,
            b"\x1b]633;A\x07$ \x1b]633;E;git staus\x07\x1b]633;C\x07\r\n\x1b]633;D;1\x07",
            &mut osc_tail,
            &mut markers,
        );
        assert_eq!(markers.len(), 1);
        assert_eq!(markers[0].command_line.as_deref(), Some("git staus"));

        assert!(find_sticky_command(&markers, 0).is_none());
        assert_eq!(
            find_sticky_command(&markers, 3).and_then(|m| m.command_line.as_deref()),
            Some("git staus")
        );

        let similar = detect_terminal_quick_fixes(
            "git staus",
            &[
                "git: 'staus' is not a git command. See 'git --help'.".to_string(),
                "The most similar command is".to_string(),
                "    status".to_string(),
            ],
            Some(1),
        );
        assert!(similar.iter().any(|q| matches!(
            &q.action,
            TerminalQuickFixAction::RunCommand(cmd) if cmd == "git status"
        )));

        let upstream = detect_terminal_quick_fixes(
            "git push",
            &[
                "fatal: The current branch feat/x has no upstream branch.".to_string(),
                "    git push --set-upstream origin feat/x".to_string(),
            ],
            Some(128),
        );
        assert!(upstream.iter().any(|q| matches!(
            &q.action,
            TerminalQuickFixAction::RunCommand(cmd) if cmd == "git push --set-upstream origin feat/x"
        )));

        let two_dash = detect_terminal_quick_fixes(
            "git log -all",
            &["error: did you mean `--all` (with two dashes)?".to_string()],
            Some(129),
        );
        assert!(two_dash.iter().any(|q| matches!(
            &q.action,
            TerminalQuickFixAction::RunCommand(cmd) if cmd == "git log --all"
        )));

        let ff = detect_terminal_quick_fixes(
            "git status",
            &[
                "Your branch is behind 'origin/main' by 2 commits, and can be fast-forwarded."
                    .to_string(),
            ],
            Some(0),
        );
        assert!(ff.iter().any(|q| matches!(
            &q.action,
            TerminalQuickFixAction::RunCommand(cmd) if cmd == "git pull"
        )));

        let pr = detect_terminal_quick_fixes(
            "git push origin feat/x",
            &["remote:   https://github.com/org/repo/pull/new/feat/x".to_string()],
            Some(0),
        );
        assert!(pr.iter().any(|q| matches!(
            &q.action,
            TerminalQuickFixAction::OpenUrl(url) if url == "https://github.com/org/repo/pull/new/feat/x"
        )));

        let port = detect_terminal_quick_fixes(
            "node server.js",
            &["Error: listen EADDRINUSE: address already in use 0.0.0.0:3000".to_string()],
            Some(1),
        );
        assert!(port
            .iter()
            .any(|q| matches!(&q.action, TerminalQuickFixAction::FreePort(3000))));
    }
}
