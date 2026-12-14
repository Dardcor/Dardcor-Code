/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{
    icons::{icon_button, paint_file_icon, paint_ui_icon, UiIcon},
    scm::draw_indeterminate_progress_bar,
    search::{apply_preserve_case, find_preview_match_ranges, Hit, SearchOptions},
    theme::ThemePalette,
};
use eframe::egui::{
    self, Align2, Color32, Key, Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Stroke,
    TextEdit, Vec2,
};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub enum SearchPanelAction {
    RunSearch,
    ClearResults,
    ReplaceAll { find: String, replace: String },
    OpenHit { path: PathBuf, line: u64 },
}

pub enum SearchExtraAction {
    ReplaceFile {
        path: PathBuf,
        find: String,
        replace: String,
    },
    DismissFile(PathBuf),
    CopyResults(String),
    OpenSearchEditor {
        title: String,
        body: String,
    },
}

pub struct SearchPanelState {
    pub query: String,
    pub replace: String,
    pub replace_open: bool,
    pub details_open: bool,
    pub options: SearchOptions,
    pub collapsed_files: HashSet<PathBuf>,
    pub confirm_replace: bool,
    pub use_ignore_files: bool,
    pub search_open_editors_only: bool,
    pub show_all_results: bool,
    pub limit: usize,
    pub focus_requested: bool,
    pending_query: Option<(String, f64)>,
    pub dismissed_hits: HashSet<(PathBuf, u64)>,
    pub query_history: Vec<String>,
    pub history_index: Option<usize>,
    extra_actions: Vec<SearchExtraAction>,
}

impl SearchPanelState {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            replace: String::new(),
            replace_open: false,
            details_open: false,
            options: SearchOptions::default(),
            collapsed_files: HashSet::new(),
            confirm_replace: false,
            use_ignore_files: true,
            search_open_editors_only: false,
            show_all_results: false,
            limit: 20_000,
            focus_requested: false,
            pending_query: None,
            dismissed_hits: HashSet::new(),
            query_history: Vec::new(),
            history_index: None,
            extra_actions: Vec::new(),
        }
    }

    pub fn take_extra_actions(&mut self) -> Vec<SearchExtraAction> {
        std::mem::take(&mut self.extra_actions)
    }

    pub fn record_query_history(&mut self, query: &str) {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.query_history.last().map(String::as_str) != Some(trimmed) {
            self.query_history.push(trimmed.to_string());
            if self.query_history.len() > 50 {
                self.query_history.remove(0);
            }
        }
        self.history_index = None;
    }

    pub fn recall_history_up(&mut self) {
        if self.query_history.is_empty() {
            return;
        }
        let next = match self.history_index {
            None => self.query_history.len() - 1,
            Some(0) => 0,
            Some(idx) => idx - 1,
        };
        self.history_index = Some(next);
        self.query = self.query_history[next].clone();
    }

    pub fn recall_history_down(&mut self) {
        let Some(idx) = self.history_index else {
            return;
        };
        if idx + 1 < self.query_history.len() {
            let next = idx + 1;
            self.history_index = Some(next);
            self.query = self.query_history[next].clone();
        } else {
            self.history_index = None;
            self.query.clear();
        }
    }

    pub fn dismiss_hit(&mut self, path: PathBuf, line: u64) {
        self.dismissed_hits.insert((path, line));
    }

    pub fn is_hit_dismissed(&self, path: &Path, line: u64) -> bool {
        self.dismissed_hits.contains(&(path.to_path_buf(), line))
    }

    pub fn reset_dismissed(&mut self) {
        self.dismissed_hits.clear();
    }

    pub fn render(
        &mut self,
        ui: &mut egui::Ui,
        root: &Path,
        hits: &[Hit],
        searched: bool,
        searching: bool,
        palette: &ThemePalette,
    ) -> Vec<SearchPanelAction> {
        let mut actions = Vec::new();
        let time = ui.ctx().input(|i| i.time);
        if searching {
            ui.ctx().request_repaint();
        }

        let (hdr_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(hdr_rect), |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("SEARCH")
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
                    if icon_button(
                        ui,
                        UiIcon::CollapseAll,
                        palette.muted,
                        palette.list_hover,
                        "Collapse All",
                    )
                    .clicked()
                    {
                        for h in hits {
                            self.collapsed_files.insert(h.path.clone());
                        }
                    }
                    if icon_button(
                        ui,
                        UiIcon::ExpandAll,
                        palette.muted,
                        palette.list_hover,
                        "Expand All",
                    )
                    .clicked()
                    {
                        self.collapsed_files.clear();
                    }
                    if icon_button(
                        ui,
                        UiIcon::ClearAll,
                        palette.muted,
                        palette.list_hover,
                        "Clear Search Results",
                    )
                    .clicked()
                    {
                        self.query.clear();
                        self.replace.clear();
                        self.confirm_replace = false;
                        self.show_all_results = false;
                        self.reset_dismissed();
                        actions.push(SearchPanelAction::ClearResults);
                    }
                    if !hits.is_empty()
                        && icon_button(
                            ui,
                            UiIcon::GoToFile,
                            palette.muted,
                            palette.list_hover,
                            "Open Results in Editor",
                        )
                        .clicked()
                    {
                        self.extra_actions
                            .push(SearchExtraAction::OpenSearchEditor {
                                title: format!("Search: {}", self.query),
                                body: format_search_editor_document(root, &self.query, hits),
                            });
                    }
                    if !hits.is_empty()
                        && icon_button(
                            ui,
                            UiIcon::Copy,
                            palette.muted,
                            palette.list_hover,
                            "Copy All Search Results",
                        )
                        .clicked()
                    {
                        self.extra_actions.push(SearchExtraAction::CopyResults(
                            format_copy_all_hits(root, hits),
                        ));
                    }
                    if icon_button(
                        ui,
                        UiIcon::Refresh,
                        if searching {
                            palette.accent_bright
                        } else {
                            palette.muted
                        },
                        palette.list_hover,
                        "Refresh Search",
                    )
                    .clicked()
                        && !self.query.is_empty()
                    {
                        let q_copy = self.query.clone();
                        self.record_query_history(&q_copy);
                        self.reset_dismissed();
                        actions.push(SearchPanelAction::RunSearch);
                    }
                });
            });
        });

        let (bar_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
        if searching {
            draw_indeterminate_progress_bar(ui.painter_at(bar_rect), bar_rect, time, palette);
        } else {
            ui.painter().line_segment(
                [bar_rect.left_center(), bar_rect.right_center()],
                Stroke::new(1.0_f32, palette.border),
            );
        }

        let input_bg = if palette.dark {
            Color32::BLACK
        } else {
            palette.editor
        };

        egui::Frame::none()
            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let chev_ic = if self.replace_open {
                        UiIcon::ChevronDown
                    } else {
                        UiIcon::ChevronRight
                    };
                    if icon_button(
                        ui,
                        chev_ic,
                        palette.muted,
                        palette.list_hover,
                        "Toggle Replace",
                    )
                    .clicked()
                    {
                        self.replace_open = !self.replace_open;
                    }

                    ui.vertical(|ui| {
                        let box_w = ui.available_width();
                        egui::Frame::none()
                            .fill(input_bg)
                            .stroke(Stroke::new(1.0_f32, palette.accent))
                            .rounding(Rounding::same(3.0))
                            .inner_margin(egui::Margin::symmetric(6.0, 3.0))
                            .show(ui, |ui| {
                                ui.set_width((box_w - 14.0).max(80.0));
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    let edit_w = (ui.available_width() - 68.0).max(40.0);
                                    let resp = ui.add(
                                        TextEdit::singleline(&mut self.query)
                                            .hint_text("Search")
                                            .frame(false)
                                            .desired_width(edit_w),
                                    );
                                    if std::mem::take(&mut self.focus_requested) {
                                        resp.request_focus();
                                    }
                                    if resp.has_focus() && ui.input(|i| i.key_pressed(Key::ArrowUp))
                                    {
                                        self.recall_history_up();
                                    }
                                    if resp.has_focus()
                                        && ui.input(|i| i.key_pressed(Key::ArrowDown))
                                    {
                                        self.recall_history_down();
                                    }
                                    if !self.query.is_empty()
                                        && resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(Key::Enter))
                                    {
                                        let q_copy = self.query.clone();
                                        self.record_query_history(&q_copy);
                                        self.reset_dismissed();
                                        actions.push(SearchPanelAction::RunSearch);
                                    }

                                    if toggle_option_btn(
                                        ui,
                                        UiIcon::CaseSensitive,
                                        self.options.case_sensitive,
                                        "Match Case",
                                        palette,
                                    ) {
                                        self.options.case_sensitive = !self.options.case_sensitive;
                                        if !self.query.is_empty() {
                                            actions.push(SearchPanelAction::RunSearch);
                                        }
                                    }
                                    if toggle_option_btn(
                                        ui,
                                        UiIcon::WholeWord,
                                        self.options.whole_word,
                                        "Match Whole Word",
                                        palette,
                                    ) {
                                        self.options.whole_word = !self.options.whole_word;
                                        if !self.query.is_empty() {
                                            actions.push(SearchPanelAction::RunSearch);
                                        }
                                    }
                                    if toggle_option_btn(
                                        ui,
                                        UiIcon::Regex,
                                        self.options.use_regex,
                                        "Use Regular Expression",
                                        palette,
                                    ) {
                                        self.options.use_regex = !self.options.use_regex;
                                        if !self.query.is_empty() {
                                            actions.push(SearchPanelAction::RunSearch);
                                        }
                                    }
                                });
                            });

                        if self.replace_open {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let rep_w = (box_w - 64.0).max(60.0);
                                egui::Frame::none()
                                    .fill(input_bg)
                                    .stroke(Stroke::new(1.0_f32, palette.border))
                                    .rounding(Rounding::same(3.0))
                                    .inner_margin(egui::Margin::symmetric(6.0, 3.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;
                                            ui.add(
                                                TextEdit::singleline(&mut self.replace)
                                                    .hint_text("Replace")
                                                    .frame(false)
                                                    .desired_width((rep_w - 22.0).max(40.0)),
                                            );
                                            if toggle_text_btn(
                                                ui,
                                                "AB",
                                                self.options.preserve_case,
                                                "Preserve Case",
                                                palette,
                                            ) {
                                                self.options.preserve_case =
                                                    !self.options.preserve_case;
                                            }
                                        });
                                    });
                                if icon_button(
                                    ui,
                                    UiIcon::ReplaceAll,
                                    if !hits.is_empty() && !self.query.is_empty() {
                                        palette.accent_bright
                                    } else {
                                        palette.muted
                                    },
                                    palette.list_hover,
                                    "Replace All across matched files",
                                )
                                .clicked()
                                    && !hits.is_empty()
                                    && !self.query.is_empty()
                                {
                                    self.confirm_replace = true;
                                }
                            });
                        }
                    });
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if searching {
                        ui.spinner();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(
                            ui,
                            UiIcon::MoreHorizontal,
                            if self.details_open {
                                palette.accent_bright
                            } else {
                                palette.muted
                            },
                            palette.list_hover,
                            "Toggle Search Details (files to include / exclude)",
                        )
                        .clicked()
                        {
                            self.details_open = !self.details_open;
                        }
                    });
                });

                if self.details_open {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("files to include")
                            .size(10.5)
                            .color(palette.muted),
                    );
                    egui::Frame::none()
                        .fill(input_bg)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(Rounding::same(3.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::singleline(&mut self.options.include_filter)
                                    .hint_text("e.g. **/*.rs, src/**/*.ts")
                                    .frame(false)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    ui.add_space(3.0);
                    ui.label(
                        RichText::new("files to exclude")
                            .size(10.5)
                            .color(palette.muted),
                    );
                    egui::Frame::none()
                        .fill(input_bg)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(Rounding::same(3.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                        .show(ui, |ui| {
                            ui.add(
                                TextEdit::singleline(&mut self.options.exclude_filter)
                                    .hint_text("e.g. **/tests/**, *.lock")
                                    .frame(false)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    ui.add_space(4.0);
                    if ui
                        .checkbox(
                            &mut self.use_ignore_files,
                            RichText::new("Use Exclude Settings and Ignore Files")
                                .size(10.8)
                                .color(palette.text),
                        )
                        .changed()
                        && !self.query.is_empty()
                    {
                        actions.push(SearchPanelAction::RunSearch);
                    }
                    if ui
                        .checkbox(
                            &mut self.search_open_editors_only,
                            RichText::new("Search Only in Open Editors")
                                .size(10.8)
                                .color(palette.text),
                        )
                        .changed()
                        && !self.query.is_empty()
                    {
                        actions.push(SearchPanelAction::RunSearch);
                    }
                }

                if self.confirm_replace {
                    let unique_f: HashSet<&PathBuf> = hits.iter().map(|h| &h.path).collect();
                    ui.add_space(5.0);
                    egui::Frame::none()
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.0_f32, palette.accent))
                        .rounding(Rounding::same(4.0))
                        .inner_margin(egui::Margin::same(6.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Replace {} matches across {} files?",
                                    hits.len(),
                                    unique_f.len()
                                ))
                                .size(11.0)
                                .color(palette.text),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui.small_button("Replace All").clicked() {
                                    self.confirm_replace = false;
                                    actions.push(SearchPanelAction::ReplaceAll {
                                        find: self.query.clone(),
                                        replace: self.replace.clone(),
                                    });
                                }
                                if ui.small_button("Cancel").clicked() {
                                    self.confirm_replace = false;
                                }
                            });
                        });
                }
            });

        let mut grouped: BTreeMap<PathBuf, Vec<&Hit>> = BTreeMap::new();
        let mut visible_count = 0usize;
        for h in hits {
            if self.is_hit_dismissed(&h.path, h.line) {
                continue;
            }
            if !self.show_all_results && visible_count >= self.limit {
                break;
            }
            grouped.entry(h.path.clone()).or_default().push(h);
            visible_count += 1;
        }

        if searched || searching {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                let summary = if searching {
                    format!("Searching... ({} matches so far)", hits.len())
                } else {
                    format!("{} results in {} files", visible_count, grouped.len())
                };
                ui.label(RichText::new(summary).size(11.0).color(palette.muted));
            });
            if !searching && hits.len() > self.limit && !self.show_all_results {
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(format!("Result limit ({}) reached.", self.limit))
                            .size(10.2)
                            .color(Color32::from_rgb(245, 158, 11)),
                    );
                    if ui.small_button("Show All").clicked() {
                        self.show_all_results = true;
                        actions.push(SearchPanelAction::RunSearch);
                    }
                });
            }
            ui.add_space(2.0);
        }

        ui.separator();

        let match_bg = Color32::from_rgba_unmultiplied(
            palette.accent.r(),
            palette.accent.g(),
            palette.accent.b(),
            105,
        );
        let del_bg = Color32::from_rgba_unmultiplied(248, 81, 73, 72);
        let add_bg = Color32::from_rgba_unmultiplied(46, 160, 67, 82);

        ScrollArea::vertical()
            .id_salt((
                "search_grouped_scroll",
                &self.query,
                &self.options.include_filter,
                &self.options.exclude_filter,
            ))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if !searched && !searching {
                    return;
                }
                if grouped.is_empty() && !searching {
                    egui::Frame::none()
                        .inner_margin(egui::Margin::symmetric(14.0, 8.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("No results found in workspace.")
                                    .size(11.5)
                                    .color(palette.muted),
                            );
                        });
                    return;
                }

                for (path, file_hits) in grouped {
                    let collapsed = self.collapsed_files.contains(&path);
                    let rel_path = path
                        .strip_prefix(root)
                        .map(Path::to_path_buf)
                        .unwrap_or_else(|_| {
                            let parent = path
                                .parent()
                                .and_then(Path::file_name)
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            PathBuf::from(parent).join(
                                path.file_name()
                                    .map(|n| n.to_os_string())
                                    .unwrap_or_default(),
                            )
                        });
                    let rel = rel_path.to_string_lossy().replace('\\', "/");
                    let (dir, fname) = match rel.rsplit_once('/') {
                        Some((d, f)) => (d, f),
                        None => ("", rel.as_str()),
                    };

                    let w = ui.available_width();
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
                    let hovered = ui.rect_contains_pointer(rect);
                    if hovered {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(rect, 0.0, palette.list_hover);
                    }
                    let painter = ui.painter_at(rect);
                    paint_ui_icon(
                        &painter,
                        Pos2::new(rect.left() + 12.0, rect.center().y),
                        if collapsed {
                            UiIcon::ChevronRight
                        } else {
                            UiIcon::ChevronDown
                        },
                        palette.muted,
                        0.76,
                    );
                    paint_file_icon(
                        &painter,
                        Pos2::new(rect.left() + 26.0, rect.center().y),
                        fname,
                    );

                    let mut file_action_hit = false;
                    let cnt_str = file_hits.len().to_string();
                    let pill_w = ((cnt_str.len() as f32) * 6.0 + 10.0).max(18.0);
                    let pill_rect = Rect::from_center_size(
                        Pos2::new(rect.right() - 10.0 - pill_w * 0.5, rect.center().y),
                        Vec2::new(pill_w, 15.0),
                    );
                    painter.rect_filled(pill_rect, Rounding::same(7.5), palette.accent);
                    painter.text(
                        pill_rect.center(),
                        Align2::CENTER_CENTER,
                        &cnt_str,
                        egui::FontId::proportional(9.5),
                        Color32::WHITE,
                    );

                    let mut max_text_x = pill_rect.left() - 6.0;
                    if hovered {
                        let dis_r = Rect::from_center_size(
                            Pos2::new(max_text_x - 9.0, rect.center().y),
                            Vec2::splat(16.0),
                        );
                        let dr = ui
                            .interact(
                                dis_r,
                                ui.make_persistent_id(("srch_dis", &path)),
                                Sense::click(),
                            )
                            .on_hover_text("Dismiss file results");
                        paint_ui_icon(&painter, dis_r.center(), UiIcon::Close, palette.text, 0.72);
                        if dr.clicked() {
                            self.extra_actions
                                .push(SearchExtraAction::DismissFile(path.clone()));
                            file_action_hit = true;
                        }
                        max_text_x -= 20.0;

                        if self.replace_open && !self.query.is_empty() {
                            let rep_r = Rect::from_center_size(
                                Pos2::new(max_text_x - 9.0, rect.center().y),
                                Vec2::splat(16.0),
                            );
                            let rr = ui
                                .interact(
                                    rep_r,
                                    ui.make_persistent_id(("srch_rep", &path)),
                                    Sense::click(),
                                )
                                .on_hover_text("Replace all matches in this file");
                            paint_ui_icon(
                                &painter,
                                rep_r.center(),
                                UiIcon::Replace,
                                palette.accent_bright,
                                0.78,
                            );
                            if rr.clicked() {
                                self.extra_actions.push(SearchExtraAction::ReplaceFile {
                                    path: path.clone(),
                                    find: self.query.clone(),
                                    replace: self.replace.clone(),
                                });
                                file_action_hit = true;
                            }
                            max_text_x -= 20.0;
                        }
                    }

                    let name_galley = painter.layout_no_wrap(
                        fname.to_string(),
                        egui::FontId::proportional(11.8),
                        if palette.dark {
                            Color32::WHITE
                        } else {
                            palette.text
                        },
                    );
                    let name_x = rect.left() + 36.0;
                    let name_w = name_galley.size().x;
                    painter.galley(
                        Pos2::new(name_x, rect.center().y - name_galley.size().y * 0.5),
                        name_galley,
                        palette.text,
                    );
                    if !dir.is_empty() && name_x + name_w + 18.0 < max_text_x {
                        painter.text(
                            Pos2::new(name_x + name_w + 6.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            dir,
                            egui::FontId::proportional(10.5),
                            palette.muted,
                        );
                    }
                    if resp.clicked() && !file_action_hit {
                        if collapsed {
                            self.collapsed_files.remove(&path);
                        } else {
                            self.collapsed_files.insert(path.clone());
                        }
                    }

                    if !collapsed {
                        for hit in file_hits {
                            let (hrect, hresp) =
                                ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::click());
                            if hresp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                ui.painter().rect_filled(hrect, 0.0, palette.list_hover);
                            }
                            let hp = ui.painter_at(hrect);
                            hp.text(
                                Pos2::new(hrect.left() + 26.0, hrect.center().y),
                                Align2::LEFT_CENTER,
                                format!("{:>4}", hit.line),
                                egui::FontId::monospace(10.0),
                                palette.muted,
                            );
                            let mut job = egui::text::LayoutJob::default();
                            let font = egui::FontId::monospace(11.0);
                            let ranges =
                                find_preview_match_ranges(&hit.preview, &self.query, &self.options);
                            if ranges.is_empty() {
                                job.append(
                                    &hit.preview,
                                    0.0,
                                    egui::TextFormat::simple(font, palette.text),
                                );
                            } else {
                                let show_rep = self.replace_open && !self.replace.is_empty();
                                let mut cursor = 0usize;
                                for (start, end) in ranges {
                                    if start > cursor {
                                        job.append(
                                            &hit.preview[cursor..start],
                                            0.0,
                                            egui::TextFormat::simple(font.clone(), palette.text),
                                        );
                                    }
                                    let matched = &hit.preview[start..end];
                                    if show_rep {
                                        job.append(
                                            matched,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: font.clone(),
                                                color: Color32::from_rgb(248, 113, 113),
                                                background: del_bg,
                                                strikethrough: Stroke::new(
                                                    1.0_f32,
                                                    Color32::from_rgb(248, 113, 113),
                                                ),
                                                ..Default::default()
                                            },
                                        );
                                        let preview_rep = if self.options.preserve_case {
                                            apply_preserve_case(matched, &self.replace)
                                        } else {
                                            self.replace.clone()
                                        };
                                        job.append(
                                            &preview_rep,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: font.clone(),
                                                color: Color32::from_rgb(134, 239, 172),
                                                background: add_bg,
                                                ..Default::default()
                                            },
                                        );
                                    } else {
                                        job.append(
                                            matched,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: font.clone(),
                                                color: Color32::WHITE,
                                                background: match_bg,
                                                ..Default::default()
                                            },
                                        );
                                    }
                                    cursor = end;
                                }
                                if cursor < hit.preview.len() {
                                    job.append(
                                        &hit.preview[cursor..],
                                        0.0,
                                        egui::TextFormat::simple(font, palette.text),
                                    );
                                }
                            }
                            let galley = ui.fonts(|f| f.layout_job(job));
                            hp.galley(
                                Pos2::new(
                                    hrect.left() + 60.0,
                                    hrect.center().y - galley.size().y * 0.5,
                                ),
                                galley,
                                palette.text,
                            );
                            let mut hit_dismissed = false;
                            if ui.rect_contains_pointer(hrect) {
                                let dis_r = Rect::from_center_size(
                                    Pos2::new(hrect.right() - 12.0, hrect.center().y),
                                    Vec2::splat(16.0),
                                );
                                let dr = ui
                                    .interact(
                                        dis_r,
                                        ui.make_persistent_id((
                                            "srch_hit_dis",
                                            &hit.path,
                                            hit.line,
                                        )),
                                        Sense::click(),
                                    )
                                    .on_hover_text("Dismiss");
                                paint_ui_icon(
                                    &hp,
                                    dis_r.center(),
                                    UiIcon::Close,
                                    palette.muted,
                                    0.72,
                                );
                                if dr.clicked() {
                                    self.dismiss_hit(hit.path.clone(), hit.line);
                                    hit_dismissed = true;
                                }
                            }
                            if hresp.clicked() && !hit_dismissed {
                                actions.push(SearchPanelAction::OpenHit {
                                    path: hit.path.clone(),
                                    line: hit.line,
                                });
                            }
                        }
                    }
                }
            });

        let requested = actions.iter().any(|a| {
            matches!(
                a,
                SearchPanelAction::RunSearch | SearchPanelAction::ClearResults
            )
        });
        let query_id = ui.make_persistent_id("search_last_query");
        let changed = ui.data_mut(|data| {
            let old = data.get_temp::<String>(query_id).unwrap_or_default();
            let signature = format!(
                "{:?}",
                (
                    &self.query,
                    &self.options.include_filter,
                    &self.options.exclude_filter
                )
            );
            data.insert_temp(query_id, signature.clone());
            old != signature && !(old.is_empty() && self.query.is_empty())
        });
        if changed {
            self.show_all_results = false;
            self.reset_dismissed();
            self.pending_query = Some((self.query.clone(), time + 0.25));
        }
        if requested {
            self.pending_query = None;
        } else if let Some((query, deadline)) = &self.pending_query {
            if query.is_empty() || time >= *deadline {
                actions.push(if query.is_empty() {
                    SearchPanelAction::ClearResults
                } else {
                    SearchPanelAction::RunSearch
                });
                self.pending_query = None;
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(*deadline - time));
            }
        }
        actions
    }
}

pub fn format_search_editor_document(root: &Path, query: &str, hits: &[Hit]) -> String {
    let header = crate::workbench::format_search_editor_header(query, hits.len());
    let body = format_copy_all_hits(root, hits);
    if body.is_empty() {
        header
    } else {
        format!("{header}\n\n{body}")
    }
}

pub fn format_copy_all_hits(workspace_root: &Path, hits: &[Hit]) -> String {
    let mut grouped: BTreeMap<String, Vec<&Hit>> = BTreeMap::new();
    for hit in hits {
        let rel = hit
            .path
            .strip_prefix(workspace_root)
            .unwrap_or(&hit.path)
            .to_string_lossy()
            .replace('\\', "/");
        grouped.entry(rel).or_default().push(hit);
    }
    let mut out = String::new();
    for (file, file_hits) in grouped {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&file);
        out.push('\n');
        for h in file_hits {
            out.push_str(&format!("  {}: {}\n", h.line, h.preview.trim()));
        }
    }
    out
}

fn toggle_option_btn(
    ui: &mut egui::Ui,
    icon: UiIcon,
    active: bool,
    tooltip: &str,
    palette: &ThemePalette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let active_bg = Color32::from_rgba_unmultiplied(
        palette.accent.r(),
        palette.accent.g(),
        palette.accent.b(),
        96,
    );
    if active {
        ui.painter()
            .rect_filled(rect, Rounding::same(3.0), active_bg);
        ui.painter().rect_stroke(
            rect,
            Rounding::same(3.0),
            Stroke::new(1.0_f32, palette.accent),
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, Rounding::same(3.0), palette.list_hover);
    }
    paint_ui_icon(
        &ui.painter_at(rect),
        rect.center(),
        icon,
        if active || resp.hovered() {
            if palette.dark {
                Color32::WHITE
            } else {
                palette.text
            }
        } else {
            palette.muted
        },
        0.86,
    );
    resp.on_hover_text(tooltip).clicked()
}

fn toggle_text_btn(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    tooltip: &str,
    palette: &ThemePalette,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(22.0, 20.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let active_bg = Color32::from_rgba_unmultiplied(
        palette.accent.r(),
        palette.accent.g(),
        palette.accent.b(),
        96,
    );
    if active {
        ui.painter()
            .rect_filled(rect, Rounding::same(3.0), active_bg);
        ui.painter().rect_stroke(
            rect,
            Rounding::same(3.0),
            Stroke::new(1.0_f32, palette.accent),
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, Rounding::same(3.0), palette.list_hover);
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        egui::FontId::monospace(10.0),
        if active || resp.hovered() {
            if palette.dark {
                Color32::WHITE
            } else {
                palette.text
            }
        } else {
            palette.muted
        },
    );
    resp.on_hover_text(tooltip).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_search_panel_defaults_and_toggles() {
        let state = SearchPanelState::new();
        assert!(state.use_ignore_files);
        assert!(!state.search_open_editors_only);
        assert!(!state.show_all_results);
    }

    #[test]
    fn test_query_history_up_down_recall() {
        let mut state = SearchPanelState::new();
        state.record_query_history("first");
        state.record_query_history("second");
        state.record_query_history("second");
        assert_eq!(state.query_history.len(), 2);

        state.recall_history_up();
        assert_eq!(state.query, "second");
        state.recall_history_up();
        assert_eq!(state.query, "first");
        state.recall_history_down();
        assert_eq!(state.query, "second");
        state.recall_history_down();
        assert_eq!(state.query, "");
    }

    #[test]
    fn test_per_hit_dismiss_and_reset() {
        let mut state = SearchPanelState::new();
        let p = PathBuf::from("src/lib.rs");
        assert!(!state.is_hit_dismissed(&p, 12));
        state.dismiss_hit(p.clone(), 12);
        assert!(state.is_hit_dismissed(&p, 12));
        assert!(!state.is_hit_dismissed(&p, 13));
        state.reset_dismissed();
        assert!(!state.is_hit_dismissed(&p, 12));
    }

    #[test]
    fn test_format_copy_all_hits_output() {
        let root = Path::new("/ws");
        let hits = vec![
            Hit {
                path: PathBuf::from("/ws/src/main.rs"),
                line: 10,
                preview: "fn main() {}".to_string(),
            },
            Hit {
                path: PathBuf::from("/ws/src/lib.rs"),
                line: 4,
                preview: "  pub mod api;".to_string(),
            },
        ];
        let out = format_copy_all_hits(root, &hits);
        assert!(out.contains("src/main.rs"));
        assert!(out.contains("10: fn main() {}"));
        assert!(out.contains("src/lib.rs"));
        assert!(out.contains("4: pub mod api;"));
    }

    #[test]
    fn test_format_search_editor_document() {
        let root = Path::new("/ws");
        let hits = vec![
            Hit {
                path: PathBuf::from("/ws/src/main.rs"),
                line: 10,
                preview: "fn main() {}".to_string(),
            },
            Hit {
                path: PathBuf::from("/ws/src/lib.rs"),
                line: 4,
                preview: "pub mod api;".to_string(),
            },
        ];
        let doc = format_search_editor_document(root, "Workbench", &hits);
        assert!(doc.starts_with("# Search: Workbench (2 results)"));
        assert!(doc.contains("src/main.rs"));
        assert!(doc.contains("10: fn main() {}"));
        assert!(doc.contains("src/lib.rs"));
        assert!(doc.contains("4: pub mod api;"));
    }
}
