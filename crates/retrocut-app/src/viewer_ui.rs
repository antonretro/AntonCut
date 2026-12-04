//! The viewer: the title strip, the picture and the transport controls under it.
//! Moved out of main.rs (refactor, Nov 20); nothing changed.

use crate::*;

impl App {
    /// Viewer: a title strip, the picture, and transport controls under it.
    pub(crate) fn viewer(&mut self, ui: &mut egui::Ui) {
        self.second_screen(&ui.ctx().clone());
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let f = self.project.format().clone();
        let tl = &self.project.timeline;
        let under = tl.span_at(self.playhead).and_then(|s| tl.clip(s.id)).map(|c| c.name.clone());
        // Skimming a video in the Media Pool: the viewer shows that file alone,
        // with none of the timeline's titles, captions or looks over it.
        let pool = self.pool_shown.and_then(|(id, at)| Some((self.project.media(id)?.name.clone(), at)));
        let skimming = pool.is_some();
        let under = match &pool {
            Some((name, at)) => Some(format!("{name}  ·  {}", at.timecode())),
            None => under,
        };


        if !self.viewer_fullscreen {
            let head = strip(ui, 24.0, BG1);
            let p = ui.painter().clone();
            p.text(head.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, under.unwrap_or_else(|| "Timeline".into()), FontId::proportional(11.5), TEXT);
            // Right-aligned viewer controls: Format · Quality · Scale · Fullscreen
            let fs_btn = Rect::from_min_size(Pos2::new(head.right() - 30.0, head.top() + 2.0), Vec2::new(24.0, 20.0));
            let scale_btn = Rect::from_min_size(Pos2::new(fs_btn.left() - 52.0, head.top() + 2.0), Vec2::new(48.0, 20.0));
            let qual_btn = Rect::from_min_size(Pos2::new(scale_btn.left() - 54.0, head.top() + 2.0), Vec2::new(50.0, 20.0));
            let yt_btn = Rect::from_min_size(Pos2::new(qual_btn.left() - 44.0, head.top() + 2.0), Vec2::new(40.0, 20.0));
            let yt_resp = ui.interact(yt_btn, ui.id().with("viewer_yt"), Sense::click());
            p.rect_filled(yt_btn, 3.0, if self.yt_guide { accent().linear_multiply(0.22) } else if yt_resp.hovered() { theme::HOVER } else { BG2 });
            p.rect_stroke(yt_btn, 3.0, Stroke::new(1.0_f32, if self.yt_guide { accent() } else { LINE }), StrokeKind::Inside);
            p.text(yt_btn.center(), Align2::CENTER_CENTER, "▶ YT", FontId::proportional(10.0), TEXT);
            if yt_resp
                .on_hover_text("Show where YouTube's play bar and buttons sit over your video (the Shorts buttons for 9:16). Only in the viewer; never exported.")
                .clicked()
            {
                self.yt_guide = !self.yt_guide;
                self.phone_guide = 0;
            }
            // TikTok and Reels guides, beside YouTube's.
            let mut left_edge = yt_btn.left();
            for (app, text, tip) in [
                (2u8, "IG", "Show where Instagram Reels' buttons, name and caption sit over a 9:16 video. Only in the viewer; never exported."),
                (1u8, "TT", "Show where TikTok's buttons, name and caption sit over a 9:16 video. Only in the viewer; never exported."),
                (3u8, "X", "Show where X's buttons and caption sit over a tall video. Only in the viewer; never exported."),
            ] {
                let b = Rect::from_min_size(Pos2::new(left_edge - 36.0, head.top() + 2.0), Vec2::new(32.0, 20.0));
                left_edge = b.left();
                let on = self.phone_guide == app;
                let r = ui.interact(b, ui.id().with(("viewer_phone", app)), Sense::click());
                p.rect_filled(b, 3.0, if on { accent().linear_multiply(0.22) } else if r.hovered() { theme::HOVER } else { BG2 });
                p.rect_stroke(b, 3.0, Stroke::new(1.0_f32, if on { accent() } else { LINE }), StrokeKind::Inside);
                p.text(b.center(), Align2::CENTER_CENTER, text, FontId::proportional(10.0), TEXT);
                if r.on_hover_text(tip).clicked() {
                    self.phone_guide = if on { 0 } else { app };
                    self.yt_guide = false;
                }
            }
            // The viewer on a second screen: a window of its own for another monitor.
            {
                let b = Rect::from_min_size(Pos2::new(left_edge - 40.0, head.top() + 2.0), Vec2::new(36.0, 20.0));
                left_edge = b.left();
                let on = crate::second_screen::is_on(ui.ctx());
                let r = ui.interact(b, ui.id().with("viewer_second_screen"), Sense::click());
                p.rect_filled(b, 3.0, if on { accent().linear_multiply(0.22) } else if r.hovered() { theme::HOVER } else { BG2 });
                p.rect_stroke(b, 3.0, Stroke::new(1.0_f32, if on { accent() } else { LINE }), StrokeKind::Inside);
                p.text(b.center(), Align2::CENTER_CENTER, "\u{E64C} 2nd", FontId::proportional(10.0), TEXT);
                if r.on_hover_text("Viewer on a second screen: opens the picture in a window of its own to drag onto your other monitor (double-click it for full screen). Click again to close it.").clicked() {
                    crate::second_screen::set(ui.ctx(), !on);
                }
            }
            p.text(
                Pos2::new(left_edge - 10.0, head.center().y),
                Align2::RIGHT_CENTER,
                format!("{}  ·  {}×{}{}", f.name, f.width, f.height, if self.player.has_audio() { "" } else { "  ·  no sound" }),
                FontId::proportional(11.0),
                DIM,
            );
            // Quality pill
            let q_resp = ui.interact(qual_btn, ui.id().with("viewer_qual"), Sense::click());
            p.rect_filled(qual_btn, 3.0, if self.preview_quality != PreviewQuality::Fast { accent().linear_multiply(0.22) } else if q_resp.hovered() { theme::HOVER } else { BG2 });
            p.rect_stroke(qual_btn, 3.0, Stroke::new(1.0_f32, if self.preview_quality != PreviewQuality::Fast { accent() } else { LINE }), StrokeKind::Inside);
            p.text(qual_btn.center(), Align2::CENTER_CENTER, self.preview_quality.label(), FontId::proportional(10.0), TEXT);
            if q_resp.on_hover_text("Preview resolution: click to cycle Fast (540p) → 720p → Full (native)").clicked() {
                self.preview_quality = match self.preview_quality {
                    PreviewQuality::Fast => PreviewQuality::High,
                    PreviewQuality::High => PreviewQuality::Full,
                    PreviewQuality::Full => PreviewQuality::Fast,
                };
                self.rev += 1;
                self.status = format!("Preview quality: {}", self.preview_quality.label());
            }
            // Scale pill
            let s_resp = ui.interact(scale_btn, ui.id().with("viewer_scale"), Sense::click());
            p.rect_filled(scale_btn, 3.0, if self.viewer_scale != ViewerScale::Fit { accent().linear_multiply(0.22) } else if s_resp.hovered() { theme::HOVER } else { BG2 });
            p.rect_stroke(scale_btn, 3.0, Stroke::new(1.0_f32, if self.viewer_scale != ViewerScale::Fit { accent() } else { LINE }), StrokeKind::Inside);
            p.text(scale_btn.center(), Align2::CENTER_CENTER, self.viewer_scale.label(), FontId::proportional(10.0), TEXT);
            if s_resp.on_hover_text("Viewer zoom scale: click to cycle Fit → 50% → 100% → 200%").clicked() {
                self.viewer_scale = match self.viewer_scale {
                    ViewerScale::Fit => ViewerScale::Percent(0.5),
                    ViewerScale::Percent(x) if (x - 0.5).abs() < 0.05 => ViewerScale::Percent(1.0),
                    ViewerScale::Percent(x) if (x - 1.0).abs() < 0.05 => ViewerScale::Percent(2.0),
                    _ => ViewerScale::Fit,
                };
            }
            // Fullscreen pill
            let fs_resp = ui.interact(fs_btn, ui.id().with("viewer_fs"), Sense::click());
            p.rect_filled(fs_btn, 3.0, if fs_resp.hovered() { theme::HOVER } else { BG2 });
            p.rect_stroke(fs_btn, 3.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
            p.text(fs_btn.center(), Align2::CENTER_CENTER, "⛶", FontId::proportional(11.5), TEXT);
            if fs_resp.on_hover_text("Toggle Fullscreen Preview (F12 or Esc to exit)").clicked() {
                self.viewer_fullscreen = true;
            }
        }

        let bottom_reserve = if self.viewer_fullscreen { 0.0 } else { 36.0 };
        let (area, area_resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), (ui.available_height() - bottom_reserve).max(40.0)), Sense::click());
        let p = ui.painter().clone();
        area_resp.context_menu(|ui| {
            ui.label(egui::RichText::new("Viewer Scale").small().color(DIM));
            if ui.selectable_label(self.viewer_scale == ViewerScale::Fit, "Fit to Window").clicked() {
                self.viewer_scale = ViewerScale::Fit;
                ui.close_menu();
            }
            for (label, pct) in [("50%", 0.5_f32), ("100% (1:1 Pixels)", 1.0), ("200%", 2.0)] {
                if ui.selectable_label(self.viewer_scale == ViewerScale::Percent(pct), label).clicked() {
                    self.viewer_scale = ViewerScale::Percent(pct);
                    ui.close_menu();
                }
            }
            ui.separator();
            ui.label(egui::RichText::new("Preview Resolution").small().color(DIM));
            for (q, label) in [
                (PreviewQuality::Fast, "Fast (Proxy / 540p)"),
                (PreviewQuality::High, "High (720p)"),
                (PreviewQuality::Full, "Full (Native 1080p+)"),
            ] {
                if ui.selectable_label(self.preview_quality == q, label).clicked() {
                    self.preview_quality = q;
                    self.rev += 1;
                    ui.close_menu();
                }
            }
            ui.separator();
            if ui.button(if self.viewer_fullscreen { "Exit Fullscreen   Esc" } else { "⛶ Fullscreen Preview   F12" }).clicked() {
                self.viewer_fullscreen = !self.viewer_fullscreen;
                ui.close_menu();
            }
        });
        p.rect_filled(area, 0.0, BG0);
        let avail = area.shrink(10.0);
        // Ctrl+scroll or a pinch over the picture zooms it: round levels while
        // snapping is on (N, as on the timeline), free otherwise.
        if area_resp.hovered() {
            let fit_pct = (avail.width() / f.width as f32).min(avail.height() / f.height as f32);
            let delta = ui.input(|i| i.zoom_delta());
            if (delta - 1.0).abs() > 1e-4 && fit_pct > 0.0 {
                let snap = !self.tracks.snap_off ^ ui.input(|i| i.key_down(egui::Key::N));
                let id = egui::Id::new("viewer_zoom_pending");
                let mut pending: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
                pending += delta.ln();
                if snap {
                    // One notch of the wheel (about 10%) moves one level.
                    if pending.abs() >= 0.09 {
                        self.viewer_scale = zoom_to(self.viewer_scale, pending.signum(), true, fit_pct);
                        pending = 0.0;
                    }
                } else {
                    self.viewer_scale = zoom_to(self.viewer_scale, delta.ln(), false, fit_pct);
                    pending = 0.0;
                }
                ui.data_mut(|d| d.insert_temp(id, pending));
            }
        }
        let (w, h) = match self.viewer_scale {
            ViewerScale::Fit => {
                if avail.width() / avail.height() > f.aspect() {
                    (avail.height() * f.aspect(), avail.height())
                } else {
                    (avail.width(), avail.width() / f.aspect())
                }
            }
            ViewerScale::Percent(pct) => (f.width as f32 * pct, f.height as f32 * pct),
        };
        let canvas = Rect::from_center_size(avail.center(), Vec2::new(w, h));
        let p = p.with_clip_rect(area);
        p.rect_filled(canvas, 0.0, Color32::BLACK);
        let has_backdrop = if let Some(tex) = self.x.backdrop_texture() {
            paint_cover(&p, tex, canvas);
            true
        } else {
            false
        };
        self.lk.picture = None;
        let live_cb = if skimming { None } else { self.live_callback() };
        if !skimming && self.paint_motion_preview(&p, canvas) {
            self.lk.picture = Some(canvas);
        } else {
            match (&self.texture, live_cb) {
                (Some(tex), Some(cb)) => {
                    let size = tex.size_vec2();
                    let scale = (canvas.width() / size.x).min(canvas.height() / size.y);
                    let rect = Rect::from_center_size(canvas.center(), size * scale);
                    self.lk.picture = Some(rect);
                    p.add(eframe::egui_wgpu::Callback::new_paint_callback(rect, cb));
                }
                (Some(tex), None) => {
                    // Fit the frame inside the canvas, keeping its shape.
                    let size = tex.size_vec2();
                    let scale = (canvas.width() / size.x).min(canvas.height() / size.y);
                    let rect = Rect::from_center_size(canvas.center(), size * scale);
                    self.lk.picture = Some(rect);
                    p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                (None, _) if has_backdrop && !self.project.timeline.clips.is_empty() => {}
                (None, _) => {
                    let text = if self.project.timeline.clips.is_empty() { "Add a clip to the timeline" } else { "No picture here" };
                    p.text(canvas.center(), Align2::CENTER_CENTER, text, FontId::proportional(16.0), Color32::from_gray(110));
                }
            }
        }
        if !skimming {
            self.paint_avatars(&p, canvas);
        }
        if self.yt_guide {
            if let Some(pic) = self.lk.picture {
                paint_youtube_guide(&p, pic, self.playhead.secs() / self.project.timeline.duration().secs().max(0.001));
            }
        }
        if self.phone_guide > 0 {
            if let Some(pic) = self.lk.picture {
                paint_phone_guide(&p, pic, self.phone_guide);
            }
        }
        // With a phone guide on a tall video: one click lifts the captions
        // clear of the buttons and caption text the apps draw at the bottom.
        let tall = self.project.format().height > self.project.format().width;
        if (self.phone_guide > 0 || self.yt_guide) && tall && self.project.captions.show && !captions_clear(&self.project.captions) {
            if let Some(pic) = self.lk.picture {
                let b = Rect::from_min_size(Pos2::new(pic.center().x - 89.0, pic.bottom() - pic.height() * PHONE_CLEAR - 32.0), Vec2::new(178.0, 24.0));
                let r = ui.interact(b, ui.id().with("captions_clear"), Sense::click());
                p.rect_filled(b, 12.0, if r.hovered() { accent() } else { accent().linear_multiply(0.85) });
                p.text(b.center(), Align2::CENTER_CENTER, "Lift captions above the buttons", FontId::proportional(10.5), Color32::WHITE);
                if r.on_hover_text("Your captions sit where YouTube Shorts, TikTok and Reels put their name, caption and buttons. This moves them up just enough.").clicked() {
                    clear_captions(&mut self.project.captions);
                    self.dirty = true;
                    self.rev += 1;
                    self.status = "Captions moved up, clear of the Shorts, TikTok and Reels buttons.".into();
                }
            }
        }
        self.mo.canvas = Some(canvas);
        match self.page {
            _ if skimming => {}
            Page::Look => self.mask_on_canvas(ui),
            Page::Motion => self.motion_on_canvas(ui),
            Page::Edit => {
                if !self.player.is_playing() && self.ti.selected.is_none() {
                    if let Some(sel_id) = self.selected {
                        let is_overlay = self
                            .project
                            .timeline
                            .connected
                            .iter()
                            .any(|c| c.id == sel_id && retrocut_core::timeline::is_picture_lane(c.lane));
                        let has_motion = self
                            .project
                            .timeline
                            .motion(sel_id)
                            .is_some_and(|m| !m.is_identity());
                        if is_overlay || has_motion {
                            self.motion_on_canvas(ui);
                        }
                    }
                }
                self.titles_on_canvas(ui, canvas);
            }
            _ => self.titles_on_canvas(ui, canvas),
        }
        if !skimming {
            self.draw_captions(&p, canvas);
            // Motion tracking: picking the point, and its path.
            self.tracking_on_canvas(ui, canvas);
        }
        // A caption style from the Captions tab, dropped on the picture.
        let drop = ui.interact(canvas, egui::Id::new("viewer-caption-drop"), Sense::hover());
        if drop.dnd_hover_payload::<captions_ui::StyleDrag>().is_some() {
            p.rect_stroke(canvas.shrink(2.0), 4.0, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
        }
        if let Some(dropped) = drop.dnd_release_payload::<captions_ui::StyleDrag>() {
            self.use_caption_style(dropped.0, None);
        }

        if self.viewer_fullscreen {
            // YouTube-style click-to-play/pause & double-click-to-exit on the video canvas.
            if area_resp.double_clicked() {
                self.viewer_fullscreen = false;
            } else if area_resp.clicked() {
                self.toggle_play();
            }

            let total = self.project.timeline.duration().secs().max(0.001);
            let bar_h = 66.0;
            let yt_area = Rect::from_min_max(Pos2::new(area.left(), area.bottom() - bar_h), area.max);
            let fg = ui.painter().clone();
            fg.rect_filled(yt_area, 0.0, Color32::from_rgba_unmultiplied(8, 8, 12, 205));

            // Scrub bar (YouTube red progress bar with chapter marker ticks)
            let pad = 16.0;
            let scrub_hit = Rect::from_min_size(Pos2::new(yt_area.left() + pad, yt_area.top() + 4.0), Vec2::new((yt_area.width() - pad * 2.0).max(40.0), 18.0));
            let scrub_resp = ui.interact(scrub_hit, ui.id().with("yt_scrub"), Sense::click_and_drag());
            let track_h = if scrub_resp.hovered() || scrub_resp.dragged() { 6.0 } else { 4.0 };
            let track = Rect::from_center_size(scrub_hit.center(), Vec2::new(scrub_hit.width(), track_h));
            fg.rect_filled(track, 2.0, Color32::from_rgba_unmultiplied(255, 255, 255, 65));

            let frac = (self.playhead.secs() / total).clamp(0.0, 1.0) as f32;
            let fill_w = track.width() * frac;
            if fill_w > 0.0 {
                let fill = Rect::from_min_size(track.min, Vec2::new(fill_w, track_h));
                fg.rect_filled(fill, 2.0, Color32::from_rgb(255, 24, 24));
            }

            // Chapter / Marker ticks along the YouTube scrub bar
            let mut markers = self.project.timeline.markers.clone();
            markers.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
            for m in &markers {
                let mf = (m.at.secs() / total).clamp(0.0, 1.0) as f32;
                let mx = track.left() + track.width() * mf;
                fg.line_segment(
                    [Pos2::new(mx, track.top() - 2.0), Pos2::new(mx, track.bottom() + 2.0)],
                    Stroke::new(2.0_f32, Color32::from_rgb(18, 18, 22)),
                );
                fg.circle_filled(Pos2::new(mx, track.top() - 4.0), 2.5, Color32::from_rgb(56, 189, 248));
            }

            let knob_x = track.left() + fill_w;
            let knob_r = if scrub_resp.hovered() || scrub_resp.dragged() { 6.5 } else { 4.5 };
            fg.circle_filled(Pos2::new(knob_x, track.center().y), knob_r, Color32::from_rgb(255, 24, 24));

            // Hover chapter + timestamp preview tooltip
            if let Some(hp) = scrub_resp.hover_pos() {
                let hf = ((hp.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0) as f64;
                let ht = Time::from_secs(hf * total);
                let chapter = markers.iter().rfind(|m| m.at <= ht).map(|m| m.name.as_str());
                let label = match chapter {
                    Some(ch) if !ch.is_empty() => format!("{ch}  ·  {}", ht.timecode()),
                    _ => ht.timecode(),
                };
                let tw = (label.len() as f32 * 6.8 + 16.0).max(58.0);
                let tip_x = if track.width() > tw {
                    hp.x.clamp(track.left() + tw * 0.5, track.right() - tw * 0.5)
                } else {
                    track.center().x
                };
                let tip_r = Rect::from_center_size(Pos2::new(tip_x, track.top() - 18.0), Vec2::new(tw, 22.0));
                fg.rect_filled(tip_r, 4.0, Color32::from_rgba_unmultiplied(15, 15, 20, 235));
                fg.text(tip_r.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.0), Color32::WHITE);
            }
            if scrub_resp.clicked() || scrub_resp.dragged() {
                if let Some(pp) = scrub_resp.interact_pointer_pos() {
                    let sf = ((pp.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0) as f64;
                    self.seek(Time::from_secs(sf * total));
                }
            }

            // Bottom control row
            let row = Rect::from_min_max(Pos2::new(yt_area.left() + pad, yt_area.top() + 24.0), Pos2::new(yt_area.right() - pad, yt_area.bottom() - 4.0));
            let playing = self.player.is_playing();
            let play_r = Rect::from_min_size(Pos2::new(row.left(), row.center().y - 13.0), Vec2::new(30.0, 26.0));
            if icon_at(ui, play_r, "yt_play", if playing { Icon::Pause } else { Icon::Play }, "Play / Pause (Space)", true, playing) {
                self.toggle_play();
            }

            // Volume slider
            let vol_r = Rect::from_min_size(Pos2::new(play_r.right() + 10.0, row.center().y - 10.0), Vec2::new(82.0, 20.0));
            let mut pct = (self.monitor_vol * 100.0).round();
            let mut v_resp = None;
            ui.scope_builder(egui::UiBuilder::new().max_rect(vol_r), |ui| {
                ui.spacing_mut().slider_width = 68.0;
                v_resp = Some(crate::bar_slider::bar_slider(ui, &mut pct, 0.0..=100.0, false));
            });
            if v_resp.is_some_and(|r| r.changed()) {
                self.monitor_vol = (pct / 100.0).clamp(0.0, 1.0);
                self.player.set_monitor_volume(self.monitor_vol);
            }

            // Timecode + active chapter name
            let active_ch = markers.iter().rfind(|m| m.at <= self.playhead).map(|m| m.name.as_str()).filter(|s| !s.is_empty());
            let tc_text = match active_ch {
                Some(ch) => format!("{} / {}   •   {ch}", self.playhead.timecode(), self.project.timeline.duration().timecode()),
                None => format!("{} / {}", self.playhead.timecode(), self.project.timeline.duration().timecode()),
            };
            fg.text(Pos2::new(vol_r.right() + 12.0, row.center().y), Align2::LEFT_CENTER, tc_text, FontId::proportional(12.0), Color32::WHITE);

            // Right-side Quality · Scale · Exit Fullscreen pills
            let exit_r = Rect::from_min_size(Pos2::new(row.right() - 108.0, row.center().y - 11.0), Vec2::new(108.0, 22.0));
            let sc_r = Rect::from_min_size(Pos2::new(exit_r.left() - 56.0, row.center().y - 11.0), Vec2::new(50.0, 22.0));
            let q_r = Rect::from_min_size(Pos2::new(sc_r.left() - 56.0, row.center().y - 11.0), Vec2::new(50.0, 22.0));

            let q_resp = ui.interact(q_r, ui.id().with("yt_qual"), Sense::click());
            fg.rect_filled(q_r, 3.0, if q_resp.hovered() { Color32::from_rgba_unmultiplied(255, 255, 255, 35) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 18) });
            fg.text(q_r.center(), Align2::CENTER_CENTER, self.preview_quality.label(), FontId::proportional(10.5), Color32::WHITE);
            if q_resp.clicked() {
                self.preview_quality = match self.preview_quality {
                    PreviewQuality::Fast => PreviewQuality::High,
                    PreviewQuality::High => PreviewQuality::Full,
                    PreviewQuality::Full => PreviewQuality::Fast,
                };
                self.rev += 1;
            }

            let sc_resp = ui.interact(sc_r, ui.id().with("yt_scale"), Sense::click());
            fg.rect_filled(sc_r, 3.0, if sc_resp.hovered() { Color32::from_rgba_unmultiplied(255, 255, 255, 35) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 18) });
            fg.text(sc_r.center(), Align2::CENTER_CENTER, self.viewer_scale.label(), FontId::proportional(10.5), Color32::WHITE);
            if sc_resp.clicked() {
                self.viewer_scale = match self.viewer_scale {
                    ViewerScale::Fit => ViewerScale::Percent(0.5),
                    ViewerScale::Percent(x) if (x - 0.5).abs() < 0.05 => ViewerScale::Percent(1.0),
                    ViewerScale::Percent(x) if (x - 1.0).abs() < 0.05 => ViewerScale::Percent(2.0),
                    _ => ViewerScale::Fit,
                };
            }

            let ex_resp = ui.interact(exit_r, ui.id().with("yt_exit"), Sense::click());
            fg.rect_filled(exit_r, 3.0, if ex_resp.hovered() { accent() } else { Color32::from_rgba_unmultiplied(255, 255, 255, 24) });
            fg.text(exit_r.center(), Align2::CENTER_CENTER, "\u{E4F6} Exit Fullscreen", FontId::proportional(11.0), Color32::WHITE);
            if ex_resp.clicked() {
                self.viewer_fullscreen = false;
            }
            return;
        }

        let bar = strip(ui, 36.0, BG1);
        p.text(bar.left_center() + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, self.playhead.timecode(), FontId::monospace(14.0), Color32::WHITE);
        p.text(
            bar.right_center() - Vec2::new(12.0, 0.0),
            Align2::RIGHT_CENTER,
            self.project.timeline.duration().timecode(),
            FontId::monospace(12.0),
            DIM,
        );
        let button = |i: f32| Rect::from_center_size(bar.center() + Vec2::new(i * 34.0, 0.0), Vec2::new(30.0, 26.0));
        use commands::{with_keys, Cmd};
        if icon_at(ui, button(-1.0), "start", Icon::ToStart, &with_keys("Go to start", Cmd::ToStart), true, false) {
            self.seek(Time::ZERO);
        }
        let playing = self.player.is_playing();
        if icon_at(ui, button(0.0), "play", if playing { Icon::Pause } else { Icon::Play }, &with_keys("Play / pause", Cmd::PlayPause), true, playing) {
            self.toggle_play();
        }
        if icon_at(ui, button(1.0), "end", Icon::ToEnd, &with_keys("Go to end", Cmd::ToEnd), true, false) {
            self.seek(self.project.timeline.duration());
        }
        if icon_at(ui, button(-2.0), "loop", Icon::Loop, "Loop playback (Ctrl+L): play again from the start at the end, as a Short repeats", true, self.loop_play) {
            self.loop_play = !self.loop_play;
        }
        // Sound level + editor monitor volume, right of the buttons.
        let meter = Rect::from_min_size(Pos2::new(button(1.0).right() + 14.0, bar.center().y - 5.0), Vec2::new(110.0, 10.0));
        if meter.right() < bar.right() - 210.0 {
            self.meter.paint(&p, meter);
            ui.interact(meter.expand(3.0), ui.id().with("level-meter"), Sense::hover()).on_hover_text(self.meter.tip());
            let vol_rect = Rect::from_min_size(Pos2::new(meter.right() + 14.0, bar.center().y - 10.0), Vec2::new(92.0, 20.0));
            let mut pct = (self.monitor_vol * 100.0).round();
            let mut resp = None;
            ui.scope_builder(egui::UiBuilder::new().max_rect(vol_rect), |ui| {
                ui.spacing_mut().slider_width = 72.0;
                resp = Some(
                    crate::bar_slider::bar_slider(ui, &mut pct, 0.0..=100.0, false)
                        .on_hover_text(format!("Editor speaker volume: {pct:.0}%\nOnly turns down your preview speakers — never changes clip audio or exports")),
                );
            });
            if resp.is_some_and(|r| r.changed()) {
                self.monitor_vol = (pct / 100.0).clamp(0.0, 1.0);
                self.player.set_monitor_volume(self.monitor_vol);
            }
        }
    }
}

/// YouTube's player over the picture, to see what it covers: the play bar
/// and controls along the bottom of a 16:9 video, or the Shorts buttons on
/// the right and the caption at the bottom of a 9:16 one. Proportions from
/// YouTube's own players. Viewer only; never exported.
fn paint_youtube_guide(p: &egui::Painter, r: Rect, played: f64) {
    let w = r.width();
    let h = r.height();
    let white = |a: u8| Color32::from_rgba_unmultiplied(255, 255, 255, a);
    let shade = |a: u8| Color32::from_rgba_unmultiplied(0, 0, 0, a);
    let red = Color32::from_rgb(255, 0, 51);
    let safe_line = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 210, 0, 140));
    let label = |at: Pos2, t: &str, align: Align2, size: f32| {
        p.text(at + Vec2::new(1.0, 1.0), align, t, FontId::proportional(size), shade(170));
        p.text(at, align, t, FontId::proportional(size), white(235));
    };
    let played = played.clamp(0.0, 1.0) as f32;
    if h > w {
        // Shorts: buttons down the right, channel and caption at the bottom.
        let u = w / 100.0;
        let fade_h = h * 0.28;
        for i in 0..14 {
            let t = i as f32 / 14.0;
            let band = Rect::from_min_max(
                Pos2::new(r.left(), r.bottom() - fade_h + fade_h * t),
                Pos2::new(r.right(), r.bottom() - fade_h + fade_h * (t + 1.0 / 14.0)),
            );
            p.rect_filled(band, 0.0, shade((t * 150.0) as u8));
        }
        let x = r.right() - u * 9.0;
        for (i, n) in ["Like", "Dislike", "Comments", "Share", "Remix"].iter().enumerate() {
            let c = Pos2::new(x, r.bottom() - h * 0.45 + i as f32 * u * 15.5);
            p.circle_filled(c, u * 5.2, shade(110));
            p.circle_stroke(c, u * 5.2, Stroke::new(1.0, white(150)));
            label(c + Vec2::new(0.0, u * 7.6), n, Align2::CENTER_CENTER, (u * 2.6).max(8.0));
        }
        let left = r.left() + u * 4.0;
        p.circle_filled(Pos2::new(left + u * 3.5, r.bottom() - h * 0.12), u * 3.5, white(200));
        label(Pos2::new(left + u * 9.0, r.bottom() - h * 0.12), "@yourchannel   Subscribe", Align2::LEFT_CENTER, (u * 3.2).max(9.0));
        label(Pos2::new(left, r.bottom() - h * 0.075), "Your Short's caption goes here...", Align2::LEFT_CENTER, (u * 3.0).max(9.0));
        let bar = Rect::from_min_size(Pos2::new(r.left(), r.bottom() - 3.0), Vec2::new(w, 3.0));
        p.rect_filled(bar, 0.0, white(70));
        p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(w * played, 3.0)), 0.0, red);
        let safe = Rect::from_min_max(Pos2::new(r.left() + u * 4.0, r.top() + h * 0.12), Pos2::new(r.right() - u * 18.0, r.bottom() - h * 0.22));
        p.rect_stroke(safe, 4.0, safe_line, egui::StrokeKind::Inside);
        label(safe.left_top() + Vec2::new(4.0, 4.0), "safe area", Align2::LEFT_TOP, 9.5);
        return;
    }
    // A 16:9 player: on a 720 px tall player the controls are 48 px tall
    // and the red bar sits just above them.
    let u = h / 720.0;
    let grad_h = h * 0.25;
    for i in 0..16 {
        let t = i as f32 / 16.0;
        let band = Rect::from_min_max(
            Pos2::new(r.left(), r.bottom() - grad_h + grad_h * t),
            Pos2::new(r.right(), r.bottom() - grad_h + grad_h * (t + 1.0 / 16.0)),
        );
        p.rect_filled(band, 0.0, shade((t * t * 170.0) as u8));
    }
    let top_h = h * 0.14;
    for i in 0..10 {
        let t = i as f32 / 10.0;
        let band = Rect::from_min_max(Pos2::new(r.left(), r.top() + top_h * t), Pos2::new(r.right(), r.top() + top_h * (t + 0.1)));
        p.rect_filled(band, 0.0, shade(((1.0 - t) * 110.0) as u8));
    }
    label(Pos2::new(r.left() + 24.0 * u, r.top() + 30.0 * u), "Your video title", Align2::LEFT_CENTER, (20.0 * u).max(9.0));
    let pad = 12.0 * u;
    let controls_h = 48.0 * u;
    let bar_y = r.bottom() - controls_h - 4.0 * u;
    let track = Rect::from_min_max(Pos2::new(r.left() + pad, bar_y - 2.0 * u), Pos2::new(r.right() - pad, bar_y + 2.0 * u));
    p.rect_filled(track, 0.0, white(80));
    let x = track.left() + track.width() * played;
    p.rect_filled(Rect::from_min_max(track.min, Pos2::new(x, track.bottom())), 0.0, red);
    p.circle_filled(Pos2::new(x, track.center().y), (6.5 * u).max(3.0), red);
    let cy = r.bottom() - controls_h * 0.5;
    let s = (15.0 * u).max(9.0);
    label(Pos2::new(r.left() + 24.0 * u, cy), "▶   ⏭   🔊   0:00 / 10:00", Align2::LEFT_CENTER, s);
    label(Pos2::new(r.right() - 24.0 * u, cy), "CC   ⚙   \u{E3F0}   ⛶", Align2::RIGHT_CENTER, s);
    // The channel's branding watermark: bottom right, just above the play bar.
    let side = 56.0 * u;
    let mark = Rect::from_min_size(Pos2::new(r.right() - 16.0 * u - side, bar_y - 16.0 * u - side), Vec2::splat(side));
    p.rect_filled(mark, 3.0, white(45));
    p.rect_stroke(mark, 3.0, Stroke::new(1.0, white(190)), egui::StrokeKind::Inside);
    label(mark.center(), "watermark", Align2::CENTER_CENTER, (11.0 * u).max(8.0));
    let safe = Rect::from_min_max(Pos2::new(r.left() + w * 0.06, r.top() + h * 0.18), Pos2::new(r.right() - w * 0.06, r.bottom() - h * 0.2));
    p.rect_stroke(safe, 4.0, safe_line, egui::StrokeKind::Inside);
    label(safe.left_top() + Vec2::new(4.0, 4.0), "safe area (end screens, cards)", Align2::LEFT_TOP, 9.5);
}


/// How far up a tall (9:16) frame YouTube Shorts, TikTok and Reels cover
/// the bottom with the name, caption and music line: captions go above it.
pub(crate) const PHONE_CLEAR: f32 = 0.27;

/// Whether captions sit clear of the phone apps' bottom text.
pub(crate) fn captions_clear(c: &retrocut_core::CaptionOptions) -> bool {
    c.height_from_bottom() >= PHONE_CLEAR - 0.005
}

/// Move captions up just enough to clear the phone apps' bottom text.
pub(crate) fn clear_captions(c: &mut retrocut_core::CaptionOptions) {
    if !captions_clear(c) {
        c.raise = PHONE_CLEAR - c.style.height_from_bottom();
    }
}

/// TikTok's, Instagram Reels' or X's screen over a 9:16 picture: the tabs at the
/// top, the buttons down the right, the name, caption and music line at the
/// bottom, and the safe area left for your own text. Places are shares of a
/// 1080×1920 frame, measured from the apps (approximate: they move a little
/// between phones and updates). Viewer only; never exported.
fn paint_phone_guide(p: &egui::Painter, r: Rect, app: u8) {
    let (w, h) = (r.width(), r.height());
    let white = |a: u8| Color32::from_rgba_unmultiplied(255, 255, 255, a);
    let shade = |a: u8| Color32::from_rgba_unmultiplied(0, 0, 0, a);
    let at = |x: f32, y: f32| Pos2::new(r.left() + w * x, r.top() + h * y);
    let label = |pos: Pos2, t: &str, align: Align2, size: f32| {
        p.text(pos + Vec2::new(1.0, 1.0), align, t, FontId::proportional(size), shade(170));
        p.text(pos, align, t, FontId::proportional(size), white(235));
    };
    let name = match app {
        1 => "TikTok",
        2 => "Instagram Reels",
        _ => "X",
    };
    if h <= w {
        label(r.center(), &format!("The {name} guide is for tall (9:16) videos"), Align2::CENTER_CENTER, 13.0);
        return;
    }
    let u = w / 100.0;
    let small = (u * 2.8).max(8.0);
    // The bottom darkens under the text.
    let fade_h = h * 0.3;
    for i in 0..14 {
        let t = i as f32 / 14.0;
        let band = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - fade_h + fade_h * t), Pos2::new(r.right(), r.bottom() - fade_h + fade_h * (t + 1.0 / 14.0)));
        p.rect_filled(band, 0.0, shade((t * 150.0) as u8));
    }
    // (name, y) down the right; then the bottom lines; then the safe box.
    let (buttons, bottom, safe): (&[(&str, f32)], &[(&str, f32)], [f32; 4]) = if app == 1 {
        label(at(0.5, 0.06), "Following    For You", Align2::CENTER_CENTER, (u * 3.6).max(9.0));
        (
            &[("Profile", 0.52), ("Like", 0.61), ("Comments", 0.69), ("Save", 0.77), ("Share", 0.85)],
            &[("@yourchannel", 0.835), ("Your caption and #hashtags go here…", 0.87), ("♫  original sound - yourchannel", 0.905)],
            [0.06, 0.10, 0.84, 0.76],
        )
    } else if app == 3 {
        label(at(0.06, 0.06), "←", Align2::LEFT_CENTER, (u * 4.4).max(10.0));
        (
            &[("Reply", 0.58), ("Repost", 0.66), ("Like", 0.74), ("Bookmark", 0.82)],
            &[("●  Your Name  @yourchannel", 0.86), ("Your post text goes here…", 0.895)],
            [0.06, 0.10, 0.84, 0.76],
        )
    } else {
        label(at(0.06, 0.06), "Reels", Align2::LEFT_CENTER, (u * 4.4).max(10.0));
        (
            &[("Like", 0.60), ("Comment", 0.68), ("Share", 0.76), ("More", 0.84)],
            &[("●  yourchannel   Follow", 0.845), ("Your caption goes here…", 0.88), ("♫  yourchannel · Original audio", 0.915)],
            [0.06, 0.11, 0.84, 0.74],
        )
    };
    for (n, y) in buttons {
        let c = at(0.91, *y);
        p.circle_filled(c, u * 4.6, shade(110));
        p.circle_stroke(c, u * 4.6, Stroke::new(1.0, white(150)));
        label(c + Vec2::new(0.0, u * 6.8), n, Align2::CENTER_CENTER, small);
    }
    for (t, y) in bottom {
        label(at(0.05, *y), t, Align2::LEFT_CENTER, (u * 3.1).max(9.0));
    }
    if app == 1 {
        // The music disc, bottom right.
        p.circle_filled(at(0.91, 0.925), u * 4.0, shade(160));
        p.circle_stroke(at(0.91, 0.925), u * 4.0, Stroke::new(1.0, white(150)));
    }
    let [l, t, rr, b] = safe;
    let rect = Rect::from_min_max(at(l, t), at(rr, b));
    p.rect_stroke(rect, 4.0, Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 210, 0, 140)), egui::StrokeKind::Inside);
    label(rect.left_top() + Vec2::new(4.0, 4.0), &format!("{name} safe area"), Align2::LEFT_TOP, 9.5);
    // Where captions must stay above.
    let y = r.bottom() - h * PHONE_CLEAR;
    p.line_segment([Pos2::new(r.left(), y), Pos2::new(r.right(), y)], Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 210, 0, 90)));
}

/// The viewer scale after a zoom gesture. `amount` is the sign of the gesture
/// when snapping (up = in), or the natural log of the zoom factor when free.
/// Snapping steps through Fit, 50%, 100% and 200% (`fit_pct` is what Fit is
/// worth in percent of the picture's own size); free zoom is 10% to 800%.
pub(crate) fn zoom_to(current: crate::ViewerScale, amount: f32, snap: bool, fit_pct: f32) -> crate::ViewerScale {
    use crate::ViewerScale;
    let now = match current {
        ViewerScale::Fit => fit_pct,
        ViewerScale::Percent(p) => p,
    };
    if !snap {
        return ViewerScale::Percent((now * amount.exp()).clamp(0.1, 8.0));
    }
    let mut levels = vec![fit_pct, 0.5, 1.0, 2.0];
    levels.sort_by(|a, b| a.total_cmp(b));
    let near = |a: f32, b: f32| (a - b).abs() < 0.005;
    let pick = if amount > 0.0 {
        levels.iter().copied().find(|l| *l > now + 0.005).unwrap_or(2.0f32.max(now))
    } else {
        levels.iter().rev().copied().find(|l| *l < now - 0.005).unwrap_or(levels[0])
    };
    if near(pick, fit_pct) { ViewerScale::Fit } else { ViewerScale::Percent(pick) }
}

#[cfg(test)]
mod zoom_tests {
    use super::zoom_to;
    use crate::ViewerScale::{Fit, Percent};

    #[test]
    fn snapping_steps_through_the_round_levels() {
        // Fit is 40% of the picture's size here.
        assert!(zoom_to(Fit, 1.0, true, 0.4) == Percent(0.5));
        assert!(zoom_to(Percent(0.5), 1.0, true, 0.4) == Percent(1.0));
        assert!(zoom_to(Percent(1.0), 1.0, true, 0.4) == Percent(2.0));
        assert!(zoom_to(Percent(2.0), 1.0, true, 0.4) == Percent(2.0));
        assert!(zoom_to(Percent(2.0), -1.0, true, 0.4) == Percent(1.0));
        assert!(zoom_to(Percent(0.5), -1.0, true, 0.4) == Fit);
        assert!(zoom_to(Fit, -1.0, true, 0.4) == Fit);
        // A free level in between snaps to the next round one.
        assert!(zoom_to(Percent(0.7), 1.0, true, 0.4) == Percent(1.0));
        assert!(zoom_to(Percent(0.7), -1.0, true, 0.4) == Percent(0.5));
    }

    #[test]
    fn fit_bigger_than_a_level_is_still_a_step() {
        // Fit is 75%: 50% sits below it.
        assert!(zoom_to(Fit, 1.0, true, 0.75) == Percent(1.0));
        assert!(zoom_to(Fit, -1.0, true, 0.75) == Percent(0.5));
        assert!(zoom_to(Percent(0.5), 1.0, true, 0.75) == Fit);
    }

    #[test]
    fn free_zoom_follows_the_gesture_and_stays_in_range() {
        match zoom_to(Percent(1.0), 0.1, false, 0.4) {
            Percent(p) => assert!((p - 1.1052).abs() < 0.01),
            Fit => panic!(),
        }
        assert!(zoom_to(Percent(7.9), 1.0, false, 0.4) == Percent(8.0));
        assert!(zoom_to(Fit, 0.0, false, 0.4) == Percent(0.4));
    }
}
