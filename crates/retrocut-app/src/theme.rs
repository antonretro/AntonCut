//! AntonCut's look. Almost all of it comes from the shared `anton-ui` kit
//! (colours, corner sizes, spacing, type sizes, the interface font and the
//! settings-panel widgets), so AntonCut, SMW Studio and the rest of the suite
//! look the same and a change in the kit reaches every app.
//!
//! Only what belongs to a video editor alone lives here: the clip and
//! playhead colours, AntonCut's own accent list, and the section header's
//! reset button, which is drawn with AntonCut's icon set.

use eframe::egui::{self, Color32};

pub use anton_ui::theme::*;

/// The named accent colours offered in Preferences, Anton Retro red (the default) first.
pub const ACCENT_CHOICES: [(&str, [u8; 3]); 3] = [("Anton Retro red", [230, 0, 18]), ("AntonOS blue", [79, 140, 255]), ("AntonCut orange", [255, 122, 26])];

pub const PLAYHEAD: Color32 = Color32::from_rgb(235, 64, 58);

pub const CLIP_VIDEO: Color32 = Color32::from_rgb(58, 108, 172);
pub const CLIP_AUDIO: Color32 = Color32::from_rgb(48, 136, 92);
pub const CLIP_STILL: Color32 = Color32::from_rgb(138, 92, 176);
/// Waveform drawn on audio clips.
pub const WAVE: Color32 = Color32::from_rgb(150, 232, 186);

pub fn prop_row<R>(ui: &mut egui::Ui, label: &str, on: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> (egui::Response, R) {
    let mut start_x = 0.0f32;
    let mut top = 0.0f32;
    let mut avail_w = 0.0f32;
    let mut h = 0.0f32;
    let mut track_w = 0.0f32;
    let (resp, out) = anton_ui::theme::prop_row(ui, label, on, |ui| {
        start_x = ui.cursor().left();
        top = ui.cursor().top();
        avail_w = ui.available_width();
        h = ui.spacing().interact_size.y;
        let out = add(ui);
        track_w = ui.spacing().slider_width.max(24.0);
        out
    });
    if avail_w > 0.0 {
        let end_x = (start_x + avail_w).max(start_x + track_w);
        let track_rect = egui::Rect::from_min_size(egui::pos2(start_x, top), egui::vec2(track_w, h));
        let row_rect = resp.rect.union(egui::Rect::from_min_max(track_rect.left_top(), egui::pos2(end_x, track_rect.bottom())));
        crate::ai_fx::record_inspector_row(ui.ctx(), label, row_rect, track_rect);
    }
    (resp, out)
}

/// A folding section's header (see the kit's `section_header`), with the
/// reset button drawn as AntonCut's undo icon. Returns (header clicked,
/// reset clicked).
pub fn section_header(ui: &mut egui::Ui, id: egui::Id, title: &str, openness: f32, differs: Option<bool>) -> (bool, bool) {
    anton_ui::theme::section_header(ui, id, title, openness, differs, |ui, slot| crate::icon_at(ui, slot.rect, slot.id, crate::Icon::Undo, slot.tip, slot.enabled, false))
}

/// A menu entry whose text may end in a shortcut after three spaces
/// ("Delete   Del"): the shortcut is drawn right-aligned and dimmed, the way
/// desktop menus show it.
pub(crate) fn menu_button(text: impl Into<String>) -> egui::Button<'static> {
    let text: String = text.into();
    match text.rsplit_once("   ") {
        Some((label, keys)) if !keys.trim().is_empty() && keys.len() <= 18 => {
            egui::Button::new(label.trim_end().to_string()).shortcut_text(keys.trim().to_string())
        }
        _ => egui::Button::new(text),
    }
}
