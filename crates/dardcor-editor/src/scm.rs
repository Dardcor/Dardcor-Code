/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{
    icons::{icon_button, paint_file_icon, paint_folder_icon, paint_ui_icon, UiIcon},
    theme::ThemePalette,
};
use eframe::egui::{
    self, Align2, Color32, Key, Modifiers, Pos2, Rect, RichText, Rounding, ScrollArea, Sense,
    Stroke, TextEdit, Vec2,
};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

pub const GIT_STATUS_LIMIT: usize = 10_000;

#[derive(Clone)]
pub struct GitFileChange {
    pub code: String,
    pub rel_path: String,
    pub abs_path: PathBuf,
    pub staged: bool,
    pub rename_from: Option<String>,
    pub is_conflict: bool,
}

#[derive(Clone)]
pub struct GitCommitItem {
    pub hash: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub author: String,
    pub when: String,
    pub refs: String,
}

#[derive(Clone)]
pub struct GitStashItem {
    pub index: String,
    pub message: String,
    pub when: String,
}

pub struct GitSnapshot {
    pub branch: String,
    pub ahead: usize,
    pub behind: usize,
    pub has_upstream: bool,
    pub merge_changes: Vec<GitFileChange>,
    pub staged: Vec<GitFileChange>,
    pub unstaged: Vec<GitFileChange>,
    pub total_changes: usize,
    pub did_hit_limit: bool,
    pub status_map: HashMap<PathBuf, String>,
    pub commits: Vec<GitCommitItem>,
    pub stashes: Vec<GitStashItem>,
    pub branches: Vec<String>,
    pub merge_msg: Option<String>,
}

pub struct ParsedPorcelain {
    pub merge_changes: Vec<GitFileChange>,
    pub staged: Vec<GitFileChange>,
    pub unstaged: Vec<GitFileChange>,
    pub total_changes: usize,
    pub did_hit_limit: bool,
    pub status_map: HashMap<PathBuf, String>,
}

pub enum ScmAction {
    Refresh,
    StageAll,
    StageAllMerge,
    UnstageAll,
    DiscardAllUnstaged,
    StageFile(String),
    UnstageFile(String),
    DiscardFile {
        rel_path: String,
        untracked: bool,
    },
    OpenDiff {
        rel_path: String,
        staged: bool,
    },
    OpenFile(PathBuf),
    OpenCommitDiff(String),
    CopyText(String),
    Commit {
        message: String,
        amend: bool,
        stage_all: bool,
        push_after: bool,
        sync_after: bool,
        no_verify: bool,
        signoff: bool,
    },
    UndoLastCommit,
    Pull,
    Push,
    Fetch,
    Sync,
    GenerateAiMessage,
    CancelAiMessage,
    AiCodeReview,
    LoadMoreCommits,
    StashApplyIdx(String),
    StashPopIdx(String),
    StashDropIdx(String),
    StashShowDiff(String),
    CheckoutBranch(String),
}

pub enum ScmExtraAction {
    OpenBranchSwitcher,
    StashSave,
    StashPop,
    StashApply,
}

#[allow(dead_code)]
pub enum ScmParityAction {
    CreateBranchFromCommit { hash: String, name: String },
    CreateTag { hash: String, name: String },
    CherryPickCommit(String),
    RevertCommit(String),
    OpenFileHead(String),
    AddToGitignore(String),
    OpenMultiDiff { staged: bool },
}

pub struct ScmViewCtx<'a> {
    #[allow(dead_code)]
    pub repo_name: &'a str,
    pub branch: &'a str,
    pub ahead: usize,
    pub behind: usize,
    pub has_upstream: bool,
    pub merge_changes: &'a [GitFileChange],
    pub staged: &'a [GitFileChange],
    pub unstaged: &'a [GitFileChange],
    pub total_changes: usize,
    pub did_hit_limit: bool,
    pub commits: &'a [GitCommitItem],
    pub has_more_commits: bool,
    pub stashes: &'a [GitStashItem],
    pub branches: &'a [String],
    pub is_refreshing: bool,
    pub is_action_running: bool,
    pub is_ai_generating: bool,
    pub busy_label: &'a str,
    pub palette: &'a ThemePalette,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScmSectionKind {
    Merge,
    Staged,
    Unstaged,
}

enum ScmRow<'a> {
    MergeHeader,
    StagedHeader,
    UnstagedHeader,
    Folder {
        key: String,
        name: String,
        depth: usize,
        expanded: bool,
    },
    File {
        change: &'a GitFileChange,
        depth: usize,
    },
}

struct PendingSmartCommit {
    message: String,
    amend: bool,
    push_after: bool,
    sync_after: bool,
    no_verify: bool,
    signoff: bool,
}

pub struct ScmState {
    pub commit_message: String,
    pub filter_query: String,
    filter_visible: bool,
    pub tree_view: bool,
    pub merge_open: bool,
    pub staged_open: bool,
    pub changes_open: bool,
    pub graph_open: bool,
    pub stashes_open: bool,
    pub branches_open: bool,
    pub show_graph: bool,
    pub show_stashes: bool,
    pub show_branches: bool,
    pub selected_key: Option<(bool, String)>,
    pub collapsed_dirs: HashSet<String>,
    pub validation_error: Option<String>,
    pub confirm_discard_all: bool,
    pub pending_discard_file: Option<(String, bool)>,
    pub smart_commit_enabled: bool,
    pub dismiss_limit_banner: bool,
    pending_smart_commit: Option<PendingSmartCommit>,
    commit_history: Vec<String>,
    commit_history_pos: Option<usize>,
    extra_actions: Vec<ScmExtraAction>,
    parity_actions: Vec<ScmParityAction>,
}

impl Default for ScmState {
    fn default() -> Self {
        Self::new()
    }
}

impl ScmState {
    pub fn new() -> Self {
        Self {
            commit_message: String::new(),
            filter_query: String::new(),
            filter_visible: false,
            tree_view: false,
            merge_open: true,
            staged_open: true,
            changes_open: true,
            graph_open: true,
            stashes_open: false,
            branches_open: false,
            show_graph: true,
            show_stashes: true,
            show_branches: true,
            selected_key: None,
            collapsed_dirs: HashSet::new(),
            validation_error: None,
            confirm_discard_all: false,
            pending_discard_file: None,
            smart_commit_enabled: false,
            dismiss_limit_banner: false,
            pending_smart_commit: None,
            commit_history: Vec::new(),
            commit_history_pos: None,
            extra_actions: Vec::new(),
            parity_actions: Vec::new(),
        }
    }

    pub fn take_extra_actions(&mut self) -> Vec<ScmExtraAction> {
        std::mem::take(&mut self.extra_actions)
    }

    #[allow(dead_code)]
    pub fn take_parity_actions(&mut self) -> Vec<ScmParityAction> {
        std::mem::take(&mut self.parity_actions)
    }

    pub fn record_commit_history(&mut self, msg: &str) {
        let trimmed = msg.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.commit_history.last().map(|s| s.as_str()) != Some(trimmed) {
            self.commit_history.push(trimmed.to_string());
            if self.commit_history.len() > 30 {
                self.commit_history.remove(0);
            }
        }
        self.commit_history_pos = None;
    }

    pub fn render(&mut self, ui: &mut egui::Ui, ctx_data: ScmViewCtx<'_>) -> Vec<ScmAction> {
        let mut actions = Vec::new();
        let palette = ctx_data.palette;
        let is_busy =
            ctx_data.is_refreshing || ctx_data.is_action_running || ctx_data.is_ai_generating;
        let is_explicit_busy = ctx_data.is_action_running || ctx_data.is_ai_generating;
        let time = ui.ctx().input(|i| i.time);
        if is_busy {
            ui.ctx().request_repaint();
        }

        let (hdr_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 35.0), Sense::hover());
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(hdr_rect), |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("SOURCE CONTROL")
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
                        UiIcon::Search,
                        palette.muted,
                        palette.list_hover,
                        "Filter changed files",
                    )
                    .clicked()
                    {
                        self.filter_visible = !self.filter_visible;
                        if !self.filter_visible {
                            self.filter_query.clear();
                        }
                    }
                    let more_id = ui.make_persistent_id("scm_more_actions_popup");
                    let more_resp = icon_button(
                        ui,
                        UiIcon::MoreHorizontal,
                        palette.muted,
                        palette.list_hover,
                        "Views and More Actions...",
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
                            ui.set_min_width(224.0);
                            if ui.button("Pull").clicked() {
                                actions.push(ScmAction::Pull);
                            }
                            if ui.button("Push").clicked() {
                                actions.push(ScmAction::Push);
                            }
                            if ui.button("Fetch").clicked() {
                                actions.push(ScmAction::Fetch);
                            }
                            if ui.button("Sync (Pull & Push)").clicked() {
                                actions.push(ScmAction::Sync);
                            }
                            ui.separator();
                            if ui.button("Commit Staged").clicked() {
                                self.trigger_commit_full(
                                    &ctx_data,
                                    false,
                                    false,
                                    true,
                                    false,
                                    false,
                                    false,
                                    false,
                                    &mut actions,
                                );
                            }
                            if ui.button("Commit (Amend)").clicked() {
                                self.trigger_commit_full(
                                    &ctx_data,
                                    true,
                                    false,
                                    false,
                                    false,
                                    false,
                                    false,
                                    false,
                                    &mut actions,
                                );
                            }
                            if ui.button("Commit (No Verify)").clicked() {
                                self.trigger_commit_full(
                                    &ctx_data,
                                    false,
                                    false,
                                    false,
                                    false,
                                    false,
                                    true,
                                    false,
                                    &mut actions,
                                );
                            }
                            if ui.button("Commit (Sign Off)").clicked() {
                                self.trigger_commit_full(
                                    &ctx_data,
                                    false,
                                    false,
                                    false,
                                    false,
                                    false,
                                    false,
                                    true,
                                    &mut actions,
                                );
                            }
                            if ui.button("Undo Last Commit").clicked() {
                                actions.push(ScmAction::UndoLastCommit);
                            }
                            ui.separator();
                            if ui.button("Stage All Changes").clicked() {
                                actions.push(ScmAction::StageAll);
                            }
                            if ui.button("Unstage All Changes").clicked() {
                                actions.push(ScmAction::UnstageAll);
                            }
                            if ui.button("Discard All Unstaged Changes").clicked() {
                                self.confirm_discard_all = true;
                            }
                            ui.separator();
                            if ui.button("Switch / Create Branch...").clicked() {
                                self.extra_actions.push(ScmExtraAction::OpenBranchSwitcher);
                            }
                            if ui.button("Stash Changes").clicked() {
                                self.extra_actions.push(ScmExtraAction::StashSave);
                            }
                            if ui.button("Pop Latest Stash").clicked() {
                                self.extra_actions.push(ScmExtraAction::StashPop);
                            }
                            if ui.button("Apply Latest Stash").clicked() {
                                self.extra_actions.push(ScmExtraAction::StashApply);
                            }
                            ui.separator();
                            if ui.button("Generate Commit Message (AI)").clicked() {
                                actions.push(ScmAction::GenerateAiMessage);
                            }
                            if ui.button("AI Code Review (Diff HEAD)").clicked() {
                                actions.push(ScmAction::AiCodeReview);
                            }
                            ui.separator();
                            ui.label(
                                RichText::new("Views")
                                    .size(10.5)
                                    .color(palette.muted)
                                    .strong(),
                            );
                            ui.checkbox(&mut self.show_graph, "Graph");
                            ui.checkbox(&mut self.show_stashes, "Stashes");
                            ui.checkbox(&mut self.show_branches, "Branches");
                        },
                    );

                    if icon_button(
                        ui,
                        UiIcon::CodeContext,
                        palette.muted,
                        palette.list_hover,
                        "AI Review Changes",
                    )
                    .clicked()
                    {
                        actions.push(ScmAction::AiCodeReview);
                    }

                    if icon_button(
                        ui,
                        UiIcon::Refresh,
                        if ctx_data.is_refreshing {
                            palette.accent_bright
                        } else {
                            palette.muted
                        },
                        palette.list_hover,
                        "Refresh Git Status",
                    )
                    .clicked()
                    {
                        actions.push(ScmAction::Refresh);
                    }

                    if icon_button(
                        ui,
                        UiIcon::Check,
                        palette.muted,
                        palette.list_hover,
                        "Commit (Ctrl+Enter)",
                    )
                    .clicked()
                    {
                        self.trigger_commit(&ctx_data, false, false, false, false, &mut actions);
                    }

                    let view_icon = if self.tree_view {
                        UiIcon::ListFlat
                    } else {
                        UiIcon::ListTree
                    };
                    let view_tip = if self.tree_view {
                        "View as List"
                    } else {
                        "View as Tree"
                    };
                    if icon_button(ui, view_icon, palette.muted, palette.list_hover, view_tip)
                        .clicked()
                    {
                        self.tree_view = !self.tree_view;
                    }
                });
            });
        });

        let (bar_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
        if is_busy {
            draw_indeterminate_progress_bar(ui.painter_at(bar_rect), bar_rect, time, palette);
        }

        let input_bg = if palette.dark {
            Color32::BLACK
        } else {
            palette.editor
        };

        egui::Frame::none()
            .inner_margin(egui::Margin {
                left: 12.0,
                right: 12.0,
                top: 6.0,
                bottom: 4.0,
            })
            .show(ui, |ui| {
                let alt_up = ui.input(|i| i.key_pressed(Key::ArrowUp) && i.modifiers.alt);
                let alt_down = ui.input(|i| i.key_pressed(Key::ArrowDown) && i.modifiers.alt);

                let input_id = ui.make_persistent_id("scm_commit_input_box");
                let has_focus = ui.memory(|m| m.has_focus(input_id));
                let ctrl_enter = has_focus && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
                let has_validation = self.validation_error.is_some();
                let input_border_col = if has_validation {
                    Color32::from_rgb(244, 135, 113)
                } else if has_focus {
                    palette.accent
                } else if palette.dark {
                    Color32::from_rgba_unmultiplied(
                        palette.accent.r(),
                        palette.accent.g(),
                        palette.accent.b(),
                        160,
                    )
                } else {
                    palette.border
                };
                let input_rounding = if has_validation {
                    Rounding {
                        nw: 4.0,
                        ne: 4.0,
                        sw: 0.0,
                        se: 0.0,
                    }
                } else {
                    Rounding::same(4.0)
                };
                let desired_rows = self.commit_message.lines().count().clamp(1, 6);
                let box_frame = egui::Frame::none()
                    .fill(input_bg)
                    .stroke(Stroke::new(1.0_f32, input_border_col))
                    .rounding(input_rounding)
                    .inner_margin(egui::Margin {
                        left: 8.0,
                        right: 26.0,
                        top: 5.0,
                        bottom: 5.0,
                    });
                let box_out = box_frame.show(ui, |ui| {
                    let placeholder = format!(
                        "Message (Ctrl+Enter to commit on \"{}\")",
                        ctx_data.branch
                    );
                    let resp = ui.add(
                        TextEdit::multiline(&mut self.commit_message)
                            .id(input_id)
                            .hint_text(placeholder)
                            .frame(false)
                            .desired_rows(desired_rows)
                            .desired_width(f32::INFINITY),
                    );
                    if resp.changed() {
                        self.validation_error = None;
                        self.commit_history_pos = None;
                    }
                    if resp.has_focus() {
                        if ctrl_enter && !ctx_data.is_action_running {
                            self.trigger_commit(
                                &ctx_data,
                                false,
                                false,
                                false,
                                false,
                                &mut actions,
                            );
                        } else if alt_up && !self.commit_history.is_empty() {
                            let next = match self.commit_history_pos {
                                None => self.commit_history.len().saturating_sub(1),
                                Some(p) => p.saturating_sub(1),
                            };
                            self.commit_history_pos = Some(next);
                            self.commit_message = self.commit_history[next].clone();
                        } else if alt_down {
                            if let Some(p) = self.commit_history_pos {
                                if p + 1 < self.commit_history.len() {
                                    let next = p + 1;
                                    self.commit_history_pos = Some(next);
                                    self.commit_message = self.commit_history[next].clone();
                                } else {
                                    self.commit_history_pos = None;
                                    self.commit_message.clear();
                                }
                            }
                        }
                    }
                });

                let sparkle_rect = Rect::from_min_size(
                    Pos2::new(
                        box_out.response.rect.right() - 23.0,
                        box_out.response.rect.top() + 3.0,
                    ),
                    Vec2::splat(20.0),
                );
                let sp_resp = ui
                    .interact(
                        sparkle_rect,
                        ui.make_persistent_id("scm_ai_sparkle"),
                        Sense::click(),
                    )
                    .on_hover_text(if ctx_data.is_ai_generating {
                        "Cancel AI Commit Message Generation"
                    } else {
                        "Generate Commit Message with AI"
                    });
                if sp_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    ui.painter()
                        .rect_filled(sparkle_rect, Rounding::same(3.0), palette.list_hover);
                }
                if ctx_data.is_ai_generating {
                    if sp_resp.hovered() {
                        paint_ui_icon(
                            &ui.painter_at(sparkle_rect),
                            sparkle_rect.center(),
                            UiIcon::Stop,
                            Color32::from_rgb(241, 76, 76),
                            0.9,
                        );
                    } else {
                        paint_loading_spinner(
                            &ui.painter_at(sparkle_rect),
                            sparkle_rect.center(),
                            5.8,
                            time,
                            palette.accent_bright,
                        );
                    }
                    if sp_resp.clicked() {
                        actions.push(ScmAction::CancelAiMessage);
                    }
                } else {
                    paint_ui_icon(
                        &ui.painter_at(sparkle_rect),
                        sparkle_rect.center(),
                        UiIcon::Sparkle,
                        if sp_resp.hovered() {
                            if palette.dark {
                                Color32::WHITE
                            } else {
                                palette.accent
                            }
                        } else {
                            palette.accent_bright
                        },
                        0.92,
                    );
                    if sp_resp.clicked() {
                        actions.push(ScmAction::GenerateAiMessage);
                    }
                }

                if let Some(err_msg) = self.validation_error.clone() {
                    egui::Frame::none()
                        .fill(if palette.dark {
                            Color32::from_rgb(48, 16, 20)
                        } else {
                            Color32::from_rgb(254, 236, 236)
                        })
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(244, 135, 113)))
                        .rounding(Rounding {
                            nw: 0.0,
                            ne: 0.0,
                            sw: 4.0,
                            se: 4.0,
                        })
                        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(err_msg)
                                        .size(11.0)
                                        .color(if palette.dark {
                                            Color32::from_rgb(252, 178, 168)
                                        } else {
                                            Color32::from_rgb(168, 34, 34)
                                        }),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_button(
                                            ui,
                                            UiIcon::Close,
                                            palette.muted,
                                            palette.list_hover,
                                            "Dismiss",
                                        )
                                        .clicked()
                                        {
                                            self.validation_error = None;
                                        }
                                    },
                                );
                            });
                        });
                }

                if should_show_limit_banner(ctx_data.did_hit_limit, self.dismiss_limit_banner) {
                    ui.add_space(4.0);
                    egui::Frame::none()
                        .fill(if palette.dark {
                            Color32::from_rgb(40, 32, 12)
                        } else {
                            Color32::from_rgb(255, 248, 224)
                        })
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(204, 167, 0)))
                        .rounding(Rounding::same(3.0))
                        .inner_margin(egui::Margin::symmetric(7.0, 4.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Too many changes were detected ({}). Only the first {} changes are shown below.",
                                    ctx_data.total_changes, GIT_STATUS_LIMIT
                                ))
                                .size(10.8)
                                .color(if palette.dark {
                                    Color32::from_rgb(245, 215, 110)
                                } else {
                                    Color32::from_rgb(122, 90, 0)
                                }),
                            );
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if ui.small_button("Add target/ to .gitignore").clicked() {
                                    self.parity_actions.push(ScmParityAction::AddToGitignore(
                                        "target/".to_string(),
                                    ));
                                }
                                if ui.small_button("Don't Show Again").clicked() {
                                    self.dismiss_limit_banner = true;
                                }
                            });
                        });
                }

                ui.add_space(6.0);
                self.render_split_commit_button(ui, &ctx_data, time, &mut actions);

                if is_explicit_busy && !ctx_data.busy_label.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let (sr, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                        paint_loading_spinner(
                            &ui.painter_at(sr),
                            sr.center(),
                            4.5,
                            time,
                            palette.accent_bright,
                        );
                        ui.label(
                            RichText::new(ctx_data.busy_label)
                                .size(11.0)
                                .color(palette.accent_bright),
                        );
                    });
                }

                if let Some(pending) = self.pending_smart_commit.as_ref() {
                    let msg_clone = pending.message.clone();
                    let amend = pending.amend;
                    let push_after = pending.push_after;
                    let sync_after = pending.sync_after;
                    let no_verify = pending.no_verify;
                    let signoff = pending.signoff;
                    ui.add_space(5.0);
                    egui::Frame::none()
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.0_f32, palette.accent))
                        .rounding(Rounding::same(4.0))
                        .inner_margin(egui::Margin::same(7.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(
                                    "There are no staged changes to commit. Stage all changes and commit?",
                                )
                                .size(11.0)
                                .color(palette.text),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui.small_button("Yes").clicked() {
                                    self.pending_smart_commit = None;
                                    self.record_commit_history(&msg_clone);
                                    actions.push(ScmAction::Commit {
                                        message: msg_clone.clone(),
                                        amend,
                                        stage_all: true,
                                        push_after,
                                        sync_after,
                                        no_verify,
                                        signoff,
                                    });
                                }
                                if ui.small_button("Always").clicked() {
                                    self.smart_commit_enabled = true;
                                    self.pending_smart_commit = None;
                                    self.record_commit_history(&msg_clone);
                                    actions.push(ScmAction::Commit {
                                        message: msg_clone,
                                        amend,
                                        stage_all: true,
                                        push_after,
                                        sync_after,
                                        no_verify,
                                        signoff,
                                    });
                                }
                                if ui.small_button("Cancel").clicked() {
                                    self.pending_smart_commit = None;
                                }
                            });
                        });
                }

                if self.confirm_discard_all {
                    ui.add_space(5.0);
                    egui::Frame::none()
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(244, 135, 113)))
                        .rounding(Rounding::same(4.0))
                        .inner_margin(egui::Margin::same(7.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(
                                    "Discard all unstaged modifications? This cannot be undone.",
                                )
                                .size(11.0)
                                .color(palette.text),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui.small_button("Discard All").clicked() {
                                    self.confirm_discard_all = false;
                                    actions.push(ScmAction::DiscardAllUnstaged);
                                }
                                if ui.small_button("Cancel").clicked() {
                                    self.confirm_discard_all = false;
                                }
                            });
                        });
                }

                if let Some((rel, untracked)) = self.pending_discard_file.clone() {
                    ui.add_space(5.0);
                    egui::Frame::none()
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(244, 135, 113)))
                        .rounding(Rounding::same(4.0))
                        .inner_margin(egui::Margin::same(7.0))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("Discard local changes in '{}'?", rel))
                                    .size(11.0)
                                    .color(palette.text),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if ui.small_button("Discard").clicked() {
                                    self.pending_discard_file = None;
                                    actions.push(ScmAction::DiscardFile {
                                        rel_path: rel,
                                        untracked,
                                    });
                                }
                                if ui.small_button("Cancel").clicked() {
                                    self.pending_discard_file = None;
                                }
                            });
                        });
                }
            });

        if self.filter_visible || !self.filter_query.is_empty() {
            egui::Frame::none()
                .inner_margin(egui::Margin::symmetric(12.0, 2.0))
                .show(ui, |ui| {
                    egui::Frame::none()
                        .fill(input_bg)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .rounding(Rounding::same(3.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 3.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(&mut self.filter_query)
                                        .hint_text("Filter changed files...")
                                        .frame(false)
                                        .desired_width(ui.available_width() - 22.0),
                                );
                                if !self.filter_query.is_empty()
                                    && icon_button(
                                        ui,
                                        UiIcon::Close,
                                        palette.muted,
                                        palette.list_hover,
                                        "Clear Filter",
                                    )
                                    .clicked()
                                {
                                    self.filter_query.clear();
                                }
                            });
                        });
                });
        }

        ui.add_space(2.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let graph_desired = if self.show_graph && self.graph_open {
            let rows_n = ctx_data.commits.len().max(1) as f32;
            let extra = if ctx_data.has_more_commits { 26.0 } else { 4.0 };
            (rows_n * 22.0 + extra).clamp(28.0, 148.0)
        } else {
            0.0
        };
        let stashes_desired = if self.show_stashes && self.stashes_open {
            ((ctx_data.stashes.len().max(1) as f32) * 22.0 + 4.0).clamp(26.0, 92.0)
        } else {
            0.0
        };
        let branches_desired = if self.show_branches && self.branches_open {
            ((ctx_data.branches.len().max(1) as f32) * 22.0 + 4.0).clamp(26.0, 92.0)
        } else {
            0.0
        };
        let (list_h, graph_body_h, stashes_body_h, branches_body_h) = clamp_scm_accordion_heights(
            ui.available_height(),
            self.show_graph,
            graph_desired,
            self.show_stashes,
            stashes_desired,
            self.show_branches,
            branches_desired,
        );

        let q = self.filter_query.trim().to_ascii_lowercase();
        let filtered_merge: Vec<&GitFileChange> = ctx_data
            .merge_changes
            .iter()
            .filter(|c| q.is_empty() || c.rel_path.to_ascii_lowercase().contains(&q))
            .collect();
        let filtered_staged: Vec<&GitFileChange> = ctx_data
            .staged
            .iter()
            .filter(|c| q.is_empty() || c.rel_path.to_ascii_lowercase().contains(&q))
            .collect();
        let filtered_unstaged: Vec<&GitFileChange> = ctx_data
            .unstaged
            .iter()
            .filter(|c| q.is_empty() || c.rel_path.to_ascii_lowercase().contains(&q))
            .collect();

        let mut rows: Vec<ScmRow<'_>> = Vec::new();
        if !filtered_merge.is_empty() {
            rows.push(ScmRow::MergeHeader);
            if self.merge_open {
                self.push_section_rows(&mut rows, &filtered_merge, "M");
            }
        }
        if !filtered_staged.is_empty() {
            rows.push(ScmRow::StagedHeader);
            if self.staged_open {
                self.push_section_rows(&mut rows, &filtered_staged, "S");
            }
        }
        if !filtered_unstaged.is_empty()
            || (filtered_staged.is_empty() && filtered_merge.is_empty())
        {
            rows.push(ScmRow::UnstagedHeader);
            if self.changes_open {
                self.push_section_rows(&mut rows, &filtered_unstaged, "U");
            }
        }

        let mut toggle_dir: Option<String> = None;
        let mut request_discard: Option<(String, bool)> = None;
        let row_height = 22.0;

        let list_w = ui.available_width();
        let (list_rect, _) = ui.allocate_exact_size(Vec2::new(list_w, list_h), Sense::hover());
        ui.allocate_new_ui(
            egui::UiBuilder::new()
                .max_rect(list_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_clip_rect(list_rect.intersect(ui.clip_rect()));
                ui.spacing_mut().item_spacing.y = 0.0;
                if filtered_merge.is_empty()
                    && filtered_staged.is_empty()
                    && filtered_unstaged.is_empty()
                {
                    if let Some(ScmRow::UnstagedHeader) = rows.first() {
                        self.render_group_header(
                            ui,
                            "Changes",
                            0,
                            ScmSectionKind::Unstaged,
                            palette,
                            &mut actions,
                        );
                    }
                    if self.changes_open {
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(14.0, 6.0))
                            .show(ui, |ui| {
                                let msg = if self.filter_query.is_empty() {
                                    "No pending changes in working tree."
                                } else {
                                    "No changed files match the filter."
                                };
                                ui.label(RichText::new(msg).size(11.5).color(palette.muted));
                            });
                    }
                } else {
                    ScrollArea::vertical()
                        .id_salt(("scm_virtual_rows", &self.filter_query))
                        .max_height(list_h)
                        .auto_shrink([false, false])
                        .show_rows(ui, row_height, rows.len(), |ui, range| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for row_idx in range {
                                match &rows[row_idx] {
                                    ScmRow::MergeHeader => {
                                        self.render_group_header(
                                            ui,
                                            "Merge Changes",
                                            filtered_merge.len(),
                                            ScmSectionKind::Merge,
                                            palette,
                                            &mut actions,
                                        );
                                    }
                                    ScmRow::StagedHeader => {
                                        self.render_group_header(
                                            ui,
                                            "Staged Changes",
                                            filtered_staged.len(),
                                            ScmSectionKind::Staged,
                                            palette,
                                            &mut actions,
                                        );
                                    }
                                    ScmRow::UnstagedHeader => {
                                        self.render_group_header(
                                            ui,
                                            "Changes",
                                            filtered_unstaged.len(),
                                            ScmSectionKind::Unstaged,
                                            palette,
                                            &mut actions,
                                        );
                                    }
                                    ScmRow::Folder {
                                        key,
                                        name,
                                        depth,
                                        expanded,
                                        ..
                                    } => {
                                        if render_scm_folder_row(
                                            ui, name, *depth, *expanded, palette,
                                        ) {
                                            toggle_dir = Some(key.clone());
                                        }
                                    }
                                    ScmRow::File { change, depth } => {
                                        let is_sel =
                                            self.selected_key.as_ref().is_some_and(|(s, p)| {
                                                *s == change.staged && p == &change.rel_path
                                            });
                                        if render_scm_file_row(
                                            ui,
                                            change,
                                            *depth,
                                            self.tree_view,
                                            is_sel,
                                            palette,
                                            &mut actions,
                                            &mut self.parity_actions,
                                            &mut request_discard,
                                        ) {
                                            self.selected_key =
                                                Some((change.staged, change.rel_path.clone()));
                                        }
                                    }
                                }
                            }
                        });
                }
            },
        );

        if let Some(dir_key) = toggle_dir {
            if !self.collapsed_dirs.remove(&dir_key) {
                self.collapsed_dirs.insert(dir_key);
            }
        }
        if let Some(disc) = request_discard {
            self.pending_discard_file = Some(disc);
        }

        if self.show_graph {
            self.render_graph_section(ui, &ctx_data, graph_body_h, &mut actions);
        }
        if self.show_stashes {
            self.render_stashes_section(ui, &ctx_data, stashes_body_h, &mut actions);
        }
        if self.show_branches {
            self.render_branches_section(ui, &ctx_data, branches_body_h, &mut actions);
        }

        actions
    }

    fn trigger_commit(
        &mut self,
        ctx_data: &ScmViewCtx<'_>,
        amend: bool,
        stage_all: bool,
        push_after: bool,
        sync_after: bool,
        actions: &mut Vec<ScmAction>,
    ) {
        self.trigger_commit_full(
            ctx_data, amend, stage_all, false, push_after, sync_after, false, false, actions,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn trigger_commit_full(
        &mut self,
        ctx_data: &ScmViewCtx<'_>,
        amend: bool,
        stage_all: bool,
        strict_staged: bool,
        push_after: bool,
        sync_after: bool,
        no_verify: bool,
        signoff: bool,
        actions: &mut Vec<ScmAction>,
    ) {
        if !ctx_data.merge_changes.is_empty() {
            self.validation_error = Some(
                "Resolve all merge conflicts and stage resolved files before committing."
                    .to_string(),
            );
            return;
        }
        let msg = self.commit_message.trim().to_string();
        if msg.is_empty() && !amend {
            self.validation_error = Some("Enter a commit message before committing.".to_string());
            return;
        }
        if strict_staged && ctx_data.staged.is_empty() {
            self.validation_error = Some(
                "No staged changes to commit. Stage files first or use Stage All & Commit."
                    .to_string(),
            );
            return;
        }
        if ctx_data.staged.is_empty() && ctx_data.unstaged.is_empty() && !amend {
            self.validation_error = Some("There are no changes to commit.".to_string());
            return;
        }
        self.validation_error = None;
        if ctx_data.staged.is_empty() && !stage_all && !amend && !self.smart_commit_enabled {
            self.pending_smart_commit = Some(PendingSmartCommit {
                message: msg,
                amend,
                push_after,
                sync_after,
                no_verify,
                signoff,
            });
            return;
        }
        let auto_stage = stage_all || (!strict_staged && ctx_data.staged.is_empty() && !amend);
        self.record_commit_history(&msg);
        actions.push(ScmAction::Commit {
            message: msg,
            amend,
            stage_all: auto_stage,
            push_after,
            sync_after,
            no_verify,
            signoff,
        });
    }

    fn render_split_commit_button(
        &mut self,
        ui: &mut egui::Ui,
        ctx_data: &ScmViewCtx<'_>,
        time: f64,
        actions: &mut Vec<ScmAction>,
    ) {
        let palette = ctx_data.palette;
        let total_w = ui.available_width();
        let drop_w = 26.0;
        let main_w = (total_w - drop_w).max(80.0);
        let h = 28.0;

        let (full_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, h), Sense::hover());
        let main_rect = Rect::from_min_size(full_rect.min, Vec2::new(main_w, h));
        let drop_rect = Rect::from_min_size(
            Pos2::new(full_rect.left() + main_w, full_rect.top()),
            Vec2::new(drop_w, h),
        );

        let has_changes = !ctx_data.staged.is_empty()
            || !ctx_data.unstaged.is_empty()
            || ctx_data.total_changes > 0;
        let has_conflicts = !ctx_data.merge_changes.is_empty();
        let clean_sync_mode =
            !has_changes && !has_conflicts && (ctx_data.ahead > 0 || ctx_data.behind > 0);
        let clean_publish_mode = !has_changes && !has_conflicts && !ctx_data.has_upstream;
        let main_disabled =
            has_conflicts || (!has_changes && !clean_sync_mode && !clean_publish_mode);

        let main_resp = ui.interact(
            main_rect,
            ui.make_persistent_id("scm_commit_main_btn"),
            if main_disabled {
                Sense::hover()
            } else {
                Sense::click()
            },
        );
        let drop_resp = ui.interact(
            drop_rect,
            ui.make_persistent_id("scm_commit_drop_btn"),
            Sense::click(),
        );
        if (!main_disabled && main_resp.hovered()) || drop_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        let base_bg = if main_disabled {
            Color32::from_rgba_unmultiplied(
                palette.button.r(),
                palette.button.g(),
                palette.button.b(),
                115,
            )
        } else {
            palette.button
        };
        let hover_bg = palette.button_hover;
        let main_bg = if !main_disabled && main_resp.hovered() {
            hover_bg
        } else {
            base_bg
        };
        let drop_bg = if drop_resp.hovered() {
            hover_bg
        } else {
            palette.button
        };
        let fg_col = if main_disabled {
            Color32::from_rgba_unmultiplied(255, 255, 255, 165)
        } else {
            Color32::WHITE
        };

        let painter = ui.painter_at(full_rect);
        painter.rect_filled(
            main_rect,
            Rounding {
                nw: 3.0,
                sw: 3.0,
                ne: 0.0,
                se: 0.0,
            },
            main_bg,
        );
        painter.rect_filled(
            drop_rect,
            Rounding {
                nw: 0.0,
                sw: 0.0,
                ne: 3.0,
                se: 3.0,
            },
            drop_bg,
        );
        painter.line_segment(
            [
                Pos2::new(drop_rect.left(), full_rect.top() + 4.0),
                Pos2::new(drop_rect.left(), full_rect.bottom() - 4.0),
            ],
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 76)),
        );

        let (btn_icon, btn_label) = if ctx_data.is_action_running {
            (
                UiIcon::Sync,
                if ctx_data.busy_label.is_empty() {
                    "Working...".to_string()
                } else {
                    ctx_data.busy_label.to_string()
                },
            )
        } else if clean_sync_mode {
            (
                UiIcon::Sync,
                format!("Sync Changes {}↓ {}↑", ctx_data.behind, ctx_data.ahead),
            )
        } else if clean_publish_mode {
            (UiIcon::CloudUpload, "Publish Branch".to_string())
        } else {
            (UiIcon::Check, "Commit".to_string())
        };

        let text_w = (btn_label.chars().count() as f32) * 6.5;
        let group_start = main_rect.center().x - (text_w + 18.0) * 0.5;
        let icon_center = Pos2::new(group_start + 7.0, main_rect.center().y);
        if ctx_data.is_action_running {
            paint_loading_spinner(&painter, icon_center, 5.2, time, Color32::WHITE);
        } else {
            paint_ui_icon(&painter, icon_center, btn_icon, fg_col, 0.92);
        }
        painter.text(
            Pos2::new(group_start + 18.0, main_rect.center().y),
            Align2::LEFT_CENTER,
            &btn_label,
            egui::FontId::proportional(12.2),
            fg_col,
        );
        paint_ui_icon(
            &painter,
            drop_rect.center(),
            UiIcon::ChevronDown,
            Color32::WHITE,
            0.84,
        );

        let hover_tip = if has_conflicts {
            "Resolve merge conflicts before committing"
        } else if main_disabled {
            "No pending changes to commit"
        } else if clean_sync_mode {
            "Pull and Push commits with remote"
        } else if clean_publish_mode {
            "Push current branch to remote"
        } else {
            "Commit changes (Ctrl+Enter)"
        };
        if main_resp.on_hover_text(hover_tip).clicked()
            && !main_disabled
            && !ctx_data.is_action_running
        {
            if clean_sync_mode {
                actions.push(ScmAction::Sync);
            } else if clean_publish_mode {
                actions.push(ScmAction::Push);
            } else {
                self.trigger_commit(ctx_data, false, false, false, false, actions);
            }
        }

        let drop_popup_id = ui.make_persistent_id("scm_commit_split_popup");
        let drop_resp = drop_resp.on_hover_text("More Commit Actions");
        if drop_resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(drop_popup_id));
        }
        egui::popup_above_or_below_widget(
            ui,
            drop_popup_id,
            &drop_resp,
            egui::AboveOrBelow::Below,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(218.0);
                if ui.button("Commit   Ctrl+Enter").clicked() {
                    self.trigger_commit(ctx_data, false, false, false, false, actions);
                }
                if ui.button("Commit & Push").clicked() {
                    self.trigger_commit(ctx_data, false, false, true, false, actions);
                }
                if ui.button("Commit & Sync").clicked() {
                    self.trigger_commit(ctx_data, false, false, false, true, actions);
                }
                ui.separator();
                if ui.button("Commit Staged").clicked() {
                    self.trigger_commit_full(
                        ctx_data, false, false, true, false, false, false, false, actions,
                    );
                }
                if ui.button("Stage All & Commit").clicked() {
                    self.trigger_commit(ctx_data, false, true, false, false, actions);
                }
                if ui.button("Commit (Amend)").clicked() {
                    self.trigger_commit(ctx_data, true, false, false, false, actions);
                }
                if ui.button("Commit (No Verify)").clicked() {
                    self.trigger_commit_full(
                        ctx_data, false, false, false, false, false, true, false, actions,
                    );
                }
                if ui.button("Commit (Sign Off)").clicked() {
                    self.trigger_commit_full(
                        ctx_data, false, false, false, false, false, false, true, actions,
                    );
                }
                if ui.button("Undo Last Commit").clicked() {
                    actions.push(ScmAction::UndoLastCommit);
                }
                ui.separator();
                if ui.button("Generate Commit Message (AI)").clicked() {
                    actions.push(ScmAction::GenerateAiMessage);
                }
                if ui.button("AI Code Review (Diff HEAD)").clicked() {
                    actions.push(ScmAction::AiCodeReview);
                }
            },
        );
    }

    fn push_section_rows<'a>(
        &self,
        rows: &mut Vec<ScmRow<'a>>,
        items: &[&'a GitFileChange],
        prefix: &str,
    ) {
        if !self.tree_view {
            for c in items {
                rows.push(ScmRow::File {
                    change: c,
                    depth: 0,
                });
            }
            return;
        }
        let mut grouped: BTreeMap<String, Vec<&'a GitFileChange>> = BTreeMap::new();
        let mut root_files: Vec<&'a GitFileChange> = Vec::new();
        for c in items {
            if let Some((dir, _)) = c.rel_path.rsplit_once('/') {
                grouped.entry(dir.to_string()).or_default().push(c);
            } else {
                root_files.push(c);
            }
        }
        for (dir, files) in grouped {
            let key = format!("{prefix}:{dir}");
            let expanded = !self.collapsed_dirs.contains(&key);
            rows.push(ScmRow::Folder {
                key,
                name: dir,
                depth: 0,
                expanded,
            });
            if expanded {
                for f in files {
                    rows.push(ScmRow::File {
                        change: f,
                        depth: 1,
                    });
                }
            }
        }
        for f in root_files {
            rows.push(ScmRow::File {
                change: f,
                depth: 0,
            });
        }
    }

    fn render_group_header(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        count: usize,
        kind: ScmSectionKind,
        palette: &ThemePalette,
        actions: &mut Vec<ScmAction>,
    ) {
        let open = match kind {
            ScmSectionKind::Merge => self.merge_open,
            ScmSectionKind::Staged => self.staged_open,
            ScmSectionKind::Unstaged => self.changes_open,
        };
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
        let hovered = resp.hovered()
            || ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| rect.contains(p));
        if hovered {
            ui.painter().rect_filled(rect, 0.0, palette.list_hover);
        }
        let painter = ui.painter_at(rect);
        let icon_fg = if palette.dark {
            Color32::WHITE
        } else {
            palette.text
        };
        paint_ui_icon(
            &painter,
            Pos2::new(rect.left() + 12.0, rect.center().y),
            if open {
                UiIcon::ChevronDown
            } else {
                UiIcon::ChevronRight
            },
            palette.muted,
            0.78,
        );
        painter.text(
            Pos2::new(rect.left() + 24.0, rect.center().y),
            Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(11.8),
            icon_fg,
        );

        let count_str = count.to_string();
        let pill_w = ((count_str.len() as f32) * 6.0 + 10.0).max(18.0);
        let pill_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 10.0 - pill_w * 0.5, rect.center().y),
            Vec2::new(pill_w, 16.0),
        );
        let pill_bg = if kind == ScmSectionKind::Merge {
            Color32::from_rgb(228, 103, 107)
        } else {
            palette.accent
        };
        painter.rect_filled(pill_rect, Rounding::same(8.0), pill_bg);
        painter.text(
            pill_rect.center(),
            Align2::CENTER_CENTER,
            &count_str,
            egui::FontId::proportional(9.8),
            Color32::WHITE,
        );

        let mut action_clicked = false;
        if hovered && count > 0 {
            let right_edge = pill_rect.left() - 4.0;
            match kind {
                ScmSectionKind::Merge => {
                    let btn_r = Rect::from_center_size(
                        Pos2::new(right_edge - 10.0, rect.center().y),
                        Vec2::splat(18.0),
                    );
                    let br = ui
                        .interact(
                            btn_r,
                            ui.make_persistent_id("scm_stage_all_merge"),
                            Sense::click(),
                        )
                        .on_hover_text("Stage All Merge Changes");
                    if br.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        painter.rect_filled(btn_r, Rounding::same(3.0), palette.list_active);
                    }
                    paint_ui_icon(
                        &painter,
                        btn_r.center(),
                        UiIcon::Plus,
                        if br.hovered() && palette.dark {
                            Color32::WHITE
                        } else {
                            icon_fg
                        },
                        0.85,
                    );
                    if br.clicked() {
                        actions.push(ScmAction::StageAllMerge);
                        action_clicked = true;
                    }
                }
                ScmSectionKind::Staged => {
                    let btn_r = Rect::from_center_size(
                        Pos2::new(right_edge - 10.0, rect.center().y),
                        Vec2::splat(18.0),
                    );
                    let diff_r = Rect::from_center_size(
                        Pos2::new(btn_r.left() - 12.0, rect.center().y),
                        Vec2::splat(18.0),
                    );
                    let br = ui
                        .interact(
                            btn_r,
                            ui.make_persistent_id("scm_unstage_all"),
                            Sense::click(),
                        )
                        .on_hover_text("Unstage All Changes");
                    let mr = ui
                        .interact(
                            diff_r,
                            ui.make_persistent_id("scm_multi_diff_staged"),
                            Sense::click(),
                        )
                        .on_hover_text("View All Staged Changes (Multi Diff)");
                    if br.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        painter.rect_filled(btn_r, Rounding::same(3.0), palette.list_active);
                    }
                    if mr.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        painter.rect_filled(diff_r, Rounding::same(3.0), palette.list_active);
                    }
                    paint_ui_icon(&painter, btn_r.center(), UiIcon::Minus, icon_fg, 0.85);
                    paint_ui_icon(&painter, diff_r.center(), UiIcon::ListFlat, icon_fg, 0.85);
                    if br.clicked() {
                        actions.push(ScmAction::UnstageAll);
                        action_clicked = true;
                    }
                    if mr.clicked() {
                        self.parity_actions
                            .push(ScmParityAction::OpenMultiDiff { staged: true });
                        action_clicked = true;
                    }
                }
                ScmSectionKind::Unstaged => {
                    let stage_r = Rect::from_center_size(
                        Pos2::new(right_edge - 10.0, rect.center().y),
                        Vec2::splat(18.0),
                    );
                    let disc_r = Rect::from_center_size(
                        Pos2::new(stage_r.left() - 12.0, rect.center().y),
                        Vec2::splat(18.0),
                    );
                    let diff_r = Rect::from_center_size(
                        Pos2::new(disc_r.left() - 12.0, rect.center().y),
                        Vec2::splat(18.0),
                    );
                    let sr = ui
                        .interact(
                            stage_r,
                            ui.make_persistent_id("scm_stage_all"),
                            Sense::click(),
                        )
                        .on_hover_text("Stage All Changes");
                    let dr = ui
                        .interact(
                            disc_r,
                            ui.make_persistent_id("scm_discard_all"),
                            Sense::click(),
                        )
                        .on_hover_text("Discard All Changes");
                    let mr = ui
                        .interact(
                            diff_r,
                            ui.make_persistent_id("scm_multi_diff_unstaged"),
                            Sense::click(),
                        )
                        .on_hover_text("View All Changes (Multi Diff)");
                    if sr.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        painter.rect_filled(stage_r, Rounding::same(3.0), palette.list_active);
                    }
                    if dr.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        painter.rect_filled(disc_r, Rounding::same(3.0), palette.list_active);
                    }
                    if mr.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        painter.rect_filled(diff_r, Rounding::same(3.0), palette.list_active);
                    }
                    paint_ui_icon(&painter, stage_r.center(), UiIcon::Plus, icon_fg, 0.85);
                    paint_ui_icon(&painter, disc_r.center(), UiIcon::Discard, icon_fg, 0.85);
                    paint_ui_icon(&painter, diff_r.center(), UiIcon::ListFlat, icon_fg, 0.85);
                    if sr.clicked() {
                        actions.push(ScmAction::StageAll);
                        action_clicked = true;
                    }
                    if dr.clicked() {
                        self.confirm_discard_all = true;
                        action_clicked = true;
                    }
                    if mr.clicked() {
                        self.parity_actions
                            .push(ScmParityAction::OpenMultiDiff { staged: false });
                        action_clicked = true;
                    }
                }
            }
        }

        if resp.clicked() && !action_clicked {
            match kind {
                ScmSectionKind::Merge => self.merge_open = !self.merge_open,
                ScmSectionKind::Staged => self.staged_open = !self.staged_open,
                ScmSectionKind::Unstaged => self.changes_open = !self.changes_open,
            }
        }
    }

    fn render_graph_section(
        &mut self,
        ui: &mut egui::Ui,
        ctx_data: &ScmViewCtx<'_>,
        body_h: f32,
        actions: &mut Vec<ScmAction>,
    ) {
        let palette = ctx_data.palette;
        let lane_palette = [
            Color32::from_rgb(255, 176, 0),
            Color32::from_rgb(220, 38, 127),
            Color32::from_rgb(100, 143, 255),
            Color32::from_rgb(254, 97, 0),
            Color32::from_rgb(153, 79, 0),
        ];

        let (hdr_rect, hdr_resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
        ui.painter().rect_filled(hdr_rect, 0.0, palette.sidebar);
        ui.painter().line_segment(
            [hdr_rect.left_top(), hdr_rect.right_top()],
            Stroke::new(1.0_f32, palette.border),
        );
        let hovered = hdr_resp.hovered()
            || ui
                .ctx()
                .pointer_hover_pos()
                .is_some_and(|p| hdr_rect.contains(p));
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(hdr_rect, 0.0, palette.list_hover);
        }
        let painter = ui.painter_at(hdr_rect);
        paint_ui_icon(
            &painter,
            Pos2::new(hdr_rect.left() + 12.0, hdr_rect.center().y),
            if self.graph_open {
                UiIcon::ChevronDown
            } else {
                UiIcon::ChevronRight
            },
            palette.muted,
            0.78,
        );
        painter.text(
            Pos2::new(hdr_rect.left() + 24.0, hdr_rect.center().y),
            Align2::LEFT_CENTER,
            "GRAPH",
            egui::FontId::proportional(10.8),
            if palette.dark {
                Color32::WHITE
            } else {
                palette.text
            },
        );
        let mut hdr_action_hit = false;
        if hovered {
            let icon_col = if palette.dark {
                Color32::WHITE
            } else {
                palette.text
            };
            let btns = [
                (
                    UiIcon::Refresh,
                    "Refresh Graph",
                    ScmAction::Refresh,
                    "g_ref",
                ),
                (UiIcon::ArrowUp, "Push", ScmAction::Push, "g_push"),
                (UiIcon::ArrowDown, "Pull", ScmAction::Pull, "g_pull"),
                (UiIcon::Sync, "Fetch", ScmAction::Fetch, "g_fetch"),
            ];
            let mut rx = hdr_rect.right() - 14.0;
            for (ic, tip, act, salt) in btns {
                let br =
                    Rect::from_center_size(Pos2::new(rx, hdr_rect.center().y), Vec2::splat(18.0));
                let r = ui
                    .interact(br, ui.make_persistent_id(salt), Sense::click())
                    .on_hover_text(tip);
                if r.hovered() {
                    painter.rect_filled(br, Rounding::same(3.0), palette.list_active);
                }
                paint_ui_icon(&painter, br.center(), ic, icon_col, 0.8);
                if r.clicked() {
                    actions.push(act);
                    hdr_action_hit = true;
                }
                rx -= 20.0;
            }
        }
        if hdr_resp.clicked() && !hdr_action_hit {
            self.graph_open = !self.graph_open;
        }

        if self.graph_open && body_h > 0.0 {
            let lanes = compute_commit_lanes(ctx_data.commits);
            let (body_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), body_h), Sense::hover());
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(body_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.set_clip_rect(body_rect.intersect(ui.clip_rect()));
                    ScrollArea::vertical()
                        .id_salt("scm_graph_scroll")
                        .max_height(body_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if ctx_data.commits.is_empty() {
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(14.0, 5.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("No commit history loaded.")
                                                .size(11.0)
                                                .color(palette.muted),
                                        );
                                    });
                            } else {
                                let total = ctx_data.commits.len();
                                for (idx, commit) in ctx_data.commits.iter().enumerate() {
                                    let w = ui.available_width();
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        ui.painter().rect_filled(rect, 0.0, palette.list_hover);
                                    }
                                    let painter = ui.painter_at(rect);
                                    let lane_info = &lanes[idx];
                                    let lane_w = 11.0_f32;
                                    let base_rail_x = rect.left() + 14.0;
                                    let active_lanes = lane_info.lane_count.clamp(1, 5);
                                    for l in 0..active_lanes {
                                        let lx = base_rail_x + (l as f32) * lane_w;
                                        let lcol = lane_palette[l % lane_palette.len()];
                                        if l == lane_info.lane {
                                            if idx > 0 {
                                                painter.line_segment(
                                                    [
                                                        Pos2::new(lx, rect.top()),
                                                        Pos2::new(lx, rect.center().y),
                                                    ],
                                                    Stroke::new(1.5_f32, lcol),
                                                );
                                            }
                                            if idx + 1 < total {
                                                painter.line_segment(
                                                    [
                                                        Pos2::new(lx, rect.center().y),
                                                        Pos2::new(lx, rect.bottom()),
                                                    ],
                                                    Stroke::new(1.5_f32, lcol),
                                                );
                                            }
                                        } else if lane_info.active_mask & (1u8 << l) != 0 {
                                            painter.line_segment(
                                                [
                                                    Pos2::new(lx, rect.top()),
                                                    Pos2::new(lx, rect.bottom()),
                                                ],
                                                Stroke::new(1.3_f32, lcol),
                                            );
                                        }
                                    }
                                    let dot_x = base_rail_x + (lane_info.lane as f32) * lane_w;
                                    let dot_col = lane_palette[lane_info.lane % lane_palette.len()];
                                    if let Some(merge_lane) = lane_info.merge_from_lane {
                                        let mx = base_rail_x + (merge_lane as f32) * lane_w;
                                        painter.line_segment(
                                            [
                                                Pos2::new(dot_x, rect.center().y),
                                                Pos2::new(mx, rect.bottom()),
                                            ],
                                            Stroke::new(
                                                1.3_f32,
                                                lane_palette[merge_lane % lane_palette.len()],
                                            ),
                                        );
                                    }
                                    if idx == 0 {
                                        painter.circle_filled(
                                            Pos2::new(dot_x, rect.center().y),
                                            3.6,
                                            dot_col,
                                        );
                                        painter.circle_stroke(
                                            Pos2::new(dot_x, rect.center().y),
                                            5.0,
                                            Stroke::new(1.0_f32, palette.accent_bright),
                                        );
                                    } else {
                                        painter.circle_filled(
                                            Pos2::new(dot_x, rect.center().y),
                                            2.8,
                                            palette.sidebar,
                                        );
                                        painter.circle_stroke(
                                            Pos2::new(dot_x, rect.center().y),
                                            2.8,
                                            Stroke::new(1.5_f32, dot_col),
                                        );
                                    }

                                    let short_hash: String = commit.hash.chars().take(7).collect();
                                    let hash_galley = painter.layout_no_wrap(
                                        short_hash,
                                        egui::FontId::monospace(9.8),
                                        palette.muted,
                                    );
                                    let hash_w = hash_galley.size().x;
                                    let hash_x = rect.right() - 8.0 - hash_w;
                                    let hash_y = rect.center().y - hash_galley.size().y * 0.5;
                                    painter.galley(
                                        Pos2::new(hash_x, hash_y),
                                        hash_galley,
                                        palette.muted,
                                    );

                                    let right_limit = hash_x - 8.0;
                                    let mut tx = base_rail_x + (active_lanes as f32) * lane_w + 4.0;
                                    if !commit.refs.is_empty() {
                                        for (ri, raw_ref) in
                                            commit.refs.split(',').take(2).enumerate()
                                        {
                                            let trimmed = raw_ref.trim();
                                            if trimmed.is_empty() {
                                                continue;
                                            }
                                            let (label, pill_bg, pill_fg) =
                                                if let Some(tag) = trimmed.strip_prefix("tag: ") {
                                                    (
                                                        tag.to_string(),
                                                        Color32::from_rgb(64, 34, 114),
                                                        Color32::from_rgb(218, 196, 255),
                                                    )
                                                } else if let Some(local) =
                                                    trimmed.strip_prefix("HEAD -> ")
                                                {
                                                    (
                                                        local.to_string(),
                                                        Color32::from_rgb(104, 72, 22),
                                                        Color32::from_rgb(255, 224, 150),
                                                    )
                                                } else if trimmed.contains('/') {
                                                    (
                                                        trimmed.to_string(),
                                                        Color32::from_rgb(24, 58, 92),
                                                        Color32::from_rgb(160, 212, 255),
                                                    )
                                                } else {
                                                    (
                                                        trimmed.to_string(),
                                                        Color32::from_rgb(86, 58, 22),
                                                        Color32::from_rgb(232, 171, 83),
                                                    )
                                                };
                                            let shown_ref = truncate_chars(&label, 10);
                                            let tag_w = ((shown_ref.chars().count() as f32) * 5.6
                                                + 8.0)
                                                .min(64.0);
                                            let min_subj_reserve =
                                                if ri == 0 { 42.0 } else { 58.0 };
                                            if tx + tag_w + min_subj_reserve > right_limit {
                                                break;
                                            }
                                            let tag_r = Rect::from_min_size(
                                                Pos2::new(tx, rect.center().y - 7.0),
                                                Vec2::new(tag_w, 14.0),
                                            );
                                            painter.rect_filled(
                                                tag_r,
                                                Rounding::same(3.0),
                                                pill_bg,
                                            );
                                            painter.text(
                                                tag_r.center(),
                                                Align2::CENTER_CENTER,
                                                &shown_ref,
                                                egui::FontId::proportional(9.4),
                                                pill_fg,
                                            );
                                            tx = tag_r.right() + 4.0;
                                        }
                                    }

                                    if right_limit > tx + 14.0 {
                                        let max_chars =
                                            (((right_limit - tx) / 6.4).max(3.0)) as usize;
                                        let subj = truncate_chars(&commit.subject, max_chars);
                                        painter.text(
                                            Pos2::new(tx, rect.center().y),
                                            Align2::LEFT_CENTER,
                                            &subj,
                                            egui::FontId::proportional(11.3),
                                            palette.text,
                                        );
                                    }

                                    let tip = format!(
                                        "{} ({})\n{} · {}\nClick to view commit diff",
                                        commit.subject, commit.hash, commit.author, commit.when
                                    );
                                    let resp = resp.on_hover_text(tip);
                                    let short_id: String = commit.hash.chars().take(7).collect();
                                    resp.context_menu(|ui| {
                                        if ui.button("Copy Commit ID").clicked() {
                                            actions.push(ScmAction::CopyText(commit.hash.clone()));
                                            ui.close_menu();
                                        }
                                        if ui.button("Copy Commit Message").clicked() {
                                            actions
                                                .push(ScmAction::CopyText(commit.subject.clone()));
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("Create Branch from Commit").clicked() {
                                            self.parity_actions.push(
                                                ScmParityAction::CreateBranchFromCommit {
                                                    hash: commit.hash.clone(),
                                                    name: format!("branch-{short_id}"),
                                                },
                                            );
                                            ui.close_menu();
                                        }
                                        if ui.button("Create Tag").clicked() {
                                            self.parity_actions.push(ScmParityAction::CreateTag {
                                                hash: commit.hash.clone(),
                                                name: format!("v-{short_id}"),
                                            });
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("Cherry-Pick").clicked() {
                                            self.parity_actions.push(
                                                ScmParityAction::CherryPickCommit(
                                                    commit.hash.clone(),
                                                ),
                                            );
                                            ui.close_menu();
                                        }
                                        if ui.button("Revert").clicked() {
                                            self.parity_actions.push(
                                                ScmParityAction::RevertCommit(commit.hash.clone()),
                                            );
                                            ui.close_menu();
                                        }
                                    });
                                    if resp.clicked() {
                                        actions
                                            .push(ScmAction::OpenCommitDiff(commit.hash.clone()));
                                    }
                                }
                                if ctx_data.has_more_commits {
                                    ui.add_space(2.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(24.0);
                                        if ui.small_button("Load More Commits...").clicked() {
                                            actions.push(ScmAction::LoadMoreCommits);
                                        }
                                    });
                                }
                            }
                        });
                },
            );
        }
    }

    fn render_stashes_section(
        &mut self,
        ui: &mut egui::Ui,
        ctx_data: &ScmViewCtx<'_>,
        body_h: f32,
        actions: &mut Vec<ScmAction>,
    ) {
        let palette = ctx_data.palette;
        let (hdr_rect, hdr_resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
        ui.painter().rect_filled(hdr_rect, 0.0, palette.sidebar);
        ui.painter().line_segment(
            [hdr_rect.left_top(), hdr_rect.right_top()],
            Stroke::new(1.0_f32, palette.border),
        );
        if hdr_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(hdr_rect, 0.0, palette.list_hover);
        }
        let painter = ui.painter_at(hdr_rect);
        paint_ui_icon(
            &painter,
            Pos2::new(hdr_rect.left() + 12.0, hdr_rect.center().y),
            if self.stashes_open {
                UiIcon::ChevronDown
            } else {
                UiIcon::ChevronRight
            },
            palette.muted,
            0.78,
        );
        painter.text(
            Pos2::new(hdr_rect.left() + 24.0, hdr_rect.center().y),
            Align2::LEFT_CENTER,
            "STASHES",
            egui::FontId::proportional(10.8),
            if palette.dark {
                Color32::WHITE
            } else {
                palette.text
            },
        );
        if !ctx_data.stashes.is_empty() {
            let cnt = ctx_data.stashes.len().to_string();
            let pw = ((cnt.len() as f32) * 6.0 + 10.0).max(18.0);
            let pr = Rect::from_center_size(
                Pos2::new(hdr_rect.right() - 10.0 - pw * 0.5, hdr_rect.center().y),
                Vec2::new(pw, 15.0),
            );
            painter.rect_filled(pr, Rounding::same(7.5), palette.accent);
            painter.text(
                pr.center(),
                Align2::CENTER_CENTER,
                cnt,
                egui::FontId::proportional(9.5),
                Color32::WHITE,
            );
        }
        if hdr_resp.clicked() {
            self.stashes_open = !self.stashes_open;
        }

        if self.stashes_open && body_h > 0.0 {
            let (body_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), body_h), Sense::hover());
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(body_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.set_clip_rect(body_rect.intersect(ui.clip_rect()));
                    ScrollArea::vertical()
                        .id_salt("scm_stashes_scroll")
                        .max_height(body_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if ctx_data.stashes.is_empty() {
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(14.0, 5.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("No stashes saved.")
                                                .size(11.0)
                                                .color(palette.muted),
                                        );
                                    });
                            } else {
                                let icon_col = if palette.dark {
                                    Color32::WHITE
                                } else {
                                    palette.text
                                };
                                for st in ctx_data.stashes {
                                    let w = ui.available_width();
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
                                    let hovered = resp.hovered()
                                        || ui
                                            .ctx()
                                            .pointer_hover_pos()
                                            .is_some_and(|p| rect.contains(p));
                                    if hovered {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        ui.painter().rect_filled(rect, 0.0, palette.list_hover);
                                    }
                                    let painter = ui.painter_at(rect);
                                    paint_ui_icon(
                                        &painter,
                                        Pos2::new(rect.left() + 18.0, rect.center().y),
                                        UiIcon::Archive,
                                        palette.accent_bright,
                                        0.8,
                                    );
                                    let mut hit_act = false;
                                    let right_lim = if hovered {
                                        let drop_r = Rect::from_center_size(
                                            Pos2::new(rect.right() - 14.0, rect.center().y),
                                            Vec2::splat(18.0),
                                        );
                                        let pop_r = Rect::from_center_size(
                                            Pos2::new(rect.right() - 34.0, rect.center().y),
                                            Vec2::splat(18.0),
                                        );
                                        let app_r = Rect::from_center_size(
                                            Pos2::new(rect.right() - 54.0, rect.center().y),
                                            Vec2::splat(18.0),
                                        );
                                        let dr = ui
                                            .interact(
                                                drop_r,
                                                ui.make_persistent_id(("st_drop", &st.index)),
                                                Sense::click(),
                                            )
                                            .on_hover_text("Drop Stash");
                                        let pr = ui
                                            .interact(
                                                pop_r,
                                                ui.make_persistent_id(("st_pop", &st.index)),
                                                Sense::click(),
                                            )
                                            .on_hover_text("Pop Stash");
                                        let ar = ui
                                            .interact(
                                                app_r,
                                                ui.make_persistent_id(("st_apply", &st.index)),
                                                Sense::click(),
                                            )
                                            .on_hover_text("Apply Stash");
                                        if dr.hovered() {
                                            painter.rect_filled(
                                                drop_r,
                                                Rounding::same(3.0),
                                                palette.list_active,
                                            );
                                        }
                                        if pr.hovered() {
                                            painter.rect_filled(
                                                pop_r,
                                                Rounding::same(3.0),
                                                palette.list_active,
                                            );
                                        }
                                        if ar.hovered() {
                                            painter.rect_filled(
                                                app_r,
                                                Rounding::same(3.0),
                                                palette.list_active,
                                            );
                                        }
                                        paint_ui_icon(
                                            &painter,
                                            drop_r.center(),
                                            UiIcon::Trash,
                                            icon_col,
                                            0.8,
                                        );
                                        paint_ui_icon(
                                            &painter,
                                            pop_r.center(),
                                            UiIcon::ArrowUp,
                                            icon_col,
                                            0.8,
                                        );
                                        paint_ui_icon(
                                            &painter,
                                            app_r.center(),
                                            UiIcon::Check,
                                            icon_col,
                                            0.8,
                                        );
                                        if dr.clicked() {
                                            actions.push(ScmAction::StashDropIdx(st.index.clone()));
                                            hit_act = true;
                                        }
                                        if pr.clicked() {
                                            actions.push(ScmAction::StashPopIdx(st.index.clone()));
                                            hit_act = true;
                                        }
                                        if ar.clicked() {
                                            actions
                                                .push(ScmAction::StashApplyIdx(st.index.clone()));
                                            hit_act = true;
                                        }
                                        rect.right() - 68.0
                                    } else {
                                        rect.right() - 10.0
                                    };
                                    let max_c = (((right_lim - (rect.left() + 30.0)) / 6.3)
                                        .max(6.0))
                                        as usize;
                                    let lbl = truncate_chars(&st.message, max_c);
                                    painter.text(
                                        Pos2::new(rect.left() + 30.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        lbl,
                                        egui::FontId::proportional(11.3),
                                        palette.text,
                                    );
                                    let tip = format!(
                                        "{}: {} ({})\nClick to view stash diff",
                                        st.index, st.message, st.when
                                    );
                                    if resp.on_hover_text(tip).clicked() && !hit_act {
                                        actions.push(ScmAction::StashShowDiff(st.index.clone()));
                                    }
                                }
                            }
                        });
                },
            );
        }
    }

    fn render_branches_section(
        &mut self,
        ui: &mut egui::Ui,
        ctx_data: &ScmViewCtx<'_>,
        body_h: f32,
        actions: &mut Vec<ScmAction>,
    ) {
        let palette = ctx_data.palette;
        let (hdr_rect, hdr_resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
        ui.painter().rect_filled(hdr_rect, 0.0, palette.sidebar);
        ui.painter().line_segment(
            [hdr_rect.left_top(), hdr_rect.right_top()],
            Stroke::new(1.0_f32, palette.border),
        );
        if hdr_resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter().rect_filled(hdr_rect, 0.0, palette.list_hover);
        }
        let painter = ui.painter_at(hdr_rect);
        paint_ui_icon(
            &painter,
            Pos2::new(hdr_rect.left() + 12.0, hdr_rect.center().y),
            if self.branches_open {
                UiIcon::ChevronDown
            } else {
                UiIcon::ChevronRight
            },
            palette.muted,
            0.78,
        );
        painter.text(
            Pos2::new(hdr_rect.left() + 24.0, hdr_rect.center().y),
            Align2::LEFT_CENTER,
            "BRANCHES",
            egui::FontId::proportional(10.8),
            if palette.dark {
                Color32::WHITE
            } else {
                palette.text
            },
        );
        if !ctx_data.branches.is_empty() {
            let cnt = ctx_data.branches.len().to_string();
            let pw = ((cnt.len() as f32) * 6.0 + 10.0).max(18.0);
            let pr = Rect::from_center_size(
                Pos2::new(hdr_rect.right() - 10.0 - pw * 0.5, hdr_rect.center().y),
                Vec2::new(pw, 15.0),
            );
            painter.rect_filled(pr, Rounding::same(7.5), palette.accent);
            painter.text(
                pr.center(),
                Align2::CENTER_CENTER,
                cnt,
                egui::FontId::proportional(9.5),
                Color32::WHITE,
            );
        }
        if hdr_resp.clicked() {
            self.branches_open = !self.branches_open;
        }

        if self.branches_open && body_h > 0.0 {
            let (body_rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), body_h), Sense::hover());
            ui.allocate_new_ui(
                egui::UiBuilder::new()
                    .max_rect(body_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.set_clip_rect(body_rect.intersect(ui.clip_rect()));
                    ScrollArea::vertical()
                        .id_salt("scm_branches_scroll")
                        .max_height(body_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if ctx_data.branches.is_empty() {
                                egui::Frame::none()
                                    .inner_margin(egui::Margin::symmetric(14.0, 5.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("No local branches found.")
                                                .size(11.0)
                                                .color(palette.muted),
                                        );
                                    });
                            } else {
                                for br in ctx_data.branches {
                                    let is_cur = br == ctx_data.branch;
                                    let w = ui.available_width();
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                        ui.painter().rect_filled(rect, 0.0, palette.list_hover);
                                    } else if is_cur {
                                        ui.painter().rect_filled(rect, 0.0, palette.list_active);
                                    }
                                    let painter = ui.painter_at(rect);
                                    paint_ui_icon(
                                        &painter,
                                        Pos2::new(rect.left() + 18.0, rect.center().y),
                                        if is_cur {
                                            UiIcon::Check
                                        } else {
                                            UiIcon::GitBranch
                                        },
                                        if is_cur {
                                            palette.accent_bright
                                        } else {
                                            palette.muted
                                        },
                                        0.82,
                                    );
                                    painter.text(
                                        Pos2::new(rect.left() + 30.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        br,
                                        egui::FontId::proportional(11.4),
                                        if is_cur && palette.dark {
                                            Color32::WHITE
                                        } else {
                                            palette.text
                                        },
                                    );
                                    if resp
                                        .on_hover_text(if is_cur {
                                            "Current checked-out branch".to_string()
                                        } else {
                                            format!("Checkout branch '{br}'")
                                        })
                                        .clicked()
                                        && !is_cur
                                    {
                                        actions.push(ScmAction::CheckoutBranch(br.clone()));
                                    }
                                }
                            }
                        });
                },
            );
        }
    }
}

struct CommitLane {
    lane: usize,
    lane_count: usize,
    active_mask: u8,
    merge_from_lane: Option<usize>,
}

fn compute_commit_lanes(commits: &[GitCommitItem]) -> Vec<CommitLane> {
    let mut active: Vec<Option<String>> = Vec::new();
    let mut out = Vec::with_capacity(commits.len());
    for c in commits {
        let lane = if let Some(pos) = active.iter().position(|h| h.as_deref() == Some(&c.hash)) {
            pos
        } else if let Some(empty) = active.iter().position(|h| h.is_none()) {
            active[empty] = Some(c.hash.clone());
            empty
        } else {
            active.push(Some(c.hash.clone()));
            active.len() - 1
        };

        let mut active_mask = 0u8;
        for (i, slot) in active.iter().enumerate().take(5) {
            if slot.is_some() {
                active_mask |= 1u8 << i;
            }
        }

        let mut merge_from_lane = None;
        if let Some(first_parent) = c.parents.first() {
            active[lane] = Some(first_parent.clone());
        } else {
            active[lane] = None;
        }
        for extra_p in c.parents.iter().skip(1) {
            if let Some(pos) = active.iter().position(|h| h.as_deref() == Some(extra_p)) {
                if merge_from_lane.is_none() && pos < 5 {
                    merge_from_lane = Some(pos);
                }
            } else if active.len() < 5 {
                let p_lane = if let Some(empty) = active.iter().position(|h| h.is_none()) {
                    active[empty] = Some(extra_p.clone());
                    empty
                } else {
                    active.push(Some(extra_p.clone()));
                    active.len() - 1
                };
                if merge_from_lane.is_none() && p_lane < 5 {
                    merge_from_lane = Some(p_lane);
                }
            }
        }

        for i in 0..active.len() {
            if i == lane {
                continue;
            }
            if active[i].is_some() && active[i] == active[lane] {
                active[i] = None;
            }
        }
        while active.last().is_some_and(|x| x.is_none()) && active.len() > 1 {
            active.pop();
        }

        out.push(CommitLane {
            lane: lane.min(4),
            lane_count: active.len().clamp(1, 5),
            active_mask,
            merge_from_lane,
        });
    }
    out
}

fn render_scm_folder_row(
    ui: &mut egui::Ui,
    name: &str,
    depth: usize,
    expanded: bool,
    palette: &ThemePalette,
) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter().rect_filled(rect, 0.0, palette.list_hover);
    }
    let painter = ui.painter_at(rect);
    let base_x = rect.left() + 16.0 + (depth as f32) * 14.0;
    paint_ui_icon(
        &painter,
        Pos2::new(base_x, rect.center().y),
        if expanded {
            UiIcon::ChevronDown
        } else {
            UiIcon::ChevronRight
        },
        palette.muted,
        0.72,
    );
    paint_folder_icon(
        &painter,
        Pos2::new(base_x + 14.0, rect.center().y),
        expanded,
        palette.accent_bright,
    );
    let max_chars = (((rect.right() - (base_x + 28.0)) / 6.5).max(8.0)) as usize;
    painter.text(
        Pos2::new(base_x + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        truncate_chars(name, max_chars),
        egui::FontId::proportional(11.8),
        palette.text,
    );
    resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn render_scm_file_row(
    ui: &mut egui::Ui,
    change: &GitFileChange,
    depth: usize,
    tree_view: bool,
    selected: bool,
    palette: &ThemePalette,
    actions: &mut Vec<ScmAction>,
    parity_actions: &mut Vec<ScmParityAction>,
    request_discard: &mut Option<(String, bool)>,
) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::click());
    let hovered = resp.hovered()
        || ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| rect.contains(p));
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if selected {
        ui.painter().rect_filled(rect, 0.0, palette.list_active);
    } else if hovered {
        ui.painter().rect_filled(rect, 0.0, palette.list_hover);
    }

    let painter = ui.painter_at(rect);
    let status_col = git_code_color(&change.code, palette);
    let icon_fg = if selected && palette.dark {
        Color32::WHITE
    } else if palette.dark {
        Color32::from_rgb(230, 230, 236)
    } else {
        palette.text
    };
    let is_deleted = change.code == "D";
    let (dir_part, file_name) = match change.rel_path.rsplit_once('/') {
        Some((d, f)) => (d, f),
        None => ("", change.rel_path.as_str()),
    };

    let base_x = rect.left() + 20.0 + (depth as f32) * 14.0;
    paint_file_icon(&painter, Pos2::new(base_x, rect.center().y), file_name);

    let badge_x = rect.right() - 12.0;
    painter.text(
        Pos2::new(badge_x, rect.center().y),
        Align2::CENTER_CENTER,
        &change.code,
        egui::FontId::monospace(11.0),
        status_col,
    );

    let mut action_hit = false;
    let show_actions = hovered || selected;
    let right_text_limit = if show_actions {
        let mut cursor_x = badge_x - 16.0;
        let stage_r =
            Rect::from_center_size(Pos2::new(cursor_x, rect.center().y), Vec2::splat(18.0));
        let sr = ui
            .interact(
                stage_r,
                ui.make_persistent_id((
                    "scm_stg",
                    change.staged,
                    change.is_conflict,
                    &change.rel_path,
                )),
                Sense::click(),
            )
            .on_hover_text(if change.staged {
                "Unstage Changes"
            } else {
                "Stage Changes"
            });
        if sr.hovered() {
            painter.rect_filled(stage_r, Rounding::same(3.0), palette.list_active);
        }
        paint_ui_icon(
            &painter,
            stage_r.center(),
            if change.staged {
                UiIcon::Minus
            } else {
                UiIcon::Plus
            },
            icon_fg,
            0.84,
        );
        if sr.clicked() {
            if change.staged {
                actions.push(ScmAction::UnstageFile(change.rel_path.clone()));
            } else {
                actions.push(ScmAction::StageFile(change.rel_path.clone()));
            }
            action_hit = true;
        }
        cursor_x -= 20.0;

        if !change.staged && !change.is_conflict {
            let disc_r =
                Rect::from_center_size(Pos2::new(cursor_x, rect.center().y), Vec2::splat(18.0));
            let dr = ui
                .interact(
                    disc_r,
                    ui.make_persistent_id(("scm_disc", &change.rel_path)),
                    Sense::click(),
                )
                .on_hover_text("Discard Changes");
            if dr.hovered() {
                painter.rect_filled(disc_r, Rounding::same(3.0), palette.list_active);
            }
            paint_ui_icon(&painter, disc_r.center(), UiIcon::Discard, icon_fg, 0.84);
            if dr.clicked() {
                *request_discard = Some((change.rel_path.clone(), change.code == "U"));
                action_hit = true;
            }
            cursor_x -= 20.0;
        }

        if !is_deleted {
            let open_r =
                Rect::from_center_size(Pos2::new(cursor_x, rect.center().y), Vec2::splat(18.0));
            let or = ui
                .interact(
                    open_r,
                    ui.make_persistent_id(("scm_open", change.staged, &change.rel_path)),
                    Sense::click(),
                )
                .on_hover_text("Open File");
            if or.hovered() {
                painter.rect_filled(open_r, Rounding::same(3.0), palette.list_active);
            }
            paint_ui_icon(&painter, open_r.center(), UiIcon::GoToFile, icon_fg, 0.84);
            if or.clicked() {
                actions.push(ScmAction::OpenFile(change.abs_path.clone()));
                action_hit = true;
            }
            cursor_x -= 20.0;
        }
        cursor_x + 4.0
    } else {
        badge_x - 12.0
    };

    let name_x = base_x + 12.0;
    let avail_px = (right_text_limit - name_x).max(24.0);
    let max_name_chars = ((avail_px / 6.6) as usize).max(4);
    let shown_name = truncate_chars(file_name, max_name_chars);
    let name_col = if selected && palette.dark {
        Color32::WHITE
    } else {
        status_col
    };
    let name_galley =
        painter.layout_no_wrap(shown_name, egui::FontId::proportional(12.0), name_col);
    let name_w = name_galley.size().x;
    let name_pos = Pos2::new(name_x, rect.center().y - name_galley.size().y * 0.5);
    painter.galley(name_pos, name_galley, name_col);
    if is_deleted {
        painter.line_segment(
            [
                Pos2::new(name_x, rect.center().y),
                Pos2::new((name_x + name_w).min(right_text_limit), rect.center().y),
            ],
            Stroke::new(1.0_f32, status_col),
        );
    }

    if !tree_view && !dir_part.is_empty() {
        let dir_x = name_x + name_w + 6.0;
        let rem_px = right_text_limit - dir_x;
        if rem_px > 26.0 {
            let max_dir_chars = ((rem_px / 5.8) as usize).max(3);
            let shown_dir = truncate_chars(dir_part, max_dir_chars);
            painter.text(
                Pos2::new(dir_x, rect.center().y),
                Align2::LEFT_CENTER,
                shown_dir,
                egui::FontId::proportional(10.8),
                palette.muted,
            );
        }
    }

    let row_tip = if let Some(from) = &change.rename_from {
        format!("{} -> {} ({})", from, change.rel_path, change.code)
    } else {
        format!("{} ({})", change.rel_path, change.code)
    };
    let resp = resp.on_hover_text(row_tip);

    resp.context_menu(|ui| {
        if ui.button("Open Changes (Diff)").clicked() {
            actions.push(ScmAction::OpenDiff {
                rel_path: change.rel_path.clone(),
                staged: change.staged,
            });
            ui.close_menu();
        }
        if !is_deleted && ui.button("Open File").clicked() {
            actions.push(ScmAction::OpenFile(change.abs_path.clone()));
            ui.close_menu();
        }
        if ui.button("Open File (HEAD)").clicked() {
            parity_actions.push(ScmParityAction::OpenFileHead(change.rel_path.clone()));
            ui.close_menu();
        }
        ui.separator();
        if change.staged {
            if ui.button("Unstage Changes").clicked() {
                actions.push(ScmAction::UnstageFile(change.rel_path.clone()));
                ui.close_menu();
            }
        } else {
            if ui.button("Stage Changes").clicked() {
                actions.push(ScmAction::StageFile(change.rel_path.clone()));
                ui.close_menu();
            }
            if !change.is_conflict && ui.button("Discard Changes").clicked() {
                *request_discard = Some((change.rel_path.clone(), change.code == "U"));
                ui.close_menu();
            }
        }
        ui.separator();
        if ui.button("Add to .gitignore").clicked() {
            let rel_norm = change.rel_path.replace('/', std::path::MAIN_SEPARATOR_STR);
            if let Some(root_str) = change.abs_path.to_string_lossy().strip_suffix(&rel_norm) {
                let root = Path::new(root_str);
                if append_to_gitignore(root, &change.rel_path).is_ok() {
                    actions.push(ScmAction::Refresh);
                }
            }
            parity_actions.push(ScmParityAction::AddToGitignore(change.rel_path.clone()));
            ui.close_menu();
        }
        if ui.button("Copy Path").clicked() {
            actions.push(ScmAction::CopyText(change.abs_path.display().to_string()));
            ui.close_menu();
        }
        if ui.button("Copy Relative Path").clicked() {
            actions.push(ScmAction::CopyText(change.rel_path.clone()));
            ui.close_menu();
        }
    });

    if resp.double_clicked() && !action_hit && !is_deleted {
        actions.push(ScmAction::OpenFile(change.abs_path.clone()));
        return true;
    }
    if resp.clicked() && !action_hit {
        actions.push(ScmAction::OpenDiff {
            rel_path: change.rel_path.clone(),
            staged: change.staged,
        });
        return true;
    }
    false
}

pub fn draw_indeterminate_progress_bar(
    painter: egui::Painter,
    rect: Rect,
    time: f64,
    palette: &ThemePalette,
) {
    let w = rect.width().max(1.0);
    let t = ((time * 0.25) % 1.0) as f32;
    let scale = if t <= 0.5 {
        1.0 + 2.0 * (t * 2.0)
    } else {
        3.0 - 2.0 * ((t - 0.5) * 2.0)
    };
    let bar_w = (w * 0.06 * scale).clamp(18.0, w * 0.45);
    let x = rect.left() - bar_w * 0.2 + (w + bar_w * 0.4) * t;
    let seg = Rect::from_min_max(
        Pos2::new(x.max(rect.left()), rect.top()),
        Pos2::new((x + bar_w).min(rect.right()), rect.bottom()),
    );
    if seg.width() > 0.5 {
        painter.rect_filled(seg, 0.0, palette.accent);
    }
}

pub fn paint_loading_spinner(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    time: f64,
    color: Color32,
) {
    let start_angle = (time * 5.8) as f32;
    let sweep = std::f32::consts::PI * 1.35;
    let steps = 14;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let a = start_angle + sweep * (i as f32 / steps as f32);
        pts.push(Pos2::new(
            center.x + radius * a.cos(),
            center.y + radius * a.sin(),
        ));
    }
    painter.add(egui::Shape::line(pts, Stroke::new(1.6_f32, color)));
}

pub fn git_code_color(code: &str, palette: &ThemePalette) -> Color32 {
    if palette.dark {
        match code {
            "M" | "T" => Color32::from_rgb(226, 192, 141),
            "A" => Color32::from_rgb(129, 184, 139),
            "U" | "R" | "C" => Color32::from_rgb(115, 201, 145),
            "D" => Color32::from_rgb(199, 78, 57),
            "!" => Color32::from_rgb(228, 103, 107),
            "I" => Color32::from_rgb(140, 140, 140),
            _ => palette.text,
        }
    } else {
        match code {
            "M" | "T" => Color32::from_rgb(137, 85, 3),
            "A" => Color32::from_rgb(88, 124, 12),
            "U" | "R" | "C" => Color32::from_rgb(0, 113, 0),
            "D" | "!" => Color32::from_rgb(173, 7, 7),
            "I" => Color32::from_rgb(142, 142, 144),
            _ => palette.text,
        }
    }
}

fn is_unmerged_pair(x: char, y: char) -> bool {
    matches!(
        (x, y),
        ('D', 'D') | ('A', 'U') | ('U', 'D') | ('U', 'A') | ('D', 'U') | ('A', 'A') | ('U', 'U')
    )
}

pub fn parse_porcelain_z_bytes(root: &Path, raw: &[u8], limit: usize) -> ParsedPorcelain {
    let mut merge_changes = Vec::new();
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    let mut status_map = HashMap::new();
    let mut total_changes = 0usize;
    let mut did_hit_limit = false;

    let mut iter = raw.split(|&b| b == 0);
    while let Some(rec) = iter.next() {
        if rec.len() < 4 || rec[2] != b' ' {
            continue;
        }
        let x = rec[0] as char;
        let y = rec[1] as char;
        let clean_rel = String::from_utf8_lossy(&rec[3..]).replace('\\', "/");
        let rename_from = if x == 'R' || x == 'C' || y == 'R' || y == 'C' {
            iter.next()
                .map(|b| String::from_utf8_lossy(b).replace('\\', "/"))
        } else {
            None
        };
        if clean_rel.is_empty() || clean_rel.ends_with('/') || (x == '!' && y == '!') {
            continue;
        }

        if is_unmerged_pair(x, y) {
            total_changes += 1;
            if merge_changes.len() + staged.len() + unstaged.len() >= limit {
                did_hit_limit = true;
                continue;
            }
            let abs = root.join(&clean_rel);
            status_map.insert(abs.clone(), "!".to_string());
            merge_changes.push(GitFileChange {
                code: "!".to_string(),
                rel_path: clean_rel,
                abs_path: abs,
                staged: false,
                rename_from,
                is_conflict: true,
            });
            continue;
        }

        if x == '?' && y == '?' {
            total_changes += 1;
            if merge_changes.len() + staged.len() + unstaged.len() >= limit {
                did_hit_limit = true;
                continue;
            }
            let abs = root.join(&clean_rel);
            status_map.insert(abs.clone(), "U".to_string());
            unstaged.push(GitFileChange {
                code: "U".to_string(),
                rel_path: clean_rel,
                abs_path: abs,
                staged: false,
                rename_from: None,
                is_conflict: false,
            });
            continue;
        }

        if x != ' ' && x != '?' {
            total_changes += 1;
            if merge_changes.len() + staged.len() + unstaged.len() < limit {
                let code = x.to_string();
                let abs = root.join(&clean_rel);
                status_map
                    .entry(abs.clone())
                    .or_insert_with(|| code.clone());
                staged.push(GitFileChange {
                    code,
                    rel_path: clean_rel.clone(),
                    abs_path: abs,
                    staged: true,
                    rename_from: rename_from.clone(),
                    is_conflict: false,
                });
            } else {
                did_hit_limit = true;
            }
        }
        if y != ' ' && y != '?' {
            total_changes += 1;
            if merge_changes.len() + staged.len() + unstaged.len() < limit {
                let code = y.to_string();
                let abs = root.join(&clean_rel);
                status_map.insert(abs.clone(), code.clone());
                unstaged.push(GitFileChange {
                    code,
                    rel_path: clean_rel,
                    abs_path: abs,
                    staged: false,
                    rename_from,
                    is_conflict: false,
                });
            } else {
                did_hit_limit = true;
            }
        }
    }

    ParsedPorcelain {
        merge_changes,
        staged,
        unstaged,
        total_changes,
        did_hit_limit,
        status_map,
    }
}

#[allow(dead_code)]
pub fn parse_porcelain_changes(
    root: &Path,
    porcelain: &str,
) -> (
    Vec<GitFileChange>,
    Vec<GitFileChange>,
    HashMap<PathBuf, String>,
) {
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    let mut status_map = HashMap::new();

    for line in porcelain.lines() {
        if line.len() < 4 || line.as_bytes()[2] != b' ' {
            continue;
        }
        let bytes = line.as_bytes();
        let x = bytes[0] as char;
        let y = bytes[1] as char;
        if x == '!' && y == '!' {
            continue;
        }
        let raw_path = line[3..].trim();
        let (rename_from, clean_rel) = match raw_path.rsplit_once(" -> ") {
            Some((src, dst)) => (
                Some(src.trim_matches('"').replace('\\', "/")),
                dst.trim_matches('"').replace('\\', "/"),
            ),
            None => (None, raw_path.trim_matches('"').replace('\\', "/")),
        };
        if clean_rel.is_empty() || clean_rel.ends_with('/') {
            continue;
        }
        let abs = root.join(&clean_rel);

        if is_unmerged_pair(x, y) {
            status_map.insert(abs.clone(), "!".to_string());
            unstaged.push(GitFileChange {
                code: "!".to_string(),
                rel_path: clean_rel,
                abs_path: abs,
                staged: false,
                rename_from,
                is_conflict: true,
            });
            continue;
        }

        if x == '?' && y == '?' {
            status_map.insert(abs.clone(), "U".to_string());
            unstaged.push(GitFileChange {
                code: "U".to_string(),
                rel_path: clean_rel,
                abs_path: abs,
                staged: false,
                rename_from: None,
                is_conflict: false,
            });
            continue;
        }

        if x != ' ' && x != '?' {
            let code = x.to_string();
            status_map
                .entry(abs.clone())
                .or_insert_with(|| code.clone());
            staged.push(GitFileChange {
                code,
                rel_path: clean_rel.clone(),
                abs_path: abs.clone(),
                staged: true,
                rename_from: rename_from.clone(),
                is_conflict: false,
            });
        }
        if y != ' ' && y != '?' {
            let code = y.to_string();
            status_map.insert(abs.clone(), code.clone());
            unstaged.push(GitFileChange {
                code,
                rel_path: clean_rel,
                abs_path: abs,
                staged: false,
                rename_from,
                is_conflict: false,
            });
        }
    }

    (staged, unstaged, status_map)
}

pub fn parse_git_commits(raw_log: &str) -> Vec<GitCommitItem> {
    let mut out = Vec::new();
    for line in raw_log.lines() {
        let parts: Vec<&str> = line.split('\u{1f}').collect();
        if parts.len() >= 6 {
            let parents: Vec<String> = parts[1].split_whitespace().map(|s| s.to_string()).collect();
            out.push(GitCommitItem {
                hash: parts[0].trim().to_string(),
                parents,
                subject: parts[2].trim().to_string(),
                author: parts[3].trim().to_string(),
                when: parts[4].trim().to_string(),
                refs: parts[5].trim().to_string(),
            });
        } else if parts.len() >= 4 {
            out.push(GitCommitItem {
                hash: parts[0].trim().to_string(),
                parents: Vec::new(),
                subject: parts[1].trim().to_string(),
                author: parts[2].trim().to_string(),
                when: parts[3].trim().to_string(),
                refs: parts
                    .get(4)
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default(),
            });
        }
    }
    out
}

pub fn parse_git_stashes(raw: &str) -> Vec<GitStashItem> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let parts: Vec<&str> = line.split('\u{1f}').collect();
        if parts.len() >= 2 {
            out.push(GitStashItem {
                index: parts[0].trim().to_string(),
                message: parts[1].trim().to_string(),
                when: parts
                    .get(2)
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default(),
            });
        }
    }
    out
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars || max_chars < 4 {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

pub fn clamp_scm_accordion_heights(
    avail_h: f32,
    show_graph: bool,
    graph_desired: f32,
    show_stashes: bool,
    stashes_desired: f32,
    show_branches: bool,
    branches_desired: f32,
) -> (f32, f32, f32, f32) {
    let min_list_h = 60.0_f32;
    let headers_h = (if show_graph { 24.0 } else { 0.0 })
        + (if show_stashes { 24.0 } else { 0.0 })
        + (if show_branches { 24.0 } else { 0.0 });
    let max_bodies_h = (avail_h - min_list_h - headers_h).max(0.0);
    let total_desired = graph_desired + stashes_desired + branches_desired;
    let (graph_h, stashes_h, branches_h) = if total_desired > max_bodies_h && total_desired > 0.0 {
        let scale = max_bodies_h / total_desired;
        (
            graph_desired * scale,
            stashes_desired * scale,
            branches_desired * scale,
        )
    } else {
        (graph_desired, stashes_desired, branches_desired)
    };
    let list_h = (avail_h - headers_h - graph_h - stashes_h - branches_h).max(min_list_h);
    (list_h, graph_h, stashes_h, branches_h)
}

pub fn should_show_limit_banner(did_hit_limit: bool, dismiss_limit_banner: bool) -> bool {
    did_hit_limit && !dismiss_limit_banner
}

pub fn append_to_gitignore(root: &Path, rel_path: &str) -> std::io::Result<bool> {
    let gitignore_path = root.join(".gitignore");
    let existing = std::fs::read_to_string(&gitignore_path).unwrap_or_default();
    let norm = rel_path.trim();
    if existing.lines().any(|line| line.trim() == norm) {
        return Ok(false);
    }
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push_str(norm);
    updated.push('\n');
    std::fs::write(gitignore_path, updated)?;
    Ok(true)
}

pub fn parse_diff_hunk_offsets(diff_body: &str) -> Vec<usize> {
    diff_body
        .lines()
        .enumerate()
        .filter_map(|(idx, line)| {
            if line.starts_with("@@ ") {
                Some(idx)
            } else {
                None
            }
        })
        .collect()
}

pub fn next_hunk_index(current: usize, total: usize, forward: bool) -> usize {
    if total == 0 {
        return 0;
    }
    if forward {
        (current + 1) % total
    } else if current == 0 {
        total - 1
    } else {
        current - 1
    }
}

pub fn extract_diff_hunk_patch(diff_body: &str, hunk_idx: usize) -> Option<String> {
    let lines: Vec<&str> = diff_body.lines().collect();
    let hunks = parse_diff_hunk_offsets(diff_body);
    let start = *hunks.get(hunk_idx)?;
    let end = hunks.get(hunk_idx + 1).copied().unwrap_or(lines.len());
    let first_hunk = hunks[0];
    let mut out = String::new();
    for line in &lines[..first_hunk] {
        out.push_str(line);
        out.push('\n');
    }
    for line in &lines[start..end] {
        out.push_str(line);
        out.push('\n');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_staged_and_unstaged_git_porcelain_separately() {
        let root = PathBuf::from(".");
        let sample = "MM src/main.rs\n D .dardcor-router/Dockerfile\nA  crates/new.rs\n?? notes.txt\nR  old.rs -> new.rs\n";
        let (staged, unstaged, map) = parse_porcelain_changes(&root, sample);
        assert_eq!(staged.len(), 3);
        assert_eq!(unstaged.len(), 3);
        assert_eq!(staged[0].code, "M");
        assert_eq!(staged[0].rel_path, "src/main.rs");
        assert_eq!(staged[2].code, "R");
        assert_eq!(staged[2].rel_path, "new.rs");
        assert_eq!(staged[2].rename_from.as_deref(), Some("old.rs"));
        assert_eq!(unstaged[1].code, "D");
        assert_eq!(unstaged[2].code, "U");
        assert!(!map.is_empty());
    }

    #[test]
    fn parses_nul_porcelain_with_conflicts_renames_utf8_and_limit() {
        let root = PathBuf::from(".");
        let raw = b"UU conflict.rs\0R  new name/file.rs\0old name/file.rs\0?? untracked \xC3\xA9.txt\0 D deleted.rs\0!! ignored.log\0";
        let parsed = parse_porcelain_z_bytes(&root, raw, 100);
        assert_eq!(parsed.merge_changes.len(), 1);
        assert_eq!(parsed.merge_changes[0].code, "!");
        assert!(parsed.merge_changes[0].is_conflict);
        assert_eq!(parsed.staged.len(), 1);
        assert_eq!(parsed.staged[0].rel_path, "new name/file.rs");
        assert_eq!(
            parsed.staged[0].rename_from.as_deref(),
            Some("old name/file.rs")
        );
        assert_eq!(parsed.unstaged.len(), 2);
        assert_eq!(parsed.total_changes, 4);
        assert!(!parsed.did_hit_limit);

        let capped = parse_porcelain_z_bytes(&root, raw, 2);
        assert!(capped.did_hit_limit);
        assert_eq!(capped.total_changes, 4);
        assert_eq!(
            capped.merge_changes.len() + capped.staged.len() + capped.unstaged.len(),
            2
        );
    }

    #[test]
    fn parses_git_commit_graph_lines() {
        let raw = "af7bbc3\u{1f}111aaa 222bbb\u{1f}feat(release): v1.0.0\u{1f}Dardcor\u{1f}2 days ago\u{1f}HEAD -> v1.0.1, main\n";
        let commits = parse_git_commits(raw);
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].hash, "af7bbc3");
        assert_eq!(commits[0].parents.len(), 2);
        assert_eq!(commits[0].subject, "feat(release): v1.0.0");
        assert!(commits[0].refs.contains("v1.0.1"));
    }

    #[test]
    fn test_clamp_scm_accordion_heights_prevents_overflow() {
        let (list_h, g_h, s_h, b_h) =
            clamp_scm_accordion_heights(220.0, true, 148.0, true, 92.0, true, 92.0);
        let headers = 72.0;
        assert!(list_h >= 60.0);
        assert!(list_h + headers + g_h + s_h + b_h <= 220.5);
    }

    #[test]
    fn test_append_to_gitignore_adds_once() {
        let base = std::env::temp_dir().join(format!("dardcor_scm_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        assert!(append_to_gitignore(&base, "target/").unwrap());
        assert!(!append_to_gitignore(&base, "target/").unwrap());
        let content = std::fs::read_to_string(base.join(".gitignore")).unwrap();
        assert_eq!(content.lines().filter(|l| *l == "target/").count(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_limit_banner_dismiss_and_visibility() {
        let mut state = ScmState::new();
        assert!(!state.dismiss_limit_banner);
        assert!(should_show_limit_banner(true, state.dismiss_limit_banner));
        assert!(!should_show_limit_banner(false, state.dismiss_limit_banner));
        state.dismiss_limit_banner = true;
        assert!(!should_show_limit_banner(true, state.dismiss_limit_banner));
    }

    #[test]
    fn parses_diff_hunks_and_extracts_patch_for_stage_or_revert() {
        let diff = "\
diff --git a/src/lib.rs b/src/lib.rs
index 1111111..2222222 100644
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -1,3 +1,4 @@
 fn alpha() {
+    let x = 1;
 }
@@ -10,3 +11,3 @@
 fn beta() {
-    let y = 2;
+    let y = 3;
 }
";
        let hunks = parse_diff_hunk_offsets(diff);
        assert_eq!(hunks, vec![4, 8]);
        assert_eq!(next_hunk_index(0, 2, true), 1);
        assert_eq!(next_hunk_index(1, 2, true), 0);
        assert_eq!(next_hunk_index(0, 2, false), 1);

        let patch_1 = extract_diff_hunk_patch(diff, 1).expect("hunk 1 patch");
        assert!(patch_1.contains("--- a/src/lib.rs"));
        assert!(patch_1.contains("+++ b/src/lib.rs"));
        assert!(patch_1.contains("@@ -10,3 +11,3 @@"));
        assert!(!patch_1.contains("let x = 1;"));
        assert!(extract_diff_hunk_patch(diff, 2).is_none());
    }
}
