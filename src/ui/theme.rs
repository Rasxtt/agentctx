use crate::ir::AgentKind;
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle,
};
use std::fs;
use std::path::Path;

// Layered obsidian-charcoal palette inspired by Zed, Linear, and Rerun (re_ui).
pub const BG_BASE: Color32 = Color32::from_rgb(11, 13, 17);
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(15, 18, 24);
pub const BG_SURFACE: Color32 = Color32::from_rgb(20, 24, 33);
pub const BG_SURFACE_HOVER: Color32 = Color32::from_rgb(26, 31, 43);
pub const BG_INPUT: Color32 = Color32::from_rgb(13, 16, 22);
pub const BG_SELECTED: Color32 = Color32::from_rgb(23, 32, 47);

pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(33, 39, 53);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(51, 61, 82);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 245, 249);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(152, 166, 188);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(100, 116, 139);

pub const ACCENT: Color32 = Color32::from_rgb(56, 189, 248);
pub const ACCENT_FILL: Color32 = Color32::from_rgb(14, 148, 214);
pub const ACCENT_FILL_HOVER: Color32 = Color32::from_rgb(28, 166, 232);

pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153);
pub const WARNING: Color32 = Color32::from_rgb(251, 191, 36);
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);

pub fn agent_color(kind: AgentKind) -> Color32 {
    match kind {
        AgentKind::Antigravity => Color32::from_rgb(56, 189, 248), // Electric sky
        AgentKind::ClaudeCode => Color32::from_rgb(245, 158, 11),  // Warm amber
        AgentKind::Codex => Color32::from_rgb(52, 211, 153),       // Mint emerald
    }
}

pub fn agent_short_name(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Antigravity => "AGY",
        AgentKind::ClaudeCode => "Claude",
        AgentKind::Codex => "Codex",
    }
}

pub fn agent_display_name(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Antigravity => "Antigravity",
        AgentKind::ClaudeCode => "Claude Code",
        AgentKind::Codex => "Codex Desktop",
    }
}

pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn configure_modern_theme(ctx: &egui::Context) {
    load_native_fonts(ctx);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.window_margin = egui::Margin::same(16.0);
    style.spacing.indent = 16.0;
    style.spacing.interact_size = egui::vec2(36.0, 30.0);

    // Slim, unobtrusive modern scrollbars
    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 6.0,
        handle_min_length: 28.0,
        bar_inner_margin: 4.0,
        bar_outer_margin: 2.0,
        floating: true,
        ..egui::style::ScrollStyle::thin()
    };

    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(18.0, FontFamily::Proportional),
        ),
        (TextStyle::Body, FontId::new(13.5, FontFamily::Proportional)),
        (
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(11.5, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(12.2, FontFamily::Monospace),
        ),
    ]
    .into();

    let mut v = egui::Visuals::dark();
    v.dark_mode = true;
    v.override_text_color = Some(TEXT_PRIMARY);
    v.panel_fill = BG_BASE;
    v.window_fill = BG_SURFACE;
    v.extreme_bg_color = BG_INPUT;
    v.faint_bg_color = BG_SURFACE;
    v.code_bg_color = BG_INPUT;

    v.window_rounding = Rounding::same(10.0);
    v.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    v.window_shadow = egui::epaint::Shadow::NONE;
    v.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 8.0),
        blur: 18.0,
        spread: 0.0,
        color: Color32::from_black_alpha(110),
    };

    v.widgets.noninteractive.bg_fill = BG_SURFACE;
    v.widgets.noninteractive.weak_bg_fill = BG_SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_SECONDARY);
    v.widgets.noninteractive.rounding = Rounding::same(6.0);

    v.widgets.inactive.bg_fill = BG_SURFACE;
    v.widgets.inactive.weak_bg_fill = BG_SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.inactive.rounding = Rounding::same(6.0);

    v.widgets.hovered.bg_fill = BG_SURFACE_HOVER;
    v.widgets.hovered.weak_bg_fill = BG_SURFACE_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.hovered.rounding = Rounding::same(6.0);
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = BG_SELECTED;
    v.widgets.active.weak_bg_fill = BG_SELECTED;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.active.rounding = Rounding::same(6.0);
    v.widgets.active.expansion = 0.0;

    v.widgets.open.bg_fill = BG_SURFACE_HOVER;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.widgets.open.rounding = Rounding::same(6.0);

    v.selection.bg_fill = with_alpha(ACCENT, 55);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = WARNING;
    v.error_fg_color = DANGER;

    style.visuals = v;
    ctx.set_style(style);
}

fn load_native_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let proportional_candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\SegUIVar.ttf",
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\bahnschrift.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/HelveticaNeue.ttc",
        ]
    } else {
        &[
            "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ]
    };

    let mono_candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\CascadiaMono.ttf",
            r"C:\Windows\Fonts\CascadiaCode.ttf",
            r"C:\Windows\Fonts\consola.ttf",
        ]
    } else if cfg!(target_os = "macos") {
        &["/System/Library/Fonts/SFNSMono.ttf"]
    } else {
        &[
            "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ]
    };

    if let Some(bytes) = load_first_existing_font(proportional_candidates) {
        fonts
            .font_data
            .insert("native_sans".to_owned(), FontData::from_owned(bytes));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "native_sans".to_owned());
        }
    }

    if let Some(bytes) = load_first_existing_font(mono_candidates) {
        fonts
            .font_data
            .insert("native_mono".to_owned(), FontData::from_owned(bytes));
        if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
            family.insert(0, "native_mono".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

fn load_first_existing_font(paths: &[&str]) -> Option<Vec<u8>> {
    for p in paths {
        if Path::new(p).is_file() {
            if let Ok(bytes) = fs::read(p) {
                return Some(bytes);
            }
        }
    }
    None
}
