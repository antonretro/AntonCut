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

/// A folding section's header (see the kit's `section_header`), with the
/// reset button drawn as AntonCut's undo icon. Returns (header clicked,
/// reset clicked).
pub fn section_header(ui: &mut egui::Ui, id: egui::Id, title: &str, openness: f32, differs: Option<bool>) -> (bool, bool) {
    anton_ui::theme::section_header(ui, id, title, openness, differs, |ui, slot| crate::icon_at(ui, slot.rect, slot.id, crate::Icon::Undo, slot.tip, slot.enabled, false))
}
