/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
mod marketplace;
use crate::{
    icons::{icon_button, paint_ui_icon, UiIcon},
    theme::ThemePalette,
};
use eframe::egui::{
    self, Align2, Color32, Pos2, RichText, Rounding, ScrollArea, Sense, Stroke, TextEdit, Vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RowLayoutMode {
    Compact,
    Standard,
    Wide,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExtensionFilter {
    All,
    BuiltIn,
    Wasm,
    Installed,
    Enabled,
    Disabled,
    Recommended,
}

pub enum ExtensionsPanelAction {
    LoadWasm,
    InstallVsix,
    RunBuiltinCommand(&'static str),
    RunWasmCommand { ext_idx: usize, cmd_id: String },
}

pub enum ExtensionsExtraAction {
    UnloadWasm(usize),
}

pub struct ExtensionsPanelState {
    pub query: String,
    workspace: PathBuf,
    recommendations: Vec<String>,
    marketplace: marketplace::Marketplace,
    pub filter: ExtensionFilter,
    pub builtin_open: bool,
    pub wasm_open: bool,
    pub vsix_open: bool,
    pub installed_vsix: Vec<dardcor_extensions::InstalledExtension>,
    vsix_loaded: bool,
    vsix_root_override: Option<PathBuf>,
    vsix_textures: HashMap<String, Option<egui::TextureHandle>>,
    pub disabled_extensions: HashSet<String>,
    pub expanded_extension: Option<String>,
    extra_actions: Vec<ExtensionsExtraAction>,
}

impl ExtensionsPanelState {
    pub fn set_workspace(&mut self, root: &Path) {
        if root == self.workspace {
            return;
        }
        self.workspace = root.to_owned();
        self.refresh_recommendations();
    }

    fn refresh_recommendations(&mut self) {
        self.recommendations.clear();
        for folder in [".dardcor-code", ".vscode"] {
            let Ok(raw) =
                std::fs::read_to_string(self.workspace.join(folder).join("extensions.json"))
            else {
                continue;
            };
            let Ok(data) = crate::config::parse(&raw) else {
                continue;
            };
            for id in data["recommendations"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
            {
                let id = id.trim().to_ascii_lowercase();
                if id.contains('.')
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
                    && !self.recommendations.contains(&id)
                {
                    self.recommendations.push(id);
                }
            }
        }
    }

    fn preferences_path() -> Option<PathBuf> {
        if cfg!(test) {
            return None;
        }
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(|home| {
                PathBuf::from(home)
                    .join(".dardcor-code")
                    .join("extensions-state.json")
            })
    }

    pub fn new() -> Self {
        let disabled_extensions = Self::preferences_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| crate::config::parse(&s).ok())
            .and_then(|v| serde_json::from_value(v["disabled"].clone()).ok())
            .unwrap_or_default();
        Self {
            query: String::new(),
            workspace: PathBuf::new(),
            recommendations: Vec::new(),
            marketplace: Default::default(),
            filter: ExtensionFilter::All,
            builtin_open: true,
            wasm_open: true,
            vsix_open: true,
            installed_vsix: Vec::new(),
            vsix_loaded: false,
            vsix_root_override: None,
            vsix_textures: HashMap::new(),
            disabled_extensions,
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

    pub fn save_preferences(&self) -> std::io::Result<()> {
        if let Some(path) = Self::preferences_path() {
            let mut disabled: Vec<_> = self.disabled_extensions.iter().collect();
            disabled.sort();
            crate::config::update(&path, serde_json::json!({}), |value| {
                if !value.is_object() {
                    return Err(std::io::Error::other("Invalid extension preferences"));
                }
                value["disabled"] = serde_json::json!(disabled);
                Ok(())
            })?;
        }
        Ok(())
    }

    pub fn toggle_extension_enabled(&mut self, id: &str) {
        if !self.disabled_extensions.remove(id) {
            self.disabled_extensions.insert(id.to_string());
        }
    }

    #[cfg(test)]
    pub fn set_vsix_root_override(&mut self, dir: Option<PathBuf>) {
        self.vsix_root_override = dir;
        self.vsix_loaded = false;
    }

    fn effective_vsix_root(&self) -> Option<PathBuf> {
        self.vsix_root_override
            .clone()
            .or_else(|| std::env::var_os("DARDCOR_EXTENSIONS_DIR").map(PathBuf::from))
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(|home| PathBuf::from(home).join(".dardcor-code").join("extensions"))
            })
    }

    pub fn refresh_vsix(&mut self) {
        self.vsix_loaded = true;
        self.vsix_textures.clear();
        self.installed_vsix = self
            .effective_vsix_root()
            .map(|dir| dardcor_extensions::scan_extensions(&dir))
            .unwrap_or_default();
    }

    pub fn install_vsix_path(
        &mut self,
        vsix_path: &Path,
    ) -> Result<dardcor_extensions::InstalledExtension, String> {
        let dir = self
            .effective_vsix_root()
            .ok_or_else(|| "Unable to determine extensions directory".to_string())?;
        let installed = dardcor_extensions::install_from_vsix(vsix_path, &dir)?;
        self.refresh_vsix();
        Ok(installed)
    }

    pub fn uninstall_vsix_id(&mut self, id: &str) -> Result<(), String> {
        let dir = self
            .effective_vsix_root()
            .ok_or_else(|| "Unable to determine extensions directory".to_string())?;
        dardcor_extensions::uninstall_extension(&dir, id)?;
        self.refresh_vsix();
        Ok(())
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
                        .color(if palette.dark {
                            Color32::WHITE
                        } else {
                            palette.text
                        })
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
                    if (!self.query.is_empty() || self.filter != ExtensionFilter::All)
                        && icon_button(
                            ui,
                            UiIcon::ClearAll,
                            palette.muted,
                            palette.list_hover,
                            "Clear Extensions Search",
                        )
                        .clicked()
                    {
                        self.query.clear();
                        self.filter = ExtensionFilter::All;
                    }
                    let more = icon_button(
                        ui,
                        UiIcon::MoreHorizontal,
                        palette.muted,
                        palette.list_hover,
                        "Views and More Actions",
                    );
                    let id = ui.make_persistent_id("extensions_more_menu");
                    if more.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(id));
                    }
                    egui::popup_above_or_below_widget(
                        ui,
                        id,
                        &more,
                        egui::AboveOrBelow::Below,
                        egui::PopupCloseBehavior::CloseOnClick,
                        |ui| {
                            if ui.button("Install from VSIX…").clicked() {
                                actions.push(ExtensionsPanelAction::InstallVsix);
                            }
                            if ui.button("Load WebAssembly…").clicked() {
                                actions.push(ExtensionsPanelAction::LoadWasm);
                            }
                            if ui.button("Refresh").clicked() {
                                self.refresh_vsix();
                                self.refresh_recommendations();
                                self.marketplace.refresh();
                            }
                        },
                    );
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
                                .hint_text("Search Extensions in Marketplace")
                                .frame(false)
                                .desired_width(f32::INFINITY),
                        );
                    });
            });

        let (eff_filter, q) = parse_filter_query(&self.query, self.filter);
        if !self.vsix_loaded && (!cfg!(test) || self.vsix_root_override.is_some()) {
            self.refresh_vsix();
        }

        let recommended = self
            .recommendations
            .iter()
            .filter(|id| id.contains(&q.to_ascii_lowercase()))
            .cloned()
            .collect::<Vec<_>>()
            .join(",");
        let ids = format!("@id:{recommended}");
        let search = if eff_filter == ExtensionFilter::Recommended && !recommended.is_empty() {
            ids.as_str()
        } else if eff_filter == ExtensionFilter::All
            && (!q.starts_with('@') || q.starts_with("@id:"))
        {
            q.as_str()
        } else {
            ""
        };
        if self.marketplace.poll(ui, search) {
            self.refresh_vsix();
        }
        if let Some(msg) = self.marketplace.notice.as_deref() {
            ui.label(msg);
        }
        let root = self.effective_vsix_root();
        ScrollArea::vertical()
            .id_salt(("ext_panel_v2_scroll", &q, eff_filter as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !search.is_empty() {
                    self.marketplace.render(ui,&self.installed_vsix,root,palette);
                    return;
                }
                if eff_filter == ExtensionFilter::Recommended {
                    ui.label("No workspace recommendations available.");
                    return;
                }
                if matches!(
                    eff_filter,
                    ExtensionFilter::BuiltIn
                        | ExtensionFilter::Installed
                        | ExtensionFilter::Enabled
                        | ExtensionFilter::Disabled
                        | ExtensionFilter::Recommended
                ) {
                    if ext_section_bar(
                        ui,
                        &format!("BUILT-IN ({})", dardcor_extensions::BUILTINS.len()),
                        self.builtin_open,
                        palette,
                    ) {
                        self.builtin_open = !self.builtin_open;
                    }
                    if self.builtin_open {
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
                                    if !q.is_empty()
                                        && !ext_id.to_ascii_lowercase().contains(&q)
                                    {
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
                                                            .small_button(if enabled {
                                                                "Disable"
                                                            } else {
                                                                "Enable"
                                                            })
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
                                            }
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
                                        });
                                    ui.add_space(4.0);
                                }
                            });
                    }
                }

                if !wasm_exts.is_empty() && matches!(
                    eff_filter,
                    ExtensionFilter::All
                        | ExtensionFilter::Wasm
                        | ExtensionFilter::Installed
                        | ExtensionFilter::Enabled
                        | ExtensionFilter::Disabled
                ) {
                    if ext_section_bar(
                        ui,
                        &format!("WEBASSEMBLY ({})", wasm_exts.len()),
                        self.wasm_open,
                        palette,
                    ) {
                        self.wasm_open = !self.wasm_open;
                    }
                    if self.wasm_open {
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                            .show(ui, |ui| {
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
                                        if !q.is_empty()
                                            && !ext.manifest.name.to_ascii_lowercase().contains(&q)
                                        {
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
                                                                .small_button(if enabled {
                                                                    "Disable"
                                                                } else {
                                                                    "Enable"
                                                                })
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
                                                }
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
                                            });
                                        ui.add_space(4.0);
                                    }
                                }
                            });
                    }
                }

                if matches!(
                    eff_filter,
                    ExtensionFilter::All
                        | ExtensionFilter::Installed
                        | ExtensionFilter::Enabled
                        | ExtensionFilter::Disabled
                ) {
                    if ext_section_bar(
                        ui,
                        &format!("INSTALLED ({})", self.installed_vsix.len()),
                        self.vsix_open,
                        palette,
                    ) {
                        self.vsix_open = !self.vsix_open;
                    }
                    if self.vsix_open {
                        egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                            .show(ui, |ui| {
                                let mut uninstall_id: Option<String> = None;
                                if self.installed_vsix.is_empty() {
                                    ui.label(
                                        RichText::new("No extensions installed.")
                                            .size(11.0)
                                            .color(palette.muted),
                                    );
                                } else {
                                    let snapshot = self.installed_vsix.clone();
                                    for ext in &snapshot {
                                        let enabled = self.is_extension_enabled(&ext.id);
                                        if matches!(eff_filter, ExtensionFilter::Enabled) && !enabled
                                        {
                                            continue;
                                        }
                                        if matches!(eff_filter, ExtensionFilter::Disabled) && enabled
                                        {
                                            continue;
                                        }
                                        let title = ext
                                            .manifest
                                            .display_name
                                            .as_deref()
                                            .unwrap_or(&ext.manifest.name);
                                        if !q.is_empty()
                                            && !title.to_ascii_lowercase().contains(&q)
                                            && !ext.id.to_ascii_lowercase().contains(&q)
                                        {
                                            continue;
                                        }
                                        let tex = self
                                            .vsix_textures
                                            .entry(ext.id.clone())
                                            .or_insert_with(|| {
                                                let path = ext.icon_path()?;
                                                let bytes = std::fs::read(path).ok()?;
                                                let image = decode_icon_color_image(&bytes)?;
                                                Some(ui.ctx().load_texture(
                                                    format!("vsix_icon_{}", ext.id),
                                                    image,
                                                    egui::TextureOptions::LINEAR,
                                                ))
                                            })
                                            .clone();
                                        let is_expanded =
                                            self.expanded_extension.as_deref() == Some(&ext.id);
                                        egui::Frame::none()
                                            .fill(palette.elevated)
                                            .stroke(Stroke::new(1.0_f32, palette.border))
                                            .rounding(Rounding::same(5.0))
                                            .inner_margin(egui::Margin::same(8.0))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    paint_extension_icon_box(
                                                        ui,
                                                        tex.as_ref(),
                                                        34.0,
                                                        palette,
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.vertical(|ui| {
                                                        ui.horizontal(|ui| {
                                                            if ui
                                                                .selectable_label(
                                                                    false,
                                                            RichText::new(title)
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
                                                        self.toggle_expanded(&ext.id);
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
                                                                "Uninstall Extension",
                                                            )
                                                            .clicked()
                                                            {
                                                                uninstall_id = Some(ext.id.clone());
                                                            }
                                                            if ui
                                                                .small_button(if enabled {
                                                                    "Disable"
                                                                } else {
                                                                    "Enable"
                                                                })
                                                                .clicked()
                                                            {
                                                                self.toggle_extension_enabled(
                                                                    &ext.id,
                                                                );
                                                            }
                                                        },
                                                    );
                                                        });
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{} | v{}",
                                                                ext.manifest.publisher,
                                                                ext.manifest.version
                                                            ))
                                                            .size(10.0)
                                                            .color(palette.muted),
                                                        );
                                                    });
                                                });
                                                if is_expanded {
                                                    ui.add_space(4.0);
                                                    ui.separator();
                                                    if let Some(ref desc) = ext.manifest.description {
                                                        ui.label(
                                                            RichText::new(desc)
                                                                .size(10.5)
                                                                .color(palette.text),
                                                        );
                                                    }
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "{} cmds | {} langs | {} themes",
                                                            ext.manifest.commands().len(),
                                                            ext.manifest.languages().len(),
                                                            ext.manifest.themes().len(),
                                                        ))
                                                        .size(10.0)
                                                        .color(palette.muted),
                                                    );
                                                }
                                            });
                                        ui.add_space(4.0);
                                    }
                                }
                                if let Some(id) = uninstall_id {
                                    self.marketplace.notice = Some(match self.uninstall_vsix_id(&id) { Ok(()) => format!("Uninstalled {id}"), Err(e) => e });
                                }
                            });
                    }
                }
            });

        actions
    }
}

pub fn parse_filter_query(raw: &str, current: ExtensionFilter) -> (ExtensionFilter, String) {
    let trimmed = raw.trim().to_ascii_lowercase();
    for (prefix, variant) in [
        ("@installed", ExtensionFilter::Installed),
        ("@enabled", ExtensionFilter::Enabled),
        ("@disabled", ExtensionFilter::Disabled),
        ("@recommended", ExtensionFilter::Recommended),
        ("@builtin", ExtensionFilter::BuiltIn),
        ("@wasm", ExtensionFilter::Wasm),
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

pub(crate) fn extension_row_layout_mode(avail_width: f32) -> RowLayoutMode {
    if avail_width < 220.0 {
        RowLayoutMode::Compact
    } else if avail_width < 360.0 {
        RowLayoutMode::Standard
    } else {
        RowLayoutMode::Wide
    }
}

pub(crate) fn format_install_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

pub(crate) fn decode_icon_color_image(bytes: &[u8]) -> Option<egui::ColorImage> {
    if bytes.is_empty() {
        return None;
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let pic = image::load_from_memory(bytes).ok()?;
    let pixels = if w > 96 || h > 96 {
        pic.thumbnail(96, 96).to_rgba8()
    } else {
        pic.to_rgba8()
    };
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [pixels.width() as usize, pixels.height() as usize],
        pixels.as_raw(),
    ))
}

pub(crate) fn paint_extension_icon_box(
    ui: &mut egui::Ui,
    tex: Option<&egui::TextureHandle>,
    size: f32,
    palette: &ThemePalette,
) {
    if let Some(tex) = tex {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        ui.painter().image(
            tex.id(),
            rect,
            egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
        ui.painter()
            .rect_filled(rect, Rounding::same(6.0), palette.elevated);
        ui.painter().rect_stroke(
            rect,
            Rounding::same(6.0),
            Stroke::new(1.0_f32, palette.border),
        );
        paint_ui_icon(
            &ui.painter_at(rect),
            rect.center(),
            UiIcon::Puzzle,
            palette.accent_bright,
            (size / 26.0).clamp(0.75, 1.35),
        );
    }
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

        let (f5, q5) = parse_filter_query("@builtin git", ExtensionFilter::All);
        assert!(f5 == ExtensionFilter::BuiltIn);
        assert_eq!(q5, "git");

        let (f6, q6) = parse_filter_query("@wasm", ExtensionFilter::All);
        assert!(f6 == ExtensionFilter::Wasm);
        assert_eq!(q6, "");

        let (f7, q7) = parse_filter_query("@themes dark", ExtensionFilter::All);
        assert!(f7 == ExtensionFilter::All);
        assert_eq!(q7, "@themes dark");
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

    #[test]
    fn test_vsix_extensions_scan_install_and_uninstall_ui() {
        let dir = tempfile::tempdir().unwrap();
        let ext_dir = dir.path().join("acme.demo-ext");
        std::fs::create_dir_all(&ext_dir).unwrap();
        std::fs::write(
            ext_dir.join("package.json"),
            r#"{"name":"demo-ext","publisher":"acme","version":"1.2.3","engines":{"vscode":"^1.80.0"}}"#,
        )
        .unwrap();

        let mut state = ExtensionsPanelState::new();
        state.set_vsix_root_override(Some(dir.path().to_path_buf()));
        state.refresh_vsix();
        assert_eq!(state.installed_vsix.len(), 1);
        assert_eq!(state.installed_vsix[0].id, "acme.demo-ext");

        let ctx = egui::Context::default();
        crate::theme::configure_fonts(&ctx);
        let pal = ThemePalette::dardcor_default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::SidePanel::left("ext_vsix_test").show(ctx, |ui| {
                let _ = state.render(ui, &[], false, &pal);
            });
        });

        assert!(state.uninstall_vsix_id("acme.demo-ext").is_ok());
        assert!(state.installed_vsix.is_empty());
    }

    #[test]
    fn test_extension_icon_decode_install_count_and_responsive_modes() {
        assert_eq!(extension_row_layout_mode(190.0), RowLayoutMode::Compact);
        assert_eq!(extension_row_layout_mode(280.0), RowLayoutMode::Standard);
        assert_eq!(extension_row_layout_mode(420.0), RowLayoutMode::Wide);

        assert_eq!(format_install_count(842), "842");
        assert_eq!(format_install_count(12_450), "12.4K");
        assert_eq!(format_install_count(2_350_000), "2.4M");

        assert!(decode_icon_color_image(b"").is_none());
        assert!(decode_icon_color_image(b"not an image").is_none());

        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([120, 80, 255, 255]));
        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let decoded = decode_icon_color_image(&png_bytes).expect("png icon should decode");
        assert_eq!(decoded.size, [4, 4]);
    }
}
