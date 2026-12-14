/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use dardcor_extensions::Theme;
use eframe::egui::{
    self, text::LayoutJob, Color32, FontId, Margin, Rounding, Stroke, Style, TextFormat, Visuals,
};
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub name: &'static str,
    pub dark: bool,
    pub editor: Color32,
    pub editor_fg: Color32,
    pub sidebar: Color32,
    pub titlebar: Color32,
    pub activitybar: Color32,
    pub statusbar: Color32,
    pub panel: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub border: Color32,
    pub selection: Color32,
    pub list_active: Color32,
    pub list_hover: Color32,
    pub line_highlight: Color32,
    pub line_number: Color32,
    pub line_number_active: Color32,
    pub chat_bubble: Color32,
    pub chat_bubble_hover: Color32,
    pub button: Color32,
    pub button_hover: Color32,
    pub accent_bright: Color32,
    pub elevated: Color32,
    pub statusbar_remote_bg: Color32,
    pub statusbar_debug_bg: Color32,
    pub status_bar_fg: Color32,
    pub git_added: Color32,
    pub git_modified: Color32,
    pub git_deleted: Color32,
    #[allow(dead_code)]
    pub tab_inactive: Color32,
    pub focus_border: Color32,
    pub editor_cursor: Color32,
    pub popup_bg: Color32,
    pub popup_border: Color32,
    pub terminal_ansi: [Color32; 16],
    pub hc: bool,
}

pub fn parse_hex_color(hex: &str, fallback: Color32) -> Color32 {
    let raw = hex.trim().trim_start_matches('#');
    let bytes = raw.as_bytes();
    let hex_byte = |hi: u8, lo: u8| -> Option<u8> {
        let h = (hi as char).to_digit(16)? as u8;
        let l = (lo as char).to_digit(16)? as u8;
        Some((h << 4) | l)
    };
    let hex_nibble = |c: u8| -> Option<u8> {
        let v = (c as char).to_digit(16)? as u8;
        Some((v << 4) | v)
    };
    match bytes.len() {
        3 => {
            if let (Some(r), Some(g), Some(b)) = (
                hex_nibble(bytes[0]),
                hex_nibble(bytes[1]),
                hex_nibble(bytes[2]),
            ) {
                return Color32::from_rgb(r, g, b);
            }
        }
        6 => {
            if let (Some(r), Some(g), Some(b)) = (
                hex_byte(bytes[0], bytes[1]),
                hex_byte(bytes[2], bytes[3]),
                hex_byte(bytes[4], bytes[5]),
            ) {
                return Color32::from_rgb(r, g, b);
            }
        }
        8 => {
            if let (Some(r), Some(g), Some(b), Some(a)) = (
                hex_byte(bytes[0], bytes[1]),
                hex_byte(bytes[2], bytes[3]),
                hex_byte(bytes[4], bytes[5]),
                hex_byte(bytes[6], bytes[7]),
            ) {
                return Color32::from_rgba_unmultiplied(r, g, b, a);
            }
        }
        _ => {}
    }
    fallback
}

fn opaque_color(c: Color32) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgb(r, g, b)
}

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, _] = a.to_srgba_unmultiplied();
    let [br, bg, bb, _] = b.to_srgba_unmultiplied();
    let blend = |x: u8, y: u8| -> u8 { ((x as f32) * (1.0 - t) + (y as f32) * t).round() as u8 };
    Color32::from_rgb(blend(ar, br), blend(ag, bg), blend(ab, bb))
}

fn composite_over(fg: Color32, bg: Color32) -> Color32 {
    let [fr, fg_c, fb, fa] = fg.to_srgba_unmultiplied();
    if fa == 255 {
        return Color32::from_rgb(fr, fg_c, fb);
    }
    let alpha = (fa as f32) / 255.0;
    mix_color(bg, Color32::from_rgb(fr, fg_c, fb), alpha)
}

fn relative_luminance(c: Color32) -> f32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    let lin = |ch: u8| -> f32 {
        let s = (ch as f32) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn readable_fg(bg: Color32, preferred: Color32) -> Color32 {
    let bg_solid = opaque_color(bg);
    let pref_solid = composite_over(preferred, bg_solid);
    if contrast_ratio(pref_solid, bg_solid) >= 4.5 {
        return pref_solid;
    }
    let white = Color32::WHITE;
    let dark = Color32::from_rgb(20, 20, 24);
    if contrast_ratio(white, bg_solid) >= contrast_ratio(dark, bg_solid) {
        white
    } else {
        dark
    }
}

fn terminal_ansi_for_theme(name: &str, dark: bool) -> [Color32; 16] {
    let hex_palette = |arr: [&str; 16]| -> [Color32; 16] {
        let mut out = [Color32::BLACK; 16];
        for (i, h) in arr.iter().enumerate() {
            out[i] = parse_hex_color(h, Color32::BLACK);
        }
        out
    };
    match name {
        "Abyss" | "Tomorrow Night Blue" => hex_palette([
            "#111111", "#ff9da4", "#d1f1a9", "#ffeead", "#bbdaff", "#ebbbff", "#99ffff", "#cccccc",
            "#333333", "#ff7882", "#b8f171", "#ffe580", "#80baff", "#d778ff", "#78ffff", "#ffffff",
        ]),
        "Monokai" => hex_palette([
            "#333333", "#c4265e", "#86b42b", "#b3b42b", "#6a7ec8", "#8c6bc8", "#56adbc", "#e3e3dd",
            "#666666", "#f92672", "#a6e22e", "#e2e22e", "#819aff", "#ae81ff", "#66d9ef", "#f8f8f2",
        ]),
        "Monokai Dimmed" => hex_palette([
            "#1e1e1e", "#c4265e", "#86b42b", "#b3b42b", "#6a7ec8", "#8c6bc8", "#56adbc", "#c5c8c6",
            "#666666", "#f92672", "#a6e22e", "#e2e22e", "#819aff", "#ae81ff", "#66d9ef", "#ffffff",
        ]),
        "Solarized Dark" | "Solarized Light" => hex_palette([
            "#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198", "#eee8d5",
            "#002b36", "#cb4b16", "#586e75", "#657b83", "#839496", "#6c71c4", "#93a1a1", "#fdf6e3",
        ]),
        _ if dark => hex_palette([
            "#000000", "#cd3131", "#0dbc79", "#e5e510", "#2472c8", "#bc3fbc", "#11a8cd", "#e5e5e5",
            "#666666", "#f14c4c", "#23d18b", "#f5f543", "#3b8eea", "#d670d6", "#29b8db", "#e5e5e5",
        ]),
        _ => hex_palette([
            "#000000", "#cd3131", "#00bc00", "#949800", "#0451a5", "#bc05bc", "#0598bc", "#555555",
            "#666666", "#cd3131", "#14ce14", "#b5ba00", "#0451a5", "#bc05bc", "#0598bc", "#a5a5a5",
        ]),
    }
}

impl ThemePalette {
    pub fn from_theme(theme: &Theme) -> Self {
        let dark = theme.dark;
        let is_dardcor_default = theme.name == "Dardcor Code Default";
        let is_dardcor_family = is_dardcor_default || theme.name.contains("Dardcor");
        let fb_bg = if dark { Color32::BLACK } else { Color32::WHITE };
        let fb_fg = if dark {
            Color32::from_rgb(204, 204, 204)
        } else {
            Color32::from_rgb(36, 36, 42)
        };
        let accent = parse_hex_color(theme.accent, Color32::from_rgb(124, 77, 255));
        let editor = parse_hex_color(theme.editor, fb_bg);
        let sidebar = parse_hex_color(theme.sidebar, fb_bg);
        let panel = parse_hex_color(theme.panel, editor);
        let elevated = if is_dardcor_default {
            Color32::from_rgb(22, 5, 40)
        } else if dark {
            mix_color(editor, Color32::WHITE, 0.06)
        } else if sidebar == editor {
            mix_color(editor, Color32::BLACK, 0.04)
        } else {
            sidebar
        };
        let fb_muted = if dark {
            Color32::from_rgb(140, 140, 140)
        } else {
            Color32::from_rgb(96, 96, 96)
        };
        let raw_muted = parse_hex_color(theme.muted, fb_muted);
        let muted = if contrast_ratio(composite_over(raw_muted, sidebar), sidebar) >= 3.2 {
            raw_muted
        } else {
            fb_muted
        };
        let list_active = parse_hex_color(
            theme.list_active,
            if is_dardcor_default {
                Color32::from_rgb(74, 20, 140)
            } else if dark {
                Color32::from_rgb(4, 57, 94)
            } else {
                Color32::from_rgb(0, 96, 192)
            },
        );
        let list_hover = parse_hex_color(
            theme.list_hover,
            if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 24)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 18)
            },
        );
        let line_highlight = parse_hex_color(
            theme.line_highlight,
            if is_dardcor_default {
                Color32::from_rgba_unmultiplied(22, 5, 40, 64)
            } else if dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 16)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 14)
            },
        );
        let raw_line_number = parse_hex_color(
            theme.line_number,
            if dark {
                Color32::from_rgb(112, 112, 128)
            } else {
                Color32::from_rgb(110, 110, 124)
            },
        );
        let line_number = {
            let [r, g, b, a] = raw_line_number.to_srgba_unmultiplied();
            if a < 110 {
                composite_over(Color32::from_rgba_unmultiplied(r, g, b, 130), editor)
            } else {
                raw_line_number
            }
        };
        let line_number_active = parse_hex_color(
            theme.line_number_active,
            if is_dardcor_default {
                Color32::from_rgb(179, 136, 255)
            } else if dark {
                Color32::from_rgb(204, 204, 204)
            } else {
                opaque_color(accent)
            },
        );
        let border = parse_hex_color(
            theme.border,
            if dark {
                Color32::from_rgb(48, 48, 52)
            } else {
                Color32::from_rgb(225, 225, 229)
            },
        );
        let accent_bright = if is_dardcor_family {
            if dark {
                Color32::from_rgb(179, 136, 255)
            } else {
                Color32::from_rgb(98, 46, 232)
            }
        } else if dark {
            mix_color(opaque_color(accent), Color32::WHITE, 0.35)
        } else {
            let solid = opaque_color(accent);
            if contrast_ratio(solid, editor) >= 4.5 {
                solid
            } else {
                mix_color(solid, Color32::BLACK, 0.35)
            }
        };
        let statusbar_remote_bg = parse_hex_color(theme.statusbar_remote, opaque_color(accent));
        let statusbar_debug_bg =
            parse_hex_color(theme.statusbar_debug, Color32::from_rgb(204, 102, 51));
        let status_bar_fg = parse_hex_color(theme.statusbar_fg, parse_hex_color(theme.text, fb_fg));
        let tab_inactive = parse_hex_color(theme.tab_inactive, sidebar);
        let focus_border = parse_hex_color(theme.focus_border, opaque_color(accent));
        let editor_cursor = parse_hex_color(theme.cursor, parse_hex_color(theme.editor_fg, fb_fg));
        let terminal_ansi = terminal_ansi_for_theme(theme.name, dark);
        let popup_bg = if is_dardcor_default {
            Color32::BLACK
        } else {
            elevated
        };
        let popup_border = if is_dardcor_default {
            Color32::from_rgb(124, 77, 255)
        } else {
            border
        };
        let git_added = if dark {
            Color32::from_rgb(63, 185, 80)
        } else {
            Color32::from_rgb(26, 127, 55)
        };
        let git_modified = if dark {
            Color32::from_rgb(226, 192, 141)
        } else {
            Color32::from_rgb(154, 103, 0)
        };
        let git_deleted = if dark {
            Color32::from_rgb(248, 81, 73)
        } else {
            Color32::from_rgb(207, 34, 46)
        };
        Self {
            name: theme.name,
            dark,
            editor,
            editor_fg: parse_hex_color(theme.editor_fg, fb_fg),
            sidebar,
            titlebar: parse_hex_color(theme.titlebar, sidebar),
            activitybar: parse_hex_color(theme.activitybar, sidebar),
            statusbar: parse_hex_color(theme.statusbar, sidebar),
            panel,
            text: parse_hex_color(theme.text, fb_fg),
            muted,
            accent,
            border,
            selection: parse_hex_color(
                theme.selection,
                Color32::from_rgba_unmultiplied(124, 77, 255, 102),
            ),
            list_active,
            list_hover,
            line_highlight,
            line_number,
            line_number_active,
            chat_bubble: parse_hex_color(theme.chat_bubble, elevated),
            chat_bubble_hover: parse_hex_color(theme.chat_bubble_hover, list_hover),
            button: parse_hex_color(theme.button, accent),
            button_hover: parse_hex_color(theme.button_hover, opaque_color(accent)),
            accent_bright,
            elevated,
            statusbar_remote_bg,
            statusbar_debug_bg,
            status_bar_fg,
            git_added,
            git_modified,
            git_deleted,
            tab_inactive,
            focus_border,
            editor_cursor,
            popup_bg,
            popup_border,
            terminal_ansi,
            hc: theme.hc,
        }
    }

    pub fn dardcor_default() -> Self {
        dardcor_extensions::THEMES
            .iter()
            .find(|t| t.name == "Dardcor Code Default")
            .map(Self::from_theme)
            .unwrap_or_else(|| Self {
                name: "Dardcor Code Default",
                dark: true,
                editor: Color32::BLACK,
                editor_fg: Color32::from_rgb(204, 204, 204),
                sidebar: Color32::BLACK,
                titlebar: Color32::BLACK,
                activitybar: Color32::BLACK,
                statusbar: Color32::BLACK,
                panel: Color32::BLACK,
                text: Color32::from_rgb(204, 204, 204),
                muted: Color32::from_rgb(140, 140, 140),
                accent: Color32::from_rgb(124, 77, 255),
                border: Color32::from_rgb(38, 35, 53),
                selection: Color32::from_rgba_unmultiplied(124, 77, 255, 102),
                list_active: Color32::from_rgb(74, 20, 140),
                list_hover: Color32::from_rgba_unmultiplied(124, 77, 255, 38),
                line_highlight: Color32::from_rgba_unmultiplied(22, 5, 40, 64),
                line_number: Color32::from_rgb(85, 85, 85),
                line_number_active: Color32::from_rgb(179, 136, 255),
                chat_bubble: Color32::from_rgb(26, 6, 46),
                chat_bubble_hover: Color32::from_rgb(40, 10, 71),
                button: Color32::from_rgb(124, 77, 255),
                button_hover: Color32::from_rgb(101, 31, 255),
                accent_bright: Color32::from_rgb(179, 136, 255),
                elevated: Color32::from_rgb(22, 5, 40),
                statusbar_remote_bg: Color32::from_rgb(101, 31, 255),
                statusbar_debug_bg: Color32::from_rgb(204, 102, 51),
                status_bar_fg: Color32::from_rgb(204, 204, 204),
                git_added: Color32::from_rgb(63, 185, 80),
                git_modified: Color32::from_rgb(226, 192, 141),
                git_deleted: Color32::from_rgb(248, 81, 73),
                tab_inactive: Color32::BLACK,
                focus_border: Color32::from_rgb(124, 77, 255),
                editor_cursor: Color32::from_rgb(124, 77, 255),
                popup_bg: Color32::BLACK,
                popup_border: Color32::from_rgb(124, 77, 255),
                terminal_ansi: terminal_ansi_for_theme("Dardcor Code Default", true),
                hc: false,
            })
    }
}

pub fn apply_palette(ctx: &egui::Context, p: &ThemePalette) {
    let is_dardcor_default = p.name == "Dardcor Code Default";
    let accent_solid = opaque_color(p.accent);
    let inactive_bg = if is_dardcor_default {
        Color32::from_rgb(22, 5, 40)
    } else if p.dark {
        mix_color(p.sidebar, p.panel, 0.35)
    } else {
        p.elevated
    };
    let hovered_bg = if is_dardcor_default {
        Color32::from_rgb(42, 8, 69)
    } else {
        composite_over(p.list_hover, p.sidebar)
    };
    let active_bg = if is_dardcor_default {
        p.list_active
    } else {
        let base = composite_over(p.list_active, p.sidebar);
        if base == p.sidebar {
            mix_color(p.sidebar, accent_solid, 0.25)
        } else {
            base
        }
    };
    let open_bg = active_bg;

    let mut visuals = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = p.dark;
    visuals.override_text_color = Some(readable_fg(p.editor, p.text));
    visuals.panel_fill = p.sidebar;
    visuals.window_fill = p.popup_bg;
    visuals.extreme_bg_color = p.editor;
    visuals.faint_bg_color = p.elevated;
    visuals.code_bg_color = p.elevated;
    visuals.window_stroke = Stroke::new(1.0_f32, opaque_color(p.popup_border));
    visuals.window_rounding = Rounding::same(6.0);
    visuals.menu_rounding = Rounding::same(5.0);
    visuals.hyperlink_color = p.accent_bright;
    visuals.selection.bg_fill = p.selection;
    visuals.selection.stroke = Stroke::new(1.0_f32, opaque_color(p.focus_border));
    visuals.text_cursor.stroke = Stroke::new(1.8_f32, p.editor_cursor);

    visuals.widgets.noninteractive.bg_fill = p.editor;
    let base_fg = readable_fg(p.editor, p.text);
    let mut disabled_fade_target = mix_color(visuals.window_fill, base_fg, 0.32);
    if contrast_ratio(
        egui::ecolor::tint_color_towards(base_fg, disabled_fade_target),
        visuals.window_fill,
    ) < 3.5
    {
        disabled_fade_target = base_fg;
    }
    visuals.widgets.noninteractive.weak_bg_fill = disabled_fade_target;
    visuals.widgets.noninteractive.bg_stroke = if p.hc {
        Stroke::new(1.0_f32, opaque_color(p.border))
    } else {
        Stroke::NONE
    };
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, readable_fg(p.editor, p.text));
    visuals.widgets.noninteractive.rounding = Rounding::same(4.0);

    visuals.widgets.inactive.bg_fill = inactive_bg;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, readable_fg(inactive_bg, p.text));
    visuals.widgets.inactive.rounding = Rounding::same(4.0);

    let subtle_hover_stroke = mix_color(opaque_color(p.border), accent_solid, 0.45);
    visuals.widgets.hovered.bg_fill = hovered_bg;
    visuals.widgets.hovered.weak_bg_fill = p.list_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, subtle_hover_stroke);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, readable_fg(hovered_bg, p.text));
    visuals.widgets.hovered.rounding = Rounding::same(4.0);

    visuals.widgets.active.bg_fill = active_bg;
    visuals.widgets.active.weak_bg_fill = p.list_active;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, opaque_color(p.focus_border));
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, readable_fg(active_bg, p.text));
    visuals.widgets.active.rounding = Rounding::same(4.0);

    visuals.widgets.open.bg_fill = open_bg;
    visuals.widgets.open.weak_bg_fill = p.chat_bubble_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, subtle_hover_stroke);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, readable_fg(open_bg, p.text));
    visuals.widgets.open.rounding = Rounding::same(4.0);

    let mut style = Style {
        visuals,
        ..Default::default()
    };
    style.spacing.item_spacing = egui::vec2(5.0, 3.0);
    style.spacing.window_margin = Margin::same(6.0);
    style.spacing.button_padding = egui::vec2(7.0, 3.0);
    style.spacing.scroll.bar_width = 10.0;
    style.spacing.scroll.bar_inner_margin = 2.0;
    style.spacing.scroll.dormant_handle_opacity = 0.45;
    style.spacing.scroll.active_handle_opacity = 0.75;
    style.spacing.scroll.interact_handle_opacity = 0.95;
    style.spacing.scroll.dormant_background_opacity = 0.0;
    style.spacing.scroll.active_background_opacity = 0.12;
    style.spacing.scroll.interact_background_opacity = 0.2;
    ctx.set_style(style);
}

pub fn codicon_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("codicon".into()))
}

fn load_first_font(
    fonts: &mut egui::FontDefinitions,
    key: &str,
    family: egui::FontFamily,
    candidates: &[&str],
    prepend: bool,
) {
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(key.into(), egui::FontData::from_owned(bytes));
            if let Some(fam) = fonts.families.get_mut(&family) {
                if prepend {
                    fam.insert(0, key.into());
                } else {
                    fam.push(key.into());
                }
            }
            break;
        }
    }
}

pub fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "codicon".into(),
        egui::FontData::from_static(include_bytes!("../assets/codicon.ttf")),
    );
    fonts.families.insert(
        egui::FontFamily::Name("codicon".into()),
        vec!["codicon".into()],
    );

    #[cfg(target_os = "windows")]
    {
        load_first_font(
            &mut fonts,
            "system_ui",
            egui::FontFamily::Proportional,
            &[
                "C:\\Windows\\Fonts\\segoeui.ttf",
                "C:\\Windows\\Fonts\\arial.ttf",
            ],
            true,
        );
        load_first_font(
            &mut fonts,
            "system_mono",
            egui::FontFamily::Monospace,
            &[
                "C:\\Windows\\Fonts\\consola.ttf",
                "C:\\Windows\\Fonts\\CascadiaMono.ttf",
                "C:\\Windows\\Fonts\\CascadiaCode.ttf",
            ],
            true,
        );
        if let Ok(sym) = std::fs::read("C:\\Windows\\Fonts\\seguisym.ttf") {
            fonts
                .font_data
                .insert("segoe_sym".into(), egui::FontData::from_owned(sym));
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                fam.push("segoe_sym".into());
            }
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                fam.push("segoe_sym".into());
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        load_first_font(
            &mut fonts,
            "system_ui",
            egui::FontFamily::Proportional,
            &[
                "/System/Library/Fonts/SFNS.ttf",
                "/System/Library/Fonts/SFNSText.ttf",
                "/System/Library/Fonts/HelveticaNeue.ttc",
                "/Library/Fonts/Arial.ttf",
            ],
            true,
        );
        load_first_font(
            &mut fonts,
            "system_mono",
            egui::FontFamily::Monospace,
            &[
                "/System/Library/Fonts/SFNSMono.ttf",
                "/System/Library/Fonts/Menlo.ttc",
                "/System/Library/Fonts/Monaco.ttf",
                "/Library/Fonts/Courier New.ttf",
            ],
            true,
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        load_first_font(
            &mut fonts,
            "system_ui",
            egui::FontFamily::Proportional,
            &[
                "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
                "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            ],
            true,
        );
        load_first_font(
            &mut fonts,
            "system_mono",
            egui::FontFamily::Monospace,
            &[
                "/usr/share/fonts/truetype/ubuntu/UbuntuMono-R.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
                "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
                "/usr/share/fonts/noto/NotoSansMono-Regular.ttf",
            ],
            true,
        );
    }

    if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        fam.push("codicon".into());
    }
    if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        fam.push("codicon".into());
    }
    ctx.set_fonts(fonts);
}

#[derive(Clone, Copy)]
struct SyntaxColors {
    keyword: Color32,
    control: Color32,
    function: Color32,
    type_name: Color32,
    identifier: Color32,
    constant: Color32,
    string: Color32,
    comment: Color32,
    number: Color32,
    punctuation: Color32,
    attribute: Color32,
    tag: Color32,
    macro_name: Color32,
}

impl SyntaxColors {
    fn for_theme(name: &str, dark: bool) -> Self {
        match name {
            "Light 2026" | "2026-light" => Self {
                keyword: Color32::from_rgb(207, 34, 46),
                control: Color32::from_rgb(207, 34, 46),
                function: Color32::from_rgb(130, 80, 223),
                type_name: Color32::from_rgb(5, 80, 174),
                identifier: Color32::from_rgb(36, 41, 47),
                constant: Color32::from_rgb(5, 80, 174),
                string: Color32::from_rgb(10, 48, 105),
                comment: Color32::from_rgb(110, 119, 129),
                number: Color32::from_rgb(9, 134, 88),
                punctuation: Color32::from_rgb(36, 41, 47),
                attribute: Color32::from_rgb(229, 0, 0),
                tag: Color32::from_rgb(17, 99, 41),
                macro_name: Color32::from_rgb(130, 80, 223),
            },
            "Dark 2026" | "2026-dark" => Self {
                keyword: Color32::from_rgb(255, 123, 114),
                control: Color32::from_rgb(255, 123, 114),
                function: Color32::from_rgb(210, 168, 255),
                type_name: Color32::from_rgb(255, 166, 87),
                identifier: Color32::from_rgb(201, 209, 217),
                constant: Color32::from_rgb(121, 192, 255),
                string: Color32::from_rgb(165, 214, 255),
                comment: Color32::from_rgb(139, 148, 158),
                number: Color32::from_rgb(121, 192, 255),
                punctuation: Color32::from_rgb(201, 209, 217),
                attribute: Color32::from_rgb(121, 192, 255),
                tag: Color32::from_rgb(126, 231, 135),
                macro_name: Color32::from_rgb(210, 168, 255),
            },
            "Default High Contrast" | "hc_black" => Self {
                keyword: Color32::from_rgb(86, 156, 214),
                control: Color32::from_rgb(197, 134, 192),
                function: Color32::from_rgb(220, 220, 170),
                type_name: Color32::from_rgb(78, 201, 176),
                identifier: Color32::from_rgb(156, 220, 254),
                constant: Color32::from_rgb(79, 193, 255),
                string: Color32::from_rgb(206, 145, 120),
                comment: Color32::from_rgb(124, 166, 104),
                number: Color32::from_rgb(181, 206, 168),
                punctuation: Color32::WHITE,
                attribute: Color32::from_rgb(156, 220, 254),
                tag: Color32::from_rgb(86, 156, 214),
                macro_name: Color32::from_rgb(197, 134, 192),
            },
            "Default High Contrast Light" | "hc_light" => Self {
                keyword: Color32::from_rgb(15, 74, 133),
                control: Color32::from_rgb(181, 32, 13),
                function: Color32::from_rgb(94, 44, 188),
                type_name: Color32::from_rgb(24, 94, 115),
                identifier: Color32::from_rgb(15, 74, 133),
                constant: Color32::from_rgb(15, 74, 133),
                string: Color32::from_rgb(9, 109, 72),
                comment: Color32::from_rgb(81, 81, 81),
                number: Color32::from_rgb(9, 109, 72),
                punctuation: Color32::from_rgb(41, 41, 41),
                attribute: Color32::from_rgb(181, 32, 13),
                tag: Color32::from_rgb(15, 74, 133),
                macro_name: Color32::from_rgb(181, 32, 13),
            },
            "Monokai" => Self {
                keyword: Color32::from_rgb(249, 38, 114),
                control: Color32::from_rgb(249, 38, 114),
                function: Color32::from_rgb(166, 226, 46),
                type_name: Color32::from_rgb(102, 217, 239),
                identifier: Color32::from_rgb(248, 248, 242),
                constant: Color32::from_rgb(174, 129, 255),
                string: Color32::from_rgb(230, 219, 116),
                comment: Color32::from_rgb(136, 132, 111),
                number: Color32::from_rgb(174, 129, 255),
                punctuation: Color32::from_rgb(248, 248, 242),
                attribute: Color32::from_rgb(166, 226, 46),
                tag: Color32::from_rgb(249, 38, 114),
                macro_name: Color32::from_rgb(166, 226, 46),
            },
            "Monokai Dimmed" => Self {
                keyword: Color32::from_rgb(103, 104, 103),
                control: Color32::from_rgb(152, 114, 162),
                function: Color32::from_rgb(206, 103, 0),
                type_name: Color32::from_rgb(155, 133, 157),
                identifier: Color32::from_rgb(197, 200, 198),
                constant: Color32::from_rgb(128, 128, 255),
                string: Color32::from_rgb(154, 168, 58),
                comment: Color32::from_rgb(154, 155, 153),
                number: Color32::from_rgb(96, 137, 180),
                punctuation: Color32::from_rgb(197, 200, 198),
                attribute: Color32::from_rgb(155, 133, 157),
                tag: Color32::from_rgb(96, 137, 180),
                macro_name: Color32::from_rgb(206, 103, 0),
            },
            "Solarized Dark" => Self {
                keyword: Color32::from_rgb(133, 153, 0),
                control: Color32::from_rgb(133, 153, 0),
                function: Color32::from_rgb(38, 139, 210),
                type_name: Color32::from_rgb(181, 137, 0),
                identifier: Color32::from_rgb(131, 148, 150),
                constant: Color32::from_rgb(42, 161, 152),
                string: Color32::from_rgb(42, 161, 152),
                comment: Color32::from_rgb(88, 110, 117),
                number: Color32::from_rgb(211, 54, 130),
                punctuation: Color32::from_rgb(131, 148, 150),
                attribute: Color32::from_rgb(147, 161, 161),
                tag: Color32::from_rgb(38, 139, 210),
                macro_name: Color32::from_rgb(203, 75, 22),
            },
            "Solarized Light" => Self {
                keyword: Color32::from_rgb(133, 153, 0),
                control: Color32::from_rgb(133, 153, 0),
                function: Color32::from_rgb(38, 139, 210),
                type_name: Color32::from_rgb(181, 137, 0),
                identifier: Color32::from_rgb(101, 123, 131),
                constant: Color32::from_rgb(42, 161, 152),
                string: Color32::from_rgb(42, 161, 152),
                comment: Color32::from_rgb(147, 161, 161),
                number: Color32::from_rgb(211, 54, 130),
                punctuation: Color32::from_rgb(101, 123, 131),
                attribute: Color32::from_rgb(88, 110, 117),
                tag: Color32::from_rgb(38, 139, 210),
                macro_name: Color32::from_rgb(203, 75, 22),
            },
            "Quiet Light" => Self {
                keyword: Color32::from_rgb(75, 131, 205),
                control: Color32::from_rgb(75, 131, 205),
                function: Color32::from_rgb(170, 55, 49),
                type_name: Color32::from_rgb(122, 62, 157),
                identifier: Color32::from_rgb(51, 51, 51),
                constant: Color32::from_rgb(156, 93, 39),
                string: Color32::from_rgb(68, 140, 39),
                comment: Color32::from_rgb(170, 170, 170),
                number: Color32::from_rgb(156, 93, 39),
                punctuation: Color32::from_rgb(119, 119, 119),
                attribute: Color32::from_rgb(156, 93, 39),
                tag: Color32::from_rgb(75, 131, 205),
                macro_name: Color32::from_rgb(122, 62, 157),
            },
            "Abyss" => Self {
                keyword: Color32::from_rgb(34, 85, 136),
                control: Color32::from_rgb(34, 85, 136),
                function: Color32::from_rgb(221, 187, 136),
                type_name: Color32::from_rgb(255, 235, 181),
                identifier: Color32::from_rgb(102, 136, 204),
                constant: Color32::from_rgb(242, 128, 208),
                string: Color32::from_rgb(34, 170, 68),
                comment: Color32::from_rgb(56, 72, 135),
                number: Color32::from_rgb(242, 128, 208),
                punctuation: Color32::from_rgb(102, 136, 204),
                attribute: Color32::from_rgb(221, 187, 136),
                tag: Color32::from_rgb(34, 85, 136),
                macro_name: Color32::from_rgb(153, 102, 184),
            },
            "Kimbie Dark" => Self {
                keyword: Color32::from_rgb(152, 103, 106),
                control: Color32::from_rgb(152, 103, 106),
                function: Color32::from_rgb(138, 177, 176),
                type_name: Color32::from_rgb(240, 100, 49),
                identifier: Color32::from_rgb(211, 175, 134),
                constant: Color32::from_rgb(247, 154, 50),
                string: Color32::from_rgb(136, 155, 74),
                comment: Color32::from_rgb(165, 122, 76),
                number: Color32::from_rgb(247, 154, 50),
                punctuation: Color32::from_rgb(211, 175, 134),
                attribute: Color32::from_rgb(247, 154, 50),
                tag: Color32::from_rgb(220, 57, 88),
                macro_name: Color32::from_rgb(126, 96, 44),
            },
            "Red" => Self {
                keyword: Color32::from_rgb(241, 39, 39),
                control: Color32::from_rgb(255, 98, 98),
                function: Color32::from_rgb(255, 180, 84),
                type_name: Color32::from_rgb(254, 199, 88),
                identifier: Color32::from_rgb(248, 248, 248),
                constant: Color32::from_rgb(153, 70, 70),
                string: Color32::from_rgb(205, 141, 141),
                comment: Color32::from_rgb(231, 192, 192),
                number: Color32::from_rgb(255, 98, 98),
                punctuation: Color32::from_rgb(248, 248, 248),
                attribute: Color32::from_rgb(255, 180, 84),
                tag: Color32::from_rgb(236, 13, 30),
                macro_name: Color32::from_rgb(255, 180, 84),
            },
            "Tomorrow Night Blue" => Self {
                keyword: Color32::from_rgb(235, 187, 255),
                control: Color32::from_rgb(235, 187, 255),
                function: Color32::from_rgb(187, 218, 255),
                type_name: Color32::from_rgb(255, 238, 173),
                identifier: Color32::WHITE,
                constant: Color32::from_rgb(255, 197, 143),
                string: Color32::from_rgb(209, 241, 169),
                comment: Color32::from_rgb(114, 133, 183),
                number: Color32::from_rgb(255, 197, 143),
                punctuation: Color32::WHITE,
                attribute: Color32::from_rgb(255, 197, 143),
                tag: Color32::from_rgb(255, 157, 164),
                macro_name: Color32::from_rgb(187, 218, 255),
            },
            _ if dark => Self {
                keyword: Color32::from_rgb(86, 156, 214),
                control: Color32::from_rgb(197, 134, 192),
                function: Color32::from_rgb(220, 220, 170),
                type_name: Color32::from_rgb(78, 201, 176),
                identifier: Color32::from_rgb(156, 220, 254),
                constant: Color32::from_rgb(79, 193, 255),
                string: Color32::from_rgb(206, 145, 120),
                comment: Color32::from_rgb(106, 153, 85),
                number: Color32::from_rgb(181, 206, 168),
                punctuation: Color32::from_rgb(212, 212, 212),
                attribute: Color32::from_rgb(156, 220, 254),
                tag: Color32::from_rgb(86, 156, 214),
                macro_name: Color32::from_rgb(197, 134, 192),
            },
            _ => Self {
                keyword: Color32::from_rgb(0, 0, 255),
                control: Color32::from_rgb(175, 0, 219),
                function: Color32::from_rgb(121, 94, 38),
                type_name: Color32::from_rgb(38, 127, 153),
                identifier: Color32::from_rgb(0, 16, 128),
                constant: Color32::from_rgb(0, 112, 193),
                string: Color32::from_rgb(163, 21, 21),
                comment: Color32::from_rgb(0, 128, 0),
                number: Color32::from_rgb(9, 134, 88),
                punctuation: Color32::from_rgb(0, 0, 0),
                attribute: Color32::from_rgb(229, 0, 0),
                tag: Color32::from_rgb(128, 0, 0),
                macro_name: Color32::from_rgb(175, 0, 219),
            },
        }
    }

    #[allow(dead_code)]
    fn for_mode(dark: bool) -> Self {
        Self::for_theme("", dark)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SyntaxLang {
    Rust,
    TypeScript,
    Json,
    Toml,
    Python,
    Go,
    Cpp,
    Java,
    CSharp,
    HtmlXml,
    Css,
    Sql,
    Shell,
    Batch,
    Yaml,
    Markdown,
    Dockerfile,
    Plain,
}

fn detect_lang(ext: &str) -> SyntaxLang {
    let norm = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    match norm.as_str() {
        "rs" | "rust" => SyntaxLang::Rust,
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "typescript"
        | "typescriptreact" | "typescript jsx" | "javascript" | "javascriptreact"
        | "javascript jsx" => SyntaxLang::TypeScript,
        "json" | "jsonc" | "jsonl" | "json lines" => SyntaxLang::Json,
        "toml" => SyntaxLang::Toml,
        "py" | "pyi" | "pyw" | "python" => SyntaxLang::Python,
        "go" | "golang" => SyntaxLang::Go,
        "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "c++" | "cuda-cpp" | "cu"
        | "cuh" => SyntaxLang::Cpp,
        "java" => SyntaxLang::Java,
        "cs" | "csx" | "csharp" | "c#" => SyntaxLang::CSharp,
        "html" | "htm" | "xml" | "svg" | "xhtml" | "xaml" | "csproj" | "plist" => {
            SyntaxLang::HtmlXml
        }
        "css" | "scss" | "sass" | "less" => SyntaxLang::Css,
        "sql" | "dsql" | "ms sql" => SyntaxLang::Sql,
        "sh" | "bash" | "zsh" | "fish" | "ksh" | "ps1" | "psm1" | "psd1" | "powershell"
        | "shellscript" | "shell script" => SyntaxLang::Shell,
        "bat" | "cmd" | "batch" => SyntaxLang::Batch,
        "yml" | "yaml" => SyntaxLang::Yaml,
        "md" | "markdown" | "mdx" | "mdown" => SyntaxLang::Markdown,
        "dockerfile" | "containerfile" | "docker" => SyntaxLang::Dockerfile,
        _ => SyntaxLang::Plain,
    }
}

struct LexState {
    block_comment_depth: usize,
    multiline_quote: Option<u8>,
    in_html_comment: bool,
    in_md_fence: bool,
    bracket_depth: usize,
    dark: bool,
}

impl LexState {
    fn new(dark: bool) -> Self {
        Self {
            block_comment_depth: 0,
            multiline_quote: None,
            in_html_comment: false,
            in_md_fence: false,
            bracket_depth: 0,
            dark,
        }
    }
}

fn bracket_pair_colors(dark: bool) -> [Color32; 4] {
    if dark {
        [
            Color32::from_rgb(255, 215, 0),
            Color32::from_rgb(218, 112, 214),
            Color32::from_rgb(23, 159, 255),
            Color32::from_rgb(46, 204, 113),
        ]
    } else {
        [
            Color32::from_rgb(184, 134, 11),
            Color32::from_rgb(142, 68, 173),
            Color32::from_rgb(4, 81, 165),
            Color32::from_rgb(17, 122, 101),
        ]
    }
}

fn unmatched_bracket_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(241, 76, 76)
    } else {
        Color32::from_rgb(205, 49, 49)
    }
}

struct SpanBuilder<'a> {
    job: &'a mut LayoutJob,
    font: FontId,
    underline: Stroke,
    pending_text: String,
    pending_color: Color32,
    pending_italic: bool,
    has_pending: bool,
}

impl<'a> SpanBuilder<'a> {
    fn new(job: &'a mut LayoutJob, font: FontId, underline: Stroke) -> Self {
        Self {
            job,
            font,
            underline,
            pending_text: String::new(),
            pending_color: Color32::TRANSPARENT,
            pending_italic: false,
            has_pending: false,
        }
    }

    fn push(&mut self, slice: &str, color: Color32, italic: bool) {
        if slice.is_empty() {
            return;
        }
        if self.has_pending && self.pending_color == color && self.pending_italic == italic {
            self.pending_text.push_str(slice);
            return;
        }
        self.flush();
        self.pending_text.push_str(slice);
        self.pending_color = color;
        self.pending_italic = italic;
        self.has_pending = true;
    }

    fn flush(&mut self) {
        if !self.has_pending || self.pending_text.is_empty() {
            return;
        }
        let mut fmt = TextFormat::simple(self.font.clone(), self.pending_color);
        fmt.italics = self.pending_italic;
        fmt.underline = self.underline;
        self.job.append(&self.pending_text, 0.0, fmt);
        self.pending_text.clear();
        self.has_pending = false;
    }
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn next_char_len(s: &str, idx: usize) -> usize {
    s[idx..].chars().next().map_or(1, char::len_utf8)
}

fn scan_quoted(line: &str, start: usize, quote: u8) -> usize {
    let bytes = line.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 1 + next_char_len(line, i + 1);
            continue;
        }
        if bytes[i] == quote {
            return i + 1;
        }
        i += next_char_len(line, i);
    }
    bytes.len()
}

fn scan_number(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    if bytes[i] == b'0'
        && i + 1 < bytes.len()
        && matches!(bytes[i + 1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O')
    {
        i += 2;
        while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
            i += 1;
        }
        return i;
    }
    while i < bytes.len()
        && (bytes[i].is_ascii_digit()
            || bytes[i] == b'_'
            || (bytes[i] == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)))
    {
        i += 1;
    }
    if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
        i += 1;
        if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
            i += 1;
        }
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
            i += 1;
        }
    }
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    i
}

fn classify_word(
    lang: SyntaxLang,
    word: &str,
    followed_by_paren: bool,
    followed_by_bang: bool,
    c: &SyntaxColors,
) -> Color32 {
    if lang == SyntaxLang::Sql {
        let up = word.to_ascii_uppercase();
        if matches!(
            up.as_str(),
            "SELECT"
                | "FROM"
                | "WHERE"
                | "INSERT"
                | "INTO"
                | "VALUES"
                | "UPDATE"
                | "SET"
                | "DELETE"
                | "CREATE"
                | "TABLE"
                | "INDEX"
                | "VIEW"
                | "ALTER"
                | "DROP"
                | "JOIN"
                | "LEFT"
                | "RIGHT"
                | "INNER"
                | "OUTER"
                | "FULL"
                | "CROSS"
                | "ON"
                | "GROUP"
                | "ORDER"
                | "BY"
                | "HAVING"
                | "LIMIT"
                | "OFFSET"
                | "AS"
                | "AND"
                | "OR"
                | "NOT"
                | "NULL"
                | "IS"
                | "IN"
                | "EXISTS"
                | "PRIMARY"
                | "KEY"
                | "FOREIGN"
                | "REFERENCES"
                | "DISTINCT"
                | "UNION"
                | "ALL"
                | "BEGIN"
                | "COMMIT"
                | "ROLLBACK"
                | "DEFAULT"
                | "CONSTRAINT"
                | "UNIQUE"
                | "CHECK"
                | "TRIGGER"
                | "FUNCTION"
                | "RETURNS"
                | "DECLARE"
                | "GRANT"
                | "REVOKE"
                | "POLICY"
                | "USING"
                | "TRUE"
                | "FALSE"
        ) {
            return c.keyword;
        }
        if matches!(
            up.as_str(),
            "CASE" | "WHEN" | "THEN" | "ELSE" | "END" | "IF" | "RETURN"
        ) {
            return c.control;
        }
        if matches!(
            up.as_str(),
            "INT"
                | "INTEGER"
                | "BIGINT"
                | "SMALLINT"
                | "TEXT"
                | "VARCHAR"
                | "CHAR"
                | "BOOLEAN"
                | "BOOL"
                | "TIMESTAMP"
                | "TIMESTAMPTZ"
                | "DATE"
                | "UUID"
                | "JSON"
                | "JSONB"
                | "FLOAT"
                | "DOUBLE"
                | "NUMERIC"
                | "DECIMAL"
                | "BYTEA"
                | "SERIAL"
        ) {
            return c.type_name;
        }
        if followed_by_paren {
            return c.function;
        }
        return c.identifier;
    }

    let is_control = match lang {
        SyntaxLang::Rust => matches!(
            word,
            "if" | "else"
                | "match"
                | "for"
                | "in"
                | "while"
                | "loop"
                | "break"
                | "continue"
                | "return"
                | "await"
                | "as"
                | "yield"
                | "try"
        ),
        SyntaxLang::TypeScript => matches!(
            word,
            "if" | "else"
                | "switch"
                | "case"
                | "default"
                | "for"
                | "of"
                | "in"
                | "while"
                | "do"
                | "break"
                | "continue"
                | "return"
                | "try"
                | "catch"
                | "finally"
                | "throw"
                | "await"
                | "yield"
                | "import"
                | "export"
                | "from"
                | "as"
        ),
        SyntaxLang::Python => matches!(
            word,
            "if" | "elif"
                | "else"
                | "for"
                | "in"
                | "while"
                | "try"
                | "except"
                | "finally"
                | "raise"
                | "return"
                | "yield"
                | "with"
                | "as"
                | "import"
                | "from"
                | "pass"
                | "break"
                | "continue"
                | "await"
                | "match"
                | "case"
                | "assert"
        ),
        SyntaxLang::Go => matches!(
            word,
            "if" | "else"
                | "for"
                | "range"
                | "switch"
                | "case"
                | "default"
                | "select"
                | "go"
                | "defer"
                | "return"
                | "break"
                | "continue"
                | "goto"
                | "fallthrough"
                | "import"
        ),
        SyntaxLang::Cpp | SyntaxLang::Java | SyntaxLang::CSharp => matches!(
            word,
            "if" | "else"
                | "for"
                | "foreach"
                | "while"
                | "do"
                | "switch"
                | "case"
                | "default"
                | "return"
                | "break"
                | "continue"
                | "goto"
                | "try"
                | "catch"
                | "finally"
                | "throw"
                | "yield"
                | "await"
                | "using"
                | "import"
                | "new"
                | "delete"
        ),
        SyntaxLang::Shell => matches!(
            word,
            "if" | "then"
                | "else"
                | "elif"
                | "fi"
                | "for"
                | "do"
                | "done"
                | "while"
                | "until"
                | "case"
                | "esac"
                | "in"
                | "return"
                | "exit"
                | "break"
                | "continue"
                | "foreach"
                | "switch"
                | "try"
                | "catch"
                | "finally"
                | "throw"
        ),
        SyntaxLang::Batch => {
            let up = word.to_ascii_uppercase();
            matches!(
                up.as_str(),
                "IF" | "ELSE" | "FOR" | "IN" | "DO" | "GOTO" | "CALL" | "EXIT"
            )
        }
        _ => false,
    };
    if is_control {
        return c.control;
    }

    let is_keyword = match lang {
        SyntaxLang::Rust => matches!(
            word,
            "fn" | "let"
                | "mut"
                | "pub"
                | "struct"
                | "enum"
                | "trait"
                | "impl"
                | "type"
                | "const"
                | "static"
                | "mod"
                | "use"
                | "crate"
                | "self"
                | "Self"
                | "super"
                | "where"
                | "async"
                | "unsafe"
                | "extern"
                | "ref"
                | "move"
                | "dyn"
                | "true"
                | "false"
                | "union"
        ),
        SyntaxLang::TypeScript => matches!(
            word,
            "const"
                | "let"
                | "var"
                | "function"
                | "class"
                | "interface"
                | "type"
                | "enum"
                | "namespace"
                | "extends"
                | "implements"
                | "new"
                | "this"
                | "super"
                | "async"
                | "typeof"
                | "keyof"
                | "readonly"
                | "public"
                | "private"
                | "protected"
                | "static"
                | "abstract"
                | "declare"
                | "true"
                | "false"
                | "null"
                | "undefined"
                | "void"
                | "delete"
                | "instanceof"
                | "get"
                | "set"
                | "satisfies"
        ),
        SyntaxLang::Python => matches!(
            word,
            "def"
                | "class"
                | "lambda"
                | "async"
                | "None"
                | "True"
                | "False"
                | "and"
                | "or"
                | "not"
                | "is"
                | "global"
                | "nonlocal"
                | "del"
                | "self"
                | "cls"
        ),
        SyntaxLang::Go => matches!(
            word,
            "func"
                | "var"
                | "const"
                | "type"
                | "struct"
                | "interface"
                | "map"
                | "chan"
                | "package"
                | "true"
                | "false"
                | "nil"
                | "iota"
        ),
        SyntaxLang::Cpp => matches!(
            word,
            "auto"
                | "const"
                | "constexpr"
                | "consteval"
                | "static"
                | "extern"
                | "struct"
                | "class"
                | "enum"
                | "union"
                | "template"
                | "typename"
                | "namespace"
                | "virtual"
                | "override"
                | "final"
                | "public"
                | "private"
                | "protected"
                | "inline"
                | "explicit"
                | "friend"
                | "operator"
                | "sizeof"
                | "alignof"
                | "decltype"
                | "noexcept"
                | "mutable"
                | "volatile"
                | "typedef"
                | "this"
                | "true"
                | "false"
                | "nullptr"
                | "NULL"
        ),
        SyntaxLang::Java => matches!(
            word,
            "class"
                | "interface"
                | "enum"
                | "record"
                | "extends"
                | "implements"
                | "package"
                | "public"
                | "private"
                | "protected"
                | "static"
                | "final"
                | "abstract"
                | "synchronized"
                | "volatile"
                | "transient"
                | "native"
                | "this"
                | "super"
                | "void"
                | "true"
                | "false"
                | "null"
                | "instanceof"
                | "var"
                | "sealed"
        ),
        SyntaxLang::CSharp => matches!(
            word,
            "class"
                | "struct"
                | "interface"
                | "enum"
                | "record"
                | "namespace"
                | "public"
                | "private"
                | "protected"
                | "internal"
                | "static"
                | "readonly"
                | "const"
                | "virtual"
                | "override"
                | "abstract"
                | "sealed"
                | "partial"
                | "async"
                | "ref"
                | "out"
                | "in"
                | "params"
                | "this"
                | "base"
                | "var"
                | "void"
                | "true"
                | "false"
                | "null"
                | "is"
                | "as"
                | "typeof"
                | "nameof"
                | "sizeof"
                | "delegate"
                | "event"
        ),
        SyntaxLang::Shell => matches!(
            word,
            "function"
                | "export"
                | "local"
                | "readonly"
                | "declare"
                | "set"
                | "unset"
                | "param"
                | "begin"
                | "process"
                | "end"
                | "true"
                | "false"
                | "echo"
                | "cd"
                | "pwd"
                | "source"
        ),
        SyntaxLang::Batch => {
            let up = word.to_ascii_uppercase();
            matches!(
                up.as_str(),
                "ECHO"
                    | "SET"
                    | "SETLOCAL"
                    | "ENDLOCAL"
                    | "OFF"
                    | "ON"
                    | "NOT"
                    | "EXIST"
                    | "DEFINED"
                    | "CD"
                    | "DIR"
                    | "COPY"
                    | "DEL"
                    | "MKDIR"
                    | "RMDIR"
            )
        }
        SyntaxLang::Json | SyntaxLang::Toml | SyntaxLang::Yaml => {
            matches!(word, "true" | "false" | "null" | "True" | "False" | "NULL")
        }
        _ => false,
    };
    if is_keyword {
        return c.keyword;
    }

    let is_builtin_type = match lang {
        SyntaxLang::Rust => matches!(
            word,
            "bool"
                | "char"
                | "str"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
                | "f32"
                | "f64"
                | "String"
                | "Vec"
                | "Option"
                | "Result"
                | "Box"
                | "Arc"
                | "Rc"
                | "HashMap"
                | "HashSet"
                | "Path"
                | "PathBuf"
                | "Some"
                | "None"
                | "Ok"
                | "Err"
        ),
        SyntaxLang::TypeScript => matches!(
            word,
            "string"
                | "number"
                | "boolean"
                | "bigint"
                | "symbol"
                | "object"
                | "any"
                | "unknown"
                | "never"
                | "Promise"
                | "Array"
                | "Record"
                | "Map"
                | "Set"
                | "Partial"
                | "Omit"
                | "Pick"
                | "Date"
                | "RegExp"
                | "Error"
                | "HTMLElement"
        ),
        SyntaxLang::Python => matches!(
            word,
            "int"
                | "str"
                | "float"
                | "bool"
                | "list"
                | "dict"
                | "set"
                | "tuple"
                | "bytes"
                | "object"
                | "Any"
                | "Optional"
                | "List"
                | "Dict"
                | "Tuple"
                | "Union"
        ),
        SyntaxLang::Go => matches!(
            word,
            "int"
                | "int8"
                | "int16"
                | "int32"
                | "int64"
                | "uint"
                | "uint8"
                | "uint16"
                | "uint32"
                | "uint64"
                | "uintptr"
                | "float32"
                | "float64"
                | "complex64"
                | "complex128"
                | "string"
                | "bool"
                | "byte"
                | "rune"
                | "error"
                | "any"
        ),
        SyntaxLang::Cpp => matches!(
            word,
            "void"
                | "bool"
                | "char"
                | "short"
                | "int"
                | "long"
                | "float"
                | "double"
                | "signed"
                | "unsigned"
                | "size_t"
                | "ssize_t"
                | "int8_t"
                | "int16_t"
                | "int32_t"
                | "int64_t"
                | "uint8_t"
                | "uint16_t"
                | "uint32_t"
                | "uint64_t"
                | "string"
                | "vector"
        ),
        SyntaxLang::Java | SyntaxLang::CSharp => matches!(
            word,
            "int"
                | "long"
                | "short"
                | "byte"
                | "char"
                | "float"
                | "double"
                | "boolean"
                | "bool"
                | "decimal"
                | "string"
                | "object"
                | "String"
                | "Integer"
                | "List"
                | "Map"
                | "Task"
        ),
        _ => false,
    };
    if is_builtin_type {
        return c.type_name;
    }

    if lang == SyntaxLang::Rust && followed_by_bang {
        return c.macro_name;
    }
    if followed_by_paren {
        return c.function;
    }
    if word.len() >= 2
        && word
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && word.bytes().any(|b| b.is_ascii_uppercase())
    {
        return c.constant;
    }
    if word.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
        && word.bytes().any(|b| b.is_ascii_lowercase())
    {
        return c.type_name;
    }
    c.identifier
}

fn highlight_code_line(
    line: &str,
    lang: SyntaxLang,
    state: &mut LexState,
    c: &SyntaxColors,
    out: &mut SpanBuilder<'_>,
) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    if lang == SyntaxLang::Markdown {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            state.in_md_fence = !state.in_md_fence;
            out.push(line, c.string, false);
            return;
        }
        if state.in_md_fence {
            out.push(line, c.string, false);
            return;
        }
        if trimmed.starts_with('#') {
            out.push(line, c.keyword, false);
            return;
        }
        if trimmed.starts_with('>') {
            out.push(line, c.comment, true);
            return;
        }
        while i < len {
            if bytes[i] == b'`' {
                let end = scan_quoted(line, i, b'`');
                out.push(&line[i..end], c.string, false);
                i = end;
            } else if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'*' {
                if let Some(rel) = line[i + 2..].find("**") {
                    let end = i + 2 + rel + 2;
                    out.push(&line[i..end], c.keyword, false);
                    i = end;
                } else {
                    out.push(&line[i..i + 2], c.punctuation, false);
                    i += 2;
                }
            } else if bytes[i] == b'[' {
                if let Some(close_b) = line[i..].find(']') {
                    let b_end = i + close_b + 1;
                    out.push(&line[i..b_end], c.identifier, false);
                    i = b_end;
                    if i < len && bytes[i] == b'(' {
                        if let Some(close_p) = line[i..].find(')') {
                            let p_end = i + close_p + 1;
                            out.push(&line[i..p_end], c.type_name, false);
                            i = p_end;
                        }
                    }
                } else {
                    out.push(&line[i..i + 1], c.punctuation, false);
                    i += 1;
                }
            } else {
                let step = next_char_len(line, i);
                out.push(&line[i..i + step], c.punctuation, false);
                i += step;
            }
        }
        return;
    }

    if lang == SyntaxLang::Dockerfile {
        let trimmed_start = bytes
            .iter()
            .position(|b| !b.is_ascii_whitespace())
            .unwrap_or(len);
        if trimmed_start < len && bytes[trimmed_start] == b'#' {
            out.push(line, c.comment, true);
            return;
        }
        if trimmed_start > 0 {
            out.push(&line[..trimmed_start], c.punctuation, false);
            i = trimmed_start;
        }
        if i < len && is_ident_start(bytes[i]) {
            let start = i;
            while i < len && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];
            let up = word.to_ascii_uppercase();
            let col = if matches!(
                up.as_str(),
                "FROM"
                    | "RUN"
                    | "CMD"
                    | "LABEL"
                    | "EXPOSE"
                    | "ENV"
                    | "ADD"
                    | "COPY"
                    | "ENTRYPOINT"
                    | "VOLUME"
                    | "USER"
                    | "WORKDIR"
                    | "ARG"
                    | "ONBUILD"
                    | "STOPSIGNAL"
                    | "HEALTHCHECK"
                    | "SHELL"
            ) {
                c.control
            } else {
                c.identifier
            };
            out.push(word, col, false);
        }
        while i < len {
            if bytes[i] == b'#' {
                out.push(&line[i..], c.comment, true);
                return;
            }
            if bytes[i] == b'"' || bytes[i] == b'\'' {
                let end = scan_quoted(line, i, bytes[i]);
                out.push(&line[i..end], c.string, false);
                i = end;
            } else if bytes[i] == b'$' {
                let start = i;
                i += 1;
                if i < len && bytes[i] == b'{' {
                    while i < len && bytes[i] != b'}' {
                        i += next_char_len(line, i);
                    }
                    if i < len {
                        i += 1;
                    }
                } else {
                    while i < len && is_ident_continue(bytes[i]) {
                        i += 1;
                    }
                }
                out.push(&line[start..i], c.identifier, false);
            } else {
                let step = next_char_len(line, i);
                out.push(&line[i..i + step], c.punctuation, false);
                i += step;
            }
        }
        return;
    }

    if lang == SyntaxLang::HtmlXml {
        while i < len {
            if state.in_html_comment {
                if let Some(pos) = line[i..].find("-->") {
                    let end = i + pos + 3;
                    out.push(&line[i..end], c.comment, true);
                    state.in_html_comment = false;
                    i = end;
                } else {
                    out.push(&line[i..], c.comment, true);
                    return;
                }
                continue;
            }
            if line[i..].starts_with("<!--") {
                state.in_html_comment = true;
                out.push(&line[i..i + 4], c.comment, true);
                i += 4;
                continue;
            }
            if bytes[i] == b'<' {
                let start = i;
                i += 1;
                if i < len && matches!(bytes[i], b'/' | b'!' | b'?') {
                    i += 1;
                }
                out.push(&line[start..i], c.punctuation, false);
                let tag_start = i;
                while i < len && (is_ident_continue(bytes[i]) || matches!(bytes[i], b'-' | b':')) {
                    i += 1;
                }
                if i > tag_start {
                    out.push(&line[tag_start..i], c.tag, false);
                }
                while i < len && bytes[i] != b'>' {
                    if bytes[i] == b'"' || bytes[i] == b'\'' {
                        let end = scan_quoted(line, i, bytes[i]);
                        out.push(&line[i..end], c.string, false);
                        i = end;
                    } else if is_ident_start(bytes[i]) {
                        let a_start = i;
                        while i < len
                            && (is_ident_continue(bytes[i]) || matches!(bytes[i], b'-' | b':'))
                        {
                            i += 1;
                        }
                        out.push(&line[a_start..i], c.attribute, false);
                    } else {
                        let step = next_char_len(line, i);
                        out.push(&line[i..i + step], c.punctuation, false);
                        i += step;
                    }
                }
                if i < len && bytes[i] == b'>' {
                    out.push(">", c.punctuation, false);
                    i += 1;
                }
                continue;
            }
            let step = next_char_len(line, i);
            out.push(&line[i..i + step], c.punctuation, false);
            i += step;
        }
        return;
    }

    if lang == SyntaxLang::Toml || lang == SyntaxLang::Yaml {
        let trimmed_pos = bytes
            .iter()
            .position(|b| !b.is_ascii_whitespace())
            .unwrap_or(len);
        if trimmed_pos < len && bytes[trimmed_pos] == b'#' {
            out.push(line, c.comment, true);
            return;
        }
        if lang == SyntaxLang::Toml && trimmed_pos < len && bytes[trimmed_pos] == b'[' {
            let end = line[trimmed_pos..]
                .find('#')
                .map_or(len, |p| trimmed_pos + p);
            out.push(&line[..end], c.type_name, false);
            if end < len {
                out.push(&line[end..], c.comment, true);
            }
            return;
        }
        let sep = if lang == SyntaxLang::Toml { b'=' } else { b':' };
        if let Some(eq_rel) = bytes[trimmed_pos..].iter().position(|&b| b == sep) {
            let eq_pos = trimmed_pos + eq_rel;
            let key_part = &line[trimmed_pos..eq_pos];
            if !key_part.contains('"') && !key_part.contains('\'') && !key_part.contains('#') {
                if trimmed_pos > 0 {
                    out.push(&line[..trimmed_pos], c.punctuation, false);
                }
                if lang == SyntaxLang::Yaml && key_part.starts_with("- ") {
                    out.push("- ", c.punctuation, false);
                    out.push(&key_part[2..], c.identifier, false);
                } else {
                    out.push(key_part, c.identifier, false);
                }
                out.push(&line[eq_pos..eq_pos + 1], c.punctuation, false);
                i = eq_pos + 1;
            }
        }
    }

    if lang == SyntaxLang::Cpp {
        let trimmed_pos = bytes
            .iter()
            .position(|b| !b.is_ascii_whitespace())
            .unwrap_or(len);
        if trimmed_pos < len && bytes[trimmed_pos] == b'#' {
            if trimmed_pos > 0 {
                out.push(&line[..trimmed_pos], c.punctuation, false);
            }
            let mut end = trimmed_pos + 1;
            while end < len && bytes[end].is_ascii_alphabetic() {
                end += 1;
            }
            out.push(&line[trimmed_pos..end], c.macro_name, false);
            i = end;
        }
    }

    if lang == SyntaxLang::Batch {
        let trimmed = line.trim_start();
        if trimmed.starts_with("::")
            || trimmed
                .get(..3)
                .is_some_and(|p| p.eq_ignore_ascii_case("REM"))
                && trimmed
                    .as_bytes()
                    .get(3)
                    .is_none_or(u8::is_ascii_whitespace)
        {
            out.push(line, c.comment, true);
            return;
        }
    }

    let supports_c_comments = matches!(
        lang,
        SyntaxLang::Rust
            | SyntaxLang::TypeScript
            | SyntaxLang::Json
            | SyntaxLang::Go
            | SyntaxLang::Cpp
            | SyntaxLang::Java
            | SyntaxLang::CSharp
            | SyntaxLang::Css
    );
    let supports_block_comments = supports_c_comments || lang == SyntaxLang::Sql;
    let supports_hash_comments = matches!(
        lang,
        SyntaxLang::Python | SyntaxLang::Toml | SyntaxLang::Yaml | SyntaxLang::Shell
    );

    while i < len {
        if state.block_comment_depth > 0 {
            let start = i;
            while i < len {
                if lang == SyntaxLang::Rust && bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    state.block_comment_depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    state.block_comment_depth -= 1;
                    i += 2;
                    if state.block_comment_depth == 0 {
                        break;
                    }
                } else {
                    i += next_char_len(line, i);
                }
            }
            out.push(&line[start..i], c.comment, true);
            continue;
        }

        if let Some(q) = state.multiline_quote {
            let start = i;
            let triple = lang == SyntaxLang::Python || lang == SyntaxLang::Toml;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 1 + next_char_len(line, i + 1);
                    continue;
                }
                if triple {
                    if i + 2 < len && bytes[i] == q && bytes[i + 1] == q && bytes[i + 2] == q {
                        i += 3;
                        state.multiline_quote = None;
                        break;
                    }
                } else if bytes[i] == q {
                    i += 1;
                    state.multiline_quote = None;
                    break;
                }
                i += next_char_len(line, i);
            }
            out.push(&line[start..i], c.string, false);
            continue;
        }

        if supports_c_comments && bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            out.push(&line[i..], c.comment, true);
            return;
        }
        if supports_block_comments && bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
            state.block_comment_depth = 1;
            out.push(&line[i..i + 2], c.comment, true);
            i += 2;
            continue;
        }
        if supports_hash_comments && bytes[i] == b'#' {
            out.push(&line[i..], c.comment, true);
            return;
        }
        if lang == SyntaxLang::Sql && bytes[i] == b'-' && bytes.get(i + 1) == Some(&b'-') {
            out.push(&line[i..], c.comment, true);
            return;
        }

        if (lang == SyntaxLang::Python || lang == SyntaxLang::Toml)
            && i + 2 < len
            && ((bytes[i] == b'"' && bytes[i + 1] == b'"' && bytes[i + 2] == b'"')
                || (bytes[i] == b'\'' && bytes[i + 1] == b'\'' && bytes[i + 2] == b'\''))
        {
            let q = bytes[i];
            let start = i;
            i += 3;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 1 + next_char_len(line, i + 1);
                    continue;
                }
                if i + 2 < len && bytes[i] == q && bytes[i + 1] == q && bytes[i + 2] == q {
                    i += 3;
                    closed = true;
                    break;
                }
                i += next_char_len(line, i);
            }
            if !closed {
                state.multiline_quote = Some(q);
            }
            out.push(&line[start..i], c.string, false);
            continue;
        }

        if (lang == SyntaxLang::TypeScript || lang == SyntaxLang::Go) && bytes[i] == b'`' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                if lang == SyntaxLang::TypeScript && bytes[i] == b'\\' && i + 1 < len {
                    i += 1 + next_char_len(line, i + 1);
                    continue;
                }
                if bytes[i] == b'`' {
                    i += 1;
                    closed = true;
                    break;
                }
                i += next_char_len(line, i);
            }
            if !closed {
                state.multiline_quote = Some(b'`');
            }
            out.push(&line[start..i], c.string, false);
            continue;
        }

        if bytes[i] == b'"' {
            let end = scan_quoted(line, i, b'"');
            let col = if lang == SyntaxLang::Json {
                let rest = line[end..].trim_start();
                if rest.starts_with(':') {
                    c.identifier
                } else {
                    c.string
                }
            } else {
                c.string
            };
            out.push(&line[i..end], col, false);
            i = end;
            continue;
        }

        if bytes[i] == b'\'' {
            if lang == SyntaxLang::Rust {
                let next_is_ident = bytes.get(i + 1).is_some_and(|&b| is_ident_start(b));
                let third_is_quote = bytes.get(i + 2) == Some(&b'\'');
                if next_is_ident && !third_is_quote {
                    let start = i;
                    i += 1;
                    while i < len && is_ident_continue(bytes[i]) {
                        i += 1;
                    }
                    out.push(&line[start..i], c.keyword, false);
                    continue;
                }
            }
            let end = scan_quoted(line, i, b'\'');
            out.push(&line[i..end], c.string, false);
            i = end;
            continue;
        }

        if lang == SyntaxLang::Rust && bytes[i] == b'#' && bytes.get(i + 1) == Some(&b'[') {
            let start = i;
            let mut depth = 0usize;
            while i < len {
                if bytes[i] == b'[' {
                    depth += 1;
                } else if bytes[i] == b']' {
                    depth = depth.saturating_sub(1);
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                    continue;
                }
                i += next_char_len(line, i);
            }
            out.push(&line[start..i], c.attribute, false);
            continue;
        }

        if matches!(
            lang,
            SyntaxLang::Python | SyntaxLang::Java | SyntaxLang::TypeScript | SyntaxLang::Css
        ) && bytes[i] == b'@'
        {
            let start = i;
            i += 1;
            while i < len && (is_ident_continue(bytes[i]) || bytes[i] == b'-') {
                i += 1;
            }
            let col = if lang == SyntaxLang::Css {
                c.control
            } else {
                c.function
            };
            out.push(&line[start..i], col, false);
            continue;
        }

        if lang == SyntaxLang::Shell && bytes[i] == b'$' {
            let start = i;
            i += 1;
            if i < len && bytes[i] == b'{' {
                while i < len && bytes[i] != b'}' {
                    i += next_char_len(line, i);
                }
                if i < len {
                    i += 1;
                }
            } else {
                while i < len && is_ident_continue(bytes[i]) {
                    i += 1;
                }
            }
            out.push(&line[start..i], c.identifier, false);
            continue;
        }

        if lang == SyntaxLang::Css && bytes[i] == b'#' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
                i += 1;
            }
            let is_hex = (i - start - 1) > 0
                && matches!(i - start - 1, 3 | 4 | 6 | 8)
                && bytes[start + 1..i].iter().all(u8::is_ascii_hexdigit);
            out.push(
                &line[start..i],
                if is_hex { c.number } else { c.function },
                false,
            );
            continue;
        }

        if bytes[i].is_ascii_digit() {
            let end = scan_number(bytes, i);
            out.push(&line[i..end], c.number, false);
            i = end;
            continue;
        }

        if is_ident_start(bytes[i]) {
            let start = i;
            while i < len
                && (is_ident_continue(bytes[i]) || (lang == SyntaxLang::Css && bytes[i] == b'-'))
            {
                i += 1;
            }
            let word = &line[start..i];
            let followed_by_paren = bytes.get(i) == Some(&b'(');
            let followed_by_bang = bytes.get(i) == Some(&b'!');
            let col = if lang == SyntaxLang::Css {
                let rest = line[i..].trim_start();
                if rest.starts_with(':') {
                    c.identifier
                } else if followed_by_paren {
                    c.function
                } else {
                    c.tag
                }
            } else if lang == SyntaxLang::Plain {
                c.punctuation
            } else {
                classify_word(lang, word, followed_by_paren, followed_by_bang, c)
            };
            if lang == SyntaxLang::Rust && followed_by_bang {
                i += 1;
                out.push(&line[start..i], col, false);
            } else {
                out.push(word, col, false);
            }
            continue;
        }

        if matches!(bytes[i], b'(' | b'[' | b'{') {
            let col = bracket_pair_colors(state.dark)[state.bracket_depth % 4];
            state.bracket_depth += 1;
            out.push(&line[i..i + 1], col, false);
            i += 1;
            continue;
        }
        if matches!(bytes[i], b')' | b']' | b'}') {
            let col = if state.bracket_depth > 0 {
                state.bracket_depth -= 1;
                bracket_pair_colors(state.dark)[state.bracket_depth % 4]
            } else {
                unmatched_bracket_color(state.dark)
            };
            out.push(&line[i..i + 1], col, false);
            i += 1;
            continue;
        }

        let step = next_char_len(line, i);
        out.push(&line[i..i + step], c.punctuation, false);
        i += step;
    }
}

pub fn highlight_code_layout(
    text: &str,
    ext: &str,
    font_size: f32,
    wrap_width: f32,
    palette: &ThemePalette,
    line_diagnostics: &[(usize, bool)],
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let font = FontId::monospace(font_size);
    let colors = SyntaxColors::for_theme(palette.name, palette.dark);
    let lang = detect_lang(ext);

    let mut diag_map: HashMap<usize, bool> = HashMap::new();
    for &(line_num, is_error) in line_diagnostics {
        diag_map
            .entry(line_num)
            .and_modify(|prev| *prev = *prev || is_error)
            .or_insert(is_error);
    }

    let mut state = LexState::new(palette.dark);
    for (idx, chunk) in text.split_inclusive('\n').enumerate() {
        let line_no = idx + 1;
        let underline = match diag_map.get(&line_no) {
            Some(true) => Stroke::new(1.3_f32, Color32::from_rgb(241, 76, 76)),
            Some(false) => Stroke::new(1.2_f32, Color32::from_rgb(204, 167, 0)),
            None => Stroke::NONE,
        };
        let (body, has_nl) = match chunk.strip_suffix('\n') {
            Some(b) => (b, true),
            None => (chunk, false),
        };
        let mut builder = SpanBuilder::new(&mut job, font.clone(), underline);
        if lang == SyntaxLang::Plain {
            builder.push(body, palette.editor_fg, false);
        } else {
            highlight_code_line(body, lang, &mut state, &colors, &mut builder);
        }
        builder.flush();
        if has_nl {
            job.append(
                "\n",
                0.0,
                TextFormat::simple(font.clone(), palette.editor_fg),
            );
        }
    }

    job
}

#[allow(dead_code)]
pub fn highlight_job(
    text: &str,
    ext: &str,
    font_size: f32,
    wrap_width: f32,
    dark: bool,
) -> LayoutJob {
    let mut palette = ThemePalette::dardcor_default();
    palette.dark = dark;
    if !dark {
        palette.editor_fg = Color32::BLACK;
    }
    highlight_code_layout(text, ext, font_size, wrap_width, &palette, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rgb_rgba_and_short_hex_colors() {
        assert_eq!(
            parse_hex_color("#7C4DFF", Color32::BLACK),
            Color32::from_rgb(124, 77, 255)
        );
        assert_eq!(parse_hex_color("#fff", Color32::BLACK), Color32::WHITE);
        assert_eq!(
            parse_hex_color("#7C4DFF66", Color32::BLACK),
            Color32::from_rgba_unmultiplied(124, 77, 255, 102)
        );
        let def = ThemePalette::dardcor_default();
        assert_eq!(def.editor, Color32::BLACK);
        assert_eq!(def.sidebar, Color32::BLACK);
        assert_eq!(def.accent, Color32::from_rgb(124, 77, 255));
        assert_eq!(def.list_active, Color32::from_rgb(74, 20, 140));
        assert_eq!(def.border, Color32::from_rgb(38, 35, 53));
        assert_eq!(def.elevated, Color32::from_rgb(22, 5, 40));
        assert_eq!(def.line_number, Color32::from_rgb(85, 85, 85));
        assert_eq!(def.line_number_active, Color32::from_rgb(179, 136, 255));
        assert_eq!(def.statusbar_remote_bg, Color32::from_rgb(124, 77, 255));
        assert_eq!(def.statusbar_debug_bg, Color32::from_rgb(101, 31, 255));
        assert_eq!(def.status_bar_fg, Color32::WHITE);
        assert!(!def.hc);
    }

    #[test]
    fn non_dardcor_themes_honor_catalog_fields_and_avoid_hardcoded_purple() {
        let monokai = dardcor_extensions::THEMES
            .iter()
            .find(|t| t.name == "Monokai")
            .unwrap();
        let p = ThemePalette::from_theme(monokai);
        assert_eq!(p.editor, Color32::from_rgb(39, 40, 34));
        assert_eq!(p.line_number, Color32::from_rgb(144, 144, 138));
        assert_eq!(p.line_number_active, Color32::from_rgb(194, 194, 191));
        assert_eq!(p.line_highlight, Color32::from_rgb(62, 61, 50));
        assert_ne!(p.accent_bright, Color32::from_rgb(179, 136, 255));

        let ctx = egui::Context::default();
        for theme in dardcor_extensions::THEMES {
            let pal = ThemePalette::from_theme(theme);
            apply_palette(&ctx, &pal);
            let style = ctx.style();
            if theme.name != "Dardcor Code Default" {
                assert_ne!(
                    style.visuals.widgets.inactive.bg_fill,
                    Color32::from_rgb(22, 5, 40)
                );
                assert_ne!(
                    style.visuals.widgets.hovered.bg_fill,
                    Color32::from_rgb(42, 8, 69)
                );
                assert_ne!(
                    style.visuals.widgets.active.bg_fill,
                    Color32::from_rgb(74, 20, 140)
                );
            }
            let active_bg = style.visuals.widgets.active.bg_fill;
            let active_fg = style.visuals.widgets.active.fg_stroke.color;
            assert!(
                contrast_ratio(active_fg, active_bg) >= 4.5,
                "low active contrast for theme {}",
                theme.name
            );
            assert_eq!(
                style.visuals.fade_out_to_color().a(),
                255,
                "transparent fade_out hides disabled text for theme {}",
                theme.name
            );
            let disabled_fg = style.visuals.gray_out(style.visuals.text_color());
            assert!(
                contrast_ratio(disabled_fg, style.visuals.window_fill) >= 3.0,
                "low disabled contrast for theme {}",
                theme.name
            );
        }
    }

    #[test]
    fn highlights_multi_language_code_with_diagnostics_and_no_size_cliff() {
        let dark = ThemePalette::dardcor_default();
        let rs_sample = concat!(
            "pub fn greet(name: &str) -> String {\n",
            "    ",
            "/",
            "/",
            " hello\n",
            "    if name.is_empty() { return String::from(\"world\"); }\n",
            "    let n = 42;\n",
            "    format!(\"{name}-{n}\")\n",
            "}\n"
        );
        let job = highlight_code_layout(
            rs_sample,
            "rs",
            13.0,
            f32::INFINITY,
            &dark,
            &[(3, true), (4, false)],
        );
        assert_eq!(job.text, rs_sample);
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::from_rgb(86, 156, 214)));
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::from_rgb(197, 134, 192)));
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::from_rgb(106, 153, 85)));
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::from_rgb(206, 145, 120)));
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.underline.color == Color32::from_rgb(241, 76, 76)));
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.underline.color == Color32::from_rgb(204, 167, 0)));

        let light_job = highlight_job("const x: number = 123;\n", "ts", 13.0, f32::INFINITY, false);
        assert!(light_job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::from_rgb(0, 0, 255)));
        assert!(light_job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::from_rgb(9, 134, 88)));

        let toml_job = highlight_job(
            "[package]\nname = \"dardcor\"\n",
            "toml",
            13.0,
            f32::INFINITY,
            true,
        );
        assert!(toml_job
            .sections
            .iter()
            .any(|s| s.format.color == Color32::from_rgb(78, 201, 176)));

        let big = "pub fn f() -> usize { let x = 1; return x; }\n".repeat(4000);
        assert!(big.len() > 150_000);
        let big_job = highlight_code_layout(&big, "rs", 13.0, f32::INFINITY, &dark, &[]);
        assert_eq!(big_job.text.len(), big.len());
        assert!(big_job.sections.len() > 100);

        let utf8_sample = "SELECT 'αβ二' FROM users -- comment\n";
        let sql_job = highlight_code_layout(utf8_sample, "sql", 13.0, f32::INFINITY, &dark, &[]);
        assert_eq!(sql_job.text, utf8_sample);
    }

    #[test]
    fn v1_parity_palette_fields_statusbar_syntax_and_style() {
        let find = |name: &str| {
            ThemePalette::from_theme(
                dardcor_extensions::THEMES
                    .iter()
                    .find(|t| t.name == name)
                    .unwrap(),
            )
        };
        let dardcor = find("Dardcor Code Default");
        assert_eq!(dardcor.tab_inactive, Color32::BLACK);
        assert_eq!(dardcor.focus_border, Color32::from_rgb(124, 77, 255));
        assert_eq!(dardcor.editor_cursor, Color32::from_rgb(124, 77, 255));
        assert_eq!(dardcor.popup_bg, Color32::BLACK);
        assert_eq!(dardcor.popup_border, Color32::from_rgb(124, 77, 255));
        assert_eq!(dardcor.border, Color32::from_rgb(38, 35, 53));
        assert_eq!(dardcor.elevated, Color32::from_rgb(22, 5, 40));

        let light_modern = find("Light Modern");
        assert_eq!(
            light_modern.statusbar_debug_bg,
            Color32::from_rgb(253, 113, 108)
        );
        assert_eq!(
            light_modern.statusbar_remote_bg,
            Color32::from_rgb(0, 95, 184)
        );
        let dark_modern = find("Dark Modern");
        assert_eq!(
            dark_modern.statusbar_debug_bg,
            Color32::from_rgb(0, 120, 212)
        );
        assert_eq!(
            dark_modern.statusbar_remote_bg,
            Color32::from_rgb(0, 120, 212)
        );

        let dark_2026 = find("Dark 2026");
        assert_eq!(dark_2026.statusbar_remote_bg, Color32::from_rgb(74, 74, 74));
        assert_eq!(
            dark_2026.statusbar_debug_bg,
            Color32::from_rgb(110, 110, 110)
        );
        let light_2026 = find("Light 2026");
        assert_eq!(
            light_2026.statusbar_remote_bg,
            Color32::from_rgb(59, 59, 59)
        );
        assert_eq!(light_2026.statusbar_debug_bg, Color32::from_rgb(85, 85, 85));

        let monokai = find("Monokai");
        assert_eq!(monokai.editor_cursor, Color32::from_rgb(248, 248, 240));
        assert_eq!(monokai.terminal_ansi[1], Color32::from_rgb(196, 38, 94));
        assert_eq!(monokai.terminal_ansi[9], Color32::from_rgb(249, 38, 114));

        let solarized_dark = find("Solarized Dark");
        assert_eq!(solarized_dark.editor_cursor, Color32::from_rgb(211, 1, 2));
        assert_eq!(
            solarized_dark.terminal_ansi[0],
            Color32::from_rgb(7, 54, 66)
        );

        let abyss = find("Abyss");
        assert_eq!(abyss.editor_cursor, Color32::from_rgb(221, 187, 136));
        assert_eq!(abyss.terminal_ansi[4], Color32::from_rgb(187, 218, 255));

        let hc_dark = find("Default High Contrast");
        assert!(hc_dark.hc);
        let hc_light = find("Default High Contrast Light");
        assert!(hc_light.hc);

        let syn_2026_light = SyntaxColors::for_theme("Light 2026", false);
        assert_eq!(syn_2026_light.keyword, Color32::from_rgb(207, 34, 46));
        assert_eq!(syn_2026_light.string, Color32::from_rgb(10, 48, 105));
        assert_eq!(syn_2026_light.constant, Color32::from_rgb(5, 80, 174));
        assert_eq!(syn_2026_light.tag, Color32::from_rgb(17, 99, 41));
        assert_eq!(syn_2026_light.function, Color32::from_rgb(130, 80, 223));
        assert_eq!(syn_2026_light.number, Color32::from_rgb(9, 134, 88));
        assert_eq!(syn_2026_light.attribute, Color32::from_rgb(229, 0, 0));

        let syn_2026_dark = SyntaxColors::for_theme("Dark 2026", true);
        assert_eq!(syn_2026_dark.keyword, Color32::from_rgb(255, 123, 114));

        let syn_monokai = SyntaxColors::for_theme("Monokai", true);
        assert_eq!(syn_monokai.keyword, Color32::from_rgb(249, 38, 114));
        assert_eq!(syn_monokai.function, Color32::from_rgb(166, 226, 46));

        let syn_solarized = SyntaxColors::for_theme("Solarized Dark", true);
        assert_eq!(syn_solarized.keyword, Color32::from_rgb(133, 153, 0));

        let syn_hc_black = SyntaxColors::for_theme("Default High Contrast", true);
        assert_eq!(syn_hc_black.comment, Color32::from_rgb(124, 166, 104));

        let syn_hc_light = SyntaxColors::for_theme("Default High Contrast Light", false);
        assert_eq!(syn_hc_light.keyword, Color32::from_rgb(15, 74, 133));
        assert_eq!(syn_hc_light.string, Color32::from_rgb(9, 109, 72));
        assert_eq!(syn_hc_light.comment, Color32::from_rgb(81, 81, 81));
        assert_eq!(syn_hc_light.function, Color32::from_rgb(94, 44, 188));

        let ctx = egui::Context::default();
        apply_palette(&ctx, &dardcor);
        let style = ctx.style();
        assert_eq!(style.spacing.scroll.bar_width, 10.0);
        assert_eq!(
            style.visuals.window_stroke,
            Stroke::new(1.0_f32, dardcor.popup_border)
        );
        assert_eq!(
            style.visuals.selection.stroke,
            Stroke::new(1.0_f32, dardcor.focus_border)
        );
        assert_eq!(
            style.visuals.widgets.active.bg_stroke,
            Stroke::new(1.0_f32, dardcor.focus_border)
        );
    }

    #[test]
    fn bracket_pair_colorization_respects_nesting_and_ignores_strings_and_comments() {
        let dark = ThemePalette::dardcor_default();
        let code = concat!(
            "fn f() {\n",
            "    let a = ([((1 + 2))]);\n",
            "    let s = \"([{}])\";\n",
            "    ",
            "/",
            "/",
            " ([{}])\n",
            "}\n"
        );
        let job = highlight_code_layout(code, "rs", 13.0, f32::INFINITY, &dark, &[]);
        let color_at = |needle: &str, occur_from: usize| -> Color32 {
            let byte_pos = code[occur_from..].find(needle).unwrap() + occur_from;
            job.sections
                .iter()
                .find(|s| s.byte_range.contains(&byte_pos))
                .unwrap()
                .format
                .color
        };

        let c_depth0 = color_at("{", 0);
        let line2 = code.find("let a = ").unwrap();
        let c_depth1 = color_at("(", line2);
        let c_depth2 = color_at("[", line2);
        let c_depth3 = color_at("(", line2 + "let a = ([".len());
        let c_depth0_wrap = color_at("(", line2 + "let a = ([(".len());

        assert_ne!(c_depth0, c_depth1);
        assert_ne!(c_depth1, c_depth2);
        assert_ne!(c_depth2, c_depth3);
        assert_ne!(c_depth0, c_depth2);
        assert_ne!(c_depth0, c_depth3);
        assert_ne!(c_depth1, c_depth3);
        assert_eq!(c_depth0, c_depth0_wrap);

        let dark_colors = SyntaxColors::for_theme(dark.name, dark.dark);
        let str_pos = code.find("\"([{}])\"").unwrap() + 1;
        let str_col = job
            .sections
            .iter()
            .find(|s| s.byte_range.contains(&str_pos))
            .unwrap()
            .format
            .color;
        assert_eq!(str_col, dark_colors.string);

        let light =
            ThemePalette::from_theme(dardcor_extensions::THEMES.iter().find(|t| !t.dark).unwrap());
        let light_job = highlight_code_layout(
            "fn g() { let x = ([1]); }\n",
            "rs",
            13.0,
            f32::INFINITY,
            &light,
            &[],
        );
        let light_open = light_job
            .sections
            .iter()
            .find(|s| light_job.text[s.byte_range.clone()].contains('{'))
            .unwrap()
            .format
            .color;
        assert_ne!(light_open, c_depth0);
    }
}
