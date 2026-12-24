use crate::ir::AgentKind;
use chrono::{DateTime, Utc};
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Stroke, TextStyle,
};
use std::fs;
use std::path::Path;

// Exact palette extracted from the reference design (deep midnight slate + crisp 1px borders + electric sky cyan)
pub const BG_BASE: Color32 = Color32::from_rgb(11, 15, 23); // #0B0F17
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(14, 19, 29); // #0E131D
pub const BG_CARD: Color32 = Color32::from_rgb(16, 22, 33); // #101621
pub const BG_SURFACE: Color32 = Color32::from_rgb(19, 26, 38); // #131A26
pub const BG_SURFACE_HOVER: Color32 = Color32::from_rgb(26, 35, 51); // #1A2333
pub const BG_INPUT: Color32 = Color32::from_rgb(10, 14, 21); // #0A0E15
pub const BG_SELECTED_ROW: Color32 = Color32::from_rgb(20, 31, 48); // #141F30
pub const BG_SELECTED_CARD: Color32 = Color32::from_rgb(19, 30, 47); // #131E2F

pub const BORDER_DIVIDER: Color32 = Color32::from_rgb(26, 34, 48); // #1A2230
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(30, 39, 54); // #1E2736
pub const BORDER_STRONG: Color32 = Color32::from_rgb(44, 57, 79); // #2C394F
pub const DOT_GRID: Color32 = Color32::from_rgb(28, 37, 54); // #1C2536

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 245, 249); // #F1F5F9
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(148, 163, 184); // #94A3B8
pub const TEXT_MUTED: Color32 = Color32::from_rgb(104, 120, 144); // #687890
pub const TEXT_ON_CYAN: Color32 = Color32::from_rgb(8, 18, 30); // #08121E

pub const ACCENT: Color32 = Color32::from_rgb(56, 189, 248); // #38BDF8
pub const ACCENT_CTA: Color32 = Color32::from_rgb(54, 188, 248); // #36BCF8
pub const ACCENT_CTA_HOVER: Color32 = Color32::from_rgb(86, 204, 255);

pub const SUCCESS: Color32 = Color32::from_rgb(52, 211, 153); // #34D399
pub const SUCCESS_TEXT: Color32 = Color32::from_rgb(110, 231, 183); // #6EE7B7
pub const SUCCESS_BG: Color32 = Color32::from_rgb(14, 34, 27); // #0E221B
pub const SUCCESS_BORDER: Color32 = Color32::from_rgb(27, 67, 50); // #1B4332

pub const WARNING: Color32 = Color32::from_rgb(245, 158, 11); // #F59E0B
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113); // #F87171

pub fn agent_color(kind: AgentKind) -> Color32 {
    match kind {
        AgentKind::Antigravity => ACCENT,
        AgentKind::ClaudeCode => WARNING,
        AgentKind::Codex => SUCCESS,
    }
}

pub fn agent_pill_colors(kind: AgentKind) -> (Color32, Color32, Color32) {
    match kind {
        AgentKind::Antigravity => (
            Color32::from_rgb(16, 38, 58),
            Color32::from_rgb(30, 74, 108),
            Color32::from_rgb(103, 208, 255),
        ),
        AgentKind::ClaudeCode => (
            Color32::from_rgb(43, 31, 15),
            Color32::from_rgb(92, 62, 24),
            Color32::from_rgb(251, 184, 72),
        ),
        AgentKind::Codex => (
            Color32::from_rgb(15, 41, 33),
            Color32::from_rgb(28, 79, 62),
            Color32::from_rgb(74, 222, 165),
        ),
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

pub fn format_relative_time(ts: Option<DateTime<Utc>>) -> String {
    let Some(dt) = ts else {
        return "-".to_string();
    };
    let delta = Utc::now().signed_duration_since(dt);
    let secs = delta.num_seconds();
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3600 {
        format!("{}m ago", delta.num_minutes())
    } else if secs < 86_400 {
        format!("{}h ago", delta.num_hours())
    } else if delta.num_days() == 1 {
        "Yesterday".to_string()
    } else if delta.num_days() < 7 {
        format!("{} days ago", delta.num_days())
    } else {
        dt.format("%b %d").to_string()
    }
}

pub fn format_bytes_human(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn configure_modern_theme(ctx: &egui::Context) {
    load_native_fonts(ctx);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = egui::Margin::same(16.0);
    style.spacing.indent = 16.0;
    style.spacing.interact_size = egui::vec2(28.0, 20.0);

    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 5.0,
        handle_min_length: 28.0,
        bar_inner_margin: 3.0,
        bar_outer_margin: 2.0,
        floating: true,
        ..egui::style::ScrollStyle::thin()
    };

    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(17.5, FontFamily::Proportional),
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
    v.window_fill = BG_CARD;
    v.extreme_bg_color = BG_INPUT;
    v.faint_bg_color = BG_SURFACE;
    v.code_bg_color = BG_INPUT;

    v.window_rounding = Rounding::same(10.0);
    v.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    v.window_shadow = egui::epaint::Shadow::NONE;
    v.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 10.0),
        blur: 24.0,
        spread: 0.0,
        color: Color32::from_black_alpha(150),
    };

    v.widgets.noninteractive.bg_fill = BG_SURFACE;
    v.widgets.noninteractive.weak_bg_fill = BG_SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_SECONDARY);
    v.widgets.noninteractive.rounding = Rounding::same(6.0);

    v.widgets.inactive.bg_fill = BG_INPUT;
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

    v.widgets.active.bg_fill = BG_SELECTED_CARD;
    v.widgets.active.weak_bg_fill = BG_SELECTED_CARD;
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
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\SegUIVar.ttf",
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
