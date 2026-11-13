//! The Inspector on the Edit page: click a clip and its settings are on the
//! right, without leaving the page. It shows the same panels as the Motion,
//! Look and Sound pages, picked with the tabs at the top.

use crate::{App, BG2, DIM, TEXT};
use eframe::egui;

/// Which of a clip's settings the Inspector is showing.
#[derive(Clone, Copy, PartialEq, Default)]
enum Tab {
    /// Position, size, turn, opacity, crop, keyframes.
    #[default]
    Motion,
    /// Colour and retro looks.
    Look,
    /// Volume, fades, clean-up.
    Sound,
}

impl App {
    pub(crate) fn clip_inspector(&mut self, ui: &mut egui::Ui) {
        // The tab is remembered while the app is open.
        let id = egui::Id::new("clip-inspector-tab");
        let mut tab = ui.data(|d| d.get_temp::<Tab>(id)).unwrap_or_default();
        egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Inspector").font(crate::theme::title_font()).color(TEXT));
                ui.add_space(8.0);
                for (t, name, hint) in [
                    (Tab::Motion, "Size & position", "Move, size, turn, fade, crop and animate the clip"),
                    (Tab::Look, "Look", "Colour and retro looks"),
                    (Tab::Sound, "Sound", "Volume, fades and clean-up"),
                ] {
                    if ui.selectable_label(tab == t, name).on_hover_text(hint).clicked() {
                        tab = t;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✕").on_hover_text("Close (clears the selection)").clicked() {
                        self.selected = None;
                    }
                });
            });
        });
        ui.data_mut(|d| d.insert_temp(id, tab));
        if self.selected.is_none() {
            ui.label(egui::RichText::new("Click a clip on the timeline.").color(DIM));
            return;
        }
        match tab {
            Tab::Motion => self.motion_inspector(ui),
            Tab::Look => self.look_inspector(ui),
            Tab::Sound => self.sound_inspector(ui),
        }
    }
}
