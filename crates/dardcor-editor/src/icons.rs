/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use crate::theme::{codicon_font, contrast_ratio, ThemePalette};
use dardcor_extensions::FileIconTheme;
use eframe::egui::{
    self, Align2, Color32, ColorImage, Painter, Pos2, Rect, Rounding, Sense, Stroke, TextureHandle,
    Vec2,
};
use std::collections::HashMap;
use std::sync::RwLock;

include!(concat!(env!("OUT_DIR"), "/provider_assets.rs"));

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActivityIcon {
    Explorer,
    Search,
    SourceControl,
    Debug,
    Extensions,
    Testing,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TitleIcon {
    Back,
    Forward,
    LayoutCustomize,
    LayoutSidebar,
    LayoutPanel,
    LayoutChat,
    Minimize,
    Maximize,
    Restore,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum UiIcon {
    ChevronRight,
    ChevronDown,
    ChevronUp,
    MoreHorizontal,
    Plus,
    Minus,
    Close,
    Search,
    Refresh,
    CollapseAll,
    NewFile,
    NewFolder,
    Sliders,
    Gear,
    MaximizePane,
    RestorePane,
    SplitHorizontal,
    SplitVertical,
    ArrowLeft,
    ArrowUp,
    Sparkle,
    Mic,
    ThumbsUp,
    ThumbsDown,
    CodeContext,
    Copy,
    Monitor,
    Shield,
    RemoteChevrons,
    GitBranch,
    GitCommit,
    GitMerge,
    CloudUpload,
    ErrorCircle,
    WarningTriangle,
    InfoCircle,
    Error,
    Warning,
    Info,
    PassFilled,
    HubotModel,
    Bell,
    BellDot,
    Bookmark,
    Archive,
    Trash,
    Endpoint,
    ServerStack,
    Layers,
    BarChart,
    PieQuota,
    TokenVault,
    TerminalPrompt,
    TerminalPowershell,
    TerminalCmd,
    TerminalBash,
    TerminalGitBash,
    Tag,
    MediaFrame,
    ProxyTree,
    Puzzle,
    Heart,
    Sun,
    Stop,
    History,
    Check,
    Sync,
    Discard,
    GoToFile,
    ListTree,
    ListFlat,
    Repo,
    CaseSensitive,
    WholeWord,
    Regex,
    Replace,
    ReplaceAll,
    ClearAll,
    ExpandAll,
    DebugStart,
    Verified,
    Filter,
    ChatSparkle,
    ArrowDown,
    LayoutGrid,
    SymbolMethod,
    SymbolStruct,
    SymbolEnum,
    SymbolInterface,
    SymbolModule,
}

pub struct LogoTextures {
    pub small_icon: TextureHandle,
    pub watermark: TextureHandle,
    ctx: egui::Context,
    raw_providers: HashMap<&'static str, &'static [u8]>,
    providers: RwLock<HashMap<String, TextureHandle>>,
}

fn decode_png_texture(
    ctx: &egui::Context,
    name: &str,
    bytes: &[u8],
    _feather_dark_bg: bool,
) -> Option<TextureHandle> {
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_image = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(name, color_image, egui::TextureOptions::LINEAR))
}

impl LogoTextures {
    pub fn load(ctx: &egui::Context) -> Option<Self> {
        let small_icon = decode_png_texture(
            ctx,
            "dardcor_small_icon",
            include_bytes!("../assets/code-192.png"),
            false,
        )?;
        let watermark = decode_png_texture(
            ctx,
            "dardcor_watermark",
            include_bytes!("../assets/dardcor-code.png"),
            false,
        )?;
        let mut raw_providers = HashMap::with_capacity(PROVIDER_PNG_ASSETS.len());
        for (key, bytes) in PROVIDER_PNG_ASSETS {
            raw_providers.insert(*key, *bytes);
        }
        Some(Self {
            small_icon,
            watermark,
            ctx: ctx.clone(),
            raw_providers,
            providers: RwLock::new(HashMap::new()),
        })
    }

    pub fn provider_icon(&self, provider_id: &str) -> Option<TextureHandle> {
        let low = provider_id.trim().to_ascii_lowercase();
        if low.is_empty() {
            return None;
        }
        if let Ok(guard) = self.providers.read() {
            if let Some(tex) = guard.get(&low) {
                return Some(tex.clone());
            }
        }
        let resolved_key: Option<&str> = if self.raw_providers.contains_key(low.as_str()) {
            Some(low.as_str())
        } else {
            let alias = match low.as_str() {
                "chatgpt-web" | "chatgpt" | "openai-compatible" | "oai" => "openai",
                "openai-codex" | "cx" => "codex",
                "deepseek-web" | "ds" => "deepseek",
                "gemini-web" | "google" | "google-ai" => "gemini",
                "claude-code" | "cc" => "claude",
                "mimo" | "xiaomi" => "xiaomi-mimo",
                "kilo" => "kilocode",
                "ag" => "antigravity",
                "or" => "openrouter",
                "gh" | "github-copilot" => "github",
                "glm-coding" | "zhipu" => "glm",
                "minimax-code" | "minimax-code-cn" => "minimax",
                "kimi-code" => "kimi-coding",
                _ => {
                    if low.contains("antigravity") {
                        "antigravity"
                    } else if low.contains("codex") {
                        "codex"
                    } else if low.contains("openai") || low.contains("chatgpt") {
                        "openai"
                    } else if low.contains("deepseek") {
                        "deepseek"
                    } else if low.contains("gemini") || low.contains("google") {
                        "gemini"
                    } else if low.contains("claude") {
                        "claude"
                    } else if low.contains("anthropic") {
                        "anthropic"
                    } else if low.contains("cline") {
                        "cline"
                    } else if low.contains("kilo") {
                        "kilocode"
                    } else if low.contains("mimo") || low.contains("xiaomi") {
                        "xiaomi-mimo"
                    } else if low.contains("opencode") {
                        "opencode"
                    } else if low.contains("openrouter") {
                        "openrouter"
                    } else if low.contains("copilot") {
                        "copilot"
                    } else if low.contains("vertex") {
                        "vertex"
                    } else if low.contains("bedrock") {
                        "bedrock"
                    } else if low.contains("azure") {
                        "azure"
                    } else if low.contains("ollama") {
                        "ollama"
                    } else {
                        ""
                    }
                }
            };
            if !alias.is_empty() && self.raw_providers.contains_key(alias) {
                Some(alias)
            } else {
                self.raw_providers
                    .keys()
                    .copied()
                    .find(|k| low.contains(*k) || k.contains(low.as_str()))
            }
        };
        let key = resolved_key?;
        if let Ok(guard) = self.providers.read() {
            if let Some(tex) = guard.get(key) {
                return Some(tex.clone());
            }
        }
        let bytes = self.raw_providers.get(key)?;
        let tex = decode_png_texture(&self.ctx, &format!("prov_{key}"), bytes, false)?;
        if let Ok(mut guard) = self.providers.write() {
            guard.insert(key.to_string(), tex.clone());
            if low != key {
                guard.insert(low, tex.clone());
            }
        }
        Some(tex)
    }
}

pub fn ui_icon_glyph(icon: UiIcon) -> &'static str {
    match icon {
        UiIcon::ChevronRight => "\u{eab6}",
        UiIcon::ChevronDown => "\u{eab4}",
        UiIcon::ChevronUp => "\u{eab7}",
        UiIcon::MoreHorizontal => "\u{ea7c}",
        UiIcon::Plus => "\u{ea60}",
        UiIcon::Minus => "\u{eb3b}",
        UiIcon::Close => "\u{ea76}",
        UiIcon::Search => "\u{ea6d}",
        UiIcon::Refresh => "\u{eb37}",
        UiIcon::CollapseAll => "\u{eac5}",
        UiIcon::NewFile => "\u{ea7f}",
        UiIcon::NewFolder => "\u{ea80}",
        UiIcon::Sliders => "\u{eb52}",
        UiIcon::Gear => "\u{eb51}",
        UiIcon::MaximizePane => "\u{eb4c}",
        UiIcon::RestorePane => "\u{eb4d}",
        UiIcon::SplitHorizontal => "\u{eb56}",
        UiIcon::SplitVertical => "\u{eb57}",
        UiIcon::ArrowLeft => "\u{ea9b}",
        UiIcon::ArrowUp => "\u{eaa1}",
        UiIcon::Sparkle => "\u{ec10}",
        UiIcon::Mic => "\u{ec0e}",
        UiIcon::ThumbsUp => "\u{eb67}",
        UiIcon::ThumbsDown => "\u{eb66}",
        UiIcon::CodeContext => "\u{eac4}",
        UiIcon::Copy => "\u{ebcc}",
        UiIcon::Monitor => "\u{ea7a}",
        UiIcon::Shield => "\u{eb53}",
        UiIcon::RemoteChevrons => "\u{eb3a}",
        UiIcon::GitBranch => "\u{ec6f}",
        UiIcon::GitCommit => "\u{eafc}",
        UiIcon::GitMerge => "\u{eafe}",
        UiIcon::CloudUpload => "\u{eac3}",
        UiIcon::ErrorCircle | UiIcon::Error => "\u{ea87}",
        UiIcon::WarningTriangle | UiIcon::Warning => "\u{ea6c}",
        UiIcon::InfoCircle | UiIcon::Info => "\u{ea74}",
        UiIcon::PassFilled => "\u{ebb3}",
        UiIcon::HubotModel => "\u{eb08}",
        UiIcon::Bell => "\u{eaa2}",
        UiIcon::BellDot => "\u{eb9a}",
        UiIcon::Bookmark => "\u{eaa5}",
        UiIcon::Archive => "\u{ea98}",
        UiIcon::Trash => "\u{ea81}",
        UiIcon::Endpoint => "\u{eb2d}",
        UiIcon::ServerStack => "\u{eb50}",
        UiIcon::Layers => "\u{ebd2}",
        UiIcon::BarChart => "\u{eb03}",
        UiIcon::PieQuota => "\u{ebe4}",
        UiIcon::TokenVault => "\u{eac9}",
        UiIcon::TerminalPrompt => "\u{ea85}",
        UiIcon::TerminalPowershell => "\u{ebc7}",
        UiIcon::TerminalCmd => "\u{ebc4}",
        UiIcon::TerminalBash => "\u{ebca}",
        UiIcon::TerminalGitBash => "\u{ec71}",
        UiIcon::Tag => "\u{ea66}",
        UiIcon::MediaFrame => "\u{eaea}",
        UiIcon::ProxyTree => "\u{eb01}",
        UiIcon::Puzzle => "\u{eae6}",
        UiIcon::Heart => "\u{eb05}",
        UiIcon::Sun => "\u{eac6}",
        UiIcon::Stop => "\u{ead7}",
        UiIcon::History => "\u{ea82}",
        UiIcon::Check => "\u{eab2}",
        UiIcon::Sync => "\u{ea77}",
        UiIcon::Discard => "\u{eae2}",
        UiIcon::GoToFile => "\u{ea94}",
        UiIcon::ListTree => "\u{eb86}",
        UiIcon::ListFlat => "\u{eb84}",
        UiIcon::Repo => "\u{ea62}",
        UiIcon::CaseSensitive => "\u{eab1}",
        UiIcon::WholeWord => "\u{eb7e}",
        UiIcon::Regex => "\u{eb38}",
        UiIcon::Replace => "\u{eb3d}",
        UiIcon::ReplaceAll => "\u{eb3c}",
        UiIcon::ClearAll => "\u{eabf}",
        UiIcon::ExpandAll => "\u{eb95}",
        UiIcon::DebugStart => "\u{ead3}",
        UiIcon::Verified => "\u{eb77}",
        UiIcon::Filter => "\u{eaf1}",
        UiIcon::ChatSparkle => "\u{ec4f}",
        UiIcon::ArrowDown => "\u{ea9a}",
        UiIcon::LayoutGrid => "\u{ebeb}",
        UiIcon::SymbolMethod => "\u{ea8c}",
        UiIcon::SymbolStruct => "\u{ea91}",
        UiIcon::SymbolEnum => "\u{ea95}",
        UiIcon::SymbolInterface => "\u{eb61}",
        UiIcon::SymbolModule => "\u{ea8b}",
    }
}

// v1.0.0 ActivitybarPart.baseWidth, actionHeight and floatingHorizontalGutter.
#[derive(Clone, Copy)]
pub struct ActivityMetrics {
    pub margin: f32,
    content: f32,
    height: f32,
    glyph: f32,
}
impl ActivityMetrics {
    pub fn new(floating: bool, compact: bool) -> Self {
        let (content, height) = match (floating, compact) {
            (true, true) => (28., 28.),
            (true, false) => (36., 36.),
            (false, true) => (36., 28.),
            (false, false) => (48., 48.),
        };
        Self {
            margin: if floating { 4. } else { 0. },
            content,
            height,
            glyph: if compact { 16. } else { 24. },
        }
    }
    pub fn width(self) -> f32 {
        self.content + 2. * self.margin
    }
}
#[test]
fn activity_geometry_matches_legacy_layout() {
    for (floating, compact, width, height, glyph) in [
        (true, false, 44., 36., 24.),
        (true, true, 36., 28., 16.),
        (false, true, 36., 28., 16.),
        (false, false, 48., 48., 24.),
    ] {
        let m = ActivityMetrics::new(floating, compact);
        assert_eq!((m.width(), m.height, m.glyph), (width, height, glyph));
    }
}
pub fn draw_activity_icon(
    ui: &mut egui::Ui,
    metrics: ActivityMetrics,
    icon: ActivityIcon,
    active: bool,
    palette: &ThemePalette,
    badge: Option<usize>,
    tooltip: &str,
) -> egui::Response {
    let size = Vec2::new(metrics.content, metrics.height);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let painter = ui.painter_at(rect);

    let is_classic = matches!(
        palette.name,
        "Dark+"
            | "Light+"
            | "Dark (Dardcor Classic)"
            | "Light (Dardcor Classic)"
            | "Dark Classic"
            | "Light Classic"
    );
    if is_classic {
        if active {
            let border_rect = Rect::from_min_size(rect.min, Vec2::new(2.0, rect.height()));
            painter.rect_filled(border_rect, Rounding::ZERO, palette.accent);
        } else if hovered {
            let hover_col = if palette.dark {
                Color32::from_rgba_unmultiplied(255, 255, 255, 17)
            } else {
                Color32::from_rgba_unmultiplied(0, 0, 0, 17)
            };
            painter.rect_filled(rect, Rounding::ZERO, hover_col);
        }
    } else if active || hovered {
        let pill_rect = Rect::from_center_size(rect.center(), Vec2::splat(metrics.height.min(36.)));
        let alpha = if active { 34 } else { 17 };
        let pill_col = if palette.dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
        } else {
            Color32::from_rgba_unmultiplied(0, 0, 0, alpha)
        };
        painter.rect_filled(pill_rect, Rounding::same(6.0), pill_col);
    }

    let color = if active || hovered {
        if palette.dark {
            Color32::WHITE
        } else {
            palette.text
        }
    } else {
        palette.muted
    };

    let glyph = match icon {
        ActivityIcon::Explorer => "\u{eaf0}",
        ActivityIcon::Search => "\u{ea6d}",
        ActivityIcon::SourceControl => "\u{ea68}",
        ActivityIcon::Debug => "\u{eb91}",
        ActivityIcon::Extensions => "\u{eae6}",
        ActivityIcon::Testing => "\u{ea79}",
        ActivityIcon::Settings => "\u{eb51}",
    };

    let c = rect.center();
    painter.text(
        c,
        Align2::CENTER_CENTER,
        glyph,
        codicon_font(metrics.glyph),
        color,
    );

    if let Some(count) = badge.filter(|&n| n > 0) {
        let label = if count > 999 {
            if count % 1000 == 0 {
                format!("{}K", count / 1000)
            } else {
                format!("{}K+", count / 1000)
            }
        } else {
            count.to_string()
        };
        let badge_w = ((label.len() as f32) * 5.4 + 7.0).clamp(16.0, rect.width() - 4.0);
        let badge_cx = (c.x + 9.0).min(rect.right() - badge_w * 0.5 - 2.0);
        let badge_rect = egui::Rect::from_center_size(
            Pos2::new(badge_cx, (c.y + 9.0).min(rect.bottom() - 8.0)),
            Vec2::new(badge_w, 16.0),
        );
        let [ar, ag, ab, _] = palette.accent.to_srgba_unmultiplied();
        let badge_bg = Color32::from_rgb(ar, ag, ab);
        let badge_fg = if contrast_ratio(Color32::WHITE, badge_bg) >= 4.5 {
            Color32::WHITE
        } else {
            Color32::from_rgb(18, 18, 22)
        };
        painter.rect_filled(badge_rect, Rounding::same(8.0), badge_bg);
        painter.text(
            badge_rect.center(),
            Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(9.0),
            badge_fg,
        );
    }

    resp.on_hover_text(tooltip)
}

pub fn draw_title_icon(
    ui: &mut egui::Ui,
    icon: TitleIcon,
    fg: Color32,
    muted: Color32,
    active_accent: Option<Color32>,
    tooltip: &str,
) -> egui::Response {
    let is_window_btn = matches!(
        icon,
        TitleIcon::Minimize | TitleIcon::Maximize | TitleIcon::Restore | TitleIcon::Close
    );
    let width = if is_window_btn { 46.0 } else { 24.0 };
    let height = if is_window_btn { 35.0 } else { 22.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let painter = ui.painter_at(rect);
    let hovered = resp.hovered();
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        let bg = if icon == TitleIcon::Close {
            Color32::from_rgb(232, 17, 35)
        } else if let Some(acc) = active_accent {
            let [r, g, b, _] = acc.to_srgba_unmultiplied();
            Color32::from_rgba_unmultiplied(r, g, b, 42)
        } else {
            let [r, g, b, _] = fg.to_srgba_unmultiplied();
            Color32::from_rgba_unmultiplied(r, g, b, 28)
        };
        let rounding = if is_window_btn {
            Rounding::ZERO
        } else {
            Rounding::same(4.0)
        };
        painter.rect_filled(rect, rounding, bg);
    }

    let color = if hovered && icon == TitleIcon::Close {
        Color32::WHITE
    } else if let Some(acc) = active_accent {
        acc
    } else if hovered {
        fg
    } else {
        muted
    };

    let glyph = match icon {
        TitleIcon::Back => "\u{ea9b}",
        TitleIcon::Forward => "\u{ea9c}",
        TitleIcon::LayoutCustomize => "\u{ebeb}",
        TitleIcon::LayoutSidebar => {
            if active_accent.is_some() {
                "\u{ebf3}"
            } else {
                "\u{ec02}"
            }
        }
        TitleIcon::LayoutPanel => {
            if active_accent.is_some() {
                "\u{ebf2}"
            } else {
                "\u{ec01}"
            }
        }
        TitleIcon::LayoutChat => {
            if active_accent.is_some() {
                "\u{ebf4}"
            } else {
                "\u{ec00}"
            }
        }
        TitleIcon::Minimize => "\u{eaba}",
        TitleIcon::Maximize => "\u{eab9}",
        TitleIcon::Restore => "\u{eabb}",
        TitleIcon::Close => "\u{eab8}",
    };

    let font_size = if is_window_btn { 14.0 } else { 15.0 };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        codicon_font(font_size),
        color,
    );

    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

pub fn paint_ui_icon(painter: &Painter, c: Pos2, icon: UiIcon, color: Color32, scale: f32) {
    let size = (14.5 * scale).clamp(10.0, 26.0);
    painter.text(
        c,
        Align2::CENTER_CENTER,
        ui_icon_glyph(icon),
        codicon_font(size),
        color,
    );
}

pub fn icon_button(
    ui: &mut egui::Ui,
    icon: UiIcon,
    color: Color32,
    hover_bg: Color32,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        ui.painter()
            .rect_filled(rect, Rounding::same(4.0), hover_bg);
    }
    let fg = if resp.hovered() {
        if ui.visuals().dark_mode {
            Color32::WHITE
        } else {
            ui.visuals().text_color()
        }
    } else {
        color
    };
    paint_ui_icon(&ui.painter_at(rect), rect.center(), icon, fg, 0.96);
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

#[allow(dead_code)]
pub fn folder_icon_color(palette: &ThemePalette, expanded: bool, selected: bool) -> Color32 {
    if palette.name == "Dardcor Code Default" || palette.name.contains("Dardcor") {
        if selected {
            Color32::from_rgb(209, 196, 233)
        } else if expanded {
            Color32::from_rgb(179, 136, 255)
        } else {
            Color32::from_rgb(167, 123, 255)
        }
    } else if selected {
        palette.accent_bright
    } else {
        let [r, g, b, _] = palette.accent.to_srgba_unmultiplied();
        if palette.dark {
            Color32::from_rgb(
                ((r as f32) * 0.85 + 32.0).min(255.0) as u8,
                ((g as f32) * 0.85 + 32.0).min(255.0) as u8,
                ((b as f32) * 0.85 + 32.0).min(255.0) as u8,
            )
        } else {
            Color32::from_rgb(r, g, b)
        }
    }
}

#[allow(dead_code)]
pub fn paint_folder_icon_themed(
    painter: &Painter,
    c: Pos2,
    expanded: bool,
    selected: bool,
    palette: &ThemePalette,
) {
    let col = folder_icon_color(palette, expanded, selected);
    paint_folder_icon(painter, c, expanded, col);
}

pub fn paint_folder_icon(painter: &Painter, c: Pos2, expanded: bool, color: Color32) {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    let stroke_col = Color32::from_rgb(r, g, b);
    let fill_col = Color32::from_rgba_unmultiplied(r, g, b, if expanded { 24 } else { 14 });
    let tab_rect = Rect::from_min_size(Pos2::new(c.x - 6.0, c.y - 4.8), Vec2::new(5.2, 2.2));
    let body_rect = Rect::from_min_size(Pos2::new(c.x - 6.0, c.y - 3.0), Vec2::new(12.4, 8.4));
    painter.rect_filled(tab_rect, Rounding::same(1.0), stroke_col);
    painter.rect_filled(body_rect, Rounding::same(1.6), fill_col);
    painter.rect_stroke(
        body_rect,
        Rounding::same(1.6),
        Stroke::new(1.2_f32, stroke_col),
    );
    if expanded {
        let flap = Rect::from_min_size(Pos2::new(c.x - 4.6, c.y - 0.5), Vec2::new(11.6, 5.9));
        painter.rect_filled(
            flap,
            Rounding::same(1.2),
            Color32::from_rgba_unmultiplied(r, g, b, 34),
        );
        painter.rect_stroke(flap, Rounding::same(1.2), Stroke::new(1.1_f32, stroke_col));
    }
}

#[derive(Clone, Copy)]
enum FileIconKind {
    Codicon(&'static str, Color32),
    Badge(&'static str, Color32, Option<Color32>),
}

fn classify_file_icon(name: &str) -> FileIconKind {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let lower = base.to_ascii_lowercase();

    match lower.as_str() {
        "cargo.toml" | "build.rs" => {
            return FileIconKind::Codicon("\u{eaf8}", Color32::from_rgb(224, 122, 82))
        }
        "cargo.lock" => return FileIconKind::Codicon("\u{ea75}", Color32::from_rgb(152, 136, 180)),
        "package.json" => {
            return FileIconKind::Codicon("\u{eb0f}", Color32::from_rgb(112, 196, 114))
        }
        "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" | "bun.lock" => {
            return FileIconKind::Codicon("\u{ea75}", Color32::from_rgb(142, 150, 168));
        }
        "tsconfig.json" | "jsconfig.json" => {
            return FileIconKind::Badge("TS", Color32::from_rgb(66, 153, 235), None);
        }
        "dockerfile" | "containerfile" => {
            return FileIconKind::Badge("DK", Color32::from_rgb(36, 150, 237), None);
        }
        "makefile" | "gnumakefile" | "cmakelists.txt" => {
            return FileIconKind::Badge("MK", Color32::from_rgb(224, 122, 95), None);
        }
        "readme.md" | "readme" => {
            return FileIconKind::Codicon("\u{eaa4}", Color32::from_rgb(79, 195, 247));
        }
        _ => {}
    }

    if lower.starts_with(".git") {
        return FileIconKind::Codicon("\u{ea68}", Color32::from_rgb(241, 80, 47));
    }
    if lower == ".env" || lower.starts_with(".env.") || lower.ends_with(".env") {
        return FileIconKind::Codicon("\u{eb11}", Color32::from_rgb(242, 201, 76));
    }
    if lower.starts_with("license") {
        return FileIconKind::Codicon("\u{eb53}", Color32::from_rgb(224, 178, 76));
    }
    if lower.starts_with("dockerfile.") || lower.ends_with(".dockerfile") {
        return FileIconKind::Badge("DK", Color32::from_rgb(36, 150, 237), None);
    }
    if lower.contains("compose") && (lower.ends_with(".yml") || lower.ends_with(".yaml")) {
        return FileIconKind::Badge("DK", Color32::from_rgb(38, 198, 218), None);
    }

    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext {
        "rs" => FileIconKind::Badge("RS", Color32::from_rgb(204, 62, 68), None),
        "ts" | "mts" | "cts" => FileIconKind::Badge("TS", Color32::from_rgb(59, 142, 234), None),
        "tsx" => FileIconKind::Badge("TX", Color32::from_rgb(56, 189, 248), None),
        "js" | "mjs" | "cjs" => FileIconKind::Badge("JS", Color32::from_rgb(241, 224, 90), None),
        "jsx" => FileIconKind::Badge("JX", Color32::from_rgb(97, 218, 251), None),
        "svelte" => FileIconKind::Badge("SV", Color32::from_rgb(255, 62, 0), None),
        "vue" => FileIconKind::Badge("VU", Color32::from_rgb(65, 184, 131), None),
        "json" | "jsonc" | "jsonl" => {
            FileIconKind::Codicon("\u{eb0f}", Color32::from_rgb(229, 192, 123))
        }
        "toml" => FileIconKind::Codicon("\u{eaf8}", Color32::from_rgb(167, 139, 250)),
        "md" | "mdx" | "markdown" => {
            FileIconKind::Codicon("\u{eb1d}", Color32::from_rgb(86, 182, 247))
        }
        "html" | "htm" | "xhtml" => {
            FileIconKind::Badge("<>", Color32::from_rgb(227, 121, 51), None)
        }
        "xml" | "xaml" | "plist" | "csproj" => {
            FileIconKind::Badge("XM", Color32::from_rgb(230, 138, 62), None)
        }
        "css" => FileIconKind::Badge("#", Color32::from_rgb(81, 154, 186), None),
        "scss" | "sass" | "less" => {
            FileIconKind::Badge("S#", Color32::from_rgb(213, 106, 160), None)
        }
        "py" | "pyi" | "pyw" => FileIconKind::Badge(
            "PY",
            Color32::from_rgb(75, 146, 214),
            Some(Color32::from_rgb(255, 212, 59)),
        ),
        "go" => FileIconKind::Badge("GO", Color32::from_rgb(81, 154, 186), None),
        "hs" => FileIconKind::Badge("HS", Color32::from_rgb(94, 80, 134), None),
        "scala" => FileIconKind::Badge("SC", Color32::from_rgb(220, 50, 47), None),
        "clj" => FileIconKind::Badge("CJ", Color32::from_rgb(99, 177, 50), None),
        "r" => FileIconKind::Badge("R", Color32::from_rgb(39, 109, 195), None),
        "jl" => FileIconKind::Badge("JL", Color32::from_rgb(149, 88, 178), None),
        "ex" => FileIconKind::Badge("EX", Color32::from_rgb(160, 116, 196), None),
        "c" => FileIconKind::Badge("C", Color32::from_rgb(101, 154, 210), None),
        "cpp" | "cc" | "cxx" | "cu" => {
            FileIconKind::Badge("C+", Color32::from_rgb(92, 142, 230), None)
        }
        "h" | "hpp" | "hh" | "hxx" => {
            FileIconKind::Badge("H", Color32::from_rgb(162, 134, 224), None)
        }
        "java" => FileIconKind::Badge("JV", Color32::from_rgb(245, 130, 32), None),
        "cs" | "csx" => FileIconKind::Badge("C#", Color32::from_rgb(155, 107, 223), None),
        "kt" | "kts" => FileIconKind::Badge("KT", Color32::from_rgb(169, 123, 255), None),
        "swift" => FileIconKind::Badge("SW", Color32::from_rgb(240, 81, 56), None),
        "rb" => FileIconKind::Badge("RB", Color32::from_rgb(218, 68, 83), None),
        "php" => FileIconKind::Badge("PH", Color32::from_rgb(136, 146, 191), None),
        "dart" => FileIconKind::Badge("DT", Color32::from_rgb(0, 180, 171), None),
        "lua" => FileIconKind::Badge("LU", Color32::from_rgb(74, 144, 226), None),
        "yml" | "yaml" => FileIconKind::Badge("YM", Color32::from_rgb(236, 106, 117), None),
        "sh" | "bash" | "zsh" | "fish" | "bat" | "cmd" => {
            FileIconKind::Codicon("\u{ea85}", Color32::from_rgb(74, 222, 128))
        }
        "ps1" | "psm1" | "psd1" => {
            FileIconKind::Codicon("\u{ebc7}", Color32::from_rgb(78, 154, 241))
        }
        "sql" | "sqlite" | "db" => {
            FileIconKind::Codicon("\u{eace}", Color32::from_rgb(34, 211, 238))
        }
        "lock" => FileIconKind::Codicon("\u{ea75}", Color32::from_rgb(142, 146, 164)),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" => {
            FileIconKind::Codicon("\u{eaea}", Color32::from_rgb(244, 114, 182))
        }
        "svg" => FileIconKind::Codicon("\u{eaea}", Color32::from_rgb(45, 212, 191)),
        "wasm" => FileIconKind::Badge("WA", Color32::from_rgb(139, 92, 246), None),
        "zip" | "tar" | "gz" | "7z" | "xz" => {
            FileIconKind::Codicon("\u{ea98}", Color32::from_rgb(212, 163, 89))
        }
        "ini" | "cfg" | "conf" | "properties" | "editorconfig" => {
            FileIconKind::Codicon("\u{eaf8}", Color32::from_rgb(148, 163, 184))
        }
        "diff" | "patch" => FileIconKind::Badge("DF", Color32::from_rgb(110, 231, 183), None),
        "graphql" | "gql" => FileIconKind::Badge("GQ", Color32::from_rgb(229, 53, 171), None),
        "proto" => FileIconKind::Badge("PR", Color32::from_rgb(56, 189, 248), None),
        "ipynb" => FileIconKind::Badge("NB", Color32::from_rgb(243, 118, 38), None),
        "pdf" => FileIconKind::Badge("PD", Color32::from_rgb(244, 63, 94), None),
        "csv" | "tsv" => FileIconKind::Badge("TB", Color32::from_rgb(52, 211, 153), None),
        "gradle" | "groovy" => FileIconKind::Badge("GR", Color32::from_rgb(45, 212, 191), None),
        "prisma" => FileIconKind::Badge("PR", Color32::from_rgb(90, 103, 216), None),
        "tf" | "tfvars" | "hcl" => FileIconKind::Badge("TF", Color32::from_rgb(132, 79, 186), None),
        "nix" => FileIconKind::Badge("NX", Color32::from_rgb(126, 186, 228), None),
        "zig" => FileIconKind::Badge("ZG", Color32::from_rgb(247, 164, 29), None),
        "sol" => FileIconKind::Badge("SL", Color32::from_rgb(129, 140, 248), None),
        "tex" | "bib" => FileIconKind::Badge("TX", Color32::from_rgb(20, 184, 166), None),
        "astro" => FileIconKind::Badge("AS", Color32::from_rgb(255, 93, 1), None),
        "fs" | "fsi" | "fsx" => FileIconKind::Badge("F#", Color32::from_rgb(55, 139, 186), None),
        "woff" | "woff2" | "ttf" | "otf" | "eot" => {
            FileIconKind::Codicon("\u{eb59}", Color32::from_rgb(192, 132, 252))
        }
        "mp4" | "webm" | "mov" | "mkv" | "mp3" | "wav" | "ogg" => {
            FileIconKind::Codicon("\u{eab4}", Color32::from_rgb(244, 114, 182))
        }
        "exe" | "dll" | "so" | "dylib" | "icns" | "bin" => {
            FileIconKind::Codicon("\u{eae8}", Color32::from_rgb(148, 163, 184))
        }
        "txt" | "log" => FileIconKind::Codicon("\u{ec5e}", Color32::from_rgb(168, 178, 193)),
        _ => FileIconKind::Codicon("\u{ea7b}", Color32::from_rgb(152, 152, 168)),
    }
}

fn classify_file_icon_themed(name: &str, theme: FileIconTheme) -> FileIconKind {
    let base = classify_file_icon(name);
    match theme {
        FileIconTheme::Seti => base,
        FileIconTheme::Modern => match base {
            FileIconKind::Codicon(glyph, col) => {
                let [r, g, b, _] = col.to_srgba_unmultiplied();
                FileIconKind::Codicon(
                    glyph,
                    Color32::from_rgb(
                        r.saturating_add(16),
                        g.saturating_add(16),
                        b.saturating_add(16),
                    ),
                )
            }
            FileIconKind::Badge(label, col, dot) => {
                let [r, g, b, _] = col.to_srgba_unmultiplied();
                FileIconKind::Badge(
                    label,
                    Color32::from_rgb(
                        r.saturating_add(14),
                        g.saturating_add(14),
                        b.saturating_add(14),
                    ),
                    dot,
                )
            }
        },
        FileIconTheme::Minimal => {
            let neutral = Color32::from_rgb(168, 174, 186);
            match base {
                FileIconKind::Codicon(glyph, _) => FileIconKind::Codicon(glyph, neutral),
                FileIconKind::Badge(_, _, _) => FileIconKind::Codicon("\u{ea7b}", neutral),
            }
        }
    }
}

pub fn paint_file_icon(painter: &Painter, c: Pos2, name: &str) {
    paint_file_icon_themed(painter, c, name, FileIconTheme::Seti);
}

#[allow(dead_code)]
pub fn paint_file_icon_themed(painter: &Painter, c: Pos2, name: &str, theme: FileIconTheme) {
    match classify_file_icon_themed(name, theme) {
        FileIconKind::Codicon(glyph, col) => {
            let size = if theme == FileIconTheme::Modern {
                15.0
            } else {
                14.5
            };
            painter.text(c, Align2::CENTER_CENTER, glyph, codicon_font(size), col);
        }
        FileIconKind::Badge(label, col, dot) => {
            let [r, g, b, _] = col.to_srgba_unmultiplied();
            let rect = Rect::from_center_size(c, Vec2::new(14.5, 11.8));
            let (fill_alpha, stroke_alpha, rounding) = if theme == FileIconTheme::Modern {
                (56, 210, 3.2)
            } else {
                (34, 155, 2.4)
            };
            painter.rect_filled(
                rect,
                Rounding::same(rounding),
                Color32::from_rgba_unmultiplied(r, g, b, fill_alpha),
            );
            painter.rect_stroke(
                rect,
                Rounding::same(rounding),
                Stroke::new(
                    0.85_f32,
                    Color32::from_rgba_unmultiplied(r, g, b, stroke_alpha),
                ),
            );
            let font_size = if label.len() <= 1 { 8.4 } else { 7.2 };
            painter.text(
                c,
                Align2::CENTER_CENTER,
                label,
                egui::FontId::monospace(font_size),
                col,
            );
            if let Some(accent_dot) = dot {
                painter.circle_filled(
                    Pos2::new(rect.right() - 1.8, rect.top() + 1.8),
                    1.6,
                    accent_dot,
                );
            }
        }
    }
}

#[cfg(test)]
pub fn file_badge(name: &str, is_dir: bool, expanded: bool) -> (&'static str, Color32) {
    file_badge_themed(name, is_dir, expanded, FileIconTheme::Seti)
}

#[cfg(test)]
pub fn file_badge_themed(
    name: &str,
    is_dir: bool,
    expanded: bool,
    theme: FileIconTheme,
) -> (&'static str, Color32) {
    if is_dir {
        if expanded {
            return ("v", Color32::from_rgb(124, 77, 255));
        }
        return (">", Color32::from_rgb(149, 117, 205));
    }
    match classify_file_icon_themed(name, theme) {
        FileIconKind::Badge(tag, col, _) => (tag, col),
        FileIconKind::Codicon(glyph, col) => {
            let tag = match glyph {
                "\u{eb0f}" => "{}",
                "\u{eaf8}" => "TM",
                "\u{eb1d}" => "MD",
                "\u{ea85}" => "SH",
                "\u{ebc7}" => "PS",
                "\u{eace}" => "DB",
                "\u{ea75}" => "LK",
                "\u{ea68}" => "GT",
                "\u{eb11}" => "EN",
                "\u{eaea}" => "IM",
                "\u{ea98}" => "AR",
                "\u{eb53}" => "LC",
                "\u{eaa4}" => "RM",
                "\u{ec5e}" => "TX",
                _ => "F",
            };
            (tag, col)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinct_file_badges_cover_common_languages_and_special_files() {
        let samples = [
            "main.rs",
            "index.ts",
            "App.tsx",
            "script.js",
            "data.json",
            "Cargo.toml",
            "config.toml",
            "README.md",
            "index.html",
            "styles.css",
            "theme.scss",
            "app.py",
            "server.go",
            "lib.cpp",
            "Main.java",
            "Program.cs",
            "deploy.yml",
            "build.sh",
            "setup.ps1",
            "schema.sql",
            "Cargo.lock",
            "Dockerfile",
            ".gitignore",
            "logo.png",
            "icon.svg",
            ".env.local",
            "package.json",
        ];
        let mut distinct_colors = std::collections::HashSet::new();
        for name in samples {
            let (tag, col) = file_badge(name, false, false);
            assert_ne!(tag, "F", "expected specific badge for {name}");
            distinct_colors.insert((col.r(), col.g(), col.b()));
        }
        assert!(distinct_colors.len() >= 18);
    }

    #[test]
    fn folder_icon_color_uses_vibrant_purple_on_dardcor_default() {
        let def = ThemePalette::dardcor_default();
        assert_eq!(
            folder_icon_color(&def, false, false),
            Color32::from_rgb(167, 123, 255)
        );
        assert_eq!(
            folder_icon_color(&def, true, false),
            Color32::from_rgb(179, 136, 255)
        );
        assert_eq!(ui_icon_glyph(UiIcon::Search), "\u{ea6d}");
        assert_eq!(ui_icon_glyph(UiIcon::SplitVertical), "\u{eb57}");
        assert_eq!(ui_icon_glyph(UiIcon::TerminalPowershell), "\u{ebc7}");
        assert_eq!(ui_icon_glyph(UiIcon::Bookmark), "\u{eaa5}");
        assert_eq!(ui_icon_glyph(UiIcon::PassFilled), "\u{ebb3}");
        assert_eq!(ui_icon_glyph(UiIcon::BellDot), "\u{eb9a}");
        assert_eq!(ui_icon_glyph(UiIcon::GitCommit), "\u{eafc}");
        assert_eq!(ui_icon_glyph(UiIcon::GitMerge), "\u{eafe}");
        assert_eq!(ui_icon_glyph(UiIcon::Archive), "\u{ea98}");
        assert_eq!(ui_icon_glyph(UiIcon::Trash), "\u{ea81}");
    }

    #[test]
    fn provider_assets_and_aliases_cover_all_major_providers() {
        assert!(PROVIDER_PNG_ASSETS.len() >= 170);
        let ctx = egui::Context::default();
        let logos = LogoTextures::load(&ctx).expect("LogoTextures::load succeeds");
        for id in [
            "antigravity",
            "openai",
            "anthropic",
            "gemini",
            "codex",
            "kiro",
            "github",
            "chatgpt-web",
            "gemini-web",
            "bedrock",
            "vertex",
            "deepseek",
            "qwen",
        ] {
            assert!(
                logos.provider_icon(id).is_some(),
                "expected embedded PNG texture for provider {id}"
            );
        }
    }

    #[test]
    fn seti_hex_colors_and_extra_languages_match_v1_parity() {
        assert_eq!(
            file_badge("style.css", false, false).1,
            Color32::from_rgb(81, 154, 186)
        );
        assert_eq!(
            file_badge("index.html", false, false).1,
            Color32::from_rgb(227, 121, 51)
        );
        assert_eq!(
            file_badge("main.go", false, false).1,
            Color32::from_rgb(81, 154, 186)
        );
        assert_eq!(
            file_badge("lib.rs", false, false).1,
            Color32::from_rgb(204, 62, 68)
        );

        for name in [
            "App.svelte",
            "App.vue",
            "Main.hs",
            "Main.scala",
            "core.clj",
            "script.r",
            "calc.jl",
            "app.ex",
        ] {
            let (tag, _) = file_badge(name, false, false);
            assert_ne!(tag, "F", "expected specific badge for {name}");
        }

        let (seti_tag, seti_col) = file_badge_themed("main.rs", false, false, FileIconTheme::Seti);
        let (mod_tag, mod_col) = file_badge_themed("main.rs", false, false, FileIconTheme::Modern);
        let (min_tag, min_col) = file_badge_themed("main.rs", false, false, FileIconTheme::Minimal);
        assert_eq!(seti_tag, "RS");
        assert_eq!(mod_tag, "RS");
        assert_ne!(seti_col, mod_col);
        assert_eq!(min_tag, "F");
        assert_eq!(min_col, Color32::from_rgb(168, 174, 186));
        assert_ne!(
            ui_icon_glyph(UiIcon::ThumbsUp),
            ui_icon_glyph(UiIcon::ThumbsDown)
        );
        assert_ne!(ui_icon_glyph(UiIcon::Mic), ui_icon_glyph(UiIcon::ThumbsUp));

        for ext_file in [
            "notebook.ipynb",
            "report.pdf",
            "data.csv",
            "infra.tf",
            "main.zig",
            "Page.astro",
        ] {
            assert!(!matches!(
                classify_file_icon(ext_file),
                FileIconKind::Codicon("\u{ea7b}", _)
            ));
        }
    }
}
