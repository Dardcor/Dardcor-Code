/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::{
    icons::{icon_button, paint_ui_icon, UiIcon},
    theme::{parse_hex_color, ThemePalette},
};
use eframe::egui::{
    self, Align2, Color32, Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, TextEdit,
    Vec2,
};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExtensionFilter {
    All,
    BuiltIn,
    Themes,
    Wasm,
    Installed,
    Enabled,
    Disabled,
    Recommended,
}

pub enum ExtensionsPanelAction {
    LoadWasm,
    RunBuiltinCommand(&'static str),
    RunWasmCommand { ext_idx: usize, cmd_id: String },
    SelectTheme(&'static dardcor_extensions::Theme),
}

pub enum ExtensionsExtraAction {
    UnloadWasm(usize),
}

pub struct ExtensionsPanelState {
    pub query: String,
    pub filter: ExtensionFilter,
    pub builtin_open: bool,
    pub themes_open: bool,
    pub wasm_open: bool,
    pub disabled_extensions: HashSet<String>,
    pub expanded_extension: Option<String>,
    extra_actions: Vec<ExtensionsExtraAction>,
}

impl ExtensionsPanelState {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            filter: ExtensionFilter::All,
            builtin_open: true,
            themes_open: true,
            wasm_open: true,
            disabled_extensions: HashSet::new(),
            expanded_extension: None,
            extra_actions: Vec::new(),
        }
    }

    pub fn take_extra_actions(&mut self) -> Vec<ExtensionsExtraAction> {
        std::mem::take(&mut self.extra_actions)
    }

    pub fn is_extension_enabled(&self, id: &str) -> bool {
        !self.disabled_extensions.contains(id)
    }

    pub fn toggle_extension_enabled(&mut self, id: &str) {
        if !self.disabled_extensions.remove(id) {
            self.disabled_extensions.insert(id.to_string());
        }
    }

    pub fn toggle_expanded(&mut self, id: &str) {
        if self.expanded_extension.as_deref() == Some(id) {
            self.expanded_extension = None;
        } else {
            self.expanded_extension = Some(id.to_string());
        }
    }

    pub fn render(
        &mut self,
        ui: &mut egui::Ui,
        wasm_exts: &[dardcor_extensions::wasm::WasmExtension],
        has_active_doc: bool,
        palette: &ThemePalette,
    ) -> Vec<ExtensionsPanelAction> {
        let mut actions = Vec::new();

        let (hdr_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(hdr_rect), |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(14.0);
                ui.label(
                    RichText::new("EXTENSIONS")
                        .size(11.0)
                        .color(if palette.dark { Color32::WHITE } else { palette.text })
                        .strong(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(6.0);
                    let flt_id = ui.make_persistent_id("ext_filter_popup");
                    let flt_resp = icon_button(
                        ui,
                        UiIcon::Filter,
                        if self.filter != ExtensionFilter::All {
                            palette.accent_bright
                        } else {
                            palette.muted
                        },
                        palette.list_hover,
                        "Filter Extensions",
                    );
                    if flt_resp.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(flt_id));
                    }
                    egui::popup_above_or_below_widget(
                        ui,
                        flt_id,
                        &flt_resp,
                        egui::AboveOrBelow::Below,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            ui.selectable_value(&mut self.filter, ExtensionFilter::All, "All");
                            ui.selectable_value(
                                &mut self.filter,
                                ExtensionFilter::BuiltIn,
                                "Built-in Rust",
                            );
                            ui.selectable_value(
                                &mut self.filter,
                                ExtensionFilter::Themes,
                                format!("Color Themes ({})", dardcor_extensions::THEMES.len()),
                            );
                            ui.selectable_value(
                                &mut self.filter,
                                ExtensionFilter::Wasm,
                                "WASM Plugins",
                            );
                            ui.separator();
                            ui.selectable_value(
                                &mut self.filter,
                                ExtensionFilter::Installed,
                                "@installed",
                            );
                            ui.selectable_value(
                                &mut self.filter,
                                ExtensionFilter::Enabled,
                                "@enabled",
                            );
                            ui.selectable_value(
                                &mut self.filter,
                                ExtensionFilter::Disabled,
                                "@disabled",
                            );
                            ui.selectable_value(
                                &mut self.filter,
                                ExtensionFilter::Recommended,
                                "@recommended",
                            );
                        },
                    );
                    if icon_button(
                        ui,
                        UiIcon::Plus,
                        palette.muted,
                        palette.list_hover,
                        "Install Rust WASM Extension (.wasm)",
                    )
                    .clicked()
                    {
                        actions.push(ExtensionsPanelAction::LoadWasm);
                    }
                });
            });
        });

        let input_bg = if palette.dark {
            Color32::BLACK
        } else {
            palette.editor
        };
        egui::Frame::none()
            .inner_margin(egui::Margin::symmetric(12.0, 4.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(input_bg)
                    .stroke(Stroke::new(1.0_f32, palette.accent))
                    .rounding(Rounding::same(3.0))
                    .inner_margin(egui::Margin::symmetric(7.0, 4.0))
                    .show(ui, |ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.query)
                                .hint_text("Search Extensions & Themes (or @installed)...")
                                .frame(false)
                                .desired_width(f32::INFINITY),
                        );
                    });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (chip, target) in [
                        ("@installed", ExtensionFilter::Installed),
                        ("@enabled", ExtensionFilter::Enabled),
                        ("@disabled", ExtensionFilter::Disabled),
                        ("@recommended", ExtensionFilter::Recommended),
                    ] {
                        let active = self.filter == target;
                        let btn = egui::Button::new(
                            RichText::new(chip)
                                .size(10.0)
                                .color(if active { Color32::WHITE } else { palette.muted }),
                        )
                        .fill(if active {
                            palette.accent
                        } else {
                            palette.elevated
                        })
                        .rounding(Rounding::same(10.0));
                        if ui.add(btn).clicked() {
                            self.filter = if active {
                                ExtensionFilter::All
                            } else {
                                target
                            };
                        }
                    }
                });
            });

        let (eff_filter, q) = parse_filter_query(&self.query, self.filter);
        let force_open = !q.is_empty();
        let builtin_open_now = force_open || self.builtin_open;
        let wasm_open_now = force_open || self.wasm_open;
        let themes_open_now = force_open || self.themes_open;
        let builtin_match_count = dardcor_extensions::BUILTINS
            .iter()
            .filter(|ext| {
                let enabled = self.is_extension_enabled(ext.name());
                match eff_filter {
                    ExtensionFilter::Enabled if !enabled => false,
                    ExtensionFilter::Disabled if enabled => false,
                    _ => builtin_matches(ext.name(), ext.commands(), &q),
                }
            })
            .count();
        let wasm_match_count = wasm_exts
            .iter()
            .filter(|ext| {
                let wasm_id = format!("wasm:{}", ext.manifest.name);
                let enabled = self.is_extension_enabled(&wasm_id);
                match eff_filter {
                    ExtensionFilter::Enabled if !enabled => false,
                    ExtensionFilter::Disabled if enabled => false,
                    _ => wasm_matches(&ext.manifest.name, &ext.manifest.commands, &q),
                }
            })
            .count();
        let theme_match_count = dardcor_extensions::THEMES
            .iter()
            .filter(|theme| q.is_empty() || text_matches(&[theme.name.to_ascii_lowercase(), theme.label.to_ascii_lowercase()], &q))
            .count();

        ScrollArea::vertical()
            .id_salt("ext_panel_v2_scroll")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(ui, |ui| {
                if matches!(
                    eff_filter,
                    ExtensionFilter::All
                        | ExtensionFilter::BuiltIn
                        | ExtensionFilter::Installed
                        | ExtensionFilter::Enabled
                        | ExtensionFilter::Disabled
                        | ExtensionFilter::Recommended
                ) {
                    if ext_section_bar(
                        ui,
                        &format!("BUILT-IN EXTENSIONS ({builtin_match_count})"),
                        builtin_open_now,
                        palette,
                    ) {
                        self.builtin_open = !self.builtin_open;
                    }
                    if builtin_open_now {
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                            .show(ui, |ui| {
                                for ext in dardcor_extensions::BUILTINS {
                                    let ext_id = ext.name();
                                    let enabled = self.is_extension_enabled(ext_id);
                                    if matches!(eff_filter, ExtensionFilter::Enabled) && !enabled {
                                        continue;
                                    }
                                    if matches!(eff_filter, ExtensionFilter::Disabled) && enabled {
                                        continue;
                                    }
                                    if !builtin_matches(ext_id, ext.commands(), &q) {
                                        continue;
                                    }
                                    let is_expanded =
                                        self.expanded_extension.as_deref() == Some(ext_id);
                                    egui::Frame::none()
                                        .fill(palette.elevated)
                                        .stroke(Stroke::new(1.0_f32, palette.border))
                                        .rounding(Rounding::same(5.0))
                                        .inner_margin(egui::Margin::same(8.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                let (ir, _) = ui.allocate_exact_size(
                                                    Vec2::splat(26.0),
                                                    Sense::hover(),
                                                );
                                                ui.painter().rect_filled(
                                                    ir,
                                                    Rounding::same(5.0),
                                                    palette.list_active,
                                                );
                                                paint_ui_icon(
                                                    &ui.painter_at(ir),
                                                    ir.center(),
                                                    UiIcon::Puzzle,
                                                    if enabled {
                                                        palette.accent_bright
                                                    } else {
                                                        palette.muted
                                                    },
                                                    0.98,
                                                );
                                                ui.vertical(|ui| {
                                                    ui.horizontal(|ui| {
                                                        if ui
                                                            .selectable_label(
                                                                false,
                                                                RichText::new(ext_id)
                                                                    .size(12.0)
                                                                    .color(if !enabled {
                                                                        palette.muted
                                                                    } else if palette.dark {
                                                                        Color32::WHITE
                                                                    } else {
                                                                        palette.text
                                                                    })
                                                                    .strong(),
                                                            )
                                                            .clicked()
                                                        {
                                                            self.toggle_expanded(ext_id);
                                                        }
                                                        let (vr, _) = ui.allocate_exact_size(
                                                            Vec2::splat(13.0),
                                                            Sense::hover(),
                                                        );
                                                        paint_ui_icon(
                                                            &ui.painter_at(vr),
                                                            vr.center(),
                                                            UiIcon::Verified,
                                                            palette.accent_bright,
                                                            0.8,
                                                        );
                                                    });
                                                    ui.label(
                                                        RichText::new(if enabled {
                                                            "Dardcor Corporation · v1.0.1"
                                                        } else {
                                                            "Dardcor Corporation · v1.0.1 · Disabled"
                                                        })
                                                        .size(10.2)
                                                        .color(palette.muted),
                                                    );
                                                });
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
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
                                                            self.toggle_extension_enabled(ext_id);
                                                        }
                                                    },
                                                );
                                            });
                                            if is_expanded {
                                                ui.add_space(4.0);
                                                ui.separator();
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Built-in Dardcor extension '{}' providing {} command(s) for active documents.",
                                                        ext_id,
                                                        ext.commands().len()
                                                    ))
                                                    .size(10.5)
                                                    .color(palette.muted),
                                                );
                                                ui.label(
                                                    RichText::new("Version: 1.0.1 · Languages: rust, toml, json, markdown")
                                                        .size(10.0)
                                                        .color(palette.muted),
                                                );
                                                ui.add_space(5.0);
                                                ui.horizontal_wrapped(|ui| {
                                                    for cmd in ext.commands() {
                                                        if ui
                                                            .add_enabled(
                                                                has_active_doc && enabled,
                                                                egui::Button::new(
                                                                    RichText::new(cmd.title).size(10.8),
                                                                ),
                                                            )
                                                            .clicked()
                                                        {
                                                            actions.push(
                                                                ExtensionsPanelAction::RunBuiltinCommand(
                                                                    cmd.id,
                                                                ),
                                                            );
                                                        }
                                                    }
                                                });
                                            }
                                        });
                                    ui.add_space(4.0);
                                }
                            });
                    }
                }


                if matches!(
                    eff_filter,
                    ExtensionFilter::All
                        | ExtensionFilter::Wasm
                        | ExtensionFilter::Installed
                        | ExtensionFilter::Enabled
                        | ExtensionFilter::Disabled
                ) {
                    if ext_section_bar(
                        ui,
                        &format!("WASM EXTENSIONS ({wasm_match_count})"),
                        wasm_open_now,
                        palette,
                    ) {
                        self.wasm_open = !self.wasm_open;
                    }
                    if wasm_open_now {
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                            .show(ui, |ui| {
                                let load_btn = egui::Button::new(
                                    RichText::new("Load Rust WASM Extension (.wasm)")
                                        .size(11.5)
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.button)
                                .min_size(Vec2::new(ui.available_width(), 26.0));
                                if ui.add(load_btn).clicked() {
                                    actions.push(ExtensionsPanelAction::LoadWasm);
                                }
                                ui.add_space(4.0);
                                if wasm_exts.is_empty() {
                                    ui.label(
                                        RichText::new(
                                            "No external .wasm extensions loaded yet. Powered by wasmi sandbox.",
                                        )
                                        .size(11.0)
                                        .color(palette.muted),
                                    );
                                } else {
                                    for (idx, ext) in wasm_exts.iter().enumerate() {
                                        let wasm_id = format!("wasm:{}", ext.manifest.name);
                                        let enabled = self.is_extension_enabled(&wasm_id);
                                        if matches!(eff_filter, ExtensionFilter::Enabled) && !enabled
                                        {
                                            continue;
                                        }
                                        if matches!(eff_filter, ExtensionFilter::Disabled) && enabled
                                        {
                                            continue;
                                        }
                                        if !wasm_matches(
                                            &ext.manifest.name,
                                            &ext.manifest.commands,
                                            &q,
                                        ) {
                                            continue;
                                        }
                                        let is_expanded =
                                            self.expanded_extension.as_deref() == Some(&wasm_id);
                                        egui::Frame::none()
                                            .fill(palette.elevated)
                                            .stroke(Stroke::new(1.0_f32, palette.border))
                                            .rounding(Rounding::same(5.0))
                                            .inner_margin(egui::Margin::same(8.0))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    if ui
                                                        .selectable_label(
                                                            false,
                                                            RichText::new(&ext.manifest.name)
                                                                .size(12.0)
                                                                .color(if enabled {
                                                                    palette.text
                                                                } else {
                                                                    palette.muted
                                                                })
                                                                .strong(),
                                                        )
                                                        .clicked()
                                                    {
                                                        self.toggle_expanded(&wasm_id);
                                                    }
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if icon_button(
                                                                ui,
                                                                UiIcon::Trash,
                                                                palette.muted,
                                                                palette.list_hover,
                                                                "Unload Extension",
                                                            )
                                                            .clicked()
                                                            {
                                                                self.extra_actions.push(
                                                                    ExtensionsExtraAction::UnloadWasm(
                                                                        idx,
                                                                    ),
                                                                );
                                                            }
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
                                                                self.toggle_extension_enabled(
                                                                    &wasm_id,
                                                                );
                                                            }
                                                        },
                                                    );
                                                });
                                                if is_expanded {
                                                    ui.add_space(4.0);
                                                    ui.separator();
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "WASM sandbox extension ({} commands)",
                                                            ext.manifest.commands.len()
                                                        ))
                                                        .size(10.5)
                                                        .color(palette.muted),
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.horizontal_wrapped(|ui| {
                                                        for cmd in &ext.manifest.commands {
                                                            if ui
                                                                .add_enabled(
                                                                    has_active_doc && enabled,
                                                                    egui::Button::new(&cmd.title),
                                                                )
                                                                .clicked()
                                                            {
                                                                actions.push(
                                                                    ExtensionsPanelAction::RunWasmCommand {
                                                                        ext_idx: idx,
                                                                        cmd_id: cmd.id.clone(),
                                                                    },
                                                                );
                                                            }
                                                        }
                                                    });
                                                }
                                            });
                                        ui.add_space(4.0);
                                    }
                                }
                            });
                    }
                }

                if matches!(
                    eff_filter,
                    ExtensionFilter::All | ExtensionFilter::Themes | ExtensionFilter::Recommended
                ) {
                    if ext_section_bar(
                        ui,
                        &format!("THEME EXTENSIONS ({theme_match_count})"),
                        themes_open_now,
                        palette,
                    ) {
                        self.themes_open = !self.themes_open;
                    }
                    if themes_open_now {
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                            .show(ui, |ui| {
                                for theme in dardcor_extensions::THEMES {
                                    if !q.is_empty()
                                        && !text_matches(
                                            &[
                                                theme.name.to_ascii_lowercase(),
                                                theme.label.to_ascii_lowercase(),
                                            ],
                                            &q,
                                        )
                                    {
                                        continue;
                                    }
                                    let active = palette.name == theme.name;
                                    let w = ui.available_width();
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    let bg = if active {
                                        palette.list_active
                                    } else if resp.hovered() {
                                        palette.list_hover
                                    } else {
                                        palette.elevated
                                    };
                                    let stroke = if active {
                                        Stroke::new(1.0_f32, palette.accent)
                                    } else {
                                        Stroke::new(1.0_f32, palette.border)
                                    };
                                    let painter = ui.painter_at(rect);
                                    painter.rect_filled(rect, Rounding::same(4.0), bg);
                                    painter.rect_stroke(rect, Rounding::same(4.0), stroke);

                                    let ed_c = parse_hex_color(theme.editor, Color32::BLACK);
                                    let acc_c = parse_hex_color(theme.accent, palette.accent);
                                    let sw1 = Rect::from_min_size(
                                        Pos2::new(rect.left() + 7.0, rect.center().y - 6.0),
                                        Vec2::splat(12.0),
                                    );
                                    let sw2 = Rect::from_min_size(
                                        Pos2::new(rect.left() + 19.0, rect.center().y - 6.0),
                                        Vec2::splat(6.0),
                                    );
                                    painter.rect_filled(sw1, Rounding::same(2.0), ed_c);
                                    painter.rect_stroke(
                                        sw1,
                                        Rounding::same(2.0),
                                        Stroke::new(1.0_f32, palette.border),
                                    );
                                    painter.rect_filled(sw2, Rounding::same(2.0), acc_c);

                                    painter.text(
                                        Pos2::new(rect.left() + 32.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        theme.name,
                                        egui::FontId::proportional(11.5),
                                        if active && palette.dark {
                                            Color32::WHITE
                                        } else {
                                            palette.text
                                        },
                                    );
                                    if active {
                                        paint_ui_icon(
                                            &painter,
                                            Pos2::new(rect.right() - 12.0, rect.center().y),
                                            UiIcon::Check,
                                            palette.accent_bright,
                                            0.84,
                                        );
                                    }
                                    if resp.clicked() {
                                        actions.push(ExtensionsPanelAction::SelectTheme(theme));
                                    }
                                    ui.add_space(3.0);
                                }
                            });
                    }
                }
            });

        actions
    }
}

fn text_matches(haystacks: &[String], q: &str) -> bool {
    q.is_empty() || haystacks.iter().any(|h| h.contains(q))
}

fn builtin_matches(name: &str, commands: &[dardcor_extensions::Command], q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    if name.to_ascii_lowercase().contains(q) {
        return true;
    }
    commands.iter().any(|cmd| {
        cmd.id.to_ascii_lowercase().contains(q)
            || cmd.title.to_ascii_lowercase().contains(q)
    })
}

fn wasm_matches(
    name: &str,
    commands: &[dardcor_extensions::wasm::CommandInfo],
    q: &str,
) -> bool {
    if q.is_empty() {
        return true;
    }
    if name.to_ascii_lowercase().contains(q) {
        return true;
    }
    commands.iter().any(|cmd| {
        cmd.id.to_ascii_lowercase().contains(q)
            || cmd.title.to_ascii_lowercase().contains(q)
    })
}

pub fn parse_filter_query(raw: &str, current: ExtensionFilter) -> (ExtensionFilter, String) {
    let trimmed = raw.trim().to_ascii_lowercase();
    for (prefix, variant) in [
        ("@installed", ExtensionFilter::Installed),
        ("@enabled", ExtensionFilter::Enabled),
        ("@disabled", ExtensionFilter::Disabled),
        ("@recommended", ExtensionFilter::Recommended),
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return (variant, rest.trim().to_string());
        }
    }
    (current, trimmed)
}

fn ext_section_bar(ui: &mut egui::Ui, title: &str, open: bool, palette: &ThemePalette) -> bool {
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
    paint_ui_icon(
        &painter,
        Pos2::new(rect.left() + 12.0, rect.center().y),
        if open {
            UiIcon::ChevronDown
        } else {
            UiIcon::ChevronRight
        },
        palette.text,
        0.78,
    );
    painter.text(
        Pos2::new(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(10.8),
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
    fn test_extension_enable_disable_toggle_persists_in_state() {
        let mut state = ExtensionsPanelState::new();
        assert!(state.is_extension_enabled("rust-formatter"));
        state.toggle_extension_enabled("rust-formatter");
        assert!(!state.is_extension_enabled("rust-formatter"));
        state.toggle_extension_enabled("rust-formatter");
        assert!(state.is_extension_enabled("rust-formatter"));
    }

    #[test]
    fn test_parse_filter_query_chips() {
        let (f, q) = parse_filter_query("@disabled rust", ExtensionFilter::All);
        assert!(f == ExtensionFilter::Disabled);
        assert_eq!(q, "rust");

        let (f2, q2) = parse_filter_query("@enabled", ExtensionFilter::All);
        assert!(f2 == ExtensionFilter::Enabled);
        assert_eq!(q2, "");

        let (f3, q3) = parse_filter_query("@installed", ExtensionFilter::All);
        assert!(f3 == ExtensionFilter::Installed);
        assert_eq!(q3, "");

        let (f4, q4) = parse_filter_query("@recommended", ExtensionFilter::All);
        assert!(f4 == ExtensionFilter::Recommended);
        assert_eq!(q4, "");
    }

    #[test]
    fn test_extension_search_matches_commands_and_language_suffixes() {
        let ext = dardcor_extensions::BUILTINS[0];
        assert!(builtin_matches(ext.name(), ext.commands(), "json"));
        assert!(builtin_matches(ext.name(), ext.commands(), "format"));
        assert!(!builtin_matches(ext.name(), ext.commands(), "python"));

        assert!(text_matches(
            &["dark modern".to_string(), "dark modern".to_string()],
            "dark"
        ));
    }

    #[test]
    fn test_expandable_detail_card_toggle() {
        let mut state = ExtensionsPanelState::new();
        assert!(state.expanded_extension.is_none());
        state.toggle_expanded("my-ext");
        assert_eq!(state.expanded_extension.as_deref(), Some("my-ext"));
        state.toggle_expanded("my-ext");
        assert!(state.expanded_extension.is_none());
    }
}
