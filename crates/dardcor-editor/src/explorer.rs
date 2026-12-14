/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{
    icons::{
        icon_button, paint_file_icon, paint_folder_icon, paint_ui_icon, ui_icon_glyph, UiIcon,
    },
    theme::{codicon_font, ThemePalette},
};
use eframe::egui::{self, Align2, Color32, Key, Pos2, RichText, ScrollArea, Sense, Stroke, Vec2};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct TreeEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
}

#[derive(Clone)]
pub struct OutlineSymbol {
    pub kind: &'static str,
    pub name: String,
    pub line: usize,
    pub color: Color32,
}

#[derive(Clone)]
pub enum TreePendingAction {
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
}

pub enum ExplorerEvent {
    OpenFile(PathBuf),
    RevealInTerminal(PathBuf),
    CopyText(String),
    Status(String),
}

pub enum ExplorerExtraEvent {
    PathDeleted(PathBuf),
    PathRenamed { old: PathBuf, new: PathBuf },
    FindInFolder(String),
    OpenCommitDiff(String),
    RestoreLocalHistory(String),
    AddFolderToWorkspace,
    CloseOpenEditor(usize),
    ActivateOpenEditor(usize),
}

#[allow(dead_code)]
pub enum ExplorerParityAction {
    OpenToSide(PathBuf),
    CompareFiles { left: PathBuf, right: PathBuf },
}

pub struct OpenEditorEntry<'a> {
    pub index: usize,
    pub name: &'a str,
    pub dirty: bool,
    pub active: bool,
}

pub fn clean_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(stripped) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{stripped}"));
    }
    if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        return PathBuf::from(stripped);
    }
    path.to_path_buf()
}

pub fn canonical_clean(path: &Path) -> io::Result<PathBuf> {
    Ok(clean_path(&path.canonicalize()?))
}

pub fn read_dir_entries(path: &Path) -> io::Result<Vec<TreeEntry>> {
    let mut list = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let p = clean_path(&entry.path());
        let is_dir = p.is_dir();
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if name == ".git" {
            continue;
        }
        list.push(TreeEntry {
            path: p,
            name,
            is_dir,
        });
    }
    list.sort_by(|a, b| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    Ok(list)
}

pub fn scan_outline(text: &str, lang_id: &str) -> Vec<OutlineSymbol> {
    let mut out = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let trimmed = raw.trim();
        let line = idx + 1;
        if lang_id == "markdown" {
            if trimmed.starts_with('#') {
                let heading = trimmed.trim_start_matches('#').trim();
                if !heading.is_empty() {
                    out.push(OutlineSymbol {
                        kind: "H",
                        name: heading.to_string(),
                        line,
                        color: Color32::from_rgb(86, 156, 214),
                    });
                }
            }
            continue;
        }
        if lang_id == "toml" {
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                let sec = trimmed.trim_matches(['[', ']']).trim();
                if !sec.is_empty() {
                    out.push(OutlineSymbol {
                        kind: "M",
                        name: sec.to_string(),
                        line,
                        color: Color32::from_rgb(156, 220, 254),
                    });
                }
            }
            continue;
        }
        if lang_id == "json" || lang_id == "jsonc" {
            if raw.starts_with("  \"") && (trimmed.ends_with('{') || trimmed.ends_with('[')) {
                if let Some(end_q) = trimmed[1..].find('"') {
                    let key = &trimmed[1..1 + end_q];
                    if !key.is_empty() {
                        out.push(OutlineSymbol {
                            kind: "M",
                            name: key.to_string(),
                            line,
                            color: Color32::from_rgb(156, 220, 254),
                        });
                    }
                }
            }
            continue;
        }
        for (kw, kind, color) in [
            (
                "pub(crate) async fn ",
                "fn",
                Color32::from_rgb(220, 220, 170),
            ),
            ("pub(crate) fn ", "fn", Color32::from_rgb(220, 220, 170)),
            ("pub(super) fn ", "fn", Color32::from_rgb(220, 220, 170)),
            ("pub const fn ", "fn", Color32::from_rgb(220, 220, 170)),
            ("pub unsafe fn ", "fn", Color32::from_rgb(220, 220, 170)),
            ("pub async fn ", "fn", Color32::from_rgb(220, 220, 170)),
            ("pub fn ", "fn", Color32::from_rgb(220, 220, 170)),
            ("const fn ", "fn", Color32::from_rgb(220, 220, 170)),
            ("unsafe fn ", "fn", Color32::from_rgb(220, 220, 170)),
            ("async fn ", "fn", Color32::from_rgb(220, 220, 170)),
            ("fn ", "fn", Color32::from_rgb(220, 220, 170)),
            ("pub(crate) struct ", "S", Color32::from_rgb(78, 201, 176)),
            ("pub struct ", "S", Color32::from_rgb(78, 201, 176)),
            ("struct ", "S", Color32::from_rgb(78, 201, 176)),
            ("pub(crate) enum ", "E", Color32::from_rgb(78, 201, 176)),
            ("pub enum ", "E", Color32::from_rgb(78, 201, 176)),
            ("enum ", "E", Color32::from_rgb(78, 201, 176)),
            ("pub trait ", "T", Color32::from_rgb(179, 136, 255)),
            ("trait ", "T", Color32::from_rgb(179, 136, 255)),
            ("impl ", "I", Color32::from_rgb(197, 134, 192)),
            ("pub mod ", "M", Color32::from_rgb(156, 220, 254)),
            ("mod ", "M", Color32::from_rgb(156, 220, 254)),
            (
                "export default async function ",
                "fn",
                Color32::from_rgb(220, 220, 170),
            ),
            (
                "export default function ",
                "fn",
                Color32::from_rgb(220, 220, 170),
            ),
            (
                "export async function ",
                "fn",
                Color32::from_rgb(220, 220, 170),
            ),
            ("export function ", "fn", Color32::from_rgb(220, 220, 170)),
            ("async function ", "fn", Color32::from_rgb(220, 220, 170)),
            ("function ", "fn", Color32::from_rgb(220, 220, 170)),
            (
                "export default class ",
                "C",
                Color32::from_rgb(78, 201, 176),
            ),
            ("export class ", "C", Color32::from_rgb(78, 201, 176)),
            ("class ", "C", Color32::from_rgb(78, 201, 176)),
            ("export interface ", "I", Color32::from_rgb(78, 201, 176)),
            ("interface ", "I", Color32::from_rgb(78, 201, 176)),
            ("export type ", "T", Color32::from_rgb(78, 201, 176)),
            ("type ", "T", Color32::from_rgb(78, 201, 176)),
            ("export const ", "M", Color32::from_rgb(156, 220, 254)),
            ("async def ", "fn", Color32::from_rgb(220, 220, 170)),
            ("def ", "fn", Color32::from_rgb(220, 220, 170)),
            ("func ", "fn", Color32::from_rgb(220, 220, 170)),
        ] {
            if let Some(rest) = trimmed.strip_prefix(kw) {
                let ident: String = rest
                    .chars()
                    .take_while(|c| {
                        c.is_alphanumeric() || *c == '_' || *c == ':' || *c == '<' || *c == '>'
                    })
                    .collect();
                if !ident.is_empty() {
                    out.push(OutlineSymbol {
                        kind,
                        name: ident,
                        line,
                        color,
                    });
                }
                break;
            }
        }
    }
    out
}

fn reveal_in_os_explorer(path: &Path) {
    #[cfg(windows)]
    {
        let arg = format!("/select,{}", path.display());
        let _ = std::process::Command::new("explorer.exe").arg(arg).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
}

fn duplicate_path(src: &Path) -> io::Result<PathBuf> {
    let parent = src
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent folder"))?;
    duplicate_into(src, parent)
}

fn duplicate_into(src: &Path, dest_dir: &Path) -> io::Result<PathBuf> {
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("copy");
    let ext = src.extension().and_then(|s| s.to_str());
    for i in 1..1000 {
        let suffix = if i == 1 {
            "copy".to_string()
        } else {
            format!("copy_{i}")
        };
        let name = match ext {
            Some(e) => format!("{stem}.{suffix}.{e}"),
            None => format!("{stem}_{suffix}"),
        };
        let candidate = dest_dir.join(name);
        if !candidate.exists() {
            if src.is_dir() {
                copy_dir_recursive(src, &candidate)?;
            } else {
                fs::copy(src, &candidate)?;
            }
            return Ok(candidate);
        }
    }
    Err(io::Error::other("Could not find free copy name"))
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else {
            fs::copy(entry.path(), dst_path)?;
        }
    }
    Ok(())
}

fn folder_git_color(
    dir: &Path,
    git_statuses: &HashMap<PathBuf, String>,
    palette: &ThemePalette,
) -> Option<Color32> {
    let mut best: Option<u8> = None;
    for (p, code) in git_statuses {
        if p.starts_with(dir) {
            let prio = match code.as_str() {
                "D" => 3,
                "M" => 2,
                _ => 1,
            };
            if best.is_none_or(|b| prio > b) {
                best = Some(prio);
            }
        }
    }
    match best {
        Some(3) => Some(palette.git_deleted),
        Some(2) => Some(palette.git_modified),
        Some(1) => Some(palette.git_added),
        _ => None,
    }
}

fn truncate_name(name: &str, max_chars: usize) -> String {
    if name.chars().count() <= max_chars {
        return name.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = name.chars().take(keep).collect();
    out.push('…');
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OutlineSortMode {
    Position,
    Name,
    Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineEntry {
    pub hash: String,
    pub date: String,
    pub author: String,
    pub message: String,
}

pub fn sort_and_filter_outline(
    symbols: &[OutlineSymbol],
    sort: OutlineSortMode,
    filter: &str,
) -> Vec<OutlineSymbol> {
    let q = filter.trim().to_ascii_lowercase();
    let mut out: Vec<OutlineSymbol> = symbols
        .iter()
        .filter(|s| q.is_empty() || s.name.to_ascii_lowercase().contains(&q))
        .cloned()
        .collect();
    match sort {
        OutlineSortMode::Position => out.sort_by_key(|s| s.line),
        OutlineSortMode::Name => out.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.line.cmp(&b.line))
        }),
        OutlineSortMode::Kind => out.sort_by(|a, b| {
            a.kind
                .cmp(b.kind)
                .then_with(|| {
                    a.name
                        .to_ascii_lowercase()
                        .cmp(&b.name.to_ascii_lowercase())
                })
                .then_with(|| a.line.cmp(&b.line))
        }),
    }
    out
}

pub fn parse_timeline_line(raw: &str) -> Option<TimelineEntry> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = trimmed.splitn(4, '|');
    if let (Some(hash), Some(date), Some(author), Some(message)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    {
        let hash = hash.trim();
        if !hash.is_empty() {
            return Some(TimelineEntry {
                hash: hash.to_string(),
                date: date.trim().to_string(),
                author: author.trim().to_string(),
                message: message.trim().to_string(),
            });
        }
    }
    let (hash, message) = match trimmed.split_once(char::is_whitespace) {
        Some((h, m)) => (h.trim(), m.trim()),
        None => (trimmed, ""),
    };
    if hash.is_empty() {
        return None;
    }
    Some(TimelineEntry {
        hash: hash.to_string(),
        date: String::new(),
        author: String::new(),
        message: message.to_string(),
    })
}

pub struct ExplorerView<'a> {
    pub active_file: Option<&'a Path>,
    pub git_statuses: &'a HashMap<PathBuf, String>,
    pub outline: &'a [OutlineSymbol],
    pub timeline: &'a [String],
}

pub struct ExplorerState {
    pub expanded: HashSet<PathBuf>,
    pub cache: BTreeMap<PathBuf, Vec<TreeEntry>>,
    pub selected: Option<PathBuf>,
    pub selected_paths: HashSet<PathBuf>,
    pub last_clicked: Option<PathBuf>,
    pub pending: Option<TreePendingAction>,
    pub input_name: String,
    pub focus_input: bool,
    pub show_open_editors: bool,
    pub open_editors_open: bool,
    pub workspace_open: bool,
    pub outline_open: bool,
    pub timeline_open: bool,
    pub outline_sort: OutlineSortMode,
    pub outline_filter: String,
    pub timeline_refresh_requested: bool,
    pub compact_folders: bool,
    pub filter_open: bool,
    pub filter_query: String,
    pub clipboard: Option<(Vec<PathBuf>, bool)>,
    pub compare_source: Option<PathBuf>,
    pub extra_roots: Vec<PathBuf>,
    pub extra_roots_collapsed: HashSet<PathBuf>,
    extra_events: Vec<ExplorerExtraEvent>,
    parity_actions: Vec<ExplorerParityAction>,
}

impl ExplorerState {
    pub fn new(root: &Path) -> Self {
        let mut expanded = HashSet::new();
        expanded.insert(root.to_path_buf());
        let mut cache = BTreeMap::new();
        if let Ok(list) = read_dir_entries(root) {
            cache.insert(root.to_path_buf(), list);
        }
        Self {
            expanded,
            cache,
            selected: None,
            selected_paths: HashSet::new(),
            last_clicked: None,
            pending: None,
            input_name: String::new(),
            focus_input: false,
            show_open_editors: false,
            open_editors_open: true,
            workspace_open: true,
            outline_open: false,
            timeline_open: false,
            outline_sort: OutlineSortMode::Position,
            outline_filter: String::new(),
            timeline_refresh_requested: false,
            compact_folders: true,
            filter_open: false,
            filter_query: String::new(),
            clipboard: None,
            compare_source: None,
            extra_roots: Vec::new(),
            extra_roots_collapsed: HashSet::new(),
            extra_events: Vec::new(),
            parity_actions: Vec::new(),
        }
    }

    pub fn take_extra_events(&mut self) -> Vec<ExplorerExtraEvent> {
        std::mem::take(&mut self.extra_events)
    }

    #[allow(dead_code)]
    pub fn take_timeline_refresh(&mut self) -> bool {
        std::mem::take(&mut self.timeline_refresh_requested)
    }

    #[allow(dead_code)]
    pub fn take_parity_actions(&mut self) -> Vec<ExplorerParityAction> {
        std::mem::take(&mut self.parity_actions)
    }

    pub fn apply_selection_click(
        &mut self,
        path: &Path,
        ctrl: bool,
        shift: bool,
        visible_order: &[PathBuf],
    ) {
        if shift {
            if let Some(anchor) = &self.last_clicked {
                if let (Some(i1), Some(i2)) = (
                    visible_order.iter().position(|p| p == anchor),
                    visible_order.iter().position(|p| p == path),
                ) {
                    let (lo, hi) = if i1 <= i2 { (i1, i2) } else { (i2, i1) };
                    self.selected_paths.clear();
                    for p in &visible_order[lo..=hi] {
                        self.selected_paths.insert(p.clone());
                    }
                    self.selected = Some(path.to_path_buf());
                    return;
                }
            }
        }
        if ctrl {
            if self.selected_paths.contains(path) {
                self.selected_paths.remove(path);
            } else {
                self.selected_paths.insert(path.to_path_buf());
            }
            self.selected = Some(path.to_path_buf());
            self.last_clicked = Some(path.to_path_buf());
            return;
        }
        self.selected_paths.clear();
        self.selected_paths.insert(path.to_path_buf());
        self.selected = Some(path.to_path_buf());
        self.last_clicked = Some(path.to_path_buf());
    }

    pub fn set_clipboard_copy(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.clipboard = Some((paths, false));
        }
    }

    pub fn set_clipboard_cut(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.clipboard = Some((paths, true));
        }
    }

    pub fn clipboard_count(&self) -> usize {
        self.clipboard.as_ref().map_or(0, |(v, _)| v.len())
    }

    pub fn paste_clipboard_into(&mut self, dest_dir: &Path) -> io::Result<Vec<PathBuf>> {
        let Some((paths, is_cut)) = self.clipboard.clone() else {
            return Ok(Vec::new());
        };
        let mut results = Vec::new();
        for src in paths {
            let Some(fname) = src.file_name() else {
                continue;
            };
            let mut target = dest_dir.join(fname);
            if is_cut {
                if target == src {
                    continue;
                }
                if target.exists() {
                    target = duplicate_into(&src, dest_dir)?;
                    let _ = if src.is_dir() {
                        fs::remove_dir_all(&src)
                    } else {
                        fs::remove_file(&src)
                    };
                } else {
                    fs::rename(&src, &target)?;
                }
                if let Some(old_parent) = src.parent() {
                    if let Ok(list) = read_dir_entries(old_parent) {
                        self.cache.insert(old_parent.to_path_buf(), list);
                    }
                }
            } else if target.exists() {
                target = duplicate_into(&src, dest_dir)?;
            } else if src.is_dir() {
                copy_dir_recursive(&src, &target)?;
            } else {
                fs::copy(&src, &target)?;
            }
            results.push(target);
        }
        if is_cut {
            self.clipboard = None;
        }
        if let Ok(list) = read_dir_entries(dest_dir) {
            self.cache.insert(dest_dir.to_path_buf(), list);
        }
        Ok(results)
    }

    pub fn select_for_compare(&mut self, path: PathBuf) {
        self.compare_source = Some(path);
    }

    pub fn compare_with_selected(&mut self, path: &Path) -> Option<(PathBuf, PathBuf)> {
        let left = self.compare_source.clone()?;
        let right = path.to_path_buf();
        self.parity_actions
            .push(ExplorerParityAction::CompareFiles {
                left: left.clone(),
                right: right.clone(),
            });
        Some((left, right))
    }

    pub fn refresh_all(&mut self, root: &Path) {
        self.cache.clear();
        if let Ok(list) = read_dir_entries(root) {
            self.cache.insert(root.to_path_buf(), list);
        }
        for extra in &self.extra_roots {
            if let Ok(list) = read_dir_entries(extra) {
                self.cache.insert(extra.clone(), list);
            }
        }
        let dirs: Vec<PathBuf> = self.expanded.iter().cloned().collect();
        for dir in dirs {
            if let Ok(list) = read_dir_entries(&dir) {
                self.cache.insert(dir, list);
            }
        }
    }

    /// Adds a secondary workspace folder (multi-root). Re-adding an existing
    /// folder is a no-op so callers can pass workspace file entries freely.
    pub fn add_root(&mut self, root: &Path) {
        if self.extra_roots.iter().any(|p| p == root) {
            return;
        }
        self.extra_roots.push(root.to_path_buf());
        self.extra_roots_collapsed.remove(root);
        self.expanded.insert(root.to_path_buf());
        if let Ok(list) = read_dir_entries(root) {
            self.cache.insert(root.to_path_buf(), list);
        }
    }

    pub fn remove_root(&mut self, root: &Path) {
        self.extra_roots.retain(|p| p != root);
        self.extra_roots_collapsed.remove(root);
        self.expanded.remove(root);
        self.cache.remove(root);
    }

    pub fn toggle_dir(&mut self, dir: &Path) {
        if self.expanded.contains(dir) {
            self.expanded.remove(dir);
        } else {
            self.expanded.insert(dir.to_path_buf());
            if let Ok(list) = read_dir_entries(dir) {
                self.cache.insert(dir.to_path_buf(), list);
            }
        }
    }

    pub fn collapse_all(&mut self, root: &Path) {
        self.expanded.clear();
        self.expanded.insert(root.to_path_buf());
    }

    pub fn begin_new_file(&mut self, root: &Path) {
        let dir = self.target_dir(root);
        self.expanded.insert(dir.clone());
        if !self.cache.contains_key(&dir) {
            if let Ok(list) = read_dir_entries(&dir) {
                self.cache.insert(dir.clone(), list);
            }
        }
        self.pending = Some(TreePendingAction::NewFile(dir));
        self.input_name.clear();
        self.focus_input = true;
    }

    pub fn begin_new_folder(&mut self, root: &Path) {
        let dir = self.target_dir(root);
        self.expanded.insert(dir.clone());
        if !self.cache.contains_key(&dir) {
            if let Ok(list) = read_dir_entries(&dir) {
                self.cache.insert(dir.clone(), list);
            }
        }
        self.pending = Some(TreePendingAction::NewFolder(dir));
        self.input_name.clear();
        self.focus_input = true;
    }

    fn target_dir(&self, root: &Path) -> PathBuf {
        if let Some(sel) = &self.selected {
            if sel.is_dir() {
                return sel.clone();
            }
            if let Some(parent) = sel.parent() {
                return parent.to_path_buf();
            }
        }
        root.to_path_buf()
    }

    pub fn render_open_editors_section(
        &mut self,
        ui: &mut egui::Ui,
        editors: &[OpenEditorEntry<'_>],
        palette: &ThemePalette,
    ) {
        let title = format!("OPEN EDITORS ({})", editors.len());
        if section_header(ui, &title, self.open_editors_open, palette) {
            self.open_editors_open = !self.open_editors_open;
        }
        if !self.open_editors_open {
            return;
        }
        if editors.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(
                    RichText::new("No open editors")
                        .size(11.0)
                        .color(palette.muted),
                );
            });
            return;
        }
        let max_h = ((editors.len() as f32) * 22.0).min(110.0);
        ScrollArea::vertical()
            .id_salt("open_editors_scroll")
            .max_height(max_h)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for ed in editors {
                    let w = ui.available_width();
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if ed.active {
                        ui.painter().rect_filled(rect, 0.0, palette.list_active);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, 0.0, palette.list_hover);
                    }
                    let painter = ui.painter_at(rect);
                    let close_r = egui::Rect::from_center_size(
                        Pos2::new(rect.left() + 14.0, rect.center().y),
                        Vec2::splat(16.0),
                    );
                    let close_resp = ui.interact(
                        close_r,
                        ui.make_persistent_id(("oe_close", ed.index)),
                        Sense::click(),
                    );
                    if ed.dirty && !resp.hovered() && !close_resp.hovered() {
                        painter.circle_filled(close_r.center(), 3.2, palette.accent_bright);
                    } else if resp.hovered() || close_resp.hovered() {
                        paint_ui_icon(
                            &painter,
                            close_r.center(),
                            UiIcon::Close,
                            if close_resp.hovered() {
                                Color32::WHITE
                            } else {
                                palette.muted
                            },
                            0.74,
                        );
                    }
                    paint_file_icon(
                        &painter,
                        Pos2::new(rect.left() + 28.0, rect.center().y),
                        ed.name,
                    );
                    painter.text(
                        Pos2::new(rect.left() + 40.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        truncate_name(ed.name, 26),
                        egui::FontId::proportional(12.0),
                        if ed.active && palette.dark {
                            Color32::WHITE
                        } else {
                            palette.text
                        },
                    );
                    if close_resp.clicked() {
                        self.extra_events
                            .push(ExplorerExtraEvent::CloseOpenEditor(ed.index));
                    } else if resp.clicked() {
                        self.extra_events
                            .push(ExplorerExtraEvent::ActivateOpenEditor(ed.index));
                    }
                }
            });
    }

    pub fn render_with_open_editors(
        &mut self,
        ui: &mut egui::Ui,
        root: &Path,
        view: &ExplorerView<'_>,
        open_editors: &[OpenEditorEntry<'_>],
        palette: &ThemePalette,
    ) -> (Vec<ExplorerEvent>, Option<usize>) {
        let timeline = view.timeline;
        let outline = view.outline;
        let mut events = Vec::new();
        let mut jump_line = None;

        let (top_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(top_rect), |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("EXPLORER")
                        .size(11.0)
                        .color(if palette.dark {
                            Color32::WHITE
                        } else {
                            palette.text
                        })
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(6.0);
                    ui.menu_button(
                        RichText::new(ui_icon_glyph(UiIcon::MoreHorizontal))
                            .font(codicon_font(15.0))
                            .color(palette.muted),
                        |ui| {
                            if ui.button("New File").clicked() {
                                self.begin_new_file(root);
                                ui.close_menu();
                            }
                            if ui.button("New Folder").clicked() {
                                self.begin_new_folder(root);
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui
                                .checkbox(&mut self.show_open_editors, "Open Editors")
                                .clicked()
                            {
                                ui.close_menu();
                            }
                            if ui.checkbox(&mut self.outline_open, "Outline").clicked() {
                                ui.close_menu();
                            }
                            if ui.checkbox(&mut self.timeline_open, "Timeline").clicked() {
                                ui.close_menu();
                            }
                            if ui
                                .checkbox(&mut self.compact_folders, "Compact Folders")
                                .clicked()
                            {
                                ui.close_menu();
                            }
                            if ui
                                .checkbox(&mut self.filter_open, "Filter on Type")
                                .clicked()
                            {
                                if !self.filter_open {
                                    self.filter_query.clear();
                                }
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("Refresh Explorer").clicked() {
                                self.refresh_all(root);
                                ui.close_menu();
                            }
                            if ui.button("Add Folder to Workspace...").clicked() {
                                self.extra_events
                                    .push(ExplorerExtraEvent::AddFolderToWorkspace);
                                ui.close_menu();
                            }
                            if ui.button("Collapse Folders in Explorer").clicked() {
                                self.collapse_all(root);
                                ui.close_menu();
                            }
                        },
                    );
                });
            });
        });

        if self.show_open_editors {
            self.render_open_editors_section(ui, open_editors, palette);
        }

        let ws_name = root
            .file_name()
            .unwrap_or(root.as_os_str())
            .to_string_lossy()
            .to_ascii_uppercase();

        let (header_row, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
        let row_hovered = ui.rect_contains_pointer(header_row);

        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(header_row), |ui| {
            ui.horizontal_centered(|ui| {
                let toggle_w = if row_hovered {
                    (header_row.width() - 96.0).max(80.0)
                } else {
                    header_row.width()
                };
                let (t_rect, t_resp) =
                    ui.allocate_exact_size(Vec2::new(toggle_w, 24.0), Sense::click());
                if t_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let chev = if self.workspace_open {
                    UiIcon::ChevronDown
                } else {
                    UiIcon::ChevronRight
                };
                paint_ui_icon(
                    &ui.painter_at(t_rect),
                    Pos2::new(t_rect.left() + 12.0, t_rect.center().y),
                    chev,
                    palette.text,
                    0.82,
                );
                ui.painter().text(
                    Pos2::new(t_rect.left() + 24.0, t_rect.center().y),
                    Align2::LEFT_CENTER,
                    &ws_name,
                    egui::FontId::proportional(11.0),
                    if palette.dark {
                        Color32::WHITE
                    } else {
                        palette.text
                    },
                );
                if t_resp.clicked() {
                    self.workspace_open = !self.workspace_open;
                }

                if row_hovered {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(4.0);
                        if icon_button(
                            ui,
                            UiIcon::CollapseAll,
                            palette.muted,
                            palette.list_hover,
                            "Collapse Folders",
                        )
                        .clicked()
                        {
                            self.collapse_all(root);
                        }
                        if icon_button(
                            ui,
                            UiIcon::Refresh,
                            palette.muted,
                            palette.list_hover,
                            "Refresh Explorer",
                        )
                        .clicked()
                        {
                            self.refresh_all(root);
                        }
                        if icon_button(
                            ui,
                            UiIcon::NewFolder,
                            palette.muted,
                            palette.list_hover,
                            "New Folder",
                        )
                        .clicked()
                        {
                            self.begin_new_folder(root);
                        }
                        if icon_button(
                            ui,
                            UiIcon::Filter,
                            if self.filter_open || !self.filter_query.is_empty() {
                                palette.accent_bright
                            } else {
                                palette.muted
                            },
                            palette.list_hover,
                            "Filter Files",
                        )
                        .clicked()
                        {
                            self.filter_open = !self.filter_open;
                            if !self.filter_open {
                                self.filter_query.clear();
                            }
                        }
                        if icon_button(
                            ui,
                            UiIcon::NewFile,
                            palette.muted,
                            palette.list_hover,
                            "New File",
                        )
                        .clicked()
                        {
                            self.begin_new_file(root);
                        }
                    });
                }
            });
        });

        if self.workspace_open && (self.filter_open || !self.filter_query.is_empty()) {
            egui::Frame::none()
                .inner_margin(egui::Margin::symmetric(8.0, 3.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let edit = egui::TextEdit::singleline(&mut self.filter_query)
                            .hint_text("Filter files...")
                            .desired_width((ui.available_width() - 24.0).max(60.0));
                        ui.add(edit);
                        if icon_button(
                            ui,
                            UiIcon::Close,
                            palette.muted,
                            palette.list_hover,
                            "Clear Filter",
                        )
                        .clicked()
                        {
                            self.filter_query.clear();
                            self.filter_open = false;
                        }
                    });
                });
        }

        let (tree_height, outline_max_h, timeline_max_h) =
            balance_accordion_heights(ui.available_height(), self.outline_open, self.timeline_open);

        if self.workspace_open {
            ScrollArea::vertical()
                .id_salt("explorer_tree_scroll")
                .max_height(tree_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let mut rows = Vec::new();
                    self.collect_rows(root, 0, &mut rows);
                    let visible_order: Vec<PathBuf> =
                        rows.iter().map(|(e, _)| e.path.clone()).collect();
                    if rows.is_empty() && self.pending.is_none() {
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            ui.label(
                                RichText::new(if !self.filter_query.trim().is_empty() {
                                    "No matching files."
                                } else {
                                    "No files in this folder yet. Click New File above to create one."
                                })
                                .size(11.5)
                                .color(palette.muted),
                            );
                        });
                    }
                    for (entry, depth) in rows {
                        self.render_row(
                            ui,
                            root,
                            &entry,
                            depth,
                            &visible_order,
                            view,
                            palette,
                            &mut events,
                        );
                    }
                    if let Some(TreePendingAction::NewFile(dir))
                    | Some(TreePendingAction::NewFolder(dir)) = self.pending.clone()
                    {
                        if dir == root {
                            self.render_inline_prompt(ui, palette, &mut events);
                        }
                    }
                    // Multi-root workspace: every secondary folder gets its own
                    // collapsible section directly below the primary tree.
                    for extra in self.extra_roots.clone() {
                        let open = !self.extra_roots_collapsed.contains(&extra);
                        let name = extra
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| extra.display().to_string());
                        let (h_rect, h_resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 24.0),
                            Sense::click(),
                        );
                        if h_resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        paint_ui_icon(
                            &ui.painter_at(h_rect),
                            Pos2::new(h_rect.left() + 12.0, h_rect.center().y),
                            if open {
                                UiIcon::ChevronDown
                            } else {
                                UiIcon::ChevronRight
                            },
                            palette.text,
                            0.82,
                        );
                        ui.painter().text(
                            Pos2::new(h_rect.left() + 24.0, h_rect.center().y),
                            Align2::LEFT_CENTER,
                            &name,
                            egui::FontId::proportional(11.0),
                            if palette.dark {
                                Color32::WHITE
                            } else {
                                palette.text
                            },
                        );
                        let mut remove_root = false;
                        let mut collapse_all_root = false;
                        if h_resp.clicked() {
                            if open {
                                self.extra_roots_collapsed.insert(extra.clone());
                            } else {
                                self.extra_roots_collapsed.remove(&extra);
                            }
                        }
                        h_resp.context_menu(|ui| {
                            if ui.button("Collapse Folder").clicked() {
                                collapse_all_root = true;
                                ui.close_menu();
                            }
                            if ui.button("Remove Folder from Workspace").clicked() {
                                remove_root = true;
                                ui.close_menu();
                            }
                        });
                        if collapse_all_root {
                            self.extra_roots_collapsed.insert(extra.clone());
                        }
                        if remove_root {
                            self.remove_root(&extra);
                            continue;
                        }
                        if open {
                            if !self.cache.contains_key(&extra) {
                                if let Ok(list) = read_dir_entries(&extra) {
                                    self.cache.insert(extra.clone(), list);
                                }
                            }
                            let mut extra_rows = Vec::new();
                            self.collect_rows(&extra, 1, &mut extra_rows);
                            let extra_order: Vec<PathBuf> =
                                extra_rows.iter().map(|(e, _)| e.path.clone()).collect();
                            for (entry, depth) in extra_rows {
                                self.render_row(
                                    ui,
                                    &extra,
                                    &entry,
                                    depth,
                                    &extra_order,
                                    view,
                                    palette,
                                    &mut events,
                                );
                            }
                            if let Some(TreePendingAction::NewFile(dir))
                            | Some(TreePendingAction::NewFolder(dir)) = self.pending.clone()
                            {
                                if dir == extra {
                                    self.render_inline_prompt(ui, palette, &mut events);
                                }
                            }
                        }
                    }
                });
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            if self.timeline_open {
                ui.horizontal(|ui| {
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new(format!("{} commits", timeline.len()))
                            .size(10.5)
                            .color(palette.muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(4.0);
                        if icon_button(
                            ui,
                            UiIcon::Refresh,
                            palette.text,
                            palette.list_hover,
                            "Refresh Timeline",
                        )
                        .clicked()
                        {
                            self.timeline_refresh_requested = true;
                        }
                    });
                });
                ScrollArea::vertical()
                    .id_salt("timeline_scroll")
                    .max_height(timeline_max_h)
                    .show(ui, |ui| {
                        if timeline.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(16.0);
                                ui.label(
                                    RichText::new(
                                        "Open a tracked file to view its Git commit timeline.",
                                    )
                                    .size(11.5)
                                    .color(palette.muted),
                                );
                            });
                        } else {
                            for line in timeline {
                                let Some(entry) = parse_timeline_line(line) else {
                                    continue;
                                };
                                let label_text = if entry.message.is_empty() {
                                    entry.hash.clone()
                                } else {
                                    entry.message.clone()
                                };
                                ui.horizontal(|ui| {
                                    ui.add_space(14.0);
                                    ui.vertical(|ui| {
                                        let resp = ui.selectable_label(
                                            false,
                                            RichText::new(&label_text)
                                                .size(11.5)
                                                .color(palette.text),
                                        );
                                        if !entry.author.is_empty() || !entry.date.is_empty() {
                                            let meta = if !entry.author.is_empty()
                                                && !entry.date.is_empty()
                                            {
                                                format!(
                                                    "{} | {} | {}",
                                                    entry.author, entry.date, entry.hash
                                                )
                                            } else {
                                                format!(
                                                    "{}{}{}",
                                                    entry.author, entry.date, entry.hash
                                                )
                                            };
                                            ui.label(
                                                RichText::new(meta).size(10.0).color(palette.muted),
                                            );
                                        }
                                        if resp.hovered() {
                                            ui.ctx()
                                                .set_cursor_icon(egui::CursorIcon::PointingHand);
                                        }
                                        let is_local = entry.hash.starts_with("local:");
                                        let hover_tip = if is_local {
                                            "Click to restore Local History snapshot"
                                        } else {
                                            "Click to view commit diff"
                                        };
                                        if resp.on_hover_text(hover_tip).clicked() {
                                            if let Some(snap_id) = entry.hash.strip_prefix("local:")
                                            {
                                                self.extra_events.push(
                                                    ExplorerExtraEvent::RestoreLocalHistory(
                                                        snap_id.to_string(),
                                                    ),
                                                );
                                            } else if entry.hash.len() >= 6
                                                && entry.hash.chars().all(|c| c.is_ascii_hexdigit())
                                            {
                                                self.extra_events.push(
                                                    ExplorerExtraEvent::OpenCommitDiff(entry.hash),
                                                );
                                            }
                                        }
                                    });
                                });
                            }
                        }
                    });
            }
            if section_header(ui, "TIMELINE", self.timeline_open, palette) {
                self.timeline_open = !self.timeline_open;
            }

            if self.outline_open {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.outline_filter)
                            .desired_width((ui.available_width() - 62.0).max(60.0))
                            .hint_text("Filter symbols..."),
                    );
                    let sort_label = match self.outline_sort {
                        OutlineSortMode::Position => "Pos",
                        OutlineSortMode::Name => "Name",
                        OutlineSortMode::Kind => "Kind",
                    };
                    if ui
                        .small_button(sort_label)
                        .on_hover_text("Cycle Outline sort (Position / Name / Kind)")
                        .clicked()
                    {
                        self.outline_sort = match self.outline_sort {
                            OutlineSortMode::Position => OutlineSortMode::Name,
                            OutlineSortMode::Name => OutlineSortMode::Kind,
                            OutlineSortMode::Kind => OutlineSortMode::Position,
                        };
                    }
                });
                let sorted_outline =
                    sort_and_filter_outline(outline, self.outline_sort, &self.outline_filter);
                ScrollArea::vertical()
                    .id_salt("outline_scroll")
                    .max_height(outline_max_h)
                    .show(ui, |ui| {
                        if sorted_outline.is_empty() {
                            ui.horizontal(|ui| {
                                ui.add_space(16.0);
                                let msg = if outline.is_empty() {
                                    "Open a source file to inspect symbols in Outline."
                                } else {
                                    "No symbols match the current filter."
                                };
                                ui.label(RichText::new(msg).size(11.5).color(palette.muted));
                            });
                        } else {
                            for sym in &sorted_outline {
                                ui.horizontal(|ui| {
                                    ui.add_space(14.0);
                                    let sym_ic = match sym.kind {
                                        "fn" => UiIcon::SymbolMethod,
                                        "S" | "C" => UiIcon::SymbolStruct,
                                        "E" => UiIcon::SymbolEnum,
                                        "T" | "I" => UiIcon::SymbolInterface,
                                        _ => UiIcon::SymbolModule,
                                    };
                                    let (ir, _) =
                                        ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                    paint_ui_icon(
                                        &ui.painter_at(ir),
                                        ir.center(),
                                        sym_ic,
                                        sym.color,
                                        0.86,
                                    );
                                    if ui
                                        .selectable_label(
                                            false,
                                            RichText::new(&sym.name).size(12.0).color(palette.text),
                                        )
                                        .clicked()
                                    {
                                        jump_line = Some(sym.line);
                                    }
                                });
                            }
                        }
                    });
            }
            if section_header(ui, "OUTLINE", self.outline_open, palette) {
                self.outline_open = !self.outline_open;
            }
        });

        (events, jump_line)
    }

    fn entry_matches_filter(&self, entry: &TreeEntry, q: &str) -> bool {
        if entry.name.to_ascii_lowercase().contains(q) {
            return true;
        }
        if entry.is_dir {
            if let Some(children) = self.cache.get(&entry.path) {
                return children.iter().any(|c| self.entry_matches_filter(c, q));
            }
        }
        false
    }

    fn collect_rows(&self, dir: &Path, depth: usize, out: &mut Vec<(TreeEntry, usize)>) {
        let q = self.filter_query.trim().to_ascii_lowercase();
        let Some(items) = self.cache.get(dir) else {
            return;
        };
        for item in items {
            if !q.is_empty() && !self.entry_matches_filter(item, &q) {
                continue;
            }
            if item.is_dir && self.compact_folders && q.is_empty() {
                let mut cur_path = item.path.clone();
                let mut display_name = item.name.clone();
                while self.expanded.contains(&cur_path) {
                    let Some(children) = self.cache.get(&cur_path) else {
                        break;
                    };
                    if children.len() == 1 && children[0].is_dir {
                        display_name.push('/');
                        display_name.push_str(&children[0].name);
                        cur_path = children[0].path.clone();
                    } else {
                        break;
                    }
                }
                let compacted = TreeEntry {
                    path: cur_path.clone(),
                    name: display_name,
                    is_dir: true,
                };
                out.push((compacted, depth));
                if self.expanded.contains(&cur_path) {
                    self.collect_rows(&cur_path, depth + 1, out);
                }
            } else {
                out.push((item.clone(), depth));
                if item.is_dir && (self.expanded.contains(&item.path) || !q.is_empty()) {
                    self.collect_rows(&item.path, depth + 1, out);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_row(
        &mut self,
        ui: &mut egui::Ui,
        root: &Path,
        entry: &TreeEntry,
        depth: usize,
        visible_order: &[PathBuf],
        view: &ExplorerView<'_>,
        palette: &ThemePalette,
        events: &mut Vec<ExplorerEvent>,
    ) {
        let active_file = view.active_file;
        let git_statuses = view.git_statuses;
        if let Some(TreePendingAction::Rename(target)) = &self.pending {
            if target == &entry.path {
                self.render_inline_prompt(ui, palette, events);
                return;
            }
        }

        let row_w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 22.0), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        let is_selected = self.selected_paths.contains(&entry.path)
            || self.selected.as_deref() == Some(entry.path.as_path())
            || active_file == Some(entry.path.as_path());
        let is_expanded = entry.is_dir && self.expanded.contains(&entry.path);

        if is_selected {
            ui.painter().rect_filled(rect, 0.0, palette.list_active);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 0.0, palette.list_hover);
        }

        let painter = ui.painter_at(rect);
        let indent_col = Color32::from_rgba_unmultiplied(
            palette.border.r(),
            palette.border.g(),
            palette.border.b(),
            90,
        );
        for lvl in 0..depth {
            let gx = rect.left() + 16.0 + (lvl as f32) * 14.0;
            painter.line_segment(
                [Pos2::new(gx, rect.top()), Pos2::new(gx, rect.bottom())],
                Stroke::new(1.0_f32, indent_col),
            );
        }

        let base_x = rect.left() + 14.0 + (depth as f32) * 14.0;
        let cy = rect.center().y;

        if entry.is_dir {
            let chev = if is_expanded {
                UiIcon::ChevronDown
            } else {
                UiIcon::ChevronRight
            };
            paint_ui_icon(&painter, Pos2::new(base_x, cy), chev, palette.muted, 0.8);
            let folder_col = if is_selected {
                palette.accent_bright
            } else if palette.name == "Dardcor Code Default" {
                Color32::from_rgb(154, 136, 194)
            } else {
                palette.accent
            };
            paint_folder_icon(
                &painter,
                Pos2::new(base_x + 15.0, cy),
                is_expanded,
                folder_col,
            );
        } else {
            paint_file_icon(&painter, Pos2::new(base_x + 14.0, cy), &entry.name);
        }

        let git_flag = git_statuses.get(&entry.path).map(String::as_str);
        let folder_dot = if entry.is_dir {
            folder_git_color(&entry.path, git_statuses, palette)
        } else {
            None
        };
        let name_color = match git_flag {
            Some("M") => palette.git_modified,
            Some("U") | Some("A") => palette.git_added,
            Some("D") => palette.git_deleted,
            _ => {
                if is_selected && palette.dark {
                    Color32::WHITE
                } else {
                    palette.text
                }
            }
        };

        let text_x = base_x + 27.0;
        let right_reserve = if git_flag.is_some() || folder_dot.is_some() {
            24.0
        } else {
            8.0
        };
        let avail_px = (rect.right() - right_reserve - text_x).max(24.0);
        let max_chars = ((avail_px / 6.8) as usize).max(4);
        let shown_name = truncate_name(&entry.name, max_chars);

        painter.text(
            Pos2::new(text_x, cy),
            Align2::LEFT_CENTER,
            &shown_name,
            egui::FontId::proportional(12.5),
            name_color,
        );

        if let Some(flag) = git_flag {
            painter.text(
                Pos2::new(rect.right() - 10.0, cy),
                Align2::RIGHT_CENTER,
                flag,
                egui::FontId::monospace(10.5),
                name_color,
            );
        } else if let Some(dot_col) = folder_dot {
            painter.circle_filled(Pos2::new(rect.right() - 12.0, cy), 2.2, dot_col);
        }

        if resp.clicked() {
            let (ctrl, shift) =
                ui.input(|i| (i.modifiers.ctrl || i.modifiers.mac_cmd, i.modifiers.shift));
            self.apply_selection_click(&entry.path, ctrl, shift, visible_order);
            if entry.is_dir {
                self.toggle_dir(&entry.path);
            } else if !ctrl && !shift {
                events.push(ExplorerEvent::OpenFile(entry.path.clone()));
            }
        }

        let rel_str = entry
            .path
            .strip_prefix(root)
            .unwrap_or(&entry.path)
            .to_string_lossy()
            .replace('\\', "/");

        resp.context_menu(|ui| {
            if !entry.is_dir {
                if ui.button("Open to the Side").clicked() {
                    self.parity_actions
                        .push(ExplorerParityAction::OpenToSide(entry.path.clone()));
                    events.push(ExplorerEvent::OpenFile(entry.path.clone()));
                    ui.close_menu();
                }
                ui.separator();
            }
            if entry.is_dir {
                if ui.button("New File").clicked() {
                    self.selected = Some(entry.path.clone());
                    self.expanded.insert(entry.path.clone());
                    self.pending = Some(TreePendingAction::NewFile(entry.path.clone()));
                    self.input_name.clear();
                    self.focus_input = true;
                    ui.close_menu();
                }
                if ui.button("New Folder").clicked() {
                    self.selected = Some(entry.path.clone());
                    self.expanded.insert(entry.path.clone());
                    self.pending = Some(TreePendingAction::NewFolder(entry.path.clone()));
                    self.input_name.clear();
                    self.focus_input = true;
                    ui.close_menu();
                }
                if ui.button("Find in Folder...").clicked() {
                    self.extra_events
                        .push(ExplorerExtraEvent::FindInFolder(format!("{rel_str}/**")));
                    ui.close_menu();
                }
                ui.separator();
            }
            if ui.button("Reveal in File Explorer").clicked() {
                reveal_in_os_explorer(&entry.path);
                ui.close_menu();
            }
            if ui.button("Open in Integrated Terminal").clicked() {
                let dir = if entry.is_dir {
                    entry.path.clone()
                } else {
                    entry
                        .path
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|| entry.path.clone())
                };
                events.push(ExplorerEvent::RevealInTerminal(dir));
                ui.close_menu();
            }
            ui.separator();
            let active_sel: Vec<PathBuf> =
                if self.selected_paths.contains(&entry.path) && !self.selected_paths.is_empty() {
                    self.selected_paths.iter().cloned().collect()
                } else {
                    vec![entry.path.clone()]
                };
            if ui.button("Cut").clicked() {
                let n = active_sel.len();
                self.set_clipboard_cut(active_sel.clone());
                events.push(ExplorerEvent::Status(format!("Cut {n} item(s)")));
                ui.close_menu();
            }
            if ui.button("Copy").clicked() {
                let n = active_sel.len();
                self.set_clipboard_copy(active_sel);
                events.push(ExplorerEvent::Status(format!("Copied {n} item(s)")));
                ui.close_menu();
            }
            let paste_dest = if entry.is_dir {
                entry.path.clone()
            } else {
                entry
                    .path
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| root.to_path_buf())
            };
            if ui
                .add_enabled(self.clipboard_count() > 0, egui::Button::new("Paste"))
                .clicked()
            {
                match self.paste_clipboard_into(&paste_dest) {
                    Ok(done) => events.push(ExplorerEvent::Status(format!(
                        "Pasted {} item(s)",
                        done.len()
                    ))),
                    Err(e) => events.push(ExplorerEvent::Status(e.to_string())),
                }
                ui.close_menu();
            }
            ui.separator();
            if !entry.is_dir {
                if ui.button("Select for Compare").clicked() {
                    self.select_for_compare(entry.path.clone());
                    events.push(ExplorerEvent::Status(format!(
                        "Selected {} for compare",
                        entry.name
                    )));
                    ui.close_menu();
                }
                if let Some(ref src) = self.compare_source {
                    if src != &entry.path && ui.button("Compare with Selected").clicked() {
                        if let Some((left, right)) = self.compare_with_selected(&entry.path) {
                            events.push(ExplorerEvent::Status(format!(
                                "Compare {} <-> {}",
                                left.file_name().unwrap_or_default().to_string_lossy(),
                                right.file_name().unwrap_or_default().to_string_lossy()
                            )));
                        }
                        ui.close_menu();
                    }
                }
                ui.separator();
            }
            if ui.button("Copy Path").clicked() {
                events.push(ExplorerEvent::CopyText(entry.path.display().to_string()));
                ui.close_menu();
            }
            if ui.button("Copy Relative Path").clicked() {
                events.push(ExplorerEvent::CopyText(rel_str.clone()));
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Duplicate").clicked() {
                match duplicate_path(&entry.path) {
                    Ok(copy_path) => {
                        if let Some(parent) = entry.path.parent() {
                            if let Ok(list) = read_dir_entries(parent) {
                                self.cache.insert(parent.to_path_buf(), list);
                            }
                        }
                        events.push(ExplorerEvent::Status(format!(
                            "Duplicated to {}",
                            copy_path.file_name().unwrap_or_default().to_string_lossy()
                        )));
                    }
                    Err(e) => events.push(ExplorerEvent::Status(e.to_string())),
                }
                ui.close_menu();
            }
            if ui.button("Rename").clicked() {
                self.pending = Some(TreePendingAction::Rename(entry.path.clone()));
                self.input_name = entry.name.clone();
                self.focus_input = true;
                ui.close_menu();
            }
            if ui.button("Delete").clicked() {
                let confirm = MessageDialog::new()
                    .set_title("Delete permanently")
                    .set_description(format!(
                        "Are you sure you want to permanently delete '{}'?",
                        entry.name
                    ))
                    .set_buttons(MessageButtons::YesNo)
                    .show();
                if matches!(confirm, MessageDialogResult::Yes) {
                    let res = if entry.is_dir {
                        fs::remove_dir_all(&entry.path)
                    } else {
                        fs::remove_file(&entry.path)
                    };
                    match res {
                        Ok(()) => {
                            if let Some(parent) = entry.path.parent() {
                                if let Ok(list) = read_dir_entries(parent) {
                                    self.cache.insert(parent.to_path_buf(), list);
                                }
                            }
                            self.extra_events
                                .push(ExplorerExtraEvent::PathDeleted(entry.path.clone()));
                            events.push(ExplorerEvent::Status(format!("Deleted {}", entry.name)));
                        }
                        Err(e) => events.push(ExplorerEvent::Status(e.to_string())),
                    }
                }
                ui.close_menu();
            }
        });

        if let Some(TreePendingAction::NewFile(dir)) | Some(TreePendingAction::NewFolder(dir)) =
            self.pending.clone()
        {
            if entry.is_dir && dir == entry.path && is_expanded {
                self.render_inline_prompt(ui, palette, events);
            }
        }
    }

    fn render_inline_prompt(
        &mut self,
        ui: &mut egui::Ui,
        palette: &ThemePalette,
        events: &mut Vec<ExplorerEvent>,
    ) {
        let Some(action) = self.pending.clone() else {
            return;
        };
        let mut commit = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            let edit = egui::TextEdit::singleline(&mut self.input_name)
                .hint_text("Enter name and press Enter")
                .desired_width(ui.available_width() - 12.0);
            let resp = ui.add(edit);
            let mut just_focused = false;
            if self.focus_input {
                resp.request_focus();
                self.focus_input = false;
                just_focused = true;
            }
            if ui.input(|i| i.key_pressed(Key::Enter)) {
                commit = true;
            }
            if ui.input(|i| i.key_pressed(Key::Escape))
                || (!just_focused
                    && resp.lost_focus()
                    && !commit
                    && ui.input(|i| i.pointer.any_pressed()))
            {
                cancel = true;
            }
        });
        let _ = palette;

        if commit {
            let trimmed = self.input_name.trim().to_string();
            self.pending = None;
            if trimmed.is_empty() || trimmed.contains("..") {
                return;
            }
            match action {
                TreePendingAction::NewFile(dir) => {
                    let target = dir.join(&trimmed);
                    if !target.exists() {
                        match fs::write(&target, "") {
                            Ok(()) => {
                                if let Ok(list) = read_dir_entries(&dir) {
                                    self.cache.insert(dir, list);
                                }
                                events.push(ExplorerEvent::OpenFile(target));
                            }
                            Err(e) => events.push(ExplorerEvent::Status(e.to_string())),
                        }
                    }
                }
                TreePendingAction::NewFolder(dir) => {
                    let target = dir.join(&trimmed);
                    match fs::create_dir_all(&target) {
                        Ok(()) => {
                            if let Ok(list) = read_dir_entries(&dir) {
                                self.cache.insert(dir, list);
                            }
                            self.expanded.insert(target);
                        }
                        Err(e) => events.push(ExplorerEvent::Status(e.to_string())),
                    }
                }
                TreePendingAction::Rename(old_path) => {
                    if let Some(parent) = old_path.parent() {
                        let new_path = parent.join(&trimmed);
                        match fs::rename(&old_path, &new_path) {
                            Ok(()) => {
                                if let Ok(list) = read_dir_entries(parent) {
                                    self.cache.insert(parent.to_path_buf(), list);
                                }
                                self.extra_events.push(ExplorerExtraEvent::PathRenamed {
                                    old: old_path,
                                    new: new_path,
                                });
                                events.push(ExplorerEvent::Status(format!("Renamed to {trimmed}")));
                            }
                            Err(e) => events.push(ExplorerEvent::Status(e.to_string())),
                        }
                    }
                }
            }
        } else if cancel {
            self.pending = None;
        }
    }
}

pub fn balance_accordion_heights(
    avail_h: f32,
    outline_open: bool,
    timeline_open: bool,
) -> (f32, f32, f32) {
    let header_overhead = 46.0_f32;
    let usable = (avail_h - header_overhead).max(60.0);
    match (outline_open, timeline_open) {
        (false, false) => (usable, 0.0, 0.0),
        (true, false) => {
            let outline_h = (usable * 0.35).clamp(36.0, 130.0);
            let tree_h = (usable - outline_h).max(60.0);
            (tree_h, outline_h, 0.0)
        }
        (false, true) => {
            let timeline_h = (usable * 0.35).clamp(36.0, 120.0);
            let tree_h = (usable - timeline_h).max(60.0);
            (tree_h, 0.0, timeline_h)
        }
        (true, true) => {
            let acc_budget = (usable * 0.45).min(240.0);
            let outline_h = (acc_budget * 0.5).max(36.0);
            let timeline_h = (acc_budget - outline_h).max(36.0);
            let tree_h = (usable - outline_h - timeline_h).max(60.0);
            (tree_h, outline_h, timeline_h)
        }
    }
}

fn section_header(ui: &mut egui::Ui, title: &str, open: bool, palette: &ThemePalette) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 23.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(rect, 0.0, palette.list_hover);
    }
    let painter = ui.painter_at(rect);
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0_f32, palette.border),
    );
    let chev = if open {
        UiIcon::ChevronDown
    } else {
        UiIcon::ChevronRight
    };
    paint_ui_icon(
        &painter,
        Pos2::new(rect.left() + 12.0, rect.center().y),
        chev,
        palette.text,
        0.8,
    );
    painter.text(
        Pos2::new(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(11.0),
        if palette.dark {
            Color32::WHITE
        } else {
            palette.text
        },
    );
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_windows_unc_prefix_cleanly() {
        let p = Path::new(r"\\?\C:\Users\Dardcor\Code");
        assert_eq!(clean_path(p), PathBuf::from(r"C:\Users\Dardcor\Code"));
        let unc = Path::new(r"\\?\UNC\server\share\repo");
        assert_eq!(clean_path(unc), PathBuf::from(r"\\server\share\repo"));
    }

    #[test]
    fn extracts_outline_symbols_from_rust_and_markdown() {
        let rust_src = "pub(crate) struct App {}\npub async fn main() {}\nimpl App {}\n";
        let syms = scan_outline(rust_src, "rust");
        assert_eq!(syms.len(), 3);
        assert_eq!(syms[0].name, "App");
        assert_eq!(syms[1].name, "main");

        let md = "# Title\nText\n## Section\n";
        let md_syms = scan_outline(md, "markdown");
        assert_eq!(md_syms.len(), 2);
        assert_eq!(md_syms[1].name, "Section");

        let toml_src = "[package]\nname = \"app\"\n[dependencies]\n";
        let toml_syms = scan_outline(toml_src, "toml");
        assert_eq!(toml_syms.len(), 2);
        assert_eq!(toml_syms[0].name, "package");
    }

    #[test]
    fn test_compact_folders_collapses_single_child_dir_chain() {
        let root = PathBuf::from("/ws");
        let a = root.join("src");
        let b = a.join("app");
        let f = b.join("main.rs");

        let mut state = ExplorerState::new(&root);
        state.compact_folders = true;
        state.cache.clear();
        state.expanded.clear();
        state.expanded.insert(root.clone());
        state.expanded.insert(a.clone());
        state.expanded.insert(b.clone());
        state.cache.insert(
            root.clone(),
            vec![TreeEntry {
                path: a.clone(),
                name: "src".to_string(),
                is_dir: true,
            }],
        );
        state.cache.insert(
            a.clone(),
            vec![TreeEntry {
                path: b.clone(),
                name: "app".to_string(),
                is_dir: true,
            }],
        );
        state.cache.insert(
            b.clone(),
            vec![TreeEntry {
                path: f.clone(),
                name: "main.rs".to_string(),
                is_dir: false,
            }],
        );

        let mut rows = Vec::new();
        state.collect_rows(&root, 0, &mut rows);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0.name, "src/app");
        assert_eq!(rows[0].0.path, b);
        assert_eq!(rows[1].0.name, "main.rs");
        assert_eq!(rows[1].1, 1);

        state.compact_folders = false;
        rows.clear();
        state.collect_rows(&root, 0, &mut rows);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].0.name, "src");
        assert_eq!(rows[1].0.name, "app");
    }

    #[test]
    fn test_filter_on_type_filters_tree_rows() {
        let root = PathBuf::from("/ws_filter");
        let mut state = ExplorerState::new(&root);
        state.cache.insert(
            root.clone(),
            vec![
                TreeEntry {
                    path: root.join("alpha.rs"),
                    name: "alpha.rs".to_string(),
                    is_dir: false,
                },
                TreeEntry {
                    path: root.join("beta.txt"),
                    name: "beta.txt".to_string(),
                    is_dir: false,
                },
            ],
        );
        state.filter_query = "alpha".to_string();
        let mut rows = Vec::new();
        state.collect_rows(&root, 0, &mut rows);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0.name, "alpha.rs");
    }

    #[test]
    fn test_multi_select_ctrl_and_shift_click() {
        let root = PathBuf::from("/ws_sel");
        let p1 = root.join("a.rs");
        let p2 = root.join("b.rs");
        let p3 = root.join("c.rs");
        let visible = vec![p1.clone(), p2.clone(), p3.clone()];

        let mut state = ExplorerState::new(&root);
        state.apply_selection_click(&p1, false, false, &visible);
        assert_eq!(state.selected_paths.len(), 1);
        assert!(state.selected_paths.contains(&p1));

        state.apply_selection_click(&p3, true, false, &visible);
        assert_eq!(state.selected_paths.len(), 2);
        assert!(state.selected_paths.contains(&p1));
        assert!(state.selected_paths.contains(&p3));

        state.apply_selection_click(&p1, false, false, &visible);
        state.apply_selection_click(&p3, false, true, &visible);
        assert_eq!(state.selected_paths.len(), 3);
        assert!(state.selected_paths.contains(&p2));
    }

    #[test]
    fn test_clipboard_copy_cut_paste_and_compare() {
        let base = std::env::temp_dir().join(format!("dardcor_exp_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let src_dir = base.join("src");
        let dst_dir = base.join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();
        let file_a = src_dir.join("hello.txt");
        fs::write(&file_a, "hello").unwrap();

        let mut state = ExplorerState::new(&base);
        state.set_clipboard_copy(vec![file_a.clone()]);
        assert_eq!(state.clipboard_count(), 1);
        let pasted = state.paste_clipboard_into(&dst_dir).unwrap();
        assert_eq!(pasted.len(), 1);
        assert!(dst_dir.join("hello.txt").exists());
        assert!(file_a.exists());

        state.set_clipboard_cut(vec![file_a.clone()]);
        let moved = state.paste_clipboard_into(&base).unwrap();
        assert_eq!(moved.len(), 1);
        assert!(base.join("hello.txt").exists());
        assert!(!file_a.exists());

        state.select_for_compare(base.join("hello.txt"));
        assert_eq!(
            state.compare_source.as_deref(),
            Some(base.join("hello.txt").as_path())
        );
        let pair = state.compare_with_selected(&dst_dir.join("hello.txt"));
        assert!(pair.is_some());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_balance_accordion_heights_prevents_tree_clipping() {
        let (tree_h, outline_h, timeline_h) = balance_accordion_heights(180.0, true, true);
        assert!(tree_h >= 60.0);
        assert!(tree_h + outline_h + timeline_h <= 180.0 + 1.0);
    }

    #[test]
    fn sort_and_filter_outline_sorts_and_filters_correctly() {
        let syms = vec![
            OutlineSymbol {
                kind: "fn",
                name: "zeta".into(),
                line: 30,
                color: Color32::WHITE,
            },
            OutlineSymbol {
                kind: "S",
                name: "Alpha".into(),
                line: 10,
                color: Color32::WHITE,
            },
            OutlineSymbol {
                kind: "fn",
                name: "beta_fn".into(),
                line: 20,
                color: Color32::WHITE,
            },
        ];

        let by_pos = sort_and_filter_outline(&syms, OutlineSortMode::Position, "");
        assert_eq!(
            by_pos.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["Alpha", "beta_fn", "zeta"]
        );

        let by_name = sort_and_filter_outline(&syms, OutlineSortMode::Name, "");
        assert_eq!(
            by_name.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["Alpha", "beta_fn", "zeta"]
        );

        let by_kind = sort_and_filter_outline(&syms, OutlineSortMode::Kind, "");
        assert_eq!(
            by_kind.iter().map(|s| s.kind).collect::<Vec<_>>(),
            vec!["S", "fn", "fn"]
        );

        let filtered = sort_and_filter_outline(&syms, OutlineSortMode::Name, "ETA");
        assert_eq!(
            filtered.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["beta_fn", "zeta"]
        );
    }

    #[test]
    fn parse_timeline_line_handles_pipe_format_and_oneline_fallback() {
        let parsed = parse_timeline_line("a1b2c3d|2026-12-05|Alice|Fix LSP rename").unwrap();
        assert_eq!(parsed.hash, "a1b2c3d");
        assert_eq!(parsed.date, "2026-12-05");
        assert_eq!(parsed.author, "Alice");
        assert_eq!(parsed.message, "Fix LSP rename");

        let fallback = parse_timeline_line("deadbee Initial commit").unwrap();
        assert_eq!(fallback.hash, "deadbee");
        assert_eq!(fallback.date, "");
        assert_eq!(fallback.author, "");
        assert_eq!(fallback.message, "Initial commit");

        assert!(parse_timeline_line("   ").is_none());
    }
}
