//! The Preferences window (Edit menu, Ctrl+,): the few choices that are
//! kept between runs, all in one place.
//!
//! Every change is saved the moment it is made, so there is no OK or Cancel.
//! Only settings that really do something are listed here.

use crate::{App, accent, DIM};
use eframe::egui::{self, Align2, Vec2};
use retrocut_core::Format;

/// What a new project starts as: the saved answer and the words for it.
const MAKES: [(&str, &str); 3] = [("youtube", "YouTube videos"), ("shorts", "Shorts, Reels and TikToks"), ("both", "Both")];

/// How the saved frame rate reads in the list. No saved rate means new
/// projects follow the first video that is added.
fn fps_label(fps: Option<(u32, u32)>) -> String {
    match fps {
        None => "Match my first video".into(),
        Some((n, d)) => match Format::RATES.iter().find(|r| r.1 * d == r.2 * n) {
            Some(r) => format!("{} fps", r.0),
            None => format!("{:.2} fps", n as f64 / d.max(1) as f64),
        },
    }
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(egui::RichText::new(text).strong().color(accent()));
    ui.add_space(2.0);
}

impl App {
    /// Call once a frame (from `help_windows`).
    pub(crate) fn prefs_window(&mut self, ctx: &egui::Context) {
        let mut open = self.h.prefs;
        if !open {
            return;
        }
        egui::Window::new("Preferences").open(&mut open).collapsible(false).resizable(false).default_width(420.0).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
                self.prefs_general(ui);
                self.prefs_appearance(ui, ctx);
                self.prefs_saving(ui);
                self.prefs_library(ui, ctx);

                heading(ui, "Updates");
                crate::updates::update_checkboxes(ui, &mut self.x.settings);

                heading(ui, "Keyboard");
                if ui.button("Show keyboard shortcuts").clicked() {
                    self.h.keys = true;
                }
            });
        });
        self.h.prefs = open;
    }

    /// The accent colour: three named choices or any colour.
    fn prefs_appearance(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(ui, "Appearance");
        ui.label(egui::RichText::new("Accent colour: selected tabs, buttons and highlights").color(DIM));
        let now = self.x.settings.accent.unwrap_or(crate::theme::ACCENT_CHOICES[0].1);
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            for (name, rgb) in crate::theme::ACCENT_CHOICES {
                let colour = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                let text = egui::RichText::new(format!("\u{25CF} {name}")).color(colour);
                if ui.selectable_label(now == rgb, text).clicked() {
                    picked = Some(rgb);
                }
            }
            let mut any = now;
            if ui.color_edit_button_srgb(&mut any).on_hover_text("Any colour").changed() {
                picked = Some(any);
            }
        });
        if let Some(rgb) = picked {
            self.x.settings.accent = Some(rgb);
            self.x.settings.save();
            crate::theme::set_accent(rgb);
            crate::theme::apply(ctx);
            ctx.request_repaint();
        }
    }

    fn prefs_general(&mut self, ui: &mut egui::Ui) {
        heading(ui, "General");
        ui.label(egui::RichText::new("New projects start as").color(DIM));
        for (key, label) in MAKES {
            let on = self.x.settings.makes.as_deref() == Some(key);
            if ui.radio(on, label).clicked() && !on {
                self.x.settings.makes = Some(key.into());
                self.x.settings.save();
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Frame rate for new projects").color(DIM));
            let mut pick = None;
            egui::ComboBox::from_id_salt("prefs-fps").selected_text(fps_label(self.x.settings.fps)).show_ui(ui, |ui| {
                if ui.selectable_label(self.x.settings.fps.is_none(), fps_label(None)).clicked() {
                    pick = Some(None);
                }
                for (label, n, d) in Format::RATES {
                    if ui.selectable_label(self.x.settings.fps == Some((n, d)), format!("{label} fps")).clicked() {
                        pick = Some(Some((n, d)));
                    }
                }
            });
            if let Some(fps) = pick.filter(|p| *p != self.x.settings.fps) {
                self.x.settings.fps = fps;
                self.x.settings.save();
            }
        });
    }

    fn prefs_saving(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Saving");
        let mut auto = !self.x.settings.no_autosave;
        let check = ui.checkbox(&mut auto, "Save changes automatically").on_hover_text("Your work is always saved when you close AntonCut, even with this off.");
        if check.changed() {
            self.x.settings.no_autosave = !auto;
            self.x.settings.save();
        }
        let folder = crate::autosave::projects_folder().map(|f| f.display().to_string()).unwrap_or_else(|| "Your Documents folder".into());
        ui.label(egui::RichText::new("New projects are saved in").color(DIM));
        ui.label(folder);
    }

    fn prefs_library(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        heading(ui, "Library");
        ui.label(egui::RichText::new("Footage folders. Files stay where they are.").color(DIM));
        if self.x.settings.libraries.is_empty() {
            ui.label(egui::RichText::new("No folders yet.").color(DIM));
        }
        let mut remove = None;
        for (i, dir) in self.x.settings.libraries.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button("Remove").on_hover_text("Unlink this folder. Nothing is deleted.").clicked() {
                    remove = Some(i);
                }
                ui.add(egui::Label::new(dir.display().to_string()).truncate());
            });
        }
        let mut rescan = false;
        if let Some(i) = remove {
            self.x.settings.libraries.remove(i);
            self.x.settings.save();
            self.x.root = None;
            rescan = true;
        }
        if ui.button("Add a folder…").clicked() {
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                if self.x.settings.add_library(dir) {
                    self.x.settings.save();
                    rescan = true;
                }
            }
        }
        if rescan {
            self.rescan_library(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_rates_read_the_way_the_frame_rate_menu_does() {
        assert_eq!(fps_label(None), "Match my first video");
        assert_eq!(fps_label(Some((30000, 1001))), "29.97 fps");
        assert_eq!(fps_label(Some((60, 1))), "60 fps");
        assert_eq!(fps_label(Some((48, 1))), "48.00 fps");
    }

    #[test]
    fn every_offered_frame_rate_has_a_name_and_the_choices_are_the_known_ones() {
        for (label, n, d) in Format::RATES {
            assert_eq!(fps_label(Some((n, d))), format!("{label} fps"));
        }
        let keys: Vec<&str> = MAKES.iter().map(|m| m.0).collect();
        assert_eq!(keys, ["youtube", "shorts", "both"]);
    }
}
