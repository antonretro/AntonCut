//! The media pool: a searchable grid or list of everything imported, in
//! folders (the user's own, else one per game folder on disk), with
//! dragging onto the timeline, right-click folders and the voiceover
//! drop-in. Moved out of main.rs (refactor, Nov 20); nothing changed.

use crate::*;

impl App {
    /// Media pool: a searchable grid of everything imported.
    pub(crate) fn media_pool(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut act: Option<FolderAct> = None;
        let mut voice_drop: Option<MediaId> = None;
        let head = strip(ui, crate::theme::HEADER_H, BG2);
        crate::theme::panel_title(ui.painter(), head, "Media Pool");
        let import = Rect::from_min_size(Pos2::new(head.right() - 30.0, head.top() + 2.0), Vec2::new(26.0, 22.0));
        if icon_at(ui, import, "import", Icon::Import, "Import media", true, false) {
            self.pick_files(ctx);
        }
        ui.horizontal_wrapped(|ui| {
            ui.menu_button("🎵 + Music", |ui| {
                for (name, file, bytes) in my_elements_ui::BUILT_IN_MUSIC {
                    if ui.button(*name).on_hover_text("Put it on a sound row at the playhead").clicked() {
                        if let Some(path) = my_elements_ui::built_in_file(file, bytes) {
                            self.add_file_at_playhead(name, path, ctx);
                        }
                        ui.close_menu();
                    }
                }
            });
            ui.menu_button("🔊 + Retro SFX", |ui| {
                for &(kind, label) in retrocut_playback::audio::RETRO_SFX {
                    if ui.button(label).clicked() {
                        let wav_path = std::env::temp_dir().join("antoncut_sfx").join(format!("{kind}.wav"));
                        if let Some(id) = self.project.media.iter().find(|m| m.path == wav_path).map(|m| m.id) {
                            if !wav_path.exists() {
                                let _ = retrocut_playback::audio::write_retro_sfx_wav(kind, &wav_path);
                            }
                            self.lib_selected = Some(id);
                            self.connect_media_at(id, self.playhead, -1);
                        } else if retrocut_playback::audio::write_retro_sfx_wav(kind, &wav_path).is_ok() {
                            let samples = retrocut_playback::audio::synth_retro_sfx(kind, 48_000);
                            let secs = (samples.len() / 2) as f64 / 48_000.0;
                            let id = self.project.add_media(MediaItem {
                                id: 0,
                                path: wav_path,
                                name: label.to_string(),
                                duration: Time::from_secs(secs),
                                width: 0,
                                height: 0,
                                fps: 0.0,
                                has_video: false,
                                has_audio: true,
                                vfr: false,
                                still: false,
                                codec: "pcm_s16le".into(),
                            });
                            self.queue_assets(id);
                            self.lib_selected = Some(id);
                            self.dirty = true;
                            self.connect_media_at(id, self.playhead, -1);
                        }
                        ui.close_menu();
                    }
                }
            });
        });
        self.missing_bar(ui, ctx);
        let (mut append, mut select) = (None, None);
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                let btn_w = 56.0;
                let search_w = (ui.available_width() - btn_w - 20.0).max(40.0);
                ui.add(egui::TextEdit::singleline(&mut self.lib_filter).hint_text("Search").desired_width(search_w));
                let mode_label = if self.lib_grid { "⊞ Grid" } else { "☰ List" };
                let tip = if self.lib_grid {
                    "Showing visual thumbnail grid. Click to switch to compact list"
                } else {
                    "Showing compact list. Click to switch to visual thumbnail grid"
                };
                if ui.add_sized([btn_w, 22.0], egui::Button::new(egui::RichText::new(mode_label).small())).on_hover_text(tip).clicked() {
                    self.lib_grid = !self.lib_grid;
                }
            });
            ui.add_space(4.0);
            if self.project.media.is_empty() {
                ui.label(egui::RichText::new("Drop files anywhere to import.\nThen drag a clip onto the timeline, or double-click it to add it at the end.").color(DIM));
            }
            let filter = self.lib_filter.to_lowercase();
            // Folders: the user's own (right-click a file, or drop it on a
            // folder), else automatic: videos by the folder they are in on
            // disk (one per game), then Pictures, Sound and Backgrounds.
            let media = self.project.media.clone();
            let user_folders = self.project.media_folders.clone();
            let folder_of = |m: &MediaItem| -> (u8, String) {
                match user_folders.get(&m.id) {
                    Some(name) => (0, name.clone()),
                    None => tracks::auto_folder(tracks::pool_group(m.still, m.has_video, &m.path), &m.path),
                }
            };
            let mut folders: Vec<((u8, String), Vec<&MediaItem>)> = Vec::new();
            for m in media.iter().filter(|m| m.name.to_lowercase().contains(&filter)) {
                let (rank, name) = folder_of(m);
                match folders.iter_mut().find(|(k, _)| k.1 == name) {
                    Some((k, items)) => {
                        k.0 = k.0.min(rank);
                        items.push(m);
                    }
                    None => folders.push(((rank, name), vec![m])),
                }
            }
            folders.sort_by(|a, b| (a.0 .0, a.0 .1.to_lowercase()).cmp(&(b.0 .0, b.0 .1.to_lowercase())));
            let mut names: Vec<String> = user_folders.values().cloned().collect();
            names.sort_by_key(|n| n.to_lowercase());
            names.dedup();
            let searching = !filter.is_empty();
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for ((_, folder), items) in &folders {
                    let open_id = egui::Id::new(("pool-folder-open", folder.as_str()));
                    let open = searching || ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(true);
                    ui.add_space(2.0);
                    let head = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let renaming = self.lib_rename.as_ref().is_some_and(|(old, _)| old == folder);
                            if renaming {
                                if let Some((_, new)) = self.lib_rename.as_mut() {
                                    let r = ui.add(egui::TextEdit::singleline(new).desired_width(140.0));
                                    r.request_focus();
                                }
                                if ui.input(|i| i.key_pressed(Key::Enter)) {
                                    let new = self.lib_rename.as_ref().map(|r| r.1.trim().to_string()).unwrap_or_default();
                                    if !new.is_empty() {
                                        act = Some(FolderAct::Rename(folder.clone(), new));
                                    }
                                    self.lib_rename = None;
                                } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                                    self.lib_rename = None;
                                }
                                None
                            } else {
                                // The arrow is drawn: the font has no ▾ / ▸.
                                let (arrow, _) = ui.allocate_exact_size(Vec2::new(9.0, 12.0), Sense::hover());
                                let c = arrow.center();
                                let pts = if open {
                                    vec![c + Vec2::new(-4.0, -2.0), c + Vec2::new(4.0, -2.0), c + Vec2::new(0.0, 3.0)]
                                } else {
                                    vec![c + Vec2::new(-2.0, -4.0), c + Vec2::new(3.0, 0.0), c + Vec2::new(-2.0, 4.0)]
                                };
                                ui.painter().add(egui::Shape::convex_polygon(pts, DIM, Stroke::NONE));
                                let r = ui.add(
                                    egui::Label::new(egui::RichText::new(folder.as_str()).size(theme::FONT_SMALL).strong().color(TEXT))
                                        .sense(Sense::click()),
                                );
                                ui.label(egui::RichText::new(items.len().to_string()).size(theme::FONT_SMALL).color(DIM));
                                Some(r)
                            }
                        })
                        .inner;
                    if let Some(r) = head {
                        if r.clicked() {
                            ui.data_mut(|d| d.insert_temp(open_id, !open));
                        }
                        // Drop a file on a folder's name to put it there.
                        if let Some(drag) = r.dnd_release_payload::<tracks::MediaDrag>() {
                            act = Some(FolderAct::Put(drag.0, Some(folder.clone())));
                        }
                        if r.dnd_hover_payload::<tracks::MediaDrag>().is_some() {
                            ui.painter().rect_stroke(r.rect.expand(2.0), 3.0, Stroke::new(1.5_f32, accent()), StrokeKind::Outside);
                        }
                        let is_users = names.contains(folder);
                        let tip = if is_users {
                            "Click to fold. Right-click to rename or remove. Drop files here to add them."
                        } else {
                            "An automatic folder. Click to fold; drop files here to keep them in a folder of this name."
                        };
                        r.on_hover_text(tip).context_menu(|ui| {
                            if ui.button("Rename…").clicked() {
                                self.lib_rename = Some((folder.clone(), folder.clone()));
                                ui.close_menu();
                            }
                            if is_users && ui.button("Remove folder (files stay)").clicked() {
                                act = Some(FolderAct::Remove(folder.clone()));
                                ui.close_menu();
                            }
                        });
                    }
                    if !open {
                        ui.add_space(4.0);
                        continue;
                    }
                    ui.add_space(4.0);
                    let avail = (ui.available_width() - 14.0).max(80.0);
                    let spacing = 6.0;
                    let cols = ((avail + spacing) / 110.0).floor().max(2.0);
                    let tile_w = if avail >= 165.0 { ((avail - spacing * (cols - 1.0)) / cols).clamp(76.0, 144.0) } else { avail.max(80.0) };
                    let thumb_h = (tile_w * 0.56).clamp(48.0, 78.0);
                    let tile_h = thumb_h + 22.0;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = if self.lib_grid { Vec2::splat(spacing) } else { Vec2::new(0.0, 4.0) };
                        for m in items {
                            let (tint, icon) = if m.still {
                                (CLIP_STILL, Icon::Picture)
                            } else if m.has_video {
                                (CLIP_VIDEO, Icon::Film)
                            } else {
                                (CLIP_AUDIO, Icon::Wave)
                            };
                            let poster = self.strips.get(&m.id).and_then(|s| s.iter().flatten().next());
                            let on = self.lib_selected == Some(m.id);
                            let resp = if self.lib_grid {
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click_and_drag());
                                let p = ui.painter();
                                let thumb = Rect::from_min_size(rect.min, Vec2::new(rect.width(), thumb_h));
                                p.rect_filled(thumb, 3.0, tint.linear_multiply(0.22));
                                // Moving over a video scrubs through it (from its filmstrip).
                                let hover_x = resp.hover_pos().filter(|_| m.has_video && !m.still).map(|h| ((h.x - thumb.left()) / thumb.width()).clamp(0.0, 1.0));
                                let scrub = hover_x.and_then(|f| {
                                    let strip = self.strips.get(&m.id)?;
                                    let i = ((f * strip.len() as f32) as usize).min(strip.len().saturating_sub(1));
                                    strip.get(i)?.as_ref()
                                });
                                if let Some(tex) = scrub.or(poster) {
                                    paint_cover(p, tex, thumb.shrink(1.0));
                                    if let Some(f) = hover_x {
                                        // Where in the video, as a thin line and a time.
                                        let x = thumb.left() + thumb.width() * f;
                                        p.line_segment([Pos2::new(x, thumb.top() + 1.0), Pos2::new(x, thumb.bottom() - 1.0)], Stroke::new(1.0_f32, accent()));
                                        let secs = ((m.duration.secs() * f as f64) * 20.0).round() / 20.0;
                                        self.pool_skim_next = Some((m.id, retrocut_core::Time::from_secs(secs)));
                                        let at = retrocut_core::Time::from_secs(m.duration.secs() * f as f64).timecode();
                                        p.rect_filled(Rect::from_min_size(thumb.left_top() + Vec2::new(2.0, 2.0), Vec2::new(56.0, 15.0)), 2.0, Color32::from_black_alpha(170));
                                        p.text(thumb.left_top() + Vec2::new(5.0, 3.0), Align2::LEFT_TOP, at, FontId::monospace(10.0), Color32::WHITE);
                                    }
                                } else if let (false, Some(peaks)) = (m.has_video, self.waves.get(&m.id)) {
                                    let body = thumb.shrink2(Vec2::new(6.0, 8.0));
                                    let pps = body.width() / (m.duration.secs() as f32).max(0.01);
                                    paint_wave(p, body, body, peaks, 0.0, pps, tint.linear_multiply(1.5), None);
                                } else {
                                    paint_icon(p, icon, Rect::from_center_size(thumb.center(), Vec2::splat(24.0)), tint.linear_multiply(1.3));
                                }
                                let edge = if on { Stroke::new(2.0_f32, accent()) } else if resp.hovered() { Stroke::new(1.0_f32, Color32::from_gray(120)) } else { Stroke::new(1.0_f32, LINE) };
                                p.rect_stroke(thumb, 3.0, edge, StrokeKind::Inside);
                                p.rect_filled(
                                    Rect::from_min_max(thumb.right_bottom() - Vec2::new(57.0, 18.0), thumb.right_bottom() - Vec2::new(2.0, 2.0)),
                                    2.0,
                                    Color32::from_black_alpha(165),
                                );
                                p.text(thumb.right_bottom() - Vec2::new(5.0, 4.0), Align2::RIGHT_BOTTOM, m.duration.timecode(), FontId::monospace(10.0), Color32::WHITE);
                                if self.x.is_missing(m.id) {
                                    p.rect_filled(thumb, 3.0, Color32::from_rgba_unmultiplied(110, 18, 18, 215));
                                    p.text(thumb.center(), Align2::CENTER_CENTER, "MISSING", FontId::proportional(11.0), Color32::WHITE);
                                }
                                if m.vfr {
                                    p.text(thumb.left_top() + Vec2::new(5.0, 4.0), Align2::LEFT_TOP, "VFR", FontId::proportional(9.5), Color32::from_rgb(255, 200, 80));
                                }
                                p.with_clip_rect(rect).text(
                                    Pos2::new(rect.left() + 2.0, thumb.bottom() + 4.0),
                                    Align2::LEFT_TOP,
                                    &m.name,
                                    FontId::proportional(11.0),
                                    if on { Color32::WHITE } else { TEXT },
                                );
                                resp
                            } else {
                                let row_w = avail.max(120.0);
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 38.0), Sense::click_and_drag());
                                let p = ui.painter();
                                let row_bg = if on { BG2 } else if resp.hovered() { BG1 } else { Color32::TRANSPARENT };
                                if row_bg != Color32::TRANSPARENT {
                                    p.rect_filled(rect, 3.0, row_bg);
                                }
                                if on {
                                    p.rect_stroke(rect, 3.0, Stroke::new(1.5_f32, accent()), StrokeKind::Inside);
                                }
                                let thumb = Rect::from_min_size(rect.min + Vec2::new(4.0, 4.0), Vec2::new(48.0, 30.0));
                                p.rect_filled(thumb, 2.0, tint.linear_multiply(0.22));
                                // Moving over a video scrubs through it (from its filmstrip).
                                let hover_x = resp.hover_pos().filter(|_| m.has_video && !m.still).map(|h| ((h.x - thumb.left()) / thumb.width()).clamp(0.0, 1.0));
                                let scrub = hover_x.and_then(|f| {
                                    let strip = self.strips.get(&m.id)?;
                                    let i = ((f * strip.len() as f32) as usize).min(strip.len().saturating_sub(1));
                                    strip.get(i)?.as_ref()
                                });
                                if let Some(tex) = scrub.or(poster) {
                                    paint_cover(p, tex, thumb.shrink(1.0));
                                    if let Some(f) = hover_x {
                                        // Where in the video, as a thin line and a time.
                                        let x = thumb.left() + thumb.width() * f;
                                        p.line_segment([Pos2::new(x, thumb.top() + 1.0), Pos2::new(x, thumb.bottom() - 1.0)], Stroke::new(1.0_f32, accent()));
                                        let secs = ((m.duration.secs() * f as f64) * 20.0).round() / 20.0;
                                        self.pool_skim_next = Some((m.id, retrocut_core::Time::from_secs(secs)));
                                        let at = retrocut_core::Time::from_secs(m.duration.secs() * f as f64).timecode();
                                        p.rect_filled(Rect::from_min_size(thumb.left_top() + Vec2::new(2.0, 2.0), Vec2::new(56.0, 15.0)), 2.0, Color32::from_black_alpha(170));
                                        p.text(thumb.left_top() + Vec2::new(5.0, 3.0), Align2::LEFT_TOP, at, FontId::monospace(10.0), Color32::WHITE);
                                    }
                                } else if let (false, Some(peaks)) = (m.has_video, self.waves.get(&m.id)) {
                                    let body = thumb.shrink2(Vec2::new(3.0, 4.0));
                                    let pps = body.width() / (m.duration.secs() as f32).max(0.01);
                                    paint_wave(p, body, body, peaks, 0.0, pps, tint.linear_multiply(1.5), None);
                                } else {
                                    paint_icon(p, icon, Rect::from_center_size(thumb.center(), Vec2::splat(16.0)), tint.linear_multiply(1.3));
                                }
                                if self.x.is_missing(m.id) {
                                    p.rect_filled(thumb, 2.0, Color32::from_rgba_unmultiplied(110, 18, 18, 215));
                                }
                                let text_rect = Rect::from_min_max(Pos2::new(thumb.right() + 8.0, rect.top() + 3.0), Pos2::new(rect.right() - 58.0, rect.bottom() - 3.0));
                                p.with_clip_rect(text_rect).text(
                                    text_rect.left_top(),
                                    Align2::LEFT_TOP,
                                    &m.name,
                                    FontId::proportional(11.5),
                                    if on { Color32::WHITE } else { TEXT },
                                );
                                let sub = if m.has_video && !m.still {
                                    format!("{}×{} · {:.0}fps", m.width, m.height, m.fps)
                                } else if m.still {
                                    format!("{}×{} · Image", m.width, m.height)
                                } else {
                                    m.codec.clone()
                                };
                                p.with_clip_rect(text_rect).text(
                                    Pos2::new(text_rect.left(), text_rect.top() + 16.0),
                                    Align2::LEFT_TOP,
                                    sub,
                                    FontId::proportional(9.5),
                                    DIM,
                                );
                                p.text(Pos2::new(rect.right() - 6.0, rect.center().y), Align2::RIGHT_CENTER, m.duration.timecode(), FontId::monospace(10.0), DIM);
                                resp
                            };
                            // Where the tile is, for the windowless tests that replay drags.
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("media-tile", m.id)), resp.rect));
                            if resp.drag_started() {
                                resp.dnd_set_drag_payload(tracks::MediaDrag(m.id));
                            }
                            if resp.dragged() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                if let Some(pos) = ui.ctx().pointer_interact_pos() {
                                    let ghost = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("media-drag")));
                                    let card = Rect::from_min_size(pos + Vec2::new(14.0, 10.0), Vec2::new(124.0, 70.0));
                                    ghost.rect_filled(card.expand(1.0), 5.0, Color32::from_black_alpha(140));
                                    ghost.rect_filled(card, 4.0, tint.linear_multiply(0.35));
                                    if let Some(tex) = poster {
                                        paint_cover(&ghost, tex, card.shrink(2.0));
                                    } else {
                                        paint_icon(&ghost, icon, Rect::from_center_size(card.center(), Vec2::splat(26.0)), tint.linear_multiply(1.3));
                                    }
                                    ghost.rect_stroke(card, 4.0, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
                                    let label = Rect::from_min_max(Pos2::new(card.left(), card.bottom() - 18.0), card.right_bottom());
                                    ghost.rect_filled(label, 0.0, Color32::from_black_alpha(170));
                                    ghost.with_clip_rect(label).text(label.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, &m.name, FontId::proportional(11.0), Color32::WHITE);
                                }
                            }
                            if resp.clicked() {
                                select = Some(m.id);
                            }
                            if resp.double_clicked() {
                                append = Some(m.id);
                            }
                            let mid = m.id;
                            let is_sound = !m.has_video;
                            resp.context_menu(|ui| {
                                if is_sound
                                    && ui
                                        .button("Drop in as the voiceover")
                                        .on_hover_text("Cuts this recording into the script's sections (where each heading's first words are said), puts each part in its section and fits the sections to the voice. Transcribe it first (Captions).")
                                        .clicked()
                                {
                                    voice_drop = Some(mid);
                                    ui.close_menu();
                                }
                                ui.menu_button("Move to folder", |ui| {
                                    ui.set_min_width(180.0);
                                    for n in &names {
                                        if ui.button(n).clicked() {
                                            act = Some(FolderAct::Put(mid, Some(n.clone())));
                                            ui.close_menu();
                                        }
                                    }
                                    if !names.is_empty() {
                                        ui.separator();
                                    }
                                    ui.horizontal(|ui| {
                                        let r = ui.add(egui::TextEdit::singleline(&mut self.lib_new_folder).hint_text("New folder").desired_width(120.0));
                                        let go = ui.button("Add").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                                        let name = self.lib_new_folder.trim().to_string();
                                        if go && !name.is_empty() {
                                            act = Some(FolderAct::Put(mid, Some(name)));
                                            self.lib_new_folder.clear();
                                            ui.close_menu();
                                        }
                                    });
                                    if user_folders.contains_key(&mid) && ui.button("Back to its automatic folder").clicked() {
                                        act = Some(FolderAct::Put(mid, None));
                                        ui.close_menu();
                                    }
                                });
                            });
                            let mut tip = m.path.display().to_string();
                            if m.has_video {
                                tip += &format!("\n{}×{}", m.width, m.height);
                                if !m.still {
                                    tip += &format!("  {:.2} fps{}", m.fps, if m.vfr { " (variable)" } else { "" });
                                }
                            }
                            resp.on_hover_text(format!("{tip}\n{}", m.codec));
                        }
                    });
                    ui.add_space(10.0);
                }
            });
        });
        if let Some(id) = select {
            self.lib_selected = Some(id);
        }
        if let Some(id) = append {
            self.append_media(id);
        }
        self.apply_folder_act(act);
        if let Some(id) = voice_drop {
            self.drop_in_voice(id);
        }
    }

    /// The media pool's "Drop in as the voiceover" (see `voice_drop`).
    pub(crate) fn drop_in_voice(&mut self, id: MediaId) {
        let Some(words) = self.project.transcripts.get(&id).cloned() else {
            self.status = "Transcribe the recording first (Captions page), so its words can be matched to the script.".into();
            return;
        };
        let parts = retrocut_core::voice_drop::find_parts(&words, &self.project.script);
        if parts.is_empty() {
            self.status = "None of the script's sections were found in this recording. Is the right script in the Script page?".into();
            return;
        }
        let name = self.project.media(id).map(|m| m.name.clone()).unwrap_or_default();
        let sound_only: Vec<MediaId> = self.project.media.iter().filter(|m| !m.has_video).map(|m| m.id).collect();
        let done = self.edit("Dropped in the voiceover", |t| t.drop_in_voice(id, &name, &parts, Time::from_secs(1.0), Time::from_secs(1.0), &|m| sound_only.contains(&m)));
        if let Some(d) = done {
            let mut s = format!("Put {} part(s) of the voiceover in their sections and fitted them. Trim retakes, then right-click a section > Fill with footage so the shots cover its new length.", d.placed.len());
            if !d.no_section.is_empty() {
                s += &format!(" No section for: {}.", d.no_section.join(", "));
            }
            if !d.had_voice.is_empty() {
                s += &format!(" Already had a voice: {}.", d.had_voice.join(", "));
            }
            self.status = s;
        }
    }

    /// Carry out what a media pool folder menu or drop asked for.
    fn apply_folder_act(&mut self, act: Option<FolderAct>) {
        match act {
            Some(FolderAct::Put(id, Some(name))) => {
                self.project.media_folders.insert(id, name.clone());
                self.status = format!("Moved to the \"{name}\" folder");
                self.dirty = true;
            }
            Some(FolderAct::Put(id, None)) => {
                self.project.media_folders.remove(&id);
                self.dirty = true;
            }
            Some(FolderAct::Rename(old, new)) => {
                // An automatic folder renamed becomes the user's: its files are put in it.
                let ids: Vec<MediaId> = self
                    .project
                    .media
                    .iter()
                    .filter(|m| match self.project.media_folders.get(&m.id) {
                        Some(n) => *n == old,
                        None => tracks::auto_folder(tracks::pool_group(m.still, m.has_video, &m.path), &m.path).1 == old,
                    })
                    .map(|m| m.id)
                    .collect();
                for id in ids {
                    self.project.media_folders.insert(id, new.clone());
                }
                self.status = format!("Renamed the folder to \"{new}\"");
                self.dirty = true;
            }
            Some(FolderAct::Remove(name)) => {
                self.project.media_folders.retain(|_, n| *n != name);
                self.status = format!("Removed the \"{name}\" folder; its files are back in their automatic folders");
                self.dirty = true;
            }
            None => {}
        }
    }

}

/// What a media pool folder menu or drop asked for.
enum FolderAct {
    Put(MediaId, Option<String>),
    Rename(String, String),
    Remove(String),
}
