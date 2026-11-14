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
/// The accent colour, which the user can change in Preferences. Kept as
/// 0xRRGGBB in an atomic so any screen can read it without passing it around.
static ACCENT_RGB: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0xE60012);

/// The named accent colours offered in Preferences, Anton Retro red (the default) first.
pub const ACCENT_CHOICES: [(&str, [u8; 3]); 3] = [("Anton Retro red", [230, 0, 18]), ("AntonOS blue", [79, 140, 255]), ("AntonCut orange", [255, 122, 26])];

/// The accent colour now in use.
pub fn accent() -> Color32 {
    let v = ACCENT_RGB.load(std::sync::atomic::Ordering::Relaxed);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Use another accent colour. Call `apply` afterwards so egui's own widgets
/// (links, selections) pick it up too.
pub fn set_accent(rgb: [u8; 3]) {
    let v = (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32;
    ACCENT_RGB.store(v, std::sync::atomic::Ordering::Relaxed);
}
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
    v.hyperlink_color = accent();
    // Selected things wear the accent; the white edge doubles as the focus
    // ring on text fields.
    v.selection.bg_fill = accent().linear_multiply(0.45);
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

// ---- settings panels (Inspector, Look, Motion, Sound) ----------------------

/// Width of the dim name column in a settings row, so every control in a
/// panel starts at the same place.
pub const LABEL_W: f32 = 92.0;
/// Room a slider keeps on its right for its number.
pub const VALUE_W: f32 = 84.0;
/// Height of a folding section's header band.
pub const SECTION_H: f32 = 30.0;
/// Space between one section and the next.
pub const SECTION_GAP: f32 = 6.0;
/// Height of the Inspector's tab bar.
pub const TABS_H: f32 = 26.0;

/// A folding section's header: a band with a chevron, the title, an accent
/// dot when the section's values aren't the defaults, and a reset button
/// on the right (only when `differs` is `Some`). Returns (header clicked,
/// reset clicked).
pub fn section_header(ui: &mut egui::Ui, id: egui::Id, title: &str, openness: f32, differs: Option<bool>) -> (bool, bool) {
    let (row, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), SECTION_H), egui::Sense::click());
    let p = ui.painter();
    let open = openness > 0.0;
    // Square bottom corners while open, so the band joins its body.
    let corners = if open { CornerRadius { nw: RADIUS_CARD, ne: RADIUS_CARD, sw: 0, se: 0 } } else { CornerRadius::same(RADIUS_CARD) };
    p.rect_filled(row, corners, BG2);
    if resp.hovered() {
        p.rect_filled(row, corners, HOVER);
    }
    if open {
        p.line_segment([row.left_bottom(), row.right_bottom()], Stroke::new(1.0_f32, LINE));
    }
    // The chevron turns from pointing right to pointing down as it opens.
    let c = egui::pos2(row.left() + 14.0, row.center().y);
    let a = openness * std::f32::consts::FRAC_PI_2;
    let turn = |x: f32, y: f32| c + Vec2::new(x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos());
    let chevron = if resp.hovered() { TEXT } else { DIM };
    p.line_segment([turn(-2.0, -4.0), turn(2.5, 0.0)], Stroke::new(1.5_f32, chevron));
    p.line_segment([turn(2.5, 0.0), turn(-2.0, 4.0)], Stroke::new(1.5_f32, chevron));
    let text = p.text(egui::pos2(row.left() + 28.0, row.center().y), Align2::LEFT_CENTER, title, title_font(), TEXT);
    let changed = differs == Some(true);
    if changed {
        p.circle_filled(egui::pos2(text.right() + 8.0, row.center().y), 3.0, accent());
    }
    let mut reset = false;
    if differs.is_some() {
        let at = Rect::from_center_size(egui::pos2(row.right() - 16.0, row.center().y), Vec2::new(24.0, 22.0));
        let tip = if changed { format!("Reset {}", title.to_lowercase()) } else { "Already at the defaults".into() };
        reset = crate::icon_at(ui, at, id.with("reset"), crate::Icon::Undo, &tip, changed, false);
    }
    (resp.clicked(), reset)
}

/// The body under a section header: a slightly darker card joined to it.
pub fn section_body<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Color32::from_rgb(25, 25, 29))
        .corner_radius(CornerRadius { nw: 0, ne: 0, sw: RADIUS_CARD, se: RADIUS_CARD })
        .inner_margin(Margin { left: 10, right: 10, top: 8, bottom: 10 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            add(ui)
        })
        .inner
}

/// One settings row: the name in a fixed-width column on the left (bright
/// when its value is changed, dim when not), the control filling the rest.
/// Sliders added inside stretch to the row. Returns the name's response
/// (it can be clicked, e.g. double-clicked to reset) and the control's.
pub fn prop_row<R>(ui: &mut egui::Ui, label: &str, on: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> (egui::Response, R) {
    ui.horizontal(|ui| {
        let h = ui.spacing().interact_size.y;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(LABEL_W, h), egui::Sense::click());
        let p = ui.painter().with_clip_rect(rect);
        p.text(rect.left_center(), Align2::LEFT_CENTER, label, FontId::proportional(FONT_BODY), if on { TEXT } else { DIM });
        ui.spacing_mut().slider_width = (ui.available_width() - VALUE_W).max(40.0);
        (resp, add(ui))
    })
    .inner
}

/// A number box as wide as the space left in its row.
pub fn wide_drag(ui: &mut egui::Ui, drag: egui::DragValue) -> egui::Response {
    let h = ui.spacing().interact_size.y;
    ui.add_sized([ui.available_width(), h], drag)
}

/// Two number boxes sharing a row, e.g. X and Y.
pub fn drag_pair(ui: &mut egui::Ui, a: egui::DragValue, b: egui::DragValue) -> (egui::Response, egui::Response) {
    let h = ui.spacing().interact_size.y;
    let w = ((ui.available_width() - ui.spacing().item_spacing.x) / 2.0).max(30.0);
    (ui.add_sized([w, h], a), ui.add_sized([w, h], b))
}

/// A small dim heading inside a section, for a group of controls.
pub fn sub_heading(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).color(DIM).small());
}

/// Equal-width tabs on a dark strip; the chosen one is filled with the
/// accent. Returns the index clicked.
pub fn segmented(ui: &mut egui::Ui, items: &[(&str, &str)], selected: Option<usize>) -> Option<usize> {
    let (strip, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), TABS_H), egui::Sense::hover());
    ui.painter().rect_filled(strip, RADIUS_SMALL + 2, BG0);
    let n = items.len().max(1) as f32;
    let inner = strip.shrink(2.0);
    let w = inner.width() / n;
    let mut clicked = None;

    if let Some(sel) = selected {
        let anim = ui.ctx().animate_value_with_time(ui.id().with("seg_slide_idx"), sel as f32, 0.16);
        let pill = Rect::from_min_size(egui::pos2(inner.left() + w * anim, inner.top()), Vec2::new(w, inner.height()));
        let p = ui.painter();
        p.rect_filled(pill, RADIUS_SMALL, accent().linear_multiply(0.45));
        p.rect_stroke(pill, RADIUS_SMALL, Stroke::new(1.0_f32, accent().linear_multiply(0.85)), egui::StrokeKind::Inside);
    }

    for (i, (name, hint)) in items.iter().enumerate() {
        let cell = Rect::from_min_size(egui::pos2(inner.left() + w * i as f32, inner.top()), Vec2::new(w, inner.height()));
        let resp = ui.interact(cell, ui.id().with(("segment", i)), egui::Sense::click());
        let on = selected == Some(i);
        let hover_t = ui.ctx().animate_bool_with_time(ui.id().with(("seg_hov", i)), resp.hovered() && !on, 0.14);
        let active_t = ui.ctx().animate_bool_with_time(ui.id().with(("seg_on", i)), on, 0.16);
        let p = ui.painter();
        if hover_t > 0.01 {
            p.rect_filled(cell, RADIUS_SMALL, HOVER.linear_multiply(hover_t));
        }
        let colour = ICON.lerp_to_gamma(Color32::WHITE, active_t.max(hover_t * 0.85));
        p.text(cell.center(), Align2::CENTER_CENTER, *name, FontId::proportional(FONT_BODY), colour);
        if resp.on_hover_text(*hint).clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Smoothly animated sliding pill switch (left = off, right = on).
pub fn animated_switch(ui: &mut egui::Ui, id: egui::Id, on: bool) -> egui::Response {
    let desired = Vec2::new(32.0, 17.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let t = ui.ctx().animate_bool_with_time(id, on, 0.16);
    let hover = ui.ctx().animate_bool_with_time(id.with("hov"), resp.hovered(), 0.12);
    let p = ui.painter();
    let track_col = Color32::from_rgb(52, 54, 62).lerp_to_gamma(accent(), t);
    p.rect_filled(rect, 8.5, track_col);
    if hover > 0.01 {
        p.rect_stroke(rect, 8.5, Stroke::new(1.0_f32, Color32::WHITE.linear_multiply(0.35 * hover)), egui::StrokeKind::Inside);
    }
    let r = 6.2;
    let cx = egui::lerp((rect.left() + r + 2.5)..=(rect.right() - r - 2.5), t);
    p.circle_filled(egui::pos2(cx, rect.center().y), r, Color32::WHITE);
    resp
}
