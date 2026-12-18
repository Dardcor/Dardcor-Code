/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::acp_agents::{AgentDef, DetectedAgent};
use crate::icons::{icon_button, paint_ui_icon, LogoTextures, UiIcon};
use crate::theme::ThemePalette;
use eframe::egui::{
    self, Align2, Color32, FontId, Margin, Pos2, Rect, RichText, Rounding, ScrollArea, Sense,
    Stroke, TextEdit, Vec2,
};
use std::collections::{HashMap, HashSet};

pub enum AgentsPageAction {
    SelectAgent(String),
    RefreshDetected,
    ProbeAgent(String),
    AddCustomAgent(crate::acp_agents::AgentDef),
    OpenAgentLogin(String),
}

pub struct AgentsPageState {
    pub search: String,
    pub expanded: HashSet<String>,
    pub probe_logs: HashMap<String, String>,
    pub show_custom_form: bool,
    pub custom_id: String,
    pub custom_name: String,
    pub custom_command: String,
    /// Command arguments as one space-separated string.
    pub custom_args: String,
    /// Whether the "Terinstall" section is expanded.
    pub installed_open: bool,
    /// Whether the "Tidak terdeteksi" section is expanded.
    pub missing_open: bool,
    /// Validation message for the custom-agent form.
    pub custom_error: Option<String>,
}

impl AgentsPageState {
    pub fn new() -> Self {
        Self {
            search: String::new(),
            expanded: HashSet::new(),
            probe_logs: HashMap::new(),
            show_custom_form: false,
            custom_id: String::new(),
            custom_name: String::new(),
            custom_command: String::new(),
            custom_args: String::new(),
            installed_open: true,
            missing_open: true,
            custom_error: None,
        }
    }

    pub fn toggle_expanded(&mut self, id: &str) {
        if !self.expanded.remove(id) {
            self.expanded.insert(id.to_string());
        }
    }

    pub fn set_probe_log(&mut self, id: &str, text: String) {
        self.probe_logs.insert(id.to_string(), text);
    }

    pub fn is_expanded(&self, id: &str) -> bool {
        self.expanded.contains(id)
    }

    pub fn toggle_installed(&mut self) {
        self.installed_open = !self.installed_open;
    }

    pub fn toggle_missing(&mut self) {
        self.missing_open = !self.missing_open;
    }

    /// Clears the custom-agent draft. The host calls this only after
    /// `AddCustomAgent` was persisted successfully (or when the user cancels).
    pub fn reset_custom_form(&mut self) {
        self.show_custom_form = false;
        self.custom_id.clear();
        self.custom_name.clear();
        self.custom_command.clear();
        self.custom_args.clear();
        self.custom_error = None;
    }

    /// Shows a persistence error from the host inside the custom-agent form.
    pub fn set_custom_error(&mut self, message: String) {
        self.custom_error = Some(message);
    }
}

impl Default for AgentsPageState {
    fn default() -> Self {
        Self::new()
    }
}

/// Case-insensitive filter over name, id, transport, and command.
/// An empty (or whitespace-only) query returns every agent unchanged.
pub(crate) fn filter_agents(detected: &[DetectedAgent], query: &str) -> Vec<DetectedAgent> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return detected.to_vec();
    }
    detected
        .iter()
        .filter(|agent| {
            [
                agent.def.name.as_str(),
                agent.def.id.as_str(),
                agent.def.transport.as_str(),
                agent.def.command.as_str(),
            ]
            .iter()
            .any(|field| field.to_lowercase().contains(&q))
        })
        .cloned()
        .collect()
}

/// Checks the required custom-agent fields. The renderer uses this both to
/// style the save button and to fill `custom_error` when save is pressed.
pub(crate) fn validate_custom_agent(id: &str, command: &str) -> Result<(), String> {
    if id.trim().is_empty() && command.trim().is_empty() {
        return Err("ID dan command wajib diisi.".to_string());
    }
    if id.trim().is_empty() {
        return Err("ID agent wajib diisi.".to_string());
    }
    if command.trim().is_empty() {
        return Err("Command agent wajib diisi.".to_string());
    }
    if !id
        .trim()
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err("ID hanya boleh huruf, angka, titik, garis bawah, atau strip.".to_string());
    }
    Ok(())
}

/// Builds the agent definition submitted by the custom-agent form.
pub(crate) fn custom_agent_from_form(id: &str, name: &str, command: &str, args: &str) -> AgentDef {
    let id = id.trim().to_string();
    let name = name.trim();
    let name = if name.is_empty() {
        id.clone()
    } else {
        name.to_string()
    };
    AgentDef {
        id: id.clone(),
        name,
        command: command.trim().to_string(),
        args: args.split_whitespace().map(str::to_string).collect(),
        env: HashMap::new(),
        icon_id: id,
        transport: "ACP custom".to_string(),
        install_hint: String::new(),
    }
}

fn card_frame(palette: &ThemePalette, active: bool) -> egui::Frame {
    egui::Frame::none()
        .fill(palette.elevated)
        .stroke(Stroke::new(
            if active { 1.2_f32 } else { 1.0_f32 },
            if active {
                palette.accent
            } else {
                palette.border
            },
        ))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::symmetric(10.0, 8.0))
}

fn separator(ui: &mut egui::Ui, palette: &ThemePalette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::ZERO, palette.border);
}

fn status_dot(ui: &mut egui::Ui, color: Color32, diameter: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), diameter * 0.5, color);
}

fn mono_label(ui: &mut egui::Ui, text: &str, color: Color32) {
    ui.label(RichText::new(text).monospace().size(10.5).color(color));
}

fn agent_icon_tile(
    ui: &mut egui::Ui,
    agent: &DetectedAgent,
    palette: &ThemePalette,
    logos: Option<&LogoTextures>,
    installed: bool,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
    ui.painter().rect_filled(
        rect,
        Rounding::same(6.0),
        if installed {
            palette.list_active
        } else {
            palette.elevated
        },
    );
    if let Some(tex) = logos.and_then(|l| l.provider_icon(&agent.def.icon_id)) {
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(20.0));
        ui.painter().image(
            tex.id(),
            icon_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let color = if installed {
            palette.git_added
        } else {
            palette.muted
        };
        ui.painter().circle_filled(rect.center(), 4.0, color);
    }
}

fn pill_badge(ui: &mut egui::Ui, text: &str, fg: Color32, palette: &ThemePalette) {
    egui::Frame::none()
        .stroke(Stroke::new(1.0_f32, palette.border))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(5.0, 1.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(9.5).color(fg));
        });
}

fn name_with_badge(
    ui: &mut egui::Ui,
    name: &str,
    size: f32,
    name_color: Color32,
    badge: &str,
    badge_color: Color32,
    palette: &ThemePalette,
) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            pill_badge(ui, badge, badge_color, palette);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(RichText::new(name).size(size).strong().color(name_color))
                        .truncate(),
                );
            });
        });
    });
}

fn ghost_button(ui: &mut egui::Ui, label: &str, palette: &ThemePalette) -> bool {
    let font = FontId::proportional(10.5);
    let text_size = ui.fonts(|f| {
        f.layout_no_wrap(label.to_string(), font.clone(), palette.muted)
            .size()
    });
    let size = Vec2::new(text_size.x + 12.0, (text_size.y + 8.0).max(24.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(rect, Rounding::same(4.0), palette.list_hover);
    }
    let color = if resp.hovered() || resp.has_focus() {
        palette.text
    } else {
        palette.muted
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        color,
    );
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            Rounding::same(4.0),
            Stroke::new(1.0_f32, palette.focus_border),
        );
    }
    widget_activated(ui, &resp)
}

fn chevron_toggle(ui: &mut egui::Ui, expanded: bool, palette: &ThemePalette) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Detail agent"));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(rect, Rounding::same(4.0), palette.list_hover);
    }
    let icon = if expanded {
        UiIcon::ChevronDown
    } else {
        UiIcon::ChevronRight
    };
    paint_ui_icon(
        &ui.painter_at(rect),
        rect.center(),
        icon,
        palette.muted,
        0.9,
    );
    let resp = resp.on_hover_text("Detail agent");
    widget_activated(ui, &resp)
}

fn section_header(
    ui: &mut egui::Ui,
    title: &str,
    open: bool,
    count: usize,
    palette: &ThemePalette,
) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(rect, Rounding::same(4.0), palette.list_hover);
    }
    let painter = ui.painter_at(rect);
    let icon = if open {
        UiIcon::ChevronDown
    } else {
        UiIcon::ChevronRight
    };
    paint_ui_icon(
        &painter,
        Pos2::new(rect.left() + 8.0, rect.center().y),
        icon,
        palette.muted,
        0.8,
    );
    let label = title.to_uppercase();
    let label_font = FontId::proportional(10.5);
    painter.text(
        Pos2::new(rect.left() + 22.0, rect.center().y),
        Align2::LEFT_CENTER,
        &label,
        label_font.clone(),
        palette.muted,
    );
    let label_w = painter
        .layout_no_wrap(label, label_font, palette.muted)
        .size()
        .x;
    let pill_text = count.to_string();
    let pill_font = FontId::proportional(9.0);
    let pill_w = painter
        .layout_no_wrap(pill_text.clone(), pill_font.clone(), palette.muted)
        .size()
        .x
        + 10.0;
    let pill_rect = Rect::from_center_size(
        Pos2::new(
            rect.left() + 22.0 + label_w + 6.0 + pill_w * 0.5,
            rect.center().y,
        ),
        Vec2::new(pill_w, 14.0),
    );
    let pill_bg = composite_over(palette.list_active, palette.sidebar);
    painter.rect_filled(pill_rect, Rounding::same(7.0), palette.list_active);
    let pill_fg = readable_fg_on(
        pill_bg,
        &[
            palette.muted,
            palette.text,
            Color32::WHITE,
            Color32::BLACK,
        ],
    );
    painter.text(
        pill_rect.center(),
        Align2::CENTER_CENTER,
        pill_text,
        pill_font,
        pill_fg,
    );
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{} section", title),
        )
    });
    widget_activated(ui, &resp)
}

/// Shortens `text` with an ellipsis until it fits `max_width`, using the
/// measured galley width (binary search over the character count).
fn truncate_to_width(ui: &egui::Ui, text: &str, font: &FontId, max_width: f32) -> String {
    if max_width <= 0.0 || text.is_empty() {
        return String::new();
    }
    let measure = |candidate: &str| -> f32 {
        ui.fonts(|fonts| {
            fonts
                .layout_no_wrap(candidate.to_string(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
    };
    if measure(text) <= max_width {
        return text.to_string();
    }
    let ellipsis = "\u{2026}";
    if measure(ellipsis) > max_width {
        return String::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + ellipsis;
        if measure(&candidate) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + ellipsis
}

fn widget_activated(ui: &egui::Ui, resp: &egui::Response) -> bool {
    resp.clicked()
        || (resp.has_focus()
            && ui.input(|i| {
                i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)
            }))
}

fn composite_over(fg: Color32, bg: Color32) -> Color32 {
    let [r, g, b, a] = fg.to_srgba_unmultiplied();
    let [br, bg_c, bb, _] = bg.to_srgba_unmultiplied();
    let af = a as f32 / 255.0;
    let blend = |f: u8, bk: u8| (f as f32 * af + bk as f32 * (1.0 - af)).round() as u8;
    Color32::from_rgb(blend(r, br), blend(g, bg_c), blend(b, bb))
}

fn readable_fg_on(bg: Color32, candidates: &[Color32]) -> Color32 {
    candidates
        .iter()
        .copied()
        .max_by(|a, b| {
            crate::theme::contrast_ratio(*a, bg)
                .partial_cmp(&crate::theme::contrast_ratio(*b, bg))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(Color32::WHITE)
}

/// Muted text that is still legible on `elevated` for every theme.
fn subtle_text(palette: &ThemePalette) -> Color32 {
    if crate::theme::contrast_ratio(palette.muted, palette.elevated) >= 4.5 {
        palette.muted
    } else {
        palette.text
    }
}

fn env_line(agent: &DetectedAgent) -> String {
    if agent.def.env.is_empty() {
        return "env: \u{2014}".to_string();
    }
    let mut keys: Vec<&String> = agent.def.env.keys().collect();
    keys.sort();
    format!(
        "env: {}",
        keys.iter()
            .map(|k| k.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn render_expanded_detail(
    ui: &mut egui::Ui,
    agent: &DetectedAgent,
    state: &AgentsPageState,
    palette: &ThemePalette,
    show_probe_hint: bool,
    show_install_hint: bool,
) {
    ui.add_space(6.0);
    separator(ui, palette);
    ui.add_space(5.0);
    let command_line = format!("$ {} {}", agent.def.command, agent.def.args.join(" "))
        .trim_end()
        .to_string();
    mono_label(ui, &command_line, palette.text);
    let binary = agent
        .binary_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "\u{2014}".to_string());
    mono_label(ui, &format!("binary: {binary}"), subtle_text(palette));
    mono_label(ui, &env_line(agent), subtle_text(palette));
    mono_label(
        ui,
        &format!("transport: {}", agent.def.transport),
        subtle_text(palette),
    );
    if show_install_hint && !agent.def.install_hint.trim().is_empty() {
        ui.label(
            RichText::new(agent.def.install_hint.trim())
                .size(10.0)
                .italics()
                .color(subtle_text(palette)),
        );
    }
    let log = state
        .probe_logs
        .get(&agent.def.id)
        .filter(|log| !log.is_empty());
    if let Some(log) = log {
        ui.add_space(4.0);
        egui::Frame::none()
            .fill(palette.editor)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .rounding(Rounding::same(4.0))
            .inner_margin(Margin::same(8.0))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt(format!("agents_probe_{}", agent.def.id))
                    .max_height(120.0)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(log)
                                .monospace()
                                .size(10.5)
                                .color(palette.text),
                        );
                    });
            });
    } else if show_probe_hint {
        ui.add_space(2.0);
        ui.label(
            RichText::new("Klik Tes untuk memeriksa koneksi agent.")
                .size(10.0)
                .color(palette.muted),
        );
    }
}

fn render_installed_card(
    ui: &mut egui::Ui,
    state: &mut AgentsPageState,
    agent: &DetectedAgent,
    selected_agent_id: &str,
    palette: &ThemePalette,
    logos: Option<&LogoTextures>,
    actions: &mut Vec<AgentsPageAction>,
) {
    let id = agent.def.id.clone();
    let is_active = selected_agent_id == id;
    let frame = card_frame(palette, is_active)
        .show(ui, |ui| {
            let mut toggle = false;
            ui.horizontal(|ui| {
                agent_icon_tile(ui, agent, palette, logos, true);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if chevron_toggle(ui, state.is_expanded(&id), palette) {
                        toggle = true;
                    }
                    if ghost_button(ui, "Login", palette) {
                        actions.push(AgentsPageAction::OpenAgentLogin(id.clone()));
                    }
                    if ghost_button(ui, "Tes", palette) {
                        actions.push(AgentsPageAction::ProbeAgent(id.clone()));
                    }
                    if is_active {
                        ui.label(
                            RichText::new("Aktif")
                                .size(10.5)
                                .color(palette.accent_bright),
                        );
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        paint_ui_icon(
                            &ui.painter_at(rect),
                            rect.center(),
                            UiIcon::Check,
                            palette.accent_bright,
                            0.8,
                        );
                    } else {
                        let button = egui::Button::new(
                            RichText::new("Pilih").size(10.5).color(Color32::WHITE),
                        )
                        .fill(palette.button)
                        .min_size(Vec2::new(64.0, 22.0))
                        .rounding(Rounding::same(4.0));
                        if ui.add(button).clicked() {
                            actions.push(AgentsPageAction::SelectAgent(id.clone()));
                        }
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            name_with_badge(
                                ui,
                                &agent.def.name,
                                12.5,
                                if palette.dark {
                                    Color32::WHITE
                                } else {
                                    palette.text
                                },
                                &agent.def.transport,
                                palette.accent_bright,
                                palette,
                            );
                            ui.horizontal(|ui| {
                                status_dot(ui, palette.git_added, 6.0);
                                ui.label(
                                    RichText::new("Terinstall")
                                        .size(10.0)
                                        .color(palette.git_added),
                                );
                            });
                            let path = agent
                                .binary_path
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| agent.def.command.clone());
                            let font = FontId::monospace(10.0);
                            let max_w = ui.available_width().max(0.0);
                            let short = truncate_to_width(ui, &path, &font, max_w);
                            ui.label(
                                RichText::new(short)
                                    .monospace()
                                    .size(10.0)
                                    .color(subtle_text(palette)),
                            );
                        });
                    });
                });
            });
            if toggle {
                state.toggle_expanded(&id);
            }
            if state.is_expanded(&id) {
                render_expanded_detail(ui, agent, state, palette, true, true);
            }
        })
        .response;
    if is_active {
        let rect = frame.rect;
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(2.0, rect.height())),
            Rounding {
                nw: 6.0,
                sw: 6.0,
                ne: 0.0,
                se: 0.0,
            },
            palette.accent,
        );
    }
}

fn render_missing_card(
    ui: &mut egui::Ui,
    state: &mut AgentsPageState,
    agent: &DetectedAgent,
    palette: &ThemePalette,
    logos: Option<&LogoTextures>,
) {
    let id = agent.def.id.clone();
    card_frame(palette, false).show(ui, |ui| {
        let mut toggle = false;
        ui.horizontal(|ui| {
            agent_icon_tile(ui, agent, palette, logos, false);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if chevron_toggle(ui, state.is_expanded(&id), palette) {
                    toggle = true;
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    name_with_badge(
                        ui,
                        &agent.def.name,
                        12.0,
                        palette.muted,
                        "Tidak terdeteksi",
                        palette.muted,
                        palette,
                    );
                });
            });
        });
        ui.label(
            RichText::new(format!("binary dicari: {}", agent.def.command))
                .monospace()
                .size(10.0)
                .color(subtle_text(palette)),
        );
        if !agent.def.install_hint.trim().is_empty() {
            ui.label(
                RichText::new(agent.def.install_hint.trim())
                    .size(10.0)
                    .color(palette.muted),
            );
        }
        if toggle {
            state.toggle_expanded(&id);
        }
        if state.is_expanded(&id) {
            render_expanded_detail(ui, agent, state, palette, false, false);
        }
    });
}

fn form_field(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    palette: &ThemePalette,
) {
    ui.label(RichText::new(label).size(9.5).color(palette.muted));
    egui::Frame::none()
        .fill(palette.editor)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .rounding(Rounding::same(3.0))
        .inner_margin(Margin::symmetric(7.0, 4.0))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(value)
                    .frame(false)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            );
        });
    ui.add_space(2.0);
}

fn render_custom_form(
    ui: &mut egui::Ui,
    state: &mut AgentsPageState,
    palette: &ThemePalette,
    actions: &mut Vec<AgentsPageAction>,
) {
    if state.custom_error.is_some() {
        state.custom_error = validate_custom_agent(&state.custom_id, &state.custom_command).err();
    }
    egui::Frame::none()
        .fill(palette.elevated)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::same(10.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Tambah agent kustom")
                    .size(12.0)
                    .strong()
                    .color(palette.text),
            );
            ui.add_space(4.0);
            form_field(ui, "ID", &mut state.custom_id, "mis. my-agent", palette);
            form_field(ui, "Nama", &mut state.custom_name, "Nama tampilan", palette);
            form_field(
                ui,
                "Command",
                &mut state.custom_command,
                "mis. my-agent-bin",
                palette,
            );
            form_field(
                ui,
                "Args",
                &mut state.custom_args,
                "dipisah spasi, mis. acp --flag",
                palette,
            );
            if let Some(error) = &state.custom_error {
                ui.label(RichText::new(error).size(10.0).color(palette.git_deleted));
            }
            ui.add_space(4.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                let valid = validate_custom_agent(&state.custom_id, &state.custom_command).is_ok();
                let save = if valid {
                    egui::Button::new(RichText::new("Simpan").size(10.5).color(Color32::WHITE))
                        .fill(palette.button)
                        .min_size(Vec2::new(64.0, 22.0))
                        .rounding(Rounding::same(4.0))
                } else {
                    egui::Button::new(RichText::new("Simpan").size(10.5).color(palette.muted))
                        .fill(palette.elevated)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .min_size(Vec2::new(64.0, 22.0))
                        .rounding(Rounding::same(4.0))
                };
                if ui.add(save).clicked() {
                    if valid {
                        let def = custom_agent_from_form(
                            &state.custom_id,
                            &state.custom_name,
                            &state.custom_command,
                            &state.custom_args,
                        );
                        actions.push(AgentsPageAction::AddCustomAgent(def));
                        // The draft stays until the workbench confirms the
                        // save (reset_custom_form on success, set_custom_error
                        // on failure).
                        state.custom_error = None;
                    } else if let Err(error) =
                        validate_custom_agent(&state.custom_id, &state.custom_command)
                    {
                        state.custom_error = Some(error);
                    }
                }
                if ghost_button(ui, "Batal", palette) {
                    state.reset_custom_form();
                }
            });
        });
}

fn paint_dashed_border(painter: &egui::Painter, rect: Rect, color: Color32) {
    let dash = 4.0;
    let gap = 3.0;
    let stroke = Stroke::new(1.0_f32, color);
    let mut x = rect.left();
    while x < rect.right() {
        let end = (x + dash).min(rect.right());
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(end, rect.top())],
            stroke,
        );
        painter.line_segment(
            [Pos2::new(x, rect.bottom()), Pos2::new(end, rect.bottom())],
            stroke,
        );
        x += dash + gap;
    }
    let mut y = rect.top();
    while y < rect.bottom() {
        let end = (y + dash).min(rect.bottom());
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.left(), end)],
            stroke,
        );
        painter.line_segment(
            [Pos2::new(rect.right(), y), Pos2::new(rect.right(), end)],
            stroke,
        );
        y += dash + gap;
    }
}

fn add_agent_button(ui: &mut egui::Ui, palette: &ThemePalette) -> bool {
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "+ Tambah agent kustom")
    });
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    paint_dashed_border(
        ui.painter(),
        rect.shrink(0.5),
        if resp.hovered() {
            palette.accent_bright
        } else {
            palette.border
        },
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "+ Tambah agent kustom\u{2026}",
        FontId::proportional(11.5),
        palette.accent_bright,
    );
    widget_activated(ui, &resp)
}

fn header(ui: &mut egui::Ui, palette: &ThemePalette, actions: &mut Vec<AgentsPageAction>) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if icon_button(
                ui,
                UiIcon::Refresh,
                palette.muted,
                palette.list_hover,
                "Deteksi ulang agent",
            )
            .clicked()
            {
                actions.push(AgentsPageAction::RefreshDetected);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new("Agents")
                            .size(19.0)
                            .strong()
                            .color(palette.text),
                    );
                    ui.label(
                        RichText::new(
                            "Agent eksternal via ACP (stdio) \u{00b7} login dikelola agent masing-masing",
                        )
                        .size(11.5)
                        .color(palette.muted),
                    );
                });
            });
        });
    });
    ui.add_space(6.0);
    separator(ui, palette);
}

fn kpi_chip(ui: &mut egui::Ui, dot: Color32, label: &str, palette: &ThemePalette) {
    egui::Frame::none()
        .fill(palette.elevated)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                status_dot(ui, dot, 6.0);
                ui.label(RichText::new(label).size(10.0).color(subtle_text(palette)));
            });
        });
}

fn kpi_row(ui: &mut egui::Ui, detected: &[DetectedAgent], palette: &ThemePalette) {
    let installed = detected.iter().filter(|agent| agent.installed()).count();
    let missing = detected.len() - installed;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
        kpi_chip(
            ui,
            palette.git_added,
            &format!("{installed} terinstall"),
            palette,
        );
        kpi_chip(
            ui,
            palette.muted,
            &format!("{missing} tidak terdeteksi"),
            palette,
        );
        kpi_chip(
            ui,
            palette.accent,
            &format!("{} total", detected.len()),
            palette,
        );
    });
}

fn search_input(ui: &mut egui::Ui, state: &mut AgentsPageState, palette: &ThemePalette) {
    egui::Frame::none()
        .fill(palette.editor)
        .stroke(Stroke::new(1.0_f32, palette.accent))
        .rounding(Rounding::same(3.0))
        .inner_margin(Margin::symmetric(7.0, 4.0))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(&mut state.search)
                    .frame(false)
                    .hint_text("Cari agent...")
                    .desired_width(f32::INFINITY),
            );
        });
}

fn render_empty(ui: &mut egui::Ui, palette: &ThemePalette) {
    let height = (ui.available_height() * 0.35).clamp(90.0, 160.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    paint_ui_icon(
        &painter,
        Pos2::new(rect.center().x, rect.center().y - 13.0),
        UiIcon::Search,
        palette.muted,
        1.5,
    );
    painter.text(
        Pos2::new(rect.center().x, rect.center().y + 12.0),
        Align2::CENTER_CENTER,
        "Tidak ada agent yang cocok.",
        FontId::proportional(11.5),
        palette.muted,
    );
}

/// Drops expanded/probe state for agents that no longer exist.
fn prune_state(state: &mut AgentsPageState, detected: &[DetectedAgent]) {
    let known: HashSet<String> = detected.iter().map(|a| a.def.id.clone()).collect();
    state.expanded.retain(|id| known.contains(id));
    state.probe_logs.retain(|id, _| known.contains(id));
}

pub fn render_agents_page(
    ui: &mut egui::Ui,
    state: &mut AgentsPageState,
    detected: &[DetectedAgent],
    selected_agent_id: &str,
    palette: &ThemePalette,
    logos: Option<&LogoTextures>,
) -> Vec<AgentsPageAction> {
    let mut actions: Vec<AgentsPageAction> = Vec::new();

    header(ui, palette, &mut actions);
    ui.add_space(8.0);
    prune_state(state, detected);
    let filtered = filter_agents(detected, &state.search);
    kpi_row(ui, &filtered, palette);
    ui.add_space(8.0);
    search_input(ui, state, palette);
    ui.add_space(6.0);
    let installed: Vec<DetectedAgent> = filtered
        .iter()
        .filter(|agent| agent.installed())
        .cloned()
        .collect();
    let missing: Vec<DetectedAgent> = filtered
        .iter()
        .filter(|agent| !agent.installed())
        .cloned()
        .collect();

    if filtered.is_empty() {
        render_empty(ui, palette);
    } else {
        if !installed.is_empty() {
            if section_header(
                ui,
                "Terinstall",
                state.installed_open,
                installed.len(),
                palette,
            ) {
                state.toggle_installed();
            }
            if state.installed_open {
                ui.add_space(2.0);
                for agent in &installed {
                    render_installed_card(
                        ui,
                        state,
                        agent,
                        selected_agent_id,
                        palette,
                        logos,
                        &mut actions,
                    );
                    ui.add_space(4.0);
                }
            }
        }
        if !missing.is_empty() {
            if !installed.is_empty() {
                ui.add_space(4.0);
            }
            if section_header(
                ui,
                "Tidak terdeteksi",
                state.missing_open,
                missing.len(),
                palette,
            ) {
                state.toggle_missing();
            }
            if state.missing_open {
                ui.add_space(2.0);
                for agent in &missing {
                    render_missing_card(ui, state, agent, palette, logos);
                    ui.add_space(4.0);
                }
            }
        }
    }

    ui.add_space(6.0);
    if add_agent_button(ui, palette) {
        state.show_custom_form = !state.show_custom_form;
        if !state.show_custom_form {
            state.custom_error = None;
        }
    }
    if state.show_custom_form {
        ui.add_space(6.0);
        render_custom_form(ui, state, palette, &mut actions);
    }

    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample_agent(
        id: &str,
        name: &str,
        command: &str,
        transport: &str,
        installed: bool,
    ) -> DetectedAgent {
        DetectedAgent {
            def: AgentDef {
                id: id.to_string(),
                name: name.to_string(),
                command: command.to_string(),
                args: vec!["acp".to_string()],
                env: HashMap::new(),
                icon_id: id.to_string(),
                transport: transport.to_string(),
                install_hint: "Install hint".to_string(),
            },
            binary_path: installed.then(|| PathBuf::from(format!("/usr/bin/{command}"))),
        }
    }

    fn sample_agents() -> Vec<DetectedAgent> {
        vec![
            sample_agent("antigravity", "Antigravity", "agy", "ACP native", true),
            sample_agent("codex", "Codex", "codex-acp", "via codex-acp", false),
            sample_agent(
                "claude-code",
                "Claude Code",
                "claude-agent-acp",
                "via claude-agent-acp",
                true,
            ),
        ]
    }

    fn ids(agents: &[DetectedAgent]) -> Vec<&str> {
        agents.iter().map(|agent| agent.def.id.as_str()).collect()
    }

    #[test]
    fn toggle_expanded_inserts_then_removes_id() {
        let mut state = AgentsPageState::new();
        assert!(!state.is_expanded("codex"));
        state.toggle_expanded("codex");
        assert!(state.is_expanded("codex"));
        state.toggle_expanded("antigravity");
        assert!(state.is_expanded("codex"));
        assert!(state.is_expanded("antigravity"));
        state.toggle_expanded("codex");
        assert!(!state.is_expanded("codex"));
        assert!(state.is_expanded("antigravity"));
    }

    #[test]
    fn set_probe_log_stores_and_overwrites_per_agent() {
        let mut state = AgentsPageState::new();
        state.set_probe_log("codex", "first".to_string());
        assert_eq!(
            state.probe_logs.get("codex").map(String::as_str),
            Some("first")
        );
        state.set_probe_log("codex", "second".to_string());
        assert_eq!(
            state.probe_logs.get("codex").map(String::as_str),
            Some("second")
        );
        state.set_probe_log("agy", "log agy".to_string());
        assert_eq!(state.probe_logs.len(), 2);
    }

    #[test]
    fn default_state_is_empty_with_custom_form_hidden() {
        let state = AgentsPageState::default();
        assert!(state.search.is_empty());
        assert!(state.expanded.is_empty());
        assert!(state.probe_logs.is_empty());
        assert!(!state.show_custom_form);
        assert!(state.custom_id.is_empty());
        assert!(state.custom_name.is_empty());
        assert!(state.custom_command.is_empty());
        assert!(state.custom_args.is_empty());
        assert!(state.installed_open);
        assert!(state.missing_open);
        assert!(state.custom_error.is_none());
    }

    #[test]
    fn sections_start_open_and_toggle_independently() {
        let mut state = AgentsPageState::new();
        state.toggle_installed();
        assert!(!state.installed_open);
        assert!(state.missing_open);
        state.toggle_installed();
        assert!(state.installed_open);
        state.toggle_missing();
        assert!(!state.missing_open);
        assert!(state.installed_open);
    }

    #[test]
    fn validate_custom_agent_requires_id_and_command() {
        assert!(validate_custom_agent("my-agent", "my-agent-bin").is_ok());
        assert!(validate_custom_agent(" my-agent ", " my-agent-bin ").is_ok());
        assert_eq!(
            validate_custom_agent("", "my-agent-bin").unwrap_err(),
            "ID agent wajib diisi."
        );
        assert_eq!(
            validate_custom_agent("my-agent", "   ").unwrap_err(),
            "Command agent wajib diisi."
        );
        assert_eq!(
            validate_custom_agent("  ", "").unwrap_err(),
            "ID dan command wajib diisi."
        );
        assert_eq!(
            validate_custom_agent("bad id", "bin").unwrap_err(),
            "ID hanya boleh huruf, angka, titik, garis bawah, atau strip."
        );
        assert!(validate_custom_agent("my.agent_2", "bin").is_ok());
    }

    #[test]
    fn state_reset_clears_draft_and_error() {
        let mut state = AgentsPageState::new();
        state.show_custom_form = true;
        state.custom_id = "draft".to_string();
        state.custom_name = "Draft".to_string();
        state.custom_command = "draft-bin".to_string();
        state.custom_args = "acp".to_string();
        state.set_custom_error("boom".to_string());
        assert_eq!(state.custom_error.as_deref(), Some("boom"));

        state.reset_custom_form();
        assert!(!state.show_custom_form);
        assert!(state.custom_id.is_empty());
        assert!(state.custom_name.is_empty());
        assert!(state.custom_command.is_empty());
        assert!(state.custom_args.is_empty());
        assert!(state.custom_error.is_none());
    }

    #[test]
    fn prune_state_drops_agents_that_disappeared() {
        let mut state = AgentsPageState::new();
        state.expanded.insert("antigravity".to_string());
        state.expanded.insert("gone-agent".to_string());
        state
            .probe_logs
            .insert("antigravity".to_string(), "OK".to_string());
        state
            .probe_logs
            .insert("gone-agent".to_string(), "old".to_string());

        prune_state(&mut state, &sample_agents());
        assert!(state.expanded.contains("antigravity"));
        assert!(!state.expanded.contains("gone-agent"));
        assert!(state.probe_logs.contains_key("antigravity"));
        assert!(!state.probe_logs.contains_key("gone-agent"));
    }

    #[test]
    fn filter_agents_is_unicode_case_insensitive() {
        let agents = vec![sample_agent("eclair", "\u{c9}clair Agent", "eclair", "ACP", true)];
        let hits = filter_agents(&agents, "\u{e9}CLAIR");
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn readable_fg_on_picks_highest_contrast() {
        let bg = Color32::from_rgb(0, 96, 192);
        assert_eq!(
            readable_fg_on(
                bg,
                &[Color32::from_rgb(113, 113, 113), Color32::WHITE]
            ),
            Color32::WHITE
        );
        assert_eq!(
            composite_over(
                Color32::from_rgba_unmultiplied(255, 255, 255, 128),
                Color32::BLACK
            ),
            Color32::from_rgb(128, 128, 128)
        );
    }

    #[test]
    fn custom_agent_from_form_trims_and_splits_fields() {
        let def = custom_agent_from_form(" my-agent ", " ", " my-agent-bin ", "acp  --flag");
        assert_eq!(def.id, "my-agent");
        assert_eq!(def.name, "my-agent");
        assert_eq!(def.command, "my-agent-bin");
        assert_eq!(def.args, vec!["acp".to_string(), "--flag".to_string()]);
        assert!(def.env.is_empty());
        assert_eq!(def.icon_id, "my-agent");
        assert_eq!(def.transport, "ACP custom");
        assert!(def.install_hint.is_empty());

        let named = custom_agent_from_form("x", "X Agent", "x-bin", "");
        assert_eq!(named.name, "X Agent");
        assert!(named.args.is_empty());
    }

    #[test]
    fn filter_agents_matches_name_id_transport_and_command_case_insensitively() {
        let agents = sample_agents();
        assert_eq!(
            ids(&filter_agents(&agents, "")),
            vec!["antigravity", "codex", "claude-code"]
        );
        assert_eq!(
            ids(&filter_agents(&agents, "ANTIGRAVITY")),
            vec!["antigravity"]
        );
        assert_eq!(
            ids(&filter_agents(&agents, "claude-code")),
            vec!["claude-code"]
        );
        assert_eq!(ids(&filter_agents(&agents, "native")), vec!["antigravity"]);
        assert_eq!(ids(&filter_agents(&agents, "AGY")), vec!["antigravity"]);
        assert_eq!(
            ids(&filter_agents(&agents, "acp")),
            vec!["antigravity", "codex", "claude-code"]
        );
        assert!(filter_agents(&agents, "tidak-ada").is_empty());
    }

    #[test]
    fn env_line_lists_sorted_keys_or_placeholder() {
        let mut agent = sample_agent("codex", "Codex", "codex-acp", "via codex-acp", true);
        assert_eq!(env_line(&agent), "env: \u{2014}");
        agent.def.env.insert("FOO".to_string(), "1".to_string());
        agent.def.env.insert("BAR".to_string(), "2".to_string());
        assert_eq!(env_line(&agent), "env: BAR, FOO");
    }
}
