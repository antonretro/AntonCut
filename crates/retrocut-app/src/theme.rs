//! AntonCut's look in one place: colours, corner sizes, spacing, type sizes
//! and the interface font.
//!
//! It follows the AntonOS family look (near-black backgrounds, dark panels
//! with a thin light edge, one scale of corner sizes, white text with a
//! dimmed second tone) but stays dense, because this is a desktop editor and
//! not a TV screen. Change a value here and every page follows.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Margin, Painter, Rect, Shadow, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::Arc;

// ---- colours ---------------------------------------------------------------

/// The one accent colour. Every highlighted, selected or "on" thing uses it,
/// so changing it here recolours the whole app.
pub const ACCENT: Color32 = Color32::from_rgb(255, 122, 26);
pub const PLAYHEAD: Color32 = Color32::from_rgb(235, 64, 58);
/// Viewer, timeline and page backgrounds: the darkest layer.
pub const BG0: Color32 = Color32::from_rgb(11, 11, 13);
/// Panels.
pub const BG1: Color32 = Color32::from_rgb(21, 21, 24);
/// Bars, headers and strips.
pub const BG2: Color32 = Color32::from_rgb(30, 30, 34);
/// Windows sit a step above the panels so they read as floating.
pub const WINDOW: Color32 = Color32::from_rgb(34, 34, 39);
/// Dividing lines: about white at 8% over a panel.
pub const LINE: Color32 = Color32::from_rgb(44, 44, 50);
/// Thin light edge round windows and menus, the "glass" rim.
pub const EDGE: Color32 = Color32::from_rgba_premultiplied(20, 20, 20, 20);
pub const TEXT: Color32 = Color32::from_rgb(228, 228, 233);
/// The second, dimmed text tone.
pub const DIM: Color32 = Color32::from_rgb(138, 138, 148);
/// Icons at rest, and when they cannot be used.
pub const ICON: Color32 = Color32::from_rgb(196, 196, 204);
pub const ICON_OFF: Color32 = Color32::from_rgb(80, 80, 88);
/// Hover wash on flat (frameless) buttons, and the stronger one while pressed.
pub const HOVER: Color32 = Color32::from_rgba_premultiplied(18, 18, 18, 18);
pub const PRESS: Color32 = Color32::from_rgba_premultiplied(30, 30, 30, 30);
/// Keyboard focus ring.
pub const FOCUS: Color32 = Color32::from_rgba_premultiplied(170, 170, 170, 170);

pub const CLIP_VIDEO: Color32 = Color32::from_rgb(58, 108, 172);
pub const CLIP_AUDIO: Color32 = Color32::from_rgb(48, 136, 92);
pub const CLIP_STILL: Color32 = Color32::from_rgb(138, 92, 176);
/// Waveform drawn on audio clips.
pub const WAVE: Color32 = Color32::from_rgb(150, 232, 186);

// Button fills: rest, hover and pressed.
const FILL: Color32 = Color32::from_rgb(40, 40, 46);
const FILL_HOVER: Color32 = Color32::from_rgb(53, 53, 60);
const FILL_PRESS: Color32 = Color32::from_rgb(64, 64, 72);

// ---- corners, spacing, sizes -----------------------------------------------

/// Small controls: buttons, fields, chips.
pub const RADIUS_SMALL: u8 = 4;
/// Cards and panels.
pub const RADIUS_CARD: u8 = 6;
/// Windows.
pub const RADIUS_WINDOW: u8 = 8;

/// Height of a toolbar control, icon or text, so a toolbar row lines up.
pub const TOOL_H: f32 = 24.0;
/// Side padding inside a text toolbar button.
pub const TOOL_PAD: f32 = 8.0;
/// Height of a panel title strip.
pub const HEADER_H: f32 = 26.0;

pub const FONT_SMALL: f32 = 10.5;
pub const FONT_BODY: f32 = 12.0;
pub const FONT_TITLE: f32 = 12.5;
pub const FONT_HEADING: f32 = 14.0;

/// Font family of the semibold interface face, for titles.
const STRONG: &str = "ui-strong";

pub fn title_font() -> FontId {
    FontId::new(FONT_TITLE, FontFamily::Name(STRONG.into()))
}

// ---- set-up ----------------------------------------------------------------

/// Put Segoe UI (Windows' own interface face) in front of egui's thin default
/// for all ordinary text, and its semibold for titles. Missing files are
/// skipped, so the app still runs with egui's font on a PC without them.
pub fn install_fonts(fonts: &mut egui::FontDefinitions) {
    let dir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:/Windows")).join("Fonts");
    let read = |file: &str| std::fs::read(dir.join(file)).ok();
    let mut base = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(bytes) = read("segoeui.ttf") {
        fonts.font_data.insert("ui".into(), Arc::new(egui::FontData::from_owned(bytes)));
        base.insert(0, "ui".into());
        fonts.families.insert(FontFamily::Proportional, base.clone());
    }
    // Always define the family, even without the file, so titles never ask
    // for one that is not there.
    let mut strong = base;
    if let Some(bytes) = read("seguisb.ttf") {
        fonts.font_data.insert(STRONG.into(), Arc::new(egui::FontData::from_owned(bytes)));
        strong.insert(0, STRONG.into());
    }
    fonts.families.insert(FontFamily::Name(STRONG.into()), strong);
}

/// egui's colours, corners and spacing for the whole app. Call once at start,
/// after the fonts are installed.
pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG1;
    v.window_fill = WINDOW;
    v.extreme_bg_color = BG0;
    v.faint_bg_color = Color32::from_rgb(25, 25, 29);
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    // Selected things wear the accent; the white edge doubles as the focus
    // ring on text fields.
    v.selection.bg_fill = ACCENT.linear_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::from_gray(245));

    v.window_corner_radius = CornerRadius::same(RADIUS_WINDOW);
    v.menu_corner_radius = CornerRadius::same(RADIUS_CARD);
    v.window_stroke = Stroke::new(1.0_f32, EDGE);
    v.window_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(130) };
    v.popup_shadow = Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(110) };

    let small = CornerRadius::same(RADIUS_SMALL);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = BG1;
    w.noninteractive.weak_bg_fill = BG1;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    w.noninteractive.corner_radius = small;
    w.inactive.bg_fill = FILL;
    w.inactive.weak_bg_fill = FILL;
    w.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(12));
    w.inactive.fg_stroke = Stroke::new(1.0_f32, ICON);
    w.inactive.corner_radius = small;
    w.hovered.bg_fill = FILL_HOVER;
    w.hovered.weak_bg_fill = FILL_HOVER;
    w.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(34));
    w.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    w.hovered.corner_radius = small;
    w.hovered.expansion = 0.0;
    // Pressed and keyboard-focused share this state in egui, so its edge is
    // bright enough to read as a focus ring.
    w.active.bg_fill = FILL_PRESS;
    w.active.weak_bg_fill = FILL_PRESS;
    w.active.bg_stroke = Stroke::new(1.0_f32, FOCUS);
    w.active.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    w.active.corner_radius = small;
    w.active.expansion = 0.0;
    w.open.bg_fill = FILL_HOVER;
    w.open.weak_bg_fill = FILL_HOVER;
    w.open.bg_stroke = Stroke::new(1.0_f32, Color32::from_white_alpha(34));
    w.open.corner_radius = small;
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(6.0, 4.0);
        s.spacing.button_padding = Vec2::new(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.spacing.window_margin = Margin::same(12);
        s.spacing.menu_margin = Margin::same(6);
        use egui::{FontFamily::Monospace, FontFamily::Proportional, TextStyle};
        s.text_styles = [
            (TextStyle::Small, FontId::new(FONT_SMALL, Proportional)),
            (TextStyle::Body, FontId::new(FONT_BODY, Proportional)),
            (TextStyle::Button, FontId::new(FONT_BODY, Proportional)),
            (TextStyle::Heading, FontId::new(FONT_HEADING, FontFamily::Name(STRONG.into()))),
            (TextStyle::Monospace, FontId::new(12.0, Monospace)),
        ]
        .into();
    });
}

// ---- shared pieces ---------------------------------------------------------

/// The title in a panel's header strip, the same on every page.
pub fn panel_title(p: &Painter, head: Rect, title: impl ToString) {
    p.text(head.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, title.to_string(), title_font(), TEXT);
}

/// A centred, dim one-line hint for a page or panel with nothing in it yet.
pub fn empty_hint(ui: &mut egui::Ui, text: &str) {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(text).color(DIM));
    });
}
