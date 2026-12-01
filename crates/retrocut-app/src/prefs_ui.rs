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
        let tab_id = egui::Id::new("prefs_active_tab");
        let mut tab: usize = ctx.data_mut(|d| *d.get_temp_mut_or_default(tab_id));
        const TABS: [&str; 6] = [
            "General & Saving",
            "Timeline & Presets",
            "Playback & Viewer",
            "Appearance & Buddy",
            "Shortcuts",
            "AI packs",
        ];

        // A fixed size from the screen, so the window never comes up squeezed
        // to an old remembered size: most pages fit with no scroll bar.
        let screen = ctx.screen_rect().size();
        let size = Vec2::new((screen.x - 80.0).clamp(560.0, 820.0), (screen.y - 140.0).clamp(400.0, 820.0));
        egui::Window::new("Preferences")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .fixed_size(size)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                // Pin the body to the window's full height: in a row, the settings
                // column otherwise only grows as tall as the short tab list
                // (Preferences came up as a 200 px strip, Nov 29).
                let body_h = (size.y - 50.0).max(300.0);
                ui.set_min_height(body_h);
                ui.horizontal_top(|ui| {
                    ui.set_min_height(body_h);
                    ui.vertical(|ui| {
                        ui.set_width(150.0);
                        for (i, label) in TABS.iter().enumerate() {
                            if ui.selectable_label(tab == i, *label).clicked() {
                                tab = i;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .min_scrolled_height(body_h)
                            .max_height(body_h)
                            .show(ui, |ui| match tab {
                            0 => {
                                self.prefs_general(ui);
                                self.prefs_saving(ui);
                                self.prefs_phone(ui);
                                self.prefs_library(ui, ctx);
                                heading(ui, "Updates");
                                crate::updates::update_checkboxes(ui, &mut self.x.settings);
                            }
                            1 => self.prefs_timeline_and_presets(ui),
                            2 => self.prefs_playback(ui),
                            3 => self.prefs_appearance(ui, ctx),
                            4 => self.prefs_shortcuts(ui),
                            _ => self.prefs_packs(ui),
                        });
                    });
                });
            });
        ctx.data_mut(|d| d.insert_temp(tab_id, tab));
        self.h.prefs = open;
    }

    fn prefs_timeline_and_presets(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Timeline Behaviour");
        let mut lock_px = self.x.settings.default_cross_track_lock_px.unwrap_or(32.0);
        ui.horizontal(|ui| {
            ui.label("Vertical cross-track alignment lock:");
            if ui.add(egui::Slider::new(&mut lock_px, 0.0..=80.0).suffix(" px")).on_hover_text("How far horizontally you must drag before a clip unlocks from its time column when moving between tracks").changed() {
                self.x.settings.default_cross_track_lock_px = Some(lock_px);
                self.x.settings.save();
            }
        });
        ui.add_space(4.0);

        heading(ui, "Saved Element Presets");
        if self.presets.presets.is_empty() {
            ui.label(egui::RichText::new("No saved Element Presets yet. Right-click any clip on the timeline → \"★ Save as Element Preset...\"").small().color(DIM));
        } else {
            let list = self.presets.presets.clone();
            let mut edit_id: Option<String> = None;
            let mut del_id: Option<String> = None;
            for p in &list {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("★ {}", p.name)).strong());
                    ui.label(egui::RichText::new(format!("({:.1}s · {} FX)", p.duration.secs(), p.effects.iter().filter(|e| e.on).count())).small().color(DIM));
                    if ui.small_button("\u{E3B4} Edit").clicked() {
                        edit_id = Some(p.id.clone());
                    }
                    if ui.small_button("Delete").clicked() {
                        del_id = Some(p.id.clone());
                    }
                });
            }
            if let Some(pid) = edit_id {
                self.h.prefs = false;
                self.enter_preset_editor(&pid);
            }
            if let Some(pid) = del_id {
                self.delete_element_preset(&pid);
            }
        }
    }

    fn prefs_playback(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Default Preview Quality");
        ui.label(egui::RichText::new("Higher quality uses native resolution instead of proxies.").small().color(DIM));
        for (idx, label, q) in [
            (0u8, "Fast (Proxy / 540p — smoothest scrubbing)", crate::PreviewQuality::Fast),
            (1u8, "High (720p)", crate::PreviewQuality::High),
            (2u8, "Full (Native 1080p+ resolution)", crate::PreviewQuality::Full),
        ] {
            let on = self.x.settings.default_preview_quality == idx;
            if ui.radio(on, label).clicked() {
                self.x.settings.default_preview_quality = idx;
                self.x.settings.save();
                self.preview_quality = q;
                self.rev += 1;
            }
        }
        heading(ui, "Graphics");
        ui.label(egui::RichText::new("How AntonCut talks to your graphics card. Changes take effect next time you open AntonCut.").small().color(DIM));
        for (idx, label, tip) in [
            (0u8, "Automatic (recommended)", "Vulkan if your graphics card has it, otherwise DirectX 12"),
            (1u8, "Vulkan", "Fast, and copes with big projects with lots of thumbnails"),
            (2u8, "DirectX 12", "Try this if the picture looks wrong or AntonCut won't start with Vulkan. Very big projects can run out of graphics memory"),
        ] {
            let on = self.x.settings.graphics == idx;
            if ui.radio(on, label).on_hover_text(tip).clicked() && !on {
                self.x.settings.graphics = idx;
                self.x.settings.save();
                self.status = "Graphics change saved: close and reopen AntonCut to use it.".into();
            }
        }
        if let Some(now) = crate::GPU_IN_USE.get() {
            ui.label(egui::RichText::new(format!("In use now: {now}")).small().color(DIM));
        }
        heading(ui, "Dropping clips");
        if ui.checkbox(&mut self.x.settings.stack_clips, "Stack clips instead of overwriting").on_hover_text("Off (as in other editors): a clip dropped or moved onto a row cuts away what it covers on that row. On: it stacks over it. Hold Alt while dropping to do the other one once").changed() {
            self.x.settings.save();
        }
        heading(ui, "Scroll bar speed");
        let mut speed = self.x.settings.scroll_bar_speed() * 100.0;
        if ui.add(egui::Slider::new(&mut speed, 5.0..=100.0).suffix(" %")).on_hover_text("How fast dragging the timeline's scroll bar moves the view when zoomed in. 100 % is a normal scroll bar; lower is gentler. Shift while dragging is always extra fine").changed() {
            self.x.settings.scroll_bar_speed_set = Some(speed / 100.0);
            self.x.settings.save();
        }
        heading(ui, "Skimming");
        if ui.checkbox(&mut self.x.settings.skim, "Skim every clip, not just the selected one").on_hover_text("Off (as in Resolve): hovering shows frames in the viewer only over the selected clip, which keeps editing smooth in big projects. On: any clip under the mouse").changed() {
            self.x.settings.save();
            self.skim = None;
        }
        heading(ui, "Viewer Scale");
        ui.horizontal(|ui| {
            for (label, sc) in [
                ("Fit", crate::ViewerScale::Fit),
                ("50%", crate::ViewerScale::Percent(0.5)),
                ("100%", crate::ViewerScale::Percent(1.0)),
                ("200%", crate::ViewerScale::Percent(2.0)),
            ] {
                if ui.selectable_label(self.viewer_scale == sc, label).clicked() {
                    self.viewer_scale = sc;
                }
            }
        });
    }

    fn prefs_shortcuts(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Quick Shortcuts");
        for (key, desc) in [
            ("Space / K", "Play / Pause"),
            ("J / L", "Shuttle Backward / Forward"),
            ("B / Ctrl+B", "Blade Tool / Split at Playhead"),
            ("G", "Group Selected Clips"),
            ("Ctrl+Alt+L", "Link / Glue Selected Clips"),
            ("F", "Freeze Frame (2s) at Playhead"),
            ("F11 / Esc", "Toggle / Exit Fullscreen Viewer"),
            ("F1", "Open Documentation"),
        ] {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(key).monospace().strong().color(accent()));
                ui.label(desc);
            });
        }
        ui.add_space(8.0);
        if ui.button("Open Full Shortcuts Reference").clicked() {
            self.h.keys = true;
        }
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
                // The selected one sits on its own accent colour, so its text
                // goes white with a tick (it was red on red, Nov 29).
                let selected = now == rgb;
                let text = if selected {
                    egui::RichText::new(format!("\u{2714} {name}")).color(egui::Color32::WHITE).strong()
                } else {
                    egui::RichText::new(format!("\u{25CF} {name}")).color(colour)
                };
                if ui.selectable_label(selected, text).clicked() {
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

        heading(ui, "UI Animations");
        let mut anim = self.x.settings.ui_animation_scale.unwrap_or(1.0);
        ui.horizontal(|ui| {
            ui.label("Animation smoothness:");
            if ui.add(egui::Slider::new(&mut anim, 0.0..=2.0).custom_formatter(|v, _| {
                if v < 0.05 { "Off".into() } else if v < 0.7 { "Snappy".into() } else if v < 1.4 { "Smooth".into() } else { "Silky".into() }
            })).changed() {
                self.x.settings.ui_animation_scale = Some(anim);
                self.x.settings.save();
                ctx.style_mut(|s| s.animation_time = 0.14 * anim);
            }
        });

        heading(ui, "Retro Buddy Assistant");
        let mut show_buddy = !self.x.settings.hide_retro_buddy;
        if ui.checkbox(&mut show_buddy, "Show low-poly 3D Retro Buddy during tours & Learn tips").changed() {
            self.x.settings.hide_retro_buddy = !show_buddy;
            self.x.settings.save();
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
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Captions stay up through pauses up to").color(DIM));
            let default = retrocut_core::captions::CaptionRules::default().hold_gap;
            let mut hold = self.x.settings.caption_hold.unwrap_or(default);
            let slider = ui
                .add(egui::Slider::new(&mut hold, 0.0..=6.0).step_by(0.1).suffix(" s"))
                .on_hover_text("For new projects. Longer pauses clear the caption until the next words. Each project can change its own on the Captions page, under Timing.");
            if slider.changed() {
                self.x.settings.caption_hold = if (hold - default).abs() < 1e-9 { None } else { Some(hold) };
                self.x.settings.save();
            }
        });
        ui.add_space(10.0);
        heading(ui, "AI Assistant (MCP)");
        ui.label(egui::RichText::new("Paste into your AI client's mcpServers config so it can edit projects with AntonCut.").color(DIM));
        if ui.button("Copy MCP config").clicked() {
            let exe = std::env::current_exe()
                .ok()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "AntonCut.exe".into());
            let json = serde_json::json!({
                "mcpServers": {
                    "antoncut": {
                        "command": exe,
                        "args": ["--mcp"]
                    }
                }
            });
            if let Ok(text) = serde_json::to_string_pretty(&json) {
                ui.ctx().copy_text(text);
                self.status = "Copied MCP config to clipboard".into();
            }
        }
    }

    fn prefs_saving(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Saving");
        let mut auto = !self.x.settings.no_autosave;
        let check = ui.checkbox(&mut auto, "Save changes automatically").on_hover_text("Your work is always saved when you close AntonCut, even with this off.");
        if check.changed() {
            self.x.settings.no_autosave = !auto;
            self.x.settings.save();
        }
        ui.add_space(8.0);
        heading(ui, "Start-up sound");
        let names = ["Off", "Quiet", "Normal"];
        let mut pick = usize::from(self.x.settings.startup_sound.min(2));
        egui::ComboBox::from_id_salt("startup-sound").selected_text(names[pick]).show_ui(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                ui.selectable_value(&mut pick, i, *name);
            }
        });
        if pick != usize::from(self.x.settings.startup_sound.min(2)) {
            self.x.settings.startup_sound = pick as u8;
            self.x.settings.save();
            // Let them hear the new level straight away.
            retrocut_playback::audio::play_startup_jingle(self.startup_gain());
        }
        ui.add_space(8.0);
        heading(ui, "Editing copies");
        let mut auto = !self.x.settings.no_auto_proxies;
        if ui
            .checkbox(&mut auto, "Make editing copies automatically")
            .on_hover_text("Small copies of your footage that jump to any spot about six times faster in the preview.\nExports always use your original files.")
            .changed()
        {
            self.x.settings.no_auto_proxies = !auto;
            self.x.settings.save();
        }
        ui.label(egui::RichText::new("Kept on the same drive as your footage, in an \"AntonCut cache\" folder.").small().color(DIM));
        let size = ui.ctx().data_mut(|d| *d.get_temp_mut_or_insert_with(egui::Id::new("proxy-size"), retrocut_media::cache::proxies_size));
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("{:.1} GB in use", size as f64 / 1_073_741_824.0)).color(DIM));
            if size > 0 && ui.button("Delete editing copies").on_hover_text("Frees the space. They are made again when needed; your footage is not touched.").clicked() {
                let freed = retrocut_media::cache::delete_proxies();
                ui.ctx().data_mut(|d| d.remove::<u64>(egui::Id::new("proxy-size")));
                self.status = format!("Deleted {:.1} GB of editing copies.", freed as f64 / 1_073_741_824.0);
            }
        });
        ui.add_space(8.0);
        heading(ui, "Projects folder");
        let folder = crate::autosave::projects_folder().map(|f| f.display().to_string()).unwrap_or_else(|| "Your Documents folder".into());
        ui.label(egui::RichText::new("New projects are saved in").color(DIM));
        ui.label(folder);
    }

    fn prefs_phone(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Phone");
        let mut on = self.x.settings.phone_inbox;
        if ui.checkbox(&mut on, "Bring in videos from my phone").on_hover_text("While a project is open, new videos and photos the AntonDrop app saves into the folder below are added to its Media pool. What is already in the folder is left alone.").changed() {
            self.x.settings.phone_inbox = on;
            self.x.settings.save();
        }
        let dir = self.x.settings.phone_dir.clone().unwrap_or_else(crate::phone_inbox::default_dir);
        ui.horizontal(|ui| {
            if ui.button("Choose folder…").clicked() {
                if let Some(d) = rfd::FileDialog::new().set_directory(&dir).pick_folder() {
                    self.x.settings.phone_dir = Some(d);
                    self.x.settings.save();
                }
            }
            ui.add(egui::Label::new(dir.display().to_string()).truncate());
        });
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
