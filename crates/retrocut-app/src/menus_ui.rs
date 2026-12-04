//! The menus along the top: File, Edit, View, Window, Timeline, Go and the
//! frame rate. Moved out of main.rs (refactor, Nov 20); nothing changed.

use crate::*;

impl App {
    /// The Timeline menu: edits that aren't needed every minute, so the
    /// toolbar under the viewer stays short.
    pub(crate) fn timeline_menu_bar(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Timeline", |ui| {
            let lib = self.lib_selected;
            if ui.add_enabled(lib.is_some(), egui::Button::new("Add the picked media at the end")).clicked() {
                self.append_media(lib.unwrap_or_default());
                ui.close_menu();
            }
            if ui.add_enabled(lib.is_some(), egui::Button::new("Add the picked media at the playhead")).clicked() {
                self.connect_media(lib.unwrap_or_default());
                ui.close_menu();
            }
            ui.separator();
            if ui
                .selectable_label(self.cams.on, "Multicam: switch angles with 1-9")
                .on_hover_text("While on, keys 1-9 cut between the recordings stacked at the playhead (1 = main track, 2 = the overlay row above it ...), playing or paused. Line them up first: right-click a clip > Speed & Footage > Line up by sound.")
                .clicked()
            {
                self.toggle_cams();
                ui.close_menu();
            }
            if ui.button("Cut to the beat").on_hover_text("Move the cuts between the selected main track clips (or all of them) onto the beats of the music under them").clicked() {
                self.cut_selection_to_beat();
                ui.close_menu();
            }
            if ui.add(crate::theme::menu_button("Freeze frame at the playhead   F")).clicked() {
                self.freeze_frame_at_playhead(2.0);
                ui.close_menu();
            }
            if ui.button("Insert gap / blank silence (0.5s)")
                .on_hover_text("Inserts 0.5s of black video and silence at the playhead, pushing later clips down")
                .clicked()
            {
                self.insert_gap_at_playhead(0.5);
                ui.close_menu();
            }
            if ui.add(crate::theme::menu_button("Insert gap / blank silence (1s)   Alt+W"))
                .on_hover_text("Inserts 1s of black video and silence at the playhead, pushing later clips down")
                .clicked()
            {
                self.insert_gap_at_playhead(1.0);
                ui.close_menu();
            }
            if ui.add(crate::theme::menu_button("Add marker   M")).clicked() {
                self.add_marker_at_playhead();
                ui.close_menu();
            }
            if ui.add(crate::theme::menu_button(commands::with_keys("Add a cross dissolve", commands::Cmd::CrossDissolve))).clicked() {
                self.add_default_transition();
                ui.close_menu();
            }
            ui.separator();
            if ui.add(crate::theme::menu_button("Group into a section   G")).clicked() {
                self.group_selection();
                ui.close_menu();
            }
            if ui.add(crate::theme::menu_button("Compound clip   Alt+G")).clicked() {
                self.compound_selection();
                ui.close_menu();
            }
            ui.separator();
            let has_end = self.project.timeline.export_end.is_some();
            if ui.button(if has_end { "Clear the export end" } else { "Set the export end at the playhead" }).on_hover_text("Clips past this line are kept as scratch and left out of the export").clicked() {
                let ph = self.playhead;
                self.edit(if has_end { "Cleared the export end" } else { "Set the export end" }, |t| {
                    t.export_end = if has_end { None } else { Some(ph) };
                    Ok(())
                });
                ui.close_menu();
            }
            if ui.button("Lift the main track up a row").on_hover_text("Moves V1 up to V2 (and V2 to V3...) so a background can go underneath").clicked() {
                let bg_media = self.add_background(retrocut_media::background::Background::Color([0, 0, 0]));
                self.edit("Lifted video layers up (V1 → V2)", |t| t.shift_video_up(bg_media).map(|_| ()));
                ui.close_menu();
            }
            ui.separator();
            if ui.add(crate::theme::menu_button("Move the clip earlier   Alt+←")).clicked() {
                self.nudge(-1);
                ui.close_menu();
            }
            if ui.add(crate::theme::menu_button("Move the clip later   Alt+→")).clicked() {
                self.nudge(1);
                ui.close_menu();
            }
        });
    }

    pub(crate) fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("AntonCut project", &["acproj", "rcproj"]).pick_file() {
            self.open(p);
        }
    }

    // ---- panels ----------------------------------------------------------

    pub(crate) fn file_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.menu_button("File", |ui| {
            if ui.button("New project…").on_hover_text("Pick a format and name on Home").clicked() {
                self.page = Page::Home;
                self.status = "New project: pick a format on the left.".into();
                ui.close_menu();
            }
            if ui.add(crate::theme::menu_button(commands::with_keys("Open…", commands::Cmd::Open))).clicked() {
                ui.close_menu();
                self.open_dialog();
            }
            ui.menu_button("Open recent", |ui| {
                if self.x.settings.recent.is_empty() {
                    ui.weak("No projects saved yet");
                }
                for path in self.x.settings.recent.clone() {
                    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if ui.button(name).on_hover_text(path.display().to_string()).clicked() {
                        ui.close_menu();
                        self.open(path);
                    }
                }
            });
            if ui.button("Open DaVinci Resolve project…").on_hover_text("Open a timeline from your Resolve projects (read-only)").clicked() {
                ui.close_menu();
                self.open_resolve_dialog();
            }
            if ui.button("Close Project").clicked() {
                self.confirm_close_project = true;
                ui.close_menu();
            }
            if ui.add(crate::theme::menu_button(commands::with_keys("Save", commands::Cmd::Save))).clicked() {
                ui.close_menu();
                self.save(false);
            }
            if ui.add(crate::theme::menu_button(commands::with_keys("Save as…", commands::Cmd::SaveAs))).clicked() {
                ui.close_menu();
                self.save(true);
            }
            if ui.button("Exit AntonCut").clicked() {
                self.confirm_close = true;
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Import media…").clicked() {
                ui.close_menu();
                self.pick_files(ctx);
            }
            if ui.button("Import timeline (FCPXML / OTIO / EDL)…").clicked() {
                ui.close_menu();
                self.import_timeline_dialog(ctx);
            }
            if ui.button("Export timeline (FCPXML / OTIO / EDL)…").clicked() {
                ui.close_menu();
                self.export_timeline_dialog();
            }
            if ui
                .button("Send to DaVinci Resolve…")
                .on_hover_text("A folder with the timeline for Resolve (File > Import > Timeline), every title as a see-through clip, and the captions")
                .clicked()
            {
                ui.close_menu();
                self.send_to_resolve_dialog();
            }
            if ui.button("Find missing files").on_hover_text("Search this PC for footage that was moved, and link it back").clicked() {
                ui.close_menu();
                self.start_relink(ctx);
            }
            ui.separator();
            if ui.button("Versions…").on_hover_text("Copies kept every 10 minutes of editing; open an older one").clicked() {
                ui.close_menu();
                self.versions_open = true;
            }
        });
        ui.menu_button("Edit", |ui| {
            let undo_tip = format!("Takes back: {}", step_name(self.history.undo_name()));
            if ui.add_enabled(self.history.can_undo(), crate::theme::menu_button(commands::with_keys("Undo", commands::Cmd::Undo))).on_hover_text(undo_tip).clicked() {
                self.undo();
                ui.close_menu();
            }
            let redo_tip = format!("Puts back: {}", step_name(self.history.redo_name()));
            if ui.add_enabled(self.history.can_redo(), crate::theme::menu_button(commands::with_keys("Redo", commands::Cmd::Redo))).on_hover_text(redo_tip).clicked() {
                self.redo();
                ui.close_menu();
            }
            if ui.button("History…").on_hover_text("Every undo step by name; click one to go back to it").clicked() {
                self.history_open = true;
                ui.close_menu();
            }
            ui.separator();
            if ui.add_enabled(self.selected.is_some(), crate::theme::menu_button("Copy clip   Ctrl+C")).on_hover_text("Copy the selected clips, to paste here or in another open project").clicked() {
                self.copy_clips(ui.ctx());
                ui.close_menu();
            }
            if ui.add_enabled(self.tabs.board.is_some(), crate::theme::menu_button("Paste clip   Ctrl+V")).on_hover_text("Paste at the playhead on a free row. Nothing under it is changed").clicked() {
                self.paste_last_copy();
                ui.close_menu();
            }
            if ui.add_enabled(self.selected.is_some(), crate::theme::menu_button("Copy Attributes   Ctrl+Alt+C")).on_hover_text("Copy Motion, Colour Look, Effects and Sound from the selected clip").clicked() {
                if let Some(id) = self.selected {
                    self.copy_attributes(id);
                }
                ui.close_menu();
            }
            let paste_attr_label = match &self.lk.copied_attrs {
                Some(a) => format!("Paste Attributes (from \"{}\")   Ctrl+Alt+V", a.from_name),
                None => "Paste Attributes   Ctrl+Alt+V".into(),
            };
            if ui.add_enabled(self.lk.copied_attrs.is_some() && self.selected.is_some(), egui::Button::new(paste_attr_label)).on_hover_text("Apply copied Motion, Colour, Effects and Sound to the selected clip(s)").clicked() {
                self.paste_attributes(self.selected);
                ui.close_menu();
            }
            if ui.add_enabled(self.selected.is_some(), crate::theme::menu_button(commands::with_keys("Delete the selected clip", commands::Cmd::Delete))).clicked() {
                self.delete_selected();
                ui.close_menu();
            }
            // Markers and cross dissolves are in the Timeline menu.
            ui.separator();
            if ui.button("Add a video track").on_hover_text("One more empty row above the main track, until the project is closed").clicked() {
                self.add_track(true);
                ui.close_menu();
            }
            if ui.button("Add a background track").on_hover_text("One more row under the main track for backgrounds or any clip").clicked() {
                self.add_bg_track();
            }
            if ui.button("Add an audio track").on_hover_text("One more empty row below the main audio, until the project is closed").clicked() {
                self.add_track(false);
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Generate 720p Fast Proxies").on_hover_text("Creates instant-seek 720p all-intra proxies for smooth scrubbing; exports always use the full-resolution originals").clicked() {
                let paths: Vec<PathBuf> = self.project.media.iter().filter(|m| m.has_video && !m.still && !retrocut_media::background::is_generated(&m.path)).map(|m| m.path.clone()).collect();
                let count = paths.len();
                if count == 0 {
                    self.status = "No video clips to build proxies for.".into();
                } else {
                    std::thread::spawn(move || {
                        for p in paths {
                            let _ = retrocut_media::cache::make_proxy(&p);
                        }
                    });
                    self.status = format!("Building 720p fast proxies for {count} clip(s) in the background…");
                }
                ui.close_menu();
            }
            if ui.button("Compact & Clean Cache").on_hover_text("Removes unused/stale cache files and enforces the 512 MB disk cap").clicked() {
                let stats = retrocut_media::cache::compact_cache(retrocut_media::cache::DEFAULT_CACHE_CAP_BYTES);
                self.status = format!(
                    "Cache compacted: removed {} file(s) ({:.1} MB freed, {:.1} MB in use)",
                    stats.deleted_files,
                    stats.freed_bytes as f64 / (1024.0 * 1024.0),
                    stats.remaining_bytes as f64 / (1024.0 * 1024.0),
                );
                ui.close_menu();
            }
            ui.separator();
            if ui.add(crate::theme::menu_button(commands::with_keys("Preferences…", commands::Cmd::Preferences))).clicked() {
                self.h.prefs = true;
                ui.close_menu();
            }
        });
        ui.menu_button("View", |ui| {
            if ui.checkbox(&mut self.loop_play, "Loop playback (Ctrl+L)").on_hover_text("At the end, play again from the start, to watch a Short the way it repeats on a phone").clicked() {
                ui.close_menu();
            }
            ui.separator();
            // The viewer in a window of its own, for a second monitor.
            let mut second = crate::second_screen::is_on(ui.ctx());
            if ui.checkbox(&mut second, "Viewer on second screen").on_hover_text("The picture in a window of its own to put on your other monitor; the timeline takes the viewer's place here. Untick to bring the viewer back").clicked() {
                crate::second_screen::set(ui.ctx(), second);
                ui.close_menu();
            }
            ui.separator();
            // Panels on the Edit page.
            if ui.checkbox(&mut self.show_pool, "Media Pool").clicked() {
                ui.close_menu();
            }
            if ui.checkbox(&mut self.s.show, "Sections").clicked() {
                ui.close_menu();
            }
            if ui
                .checkbox(&mut self.tracks.show_bg, "Background rows (BG1, BG2)")
                .on_hover_text("Rows under the main track for backdrops and blurred backgrounds. Hidden while nothing is on them; they show by themselves when something is.")
                .clicked()
            {
                ui.close_menu();
            }
        });
        ui.menu_button("Window", |ui| {
            ui.label(egui::RichText::new("Workspace Panels & Tabs").small().color(DIM));
            ui.separator();
            if ui.checkbox(&mut self.show_pool, "Media Pool & Left Tabs").clicked() {
                ui.close_menu();
            }
            if ui.checkbox(&mut self.show_inspector, "Inspector (Video / Color / FX / Audio)").clicked() {
                ui.close_menu();
            }
            if ui.checkbox(&mut self.show_timeline, "Timeline").clicked() {
                ui.close_menu();
            }
            if ui
                .checkbox(&mut self.x.settings.wide_timeline, "Full-width timeline")
                .on_hover_text("The timeline runs the whole width of the window, and the Media Pool and Inspector stop above it. Off: they run down the sides and the timeline sits between them")
                .clicked()
            {
                self.x.settings.save();
                ui.close_menu();
            }
            if ui.checkbox(&mut self.s.show, "Sections Panel").clicked() {
                ui.close_menu();
            }
            ui.separator();
            let focused = !self.show_pool && !self.show_inspector;
            if ui.selectable_label(focused, "Focus layout: viewer and timeline only (Tab)").clicked() {
                self.toggle_focus_layout();
                ui.close_menu();
            }
            if ui.checkbox(&mut self.viewer_fullscreen, "Fullscreen Viewer (F12)").clicked() {
                ui.close_menu();
            }
            if ui.button("Reset Workspace Layout").clicked() {
                self.show_pool = true;
                self.show_inspector = true;
                self.show_timeline = true;
                self.viewer_fullscreen = false;
                ui.close_menu();
            }
        });
        ui.menu_button("Go", |ui| {
            for (page, name, _) in Page::ALL {
                if ui.selectable_label(self.page == page, name).clicked() {
                    self.page = page;
                    ui.close_menu();
                }
            }
        });
    }

}
