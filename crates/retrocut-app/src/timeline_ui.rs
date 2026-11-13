//! Timeline widget and compact edit toolbar (extracted from main.rs).

use crate::*;

impl App {
    /// Compact tool strip between the viewer and the timeline.
    pub(crate) fn timeline_tools(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let lib = self.lib_selected;
                if icon_btn(ui, Icon::Append, "Add the selected media to the end of the timeline", lib.is_some(), false) {
                    self.append_media(lib.unwrap());
                }
                if icon_btn(ui, Icon::Connect, "Connect the selected media at the playhead (video above, audio below)", lib.is_some(), false) {
                    self.connect_media(lib.unwrap());
                }
                if icon_btn(ui, Icon::Link, "Link the selected sound to the selected clip: it trims and splits with the picture. On a connected clip: link or unlink it (Ctrl+Alt+L)", self.selected.is_some(), false) {
                    let on_connected = self.selected.is_some_and(|id| self.project.timeline.connected.iter().any(|c| c.id == id));
                    if on_connected { self.toggle_link() } else { self.link_sound() }
                }
                if icon_btn(ui, Icon::Group, "Group the selected clips into a section (G). Shift+click to select several", self.selected.is_some(), false) {
                    self.group_selection();
                }
                let cuts = self.project.timeline.clips.len() > 1;
                if icon_btn(ui, Icon::Transition, "Add a cross dissolve (Ctrl+T): at both ends of the selected clip, or on the cut nearest the playhead. More in the Transitions tab", cuts, false) {
                    self.add_default_transition();
                }
                tool_gap(ui);
                if icon_btn(ui, Icon::Blade, "Split at the playhead (B)", true, false) {
                    self.split();
                }
                let sel = self.selected.is_some();
                if icon_btn(ui, Icon::Trash, "Delete the selected clip (Del). Later clips close the space", sel, false) {
                    self.delete_selected();
                }
                if icon_btn(ui, Icon::Left, "Move the clip earlier (Alt+Left)", sel, false) {
                    self.nudge(-1);
                }
                if icon_btn(ui, Icon::Right, "Move the clip later (Alt+Right)", sel, false) {
                    self.nudge(1);
                }
                tool_gap(ui);
                if tool_text(ui, "Select (A)", self.tool == edit_tools::EditTool::Select).clicked() {
                    self.tool = edit_tools::EditTool::Select;
                }
                if tool_text(ui, "Trim (T)", self.tool == edit_tools::EditTool::Trim).on_hover_text("Drag edges to Ripple, cuts to Roll, Alt+drag to Slip, Shift+Alt+drag to Slide").clicked() {
                    self.tool = edit_tools::EditTool::Trim;
                }
                if tool_text(ui, "Marker (M)", false).on_hover_text("Add a marker / YouTube chapter at the playhead").clicked() {
                    self.add_marker_at_playhead();
                }
                if tool_text(ui, "Script & Voice", false).on_hover_text("Go to the Script page: write or open your script and record the voiceover").clicked() {
                    self.page = Page::Script;
                }
                tool_gap(ui);
                if icon_btn(ui, Icon::Undo, "Undo (Ctrl+Z)", self.history.can_undo(), false) {
                    self.undo();
                }
                if icon_btn(ui, Icon::Redo, "Redo (Ctrl+Y)", self.history.can_redo(), false) {
                    self.redo();
                }
                self.transition_controls(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(ui, Icon::Plus, "Zoom in", true, false) {
                        self.px_per_sec = (self.px_per_sec * 1.4).min(400.0);
                    }
                    ui.spacing_mut().slider_width = 110.0;
                    ui.add(egui::Slider::new(&mut self.px_per_sec, 4.0..=400.0).logarithmic(true).show_value(false));
                    if icon_btn(ui, Icon::Minus, "Zoom out", true, false) {
                        self.px_per_sec = (self.px_per_sec / 1.4).max(4.0);
                    }
                });
            });
        });
    }

    /// Timeline: track headers on the left, ruler and lanes on the right.
    ///
    /// The magnetic storyline is drawn as V1 (picture) and A1 (its sound).
    /// Connected clips sit on their own lane's row: V2, V3, ... above for
    /// pictures, A2, A3, ... below for music and voiceover (see `tracks.rs`).
    /// With more rows than fit, the tracks scroll up and down.
    pub(crate) fn timeline(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        self.timeline_tools(ui);
        const HEAD: f32 = 124.0;
        const RULER: f32 = 28.0;
        const SECT: f32 = 20.0;
        const TITLES: f32 = 24.0;
        let layout = self.track_layout();
        let pps = self.px_per_sec;
        let total = self.project.timeline.duration().secs() as f32;
        // Room for every row plus a little below, or the whole panel.
        let height = ui.available_height().max(RULER + SECT + TITLES + layout.height() + 34.0).max(190.0);

        egui::ScrollArea::vertical().id_salt("tracks").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                // Track headers: fixed while the lanes scroll sideways, and
                // scrolled up and down with them so they stay in line.
                let (hr, hp) = ui.allocate_painter(Vec2::new(HEAD, height), Sense::hover());
                let h = hr.rect;
                hp.rect_filled(h, 0.0, BG1);
                let corner = Rect::from_min_size(h.min, Vec2::new(HEAD, RULER));
                hp.rect_filled(corner, 0.0, BG2);
                hp.text(corner.center(), Align2::CENTER_CENTER, self.playhead.timecode(), FontId::monospace(15.0), Color32::WHITE);
                let sect = Rect::from_min_size(Pos2::new(h.left(), h.top() + RULER), Vec2::new(HEAD, SECT));
                hp.rect_filled(sect, 0.0, Color32::from_rgb(23, 23, 27));
                hp.text(sect.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, "Sections", FontId::proportional(10.5), DIM);
                let trow = Rect::from_min_size(Pos2::new(h.left(), h.top() + RULER + SECT), Vec2::new(HEAD, TITLES));
                hp.rect_filled(trow, 0.0, Color32::from_rgb(22, 20, 26));
                let badge = Rect::from_center_size(Pos2::new(trow.left() + 20.0, trow.center().y), Vec2::new(26.0, 17.0));
                hp.rect_filled(badge, 3.0, titles_ui::CLIP_TITLE.linear_multiply(0.6));
                hp.text(badge.center(), Align2::CENTER_CENTER, "T", FontId::proportional(10.5), Color32::WHITE);
                hp.text(Pos2::new(trow.left() + 40.0, trow.center().y), Align2::LEFT_CENTER, "Titles", FontId::proportional(11.0), TEXT);
                tracks::paint_headers(&hp, layout, h.left(), h.top() + RULER + SECT + TITLES, HEAD);
                let plus = Rect::from_min_size(Pos2::new(h.right() - 24.0, sect.top() + 2.0), Vec2::new(20.0, SECT - 4.0));
                self.track_header_controls(ui, layout, Pos2::new(h.left(), h.top() + RULER + SECT + TITLES), HEAD, plus);
                hp.line_segment([h.right_top(), h.right_bottom()], Stroke::new(1.0_f32, LINE));

                // Keeps its height to the rows, so the outer area scrolls them.
                let mut lanes_area = egui::ScrollArea::horizontal().id_salt("lanes").auto_shrink([false, true]);
                if let Some(x) = self.s.scroll_to.take() {
                    lanes_area = lanes_area.horizontal_scroll_offset(x);
                }
                lanes_area.show(ui, |ui| {
                    self.s.view_width = ui.clip_rect().width();
                    let size = Vec2::new((total * pps + 300.0).max(ui.available_width()), height);
                    let view = ui.clip_rect();
                    let (resp, p) = ui.allocate_painter(size, Sense::click_and_drag());
                    let o = resp.rect.min;
                    let x_of = |t: Time| o.x + t.secs() as f32 * pps;
                    p.rect_filled(resp.rect, 0.0, BG0);

                    // Lanes. Everything that needs a row's place asks `layout`.
                    let rows_top = o.y + RULER + SECT + TITLES;
                    tracks::paint_rows(&p, layout, rows_top, o.x, resp.rect.max.x);
                    let row_span = |t: tracks::Track| layout.span(t, rows_top).unwrap_or((rows_top, 0.0));
                    let lane_rect = |t: tracks::Track, a: Time, b: Time| {
                        let (top, h) = row_span(t);
                        Rect::from_min_max(Pos2::new(x_of(a), top), Pos2::new(x_of(b), top + h))
                    };
                    let (v1_top, _) = row_span(tracks::Track::V1);
                    let (a1_top, a1_h) = row_span(tracks::Track::A1);
                    let storyline = |pos: &Pos2| pos.y >= v1_top && pos.y <= a1_top + a1_h;

                    // Ruler: labelled ticks about 90 px apart, with 4 small ticks between.
                    let ruler = Rect::from_min_size(o, Vec2::new(size.x, RULER));
                    p.rect_filled(ruler, 0.0, BG1);
                    p.line_segment([ruler.left_bottom(), ruler.right_bottom()], Stroke::new(1.0_f32, LINE));
                    let step = [0.1, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0, 600.0]
                        .into_iter()
                        .find(|s| s * pps >= 90.0)
                        .unwrap_or(1800.0);
                    let mut n = 0;
                    while o.x + n as f32 * step / 5.0 * pps < resp.rect.max.x {
                        let x = o.x + n as f32 * step / 5.0 * pps;
                        let major = n % 5 == 0;
                        let top = ruler.bottom() - if major { 12.0 } else { 5.0 };
                        p.line_segment([Pos2::new(x, top), Pos2::new(x, ruler.bottom())], Stroke::new(1.0_f32, Color32::from_gray(if major { 110 } else { 62 })));
                        if major {
                            p.text(
                                Pos2::new(x + 4.0, ruler.top() + 4.0),
                                Align2::LEFT_TOP,
                                Time::from_secs((n as f32 * step / 5.0) as f64).timecode(),
                                FontId::monospace(10.0),
                                Color32::from_gray(150),
                            );
                        }
                        n += 1;
                    }

                    let click = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged());
                    let shift = ui.input(|i| i.modifiers.shift);
                    let alt = ui.input(|i| i.modifiers.alt);
                    let sel = self.selection();

                    // Edge-drag trimming on storyline clips and connected clips.
                    let edge_px = 7.0f32;
                    let spans_now = self.project.timeline.spans();
                    if let Some(hover) = ui.ctx().pointer_hover_pos() {
                        if storyline(&hover) {
                            for s in &spans_now {
                                let lx = x_of(s.start);
                                let rx = x_of(s.end);
                                if (hover.x - lx).abs() <= edge_px && s.index > 0 && self.tool == edit_tools::EditTool::Trim {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
                                    break;
                                } else if (hover.x - lx).abs() <= edge_px || (hover.x - rx).abs() <= edge_px {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                    break;
                                }
                            }
                        } else {
                            for c in &self.project.timeline.connected {
                                let Some(start) = self.project.timeline.connected_start(c) else { continue };
                                let video = self.has_picture(c.media);
                                let lane = tracks::shown_lane(c.lane, video);
                                let (top, h) = row_span(tracks::Track::Connected(lane));
                                if hover.y >= top && hover.y <= top + h {
                                    let lx = x_of(start);
                                    let rx = x_of(start + c.duration);
                                    if (hover.x - lx).abs() <= edge_px || (hover.x - rx).abs() <= edge_px {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if resp.drag_started() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            if storyline(&pos) {
                                for s in &spans_now {
                                    let lx = x_of(s.start);
                                    let rx = x_of(s.end);
                                    let kind = if (pos.x - lx).abs() <= edge_px {
                                        if s.index > 0 && self.tool == edit_tools::EditTool::Trim {
                                            Some((edit_tools::TrimKind::Roll, self.project.timeline.clips[s.index - 1].id))
                                        } else {
                                            Some((edit_tools::TrimKind::RippleStart, s.id))
                                        }
                                    } else if (pos.x - rx).abs() <= edge_px {
                                        if s.index + 1 < spans_now.len() && self.tool == edit_tools::EditTool::Trim {
                                            Some((edit_tools::TrimKind::Roll, s.id))
                                        } else {
                                            Some((edit_tools::TrimKind::RippleEnd, s.id))
                                        }
                                    } else if pos.x > lx + edge_px && pos.x < rx - edge_px && alt {
                                        let k = if shift { edit_tools::TrimKind::Slide } else { edit_tools::TrimKind::Slip };
                                        Some((k, s.id))
                                    } else {
                                        None
                                    };
                                    if let Some((kind, clip_id)) = kind {
                                        self.trim_drag = Some(edit_tools::TrimDrag {
                                            kind,
                                            clip_id,
                                            start_x: pos.x,
                                            media_duration: Time::ZERO,
                                            snapshot: self.project.timeline.clone(),
                                        });
                                        break;
                                    }
                                }
                            } else {
                                for c in &self.project.timeline.connected {
                                    let Some(start) = self.project.timeline.connected_start(c) else { continue };
                                    let video = self.has_picture(c.media);
                                    let lane = tracks::shown_lane(c.lane, video);
                                    let (top, h) = row_span(tracks::Track::Connected(lane));
                                    if pos.y >= top && pos.y <= top + h {
                                        let lx = x_of(start);
                                        let rx = x_of(start + c.duration);
                                        let kind = if (pos.x - lx).abs() <= edge_px {
                                            Some(edit_tools::TrimKind::ConnStart)
                                        } else if (pos.x - rx).abs() <= edge_px {
                                            Some(edit_tools::TrimKind::ConnEnd)
                                        } else {
                                            None
                                        };
                                        if let Some(kind) = kind {
                                            let max_len = self.project.media(c.media).map_or(c.source_in + c.duration, Self::media_len);
                                            self.trim_drag = Some(edit_tools::TrimDrag {
                                                kind,
                                                clip_id: c.id,
                                                start_x: pos.x,
                                                media_duration: max_len,
                                                snapshot: self.project.timeline.clone(),
                                            });
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if resp.dragged() {
                        if let (Some(drag), Some(pos)) = (&self.trim_drag, resp.interact_pointer_pos()) {
                            let dt = Time::from_secs(((pos.x - drag.start_x) / pps) as f64);
                            let mut next = drag.snapshot.clone();
                            let res = match drag.kind {
                                edit_tools::TrimKind::RippleStart => next.trim_start(drag.clip_id, dt),
                                edit_tools::TrimKind::RippleEnd => next.trim_end(drag.clip_id, dt),
                                edit_tools::TrimKind::Roll => next.roll_edit(drag.clip_id, dt),
                                edit_tools::TrimKind::Slip => next.slip_clip(drag.clip_id, dt),
                                edit_tools::TrimKind::Slide => next.slide_clip(drag.clip_id, dt),
                                edit_tools::TrimKind::ConnStart => next.trim_connected_start(drag.clip_id, dt),
                                edit_tools::TrimKind::ConnEnd => next.trim_connected_end(drag.clip_id, dt, drag.media_duration),
                            };
                            if res.is_ok() {
                                self.project.timeline = next;
                                self.rev += 1;
                                self.status = format!("{} {:+.2}s", drag.kind.label(), dt.secs());
                            }
                        }
                    }
                    if resp.drag_stopped() {
                        if let Some(drag) = self.trim_drag.take() {
                            if self.project.timeline != drag.snapshot {
                                self.history.record(drag.snapshot);
                                self.dirty = true;
                                self.rev += 1;
                            }
                        }
                    }
                    let sect_row = Rect::from_min_size(Pos2::new(o.x, o.y + RULER), Vec2::new(size.x, SECT));
                    let lanes_rect = Rect::from_min_max(Pos2::new(o.x, o.y + RULER + SECT + TITLES), resp.rect.max);
                    let title_row = Rect::from_min_size(Pos2::new(o.x, o.y + RULER + SECT), Vec2::new(size.x, TITLES));
                    let section_hit = self.paint_sections(&p, sect_row, lanes_rect, x_of, click.filter(|_| resp.clicked() || resp.double_clicked()));
                    let mut hit: Option<ClipId> = None;
                    let draw = |lane: Rect, name: &str, fill: Color32, selected: bool| {
                        let r = lane.shrink2(Vec2::new(0.5, 2.0));
                        p.rect_filled(r, 3.0, fill);
                        // Darker title band along the top of the clip.
                        let band = Rect::from_min_size(r.min, Vec2::new(r.width(), r.height().min(15.0)));
                        p.rect_filled(band, 3.0, Color32::from_black_alpha(70));
                        let edge = if selected { Stroke::new(2.0_f32, ACCENT) } else { Stroke::new(1.0_f32, Color32::from_black_alpha(190)) };
                        p.rect_stroke(r, 3.0, edge, StrokeKind::Inside);
                        p.with_clip_rect(r.shrink2(Vec2::new(4.0, 0.0))).text(
                            r.left_top() + Vec2::new(6.0, 1.5),
                            Align2::LEFT_TOP,
                            name,
                            FontId::proportional(10.5),
                            Color32::WHITE,
                        );
                    };

                    // Fades as slopes and the volume change as a number on sound clips.
                    let sound_marks = |r: Rect, s: &retrocut_core::Sound| {
                        let body = clip_body(r);
                        let line = Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 200));
                        if s.fade_in > 0.0 {
                            let x = (body.left() + s.fade_in * pps).min(body.right());
                            p.line_segment([body.left_bottom(), Pos2::new(x, body.top())], line);
                        }
                        if s.fade_out > 0.0 {
                            let x = (body.right() - s.fade_out * pps).max(body.left());
                            p.line_segment([Pos2::new(x, body.top()), body.right_bottom()], line);
                        }
                        let label = if s.mute { Some("muted".to_string()) } else if s.gain_db != 0.0 { Some(format!("{:+.0} dB", s.gain_db)) } else { None };
                        let label = match (label, s.duck) {
                            (Some(l), true) => Some(format!("{l} Â· ducks")),
                            (None, true) => Some("ducks".into()),
                            (l, false) => l,
                        };
                        if let Some(l) = label.filter(|_| r.width() > 50.0) {
                            p.with_clip_rect(r).text(r.right_top() + Vec2::new(-6.0, 1.5), Align2::RIGHT_TOP, l, FontId::proportional(10.0), Color32::WHITE);
                        }
                    };
                    // Keyframes as small diamonds along the bottom of the clip.
                    let keys = |r: Rect, m: &retrocut_core::Motion| {
                        for k in &m.keys {
                            let x = r.left() + k.at.secs() as f32 * pps;
                            if x >= r.left() - 1.0 && x <= r.right() + 1.0 {
                                let c = Pos2::new(x.clamp(r.left() + 4.0, r.right() - 4.0), r.bottom() - 7.0);
                                let d = 4.0;
                                p.add(egui::Shape::convex_polygon(vec![c + Vec2::new(0.0, -d), c + Vec2::new(d, 0.0), c + Vec2::new(0.0, d), c + Vec2::new(-d, 0.0)], Color32::WHITE, Stroke::new(1.0_f32, Color32::BLACK)));
                            }
                        }
                    };
                    // A small colour dot on clips that have a look.
                    let graded = |r: Rect| {
                        if r.width() > 24.0 {
                            let c = Pos2::new(r.right() - 9.0, r.top() + 9.0);
                            p.circle(c, 4.0, ACCENT, Stroke::new(1.0_f32, Color32::from_black_alpha(200)));
                        }
                    };
                    // What is under the pointer, for right-click menus and
                    // dragging connected clips between rows.
                    let mut story_rects: Vec<(ClipId, Rect)> = Vec::new();
                    let mut a1_detach_rects: Vec<(ClipId, Rect, Time, Time)> = Vec::new();
                    let mut conn_rects: Vec<(ClipId, Rect, i32, bool)> = Vec::new();
                    // Storyline: picture on V1, its sound on A1, always edge to edge.
                    for s in self.project.timeline.spans() {
                        let c = &self.project.timeline.clips[s.index];
                        let (video, audio, still, secs) = match self.project.media(c.media) {
                            Some(m) => (m.has_video, m.has_audio, m.still, m.duration.secs()),
                            None => (true, false, false, 0.0),
                        };
                        let on = sel.contains(&c.id);
                        for (track, show, fill) in [(tracks::Track::V1, video, if still { CLIP_STILL } else { CLIP_VIDEO }), (tracks::Track::A1, audio && !c.audio_detached, CLIP_AUDIO)] {
                            if show {
                                let picture = track == tracks::Track::V1;
                                let rect = lane_rect(track, s.start, s.end);
                                story_rects.push((c.id, rect));
                                if !picture && video {
                                    a1_detach_rects.push((c.id, rect, s.start, c.duration));
                                }
                                draw(rect, &c.name, fill, on);
                                if picture && !c.grade.is_neutral() {
                                    graded(rect);
                                }
                                if picture {
                                    keys(rect, &c.motion);
                                }
                                if !picture && !c.sound.is_neutral() {
                                    sound_marks(rect, &c.sound);
                                }
                                let body = clip_body(rect);
                                if picture {
                                    if let Some(strip) = self.strips.get(&c.media) {
                                        paint_filmstrip(&p, body, view, strip, c.source_in.secs(), secs, pps);
                                    }
                                } else if let Some(peaks) = self.waves.get(&c.media) {
                                    paint_wave(&p, body, view, peaks, c.source_in.secs(), pps, WAVE);
                                }
                                if click.is_some_and(|pos| rect.contains(pos)) {
                                    hit = Some(c.id);
                                }
                            }
                        }
                    }
                    // Connected clips, each on its own lane's row, with a short
                    // stem showing where they are attached.
                    for c in &self.project.timeline.connected {
                        let Some(start) = self.project.timeline.connected_start(c) else { continue };
                        let m = self.project.media(c.media);
                        let video = m.is_some_and(|m| m.has_video);
                        let lane = tracks::shown_lane(c.lane, video);
                        let above = lane > 0;
                        let fill = match m {
                            _ if !above => CLIP_AUDIO,
                            Some(m) if m.still => CLIP_STILL,
                            _ => CLIP_VIDEO,
                        };
                        let rect = lane_rect(tracks::Track::Connected(lane), start, start + c.duration);
                        conn_rects.push((c.id, rect, lane, video));
                        // A linked clip lights up with its picture.
                        let on = self.selected == Some(c.id) || (c.linked && sel.contains(&c.anchor));
                        draw(rect, &c.name, fill.linear_multiply(0.85), on);
                        if above && !c.grade.is_neutral() {
                            graded(rect);
                        }
                        if above {
                            keys(rect, &c.motion);
                        }
                        if !above && !c.sound.is_neutral() {
                            sound_marks(rect, &c.sound);
                        }
                        if c.linked && rect.width() > 30.0 {
                            let mark = Rect::from_min_size(Pos2::new(rect.right() - 20.0, rect.top() + 3.0), Vec2::new(14.0, 10.0));
                            paint_icon(&p, Icon::Link, mark, Color32::WHITE);
                        }
                        let body = clip_body(rect);
                        if above {
                            if let Some(strip) = self.strips.get(&c.media) {
                                let secs = m.map_or(0.0, |m| m.duration.secs());
                                paint_filmstrip(&p, body, view, strip, c.source_in.secs(), secs, pps);
                            }
                        } else if let Some(peaks) = self.waves.get(&c.media) {
                            paint_wave(&p, body, view, peaks, c.source_in.secs(), pps, WAVE);
                        }
                        let x = rect.left() + 1.0;
                        let stem = if above { [Pos2::new(x, rect.bottom() - 2.0), Pos2::new(x, rect.bottom() + 3.0)] } else { [Pos2::new(x, rect.top() - 3.0), Pos2::new(x, rect.top() + 2.0)] };
                        p.line_segment(stem, Stroke::new(2.0_f32, Color32::from_gray(200)));
                        if click.is_some_and(|pos| rect.contains(pos)) {
                            hit = Some(c.id);
                        }
                    }

                    // The sound of each clip above the main track, on the
                    // matching row below, so you can see where it went.
                    let mut sound_rects: Vec<(ClipId, Rect, i32)> = Vec::new();
                    for (id, row) in self.sound_parts() {
                        let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == id) else { continue };
                        let Some(start) = self.project.timeline.connected_start(c) else { continue };
                        let rect = lane_rect(tracks::Track::Connected(row), start, start + c.duration);
                        sound_rects.push((c.id, rect, row));
                        let on = self.selected == Some(c.id);
                        draw(rect, &c.name, CLIP_AUDIO.linear_multiply(0.85), on);
                        if !c.sound.is_neutral() {
                            sound_marks(rect, &c.sound);
                        }
                        if let Some(peaks) = self.waves.get(&c.media) {
                            paint_wave(&p, clip_body(rect), view, peaks, c.source_in.secs(), pps, WAVE);
                        }
                        if rect.width() > 30.0 {
                            let mark = Rect::from_min_size(Pos2::new(rect.right() - 20.0, rect.top() + 3.0), Vec2::new(14.0, 10.0));
                            paint_icon(&p, Icon::Link, mark, Color32::WHITE);
                        }
                        if click.is_some_and(|pos| rect.contains(pos)) {
                            hit = Some(c.id);
                        }
                    }

                    // Transitions sit over their cuts, on top of the clips.
                    // A right-click finds them too, for the menu.
                    let right = resp.interact_pointer_pos().filter(|_| resp.secondary_clicked());
                    let rows = [row_span(tracks::Track::V1), row_span(tracks::Track::A1)];
                    let transition_hit = self.paint_transitions(&p, rows, x_of, click.filter(|_| resp.clicked()).or(right));
                    let title_hit = self.paint_title_row(&p, title_row, x_of, click.filter(|_| resp.clicked() || resp.double_clicked()));
                    // A transition or media clip dragged from the browser lands on the timeline.
                    let time_at = |x: f32| Time::from_secs(((x - o.x) / pps).max(0.0) as f64);
                    let insert_spot = |x: f32| -> (usize, f32) {
                        for s in &spans_now {
                            let mid = (x_of(s.start) + x_of(s.end)) * 0.5;
                            if x < mid {
                                return (s.index, x_of(s.start));
                            }
                        }
                        let end_x = spans_now.last().map_or(o.x, |s| x_of(s.end));
                        (spans_now.len(), end_x)
                    };
                    if resp.dnd_hover_payload::<transitions_ui::Dragged>().is_some() {
                        if let Some(pos) = ui.ctx().pointer_hover_pos() {
                            if let Some((_, cut)) = self.project.timeline.cut_near(time_at(pos.x)) {
                                self.paint_drop_target(&p, x_of(cut), rows_top, rows_top + layout.height());
                            }
                        }
                    } else if let Some(payload) = resp.dnd_hover_payload::<tracks::MediaDrag>() {
                        if let (Some(pos), Some(m)) = (ui.ctx().pointer_hover_pos(), self.project.media(payload.0)) {
                            let track = layout.row_at(pos.y - rows_top).and_then(|r| layout.track(r));
                            let at = time_at(pos.x);
                            let drop = self.main_drop_at(at, m);
                            match track {
                                Some(tracks::Track::V1) if matches!(drop, tracks::MainDrop::Cover(_)) => {
                                    let lane = if let tracks::MainDrop::Cover(l) = drop { l } else { 1 };
                                    let (top, h) = row_span(tracks::Track::Connected(lane));
                                    let ghost = Rect::from_min_max(
                                        Pos2::new(x_of(at), top),
                                        Pos2::new(x_of(at + m.duration), top + h),
                                    ).shrink2(Vec2::new(0.5, 2.0));
                                    p.rect_filled(ghost, 3.0, ACCENT.linear_multiply(0.18));
                                    p.rect_stroke(ghost, 3.0, Stroke::new(2.0_f32, ACCENT), StrokeKind::Inside);
                                }
                                Some(tracks::Track::V1) => {
                                    let (_, drop_x) = insert_spot(pos.x);
                                    let (top, h) = row_span(tracks::Track::V1);
                                    self.paint_drop_target(&p, drop_x, top, top + h);
                                }
                                Some(tracks::Track::Connected(l)) => {
                                    let lane = if m.has_video { l.max(1) } else { l.min(-1) };
                                    let (top, h) = row_span(tracks::Track::Connected(lane));
                                    let ghost = Rect::from_min_max(
                                        Pos2::new(x_of(at), top),
                                        Pos2::new(x_of(at + m.duration), top + h),
                                    ).shrink2(Vec2::new(0.5, 2.0));
                                    p.rect_filled(ghost, 3.0, ACCENT.linear_multiply(0.18));
                                    p.rect_stroke(ghost, 3.0, Stroke::new(2.0_f32, ACCENT), StrokeKind::Inside);
                                }
                                _ => {
                                    let (_, drop_x) = insert_spot(pos.x);
                                    let (top, h) = row_span(tracks::Track::V1);
                                    self.paint_drop_target(&p, drop_x, top, top + h);
                                }
                            }
                        }
                    }
                    // Dragging a connected clip moves it in time and/or between rows;
                    // dragging A1 down detaches its audio to A2+;
                    // dragging a storyline clip body reorders it along the storyline.
                    if resp.drag_started_by(egui::PointerButton::Primary) && self.trim_drag.is_none() && !alt {
                        let from = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
                        if let Some(&(id, _, lane, video)) = from.and_then(|pos| conn_rects.iter().rev().find(|r| r.1.contains(pos))) {
                            if let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == id) {
                                if let Some(orig_start) = self.project.timeline.connected_start(c) {
                                    self.tracks.drag = Some(tracks::LaneDrag {
                                        id,
                                        from: lane,
                                        video,
                                        from_a1: false,
                                        start_x: from.map_or(0.0, |p| p.x),
                                        orig_start,
                                        duration: c.duration,
                                        target_time: orig_start,
                                        to: None,
                                        sound_part: false,
                                        to_main: None,
                                    });
                                    self.click_clip(Some(id), false);
                                    self.t.selected = None;
                                    self.ti.selected = None;
                                }
                            }
                        } else if let Some(&(id, _, orig_start, duration)) = from.and_then(|pos| a1_detach_rects.iter().find(|r| r.1.contains(pos))) {
                            self.tracks.drag = Some(tracks::LaneDrag {
                                id,
                                from: 0,
                                video: false,
                                from_a1: true,
                                start_x: from.map_or(0.0, |p| p.x),
                                orig_start,
                                duration,
                                target_time: orig_start,
                                to: None,
                                sound_part: false,
                                to_main: None,
                            });
                            self.click_clip(Some(id), false);
                            self.t.selected = None;
                            self.ti.selected = None;
                        } else if let Some(&(id, _, row)) = from.and_then(|pos| sound_rects.iter().find(|r| r.1.contains(pos))) {
                            if let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == id) {
                                if let Some(orig_start) = self.project.timeline.connected_start(c) {
                                    self.tracks.drag = Some(tracks::LaneDrag {
                                        id,
                                        from: row,
                                        video: false,
                                        from_a1: false,
                                        start_x: from.map_or(0.0, |p| p.x),
                                        orig_start,
                                        duration: c.duration,
                                        target_time: orig_start,
                                        to: None,
                                        sound_part: true,
                                        to_main: None,
                                    });
                                    self.click_clip(Some(id), false);
                                    self.t.selected = None;
                                    self.ti.selected = None;
                                }
                            }
                        } else if let Some(&(id, _)) = from.and_then(|pos| story_rects.iter().find(|r| r.1.contains(pos))) {
                            if let Ok(orig_index) = self.project.timeline.index_of(id) {
                                let duration = self.project.timeline.clips[orig_index].duration;
                                self.tracks.story_drag = Some(tracks::StoryDrag {
                                    id,
                                    orig_index,
                                    target_index: orig_index,
                                    duration,
                                    target_lane: None,
                                });
                                self.click_clip(Some(id), false);
                                self.t.selected = None;
                                self.ti.selected = None;
                            }
                        }
                    }
                    if let (Some(drag), Some(pos)) = (&mut self.tracks.drag, resp.interact_pointer_pos()) {
                        let dt = ((pos.x - drag.start_x) / pps) as f64;
                        drag.target_time = if drag.from_a1 { drag.orig_start } else { Time::from_secs((drag.orig_start.secs() + dt).max(0.0)) };
                        drag.to = tracks::drop_lane(layout, pos.y - rows_top, drag.from, drag.video);
                        // A clip with a picture can come down onto the main
                        // track: by its picture onto V1, or by its sound onto A1.
                        let over = layout.row_at(pos.y - rows_top).and_then(|r| layout.track(r));
                        let onto_main = !drag.from_a1
                            && ((drag.video && over == Some(tracks::Track::V1)) || (drag.sound_part && over == Some(tracks::Track::A1)));
                        drag.to_main = onto_main.then(|| insert_spot(pos.x).0);
                    }
                    if let Some(drag) = self.tracks.drag {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        if let Some(index) = drag.to_main {
                            let x = spans_now.iter().find(|s| s.index == index).map_or_else(|| spans_now.last().map_or(o.x, |s| x_of(s.end)), |s| x_of(s.start));
                            let (top, _) = row_span(tracks::Track::V1);
                            let (a1_top, a1_h) = row_span(tracks::Track::A1);
                            self.paint_drop_target(&p, x, top, a1_top + a1_h);
                        }
                        let target_track = match drag.to {
                            Some(l) => tracks::Track::Connected(l),
                            None if drag.from_a1 => tracks::Track::A1,
                            None => tracks::Track::Connected(drag.from),
                        };
                        let (top, h) = row_span(target_track);
                        let ghost = Rect::from_min_max(
                            Pos2::new(x_of(drag.target_time), top),
                            Pos2::new(x_of(drag.target_time + drag.duration), top + h),
                        ).shrink2(Vec2::new(0.5, 2.0));
                        p.rect_filled(ghost, 3.0, ACCENT.linear_multiply(0.18));
                        p.rect_stroke(ghost, 3.0, Stroke::new(2.0_f32, ACCENT), StrokeKind::Inside);
                        if !resp.dragged() {
                            self.tracks.drag = None;
                            if let Some(index) = drag.to_main {
                                let len = self.project.timeline.connected.iter().find(|c| c.id == drag.id).and_then(|c| self.project.media(c.media)).map_or(drag.duration, Self::media_len);
                                if let Some(new) = self.edit("Moved to the main track", |t| t.move_connected_to_storyline(drag.id, index, len)) {
                                    self.selected = Some(new);
                                }
                            } else if drag.from_a1 {
                                if let Some(to) = drag.to {
                                    self.detach_audio_to_lane(drag.id, to);
                                }
                            } else {
                                // Dragged by its sound: a sound row means the matching picture row.
                                let to = if drag.sound_part { drag.to.map(|row| (-row).max(1)) } else { drag.to };
                                let time_changed = (drag.target_time.secs() - drag.orig_start.secs()).abs() > 0.01;
                                if time_changed || to.is_some() {
                                    self.edit("Moved clip", |t| t.move_connected(drag.id, drag.target_time, to));
                                }
                            }
                        }
                    }
                    if let Some(mut drag) = self.tracks.story_drag {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let track = layout.row_at(pos.y - rows_top).and_then(|r| layout.track(r));
                            let can_lift = spans_now.len() > 1
                                && self.project.timeline.clip(drag.id).is_some_and(|c| self.has_picture(c.media));
                            if let Some(tracks::Track::Connected(lane)) = track.filter(|_| can_lift) {
                                let lane = lane.max(1);
                                let at = time_at(pos.x);
                                drag.target_lane = Some((lane, at));
                                self.tracks.story_drag = Some(drag);
                                let (top, h) = row_span(tracks::Track::Connected(lane));
                                let ghost = Rect::from_min_max(
                                    Pos2::new(x_of(at), top),
                                    Pos2::new(x_of(at + drag.duration), top + h),
                                ).shrink2(Vec2::new(0.5, 2.0));
                                p.rect_filled(ghost, 3.0, ACCENT.linear_multiply(0.18));
                                p.rect_stroke(ghost, 3.0, Stroke::new(2.0_f32, ACCENT), StrokeKind::Inside);
                            } else {
                                drag.target_lane = None;
                                let (idx, drop_x) = insert_spot(pos.x);
                                let adjusted = if idx > drag.orig_index { idx - 1 } else { idx };
                                drag.target_index = adjusted;
                                self.tracks.story_drag = Some(drag);
                                let (top, h) = row_span(tracks::Track::V1);
                                self.paint_drop_target(&p, drop_x, top, top + h);
                            }
                        }
                        if !resp.dragged() {
                            self.tracks.story_drag = None;
                            if let Some((lane, at)) = drag.target_lane {
                                self.edit("Moved to overlay track", |t| t.move_storyline_to_connected(drag.id, at, lane));
                            } else if drag.target_index != drag.orig_index {
                                self.edit("Moved clip", |t| t.move_clip(drag.id, drag.target_index));
                            }
                        }
                    }
                    if let Some(pos) = right {
                        let target = if let Some(id) = transition_hit {
                            tracks::MenuTarget::Transition(id)
                        } else if let Some(r) = conn_rects.iter().rev().find(|r| r.1.contains(pos)) {
                            tracks::MenuTarget::Connected(r.0)
                        } else if let Some(r) = sound_rects.iter().find(|r| r.1.contains(pos)) {
                            tracks::MenuTarget::Connected(r.0)
                        } else if let Some(r) = story_rects.iter().find(|r| r.1.contains(pos)) {
                            tracks::MenuTarget::Storyline(r.0, time_at(pos.x))
                        } else {
                            tracks::MenuTarget::Empty(time_at(pos.x))
                        };
                        self.open_timeline_menu(target);
                    }
                    resp.context_menu(|ui| self.timeline_menu(ui));
                    if let Some(dropped) = resp.dnd_release_payload::<tracks::MediaDrag>() {
                        if let Some(pos) = ui.ctx().pointer_latest_pos() {
                            let track = layout.row_at(pos.y - rows_top).and_then(|r| layout.track(r));
                            let at = time_at(pos.x);
                            let drop = self.project.media(dropped.0).cloned().map(|m| self.main_drop_at(at, &m));
                            match track {
                                Some(tracks::Track::V1) if matches!(drop, Some(tracks::MainDrop::Cover(_))) => {
                                    let lane = if let Some(tracks::MainDrop::Cover(l)) = drop { l } else { 1 };
                                    self.cover_with(dropped.0, at, lane);
                                }
                                Some(tracks::Track::Connected(lane)) => {
                                    self.connect_media_at(dropped.0, at, lane);
                                }
                                Some(tracks::Track::A1) if self.project.media(dropped.0).is_some_and(|m| !m.has_video) => {
                                    self.connect_media_at(dropped.0, at, -1);
                                }
                                _ => {
                                    let (index, _) = insert_spot(pos.x);
                                    self.insert_media_at(dropped.0, index);
                                }
                            }
                        } else {
                            self.append_media(dropped.0);
                        }
                    } else if let Some(dropped) = resp.dnd_release_payload::<titles_ui::TitleDrag>() {
                        let at = ui.ctx().pointer_latest_pos().map_or(self.playhead, |pos| time_at(pos.x));
                        self.add_title_at(dropped.0, at);
                    } else if let Some(dropped) = resp.dnd_release_payload::<transitions_ui::Dragged>() {
                        let at = ui.ctx().pointer_latest_pos().map_or(self.playhead, |pos| time_at(pos.x));
                        if let Some((clip, _)) = self.project.timeline.cut_near(at) {
                            self.apply_transition(clip, &dropped.0);
                        }
                    } else if let Some(id) = section_hit {
                        self.jump_to_group(id, resp.double_clicked());
                    } else if let Some(id) = title_hit {
                        self.select_title(id, resp.double_clicked());
                    } else if let Some(id) = transition_hit.filter(|_| right.is_none()) {
                        self.t.selected = Some(id);
                        self.ti.selected = None;
                        self.selected = None;
                    } else if let Some(pos) = click.filter(|_| self.trim_drag.is_none() && self.tracks.drag.is_none() && self.tracks.story_drag.is_none()) {
                        let secs = ((pos.x - o.x) / pps).clamp(0.0, total.max(0.0));
                        self.seek(Time::from_secs(secs as f64));
                        if resp.clicked() {
                            self.click_clip(hit, shift);
                            self.t.selected = None;
                            self.ti.selected = None;
                        }
                    }

                    // Markers along the bottom of the ruler.
                    for mk in &self.project.timeline.markers {
                        let mx = x_of(mk.at);
                        let flag = [
                            Pos2::new(mx, ruler.bottom() - 10.0),
                            Pos2::new(mx + 6.0, ruler.bottom() - 6.0),
                            Pos2::new(mx, ruler.bottom()),
                        ];
                        p.add(egui::Shape::convex_polygon(flag.to_vec(), Color32::from_rgb(80, 200, 255), Stroke::NONE));
                    }

                    // Playhead: red line with a marker on the ruler.
                    let x = x_of(self.playhead);
                    p.line_segment([Pos2::new(x, o.y + 10.0), Pos2::new(x, resp.rect.max.y)], Stroke::new(1.5_f32, PLAYHEAD));
                    p.add(egui::Shape::convex_polygon(
                        vec![
                            Pos2::new(x - 6.0, o.y + 2.0),
                            Pos2::new(x + 6.0, o.y + 2.0),
                            Pos2::new(x + 6.0, o.y + 10.0),
                            Pos2::new(x, o.y + 17.0),
                            Pos2::new(x - 6.0, o.y + 10.0),
                        ],
                        PLAYHEAD,
                        Stroke::NONE,
                    ));

                    if self.project.timeline.clips.is_empty() {
                        p.text(
                            Pos2::new(o.x + 16.0, v1_top + tracks::Track::V1.height() * 0.5),
                            Align2::LEFT_CENTER,
                            "Double-click a clip in the media pool to start the timeline.",
                            FontId::proportional(12.5),
                            Color32::from_gray(105),
                        );
                    }
                });
            });
        });
    }
}
