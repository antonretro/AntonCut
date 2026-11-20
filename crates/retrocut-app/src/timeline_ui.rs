//! Timeline widget and compact edit toolbar (extracted from main.rs).

use crate::*;

/// The zoom range, in pixels per second of video.
const MIN_PPS: f32 = 0.25;
const MAX_PPS: f32 = 400.0;

/// The thin bright line drawn down the tracks while something is snapped.
const SNAP_GUIDE: Color32 = Color32::from_rgb(255, 226, 92);

/// Where the edge a trim drags sat before the drag, so snapping can line up
/// that edge (not the pointer's offset from it). Slip and Slide move no
/// edge on the timeline, so they don't snap.
fn trim_edge(tl: &Timeline, kind: edit_tools::TrimKind, id: ClipId) -> Option<Time> {
    use edit_tools::TrimKind as K;
    match kind {
        K::RippleStart => tl.span_of(id).ok().map(|s| s.start),
        K::RippleEnd | K::Roll => tl.span_of(id).ok().map(|s| s.end),
        K::ConnStart | K::ConnEnd => {
            let c = tl.connected.iter().find(|c| c.id == id)?;
            let start = tl.connected_start(c)?;
            Some(if kind == K::ConnStart { start } else { start + c.duration })
        }
        K::TitleStart | K::TitleEnd => {
            let t = tl.title(id)?;
            let start = tl.title_start(t)?;
            Some(if kind == K::TitleStart { start } else { start + t.duration })
        }
        K::Slip | K::Slide => None,
    }
}

impl App {
    /// Zoom the timeline by `factor`, keeping one point still on screen:
    /// `anchor` pixels from the left of the lanes (the pointer, for the
    /// mouse wheel), or else the playhead, or the middle when the playhead
    /// is out of view.
    pub(crate) fn zoom_timeline(&mut self, factor: f32, anchor: Option<f32>) {
        let old = self.px_per_sec;
        let new = (old * factor).clamp(MIN_PPS, MAX_PPS);
        if !factor.is_finite() || (new - old).abs() < 1e-4 {
            return;
        }
        let offset = self.tracks.scroll_x;
        let width = self.s.view_width;
        let anchor = anchor.unwrap_or_else(|| {
            let playhead = self.playhead.secs() as f32 * old - offset;
            if (0.0..=width).contains(&playhead) { playhead } else { width * 0.5 }
        });
        self.px_per_sec = new;
        self.s.scroll_to = Some(tracks::zoom_offset(offset, anchor, old, new));
    }

    /// `N` and the Snap button.
    pub(crate) fn toggle_snapping(&mut self) {
        self.tracks.snap_off = !self.tracks.snap_off;
        self.status = if self.tracks.snap_off {
            "Snapping off (N). Clips and edges go exactly where you drop them.".into()
        } else {
            "Snapping on (N). Hold Shift while dragging to place something freely.".into()
        };
    }

    /// Compact tool strip between the viewer and the timeline.
    pub(crate) fn timeline_tools(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Focus mode: one section on its own, with the way back.
            if let Some(gid) = self.s.focus {
                match (self.project.timeline.group(gid).map(|g| g.name.clone()), self.project.timeline.group_span(gid)) {
                    (Some(name), Some(span)) => {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            if ui.button("< Whole video").on_hover_text("Back to the whole timeline (Esc)").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                self.s.focus = None;
                                self.zoom_to_fit();
                            }
                            ui.label(egui::RichText::new(format!("Editing: {name}")).strong().color(accent()));
                            ui.label(
                                egui::RichText::new(format!("{} long. Drag the start or end line to make it shorter or longer.", (span.end - span.start).timecode()))
                                    .small()
                                    .color(DIM),
                            );
                        });
                    }
                    _ => self.s.focus = None,
                }
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                // The tools first, as one group; then the few actions used
                // all the time. The rest live in the Timeline menu.
                let tools: [(edit_tools::EditTool, &str, &str); 6] = [
                    (edit_tools::EditTool::Select, "Select", "Select (A): click or drag clips; drag in empty space (or Shift+drag) to select several"),
                    (edit_tools::EditTool::BoxSelect, "Box", "Box select: drag a box across any rows to select several clips"),
                    (edit_tools::EditTool::Trim, "Trim", "Trim (T): drag edges to ripple, cuts to roll, Alt+drag to slip, Shift+Alt+drag to slide"),
                    (edit_tools::EditTool::Blade, "Blade", "Blade (B): click any clip to cut it under the pointer"),
                    (edit_tools::EditTool::Range, "Range", "Range (R): drag a range, then Delete cuts that slice from every row"),
                    (edit_tools::EditTool::Position, "Pos", "Position (P): drag main-track clips without the others closing up (it can cover what it lands on)"),
                ];
                for (tool, name, tip) in tools {
                    if tool_text(ui, name, self.tool == tool).on_hover_text(tip).clicked() {
                        self.tool = tool;
                    }
                }
                tool_gap(ui);
                if icon_btn(ui, Icon::Blade, "Cut at the playhead (Ctrl+B)", true, false) {
                    self.split();
                }
                let sel = self.selected.is_some() || !self.tracks.multi.is_empty();
                if icon_btn(ui, Icon::Trash, "Delete the selection (Del). Later clips close the space", sel, false) {
                    self.delete_selected();
                }
                if icon_btn(ui, Icon::Link, "Link the selected sound to the selected clip: it trims and splits with the picture. On a connected clip: link or unlink it", self.selected.is_some(), false) {
                    let on_connected = self.selected.is_some_and(|id| self.project.timeline.connected.iter().any(|c| c.id == id));
                    if on_connected { self.toggle_link() } else { self.link_sound() }
                }
                let cuts = self.project.timeline.clips.len() > 1;
                if icon_btn(ui, Icon::Transition, "Add a cross dissolve (Ctrl+T) at the selected clip's ends or the cut nearest the playhead", cuts, false) {
                    self.add_default_transition();
                }
                tool_gap(ui);
                if icon_btn(ui, Icon::Undo, &format!("Undo (Ctrl+Z): {}", self.history.undo_name().unwrap_or("nothing")), self.history.can_undo(), false) {
                    self.undo();
                }
                if icon_btn(ui, Icon::Redo, &format!("Redo (Ctrl+Y): {}", self.history.redo_name().unwrap_or("nothing")), self.history.can_redo(), false) {
                    self.redo();
                }
                // On the Edit page the Inspector shows the transition instead.
                if self.page != Page::Edit {
                    self.transition_controls(ui);
                }
                // What's selected, the video's format and its length, as in a pro
                // editor's timeline bar; drawn left of the zoom controls.
                let picked = if self.tracks.multi.is_empty() { usize::from(self.selected.is_some() || self.ti.selected.is_some()) } else { self.tracks.multi.len() };
                let f = self.project.format();
                let fps = f.fps_num as f32 / f.fps_den.max(1) as f32;
                let info = format!(
                    "{picked} selected   |   {}×{}  {} fps   |   {}",
                    f.width,
                    f.height,
                    if fps.fract().abs() < 0.01 { format!("{fps:.0}") } else { format!("{fps:.2}") },
                    self.project.timeline.duration().timecode()
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(ui, Icon::Plus, "Zoom in (Ctrl +, or Ctrl + mouse wheel over the timeline)", true, false) {
                        self.zoom_timeline(1.4, None);
                    }
                    if ui.available_width() >= 118.0 {
                        ui.spacing_mut().slider_width = 88.0;
                        let mut pps = self.px_per_sec;
                        let slider = ui.add(egui::Slider::new(&mut pps, MIN_PPS..=MAX_PPS).logarithmic(true).show_value(false));
                        if slider.on_hover_text("Zoom. Shift+Z fits the whole video").changed() && self.px_per_sec > 0.0 {
                            self.zoom_timeline(pps / self.px_per_sec, None);
                        }
                    }
                    if icon_btn(ui, Icon::Minus, "Zoom out (Ctrl −)", true, false) {
                        self.zoom_timeline(1.0 / 1.4, None);
                    }
                    if ui.available_width() >= 330.0 {
                        ui.add_space(10.0);
                        ui.label(egui::RichText::new(&info).size(11.5).color(DIM));
                    }
                    if ui.available_width() >= 76.0 {
                        ui.add_space(4.0);
                        ui.spacing_mut().slider_width = 50.0;
                        let h_slider = ui.add(egui::Slider::new(&mut self.tracks.height_scale, 0.65..=2.2).show_value(false));
                        if h_slider.double_clicked() {
                            self.tracks.height_scale = 1.0;
                        }
                        h_slider.on_hover_text(format!("Track & clip height: {:.0}% (double-click to reset)", self.tracks.height_scale * 100.0));
                        ui.label(egui::RichText::new("H").color(DIM).small());
                    }
                    if ui.available_width() >= 48.0 {
                        ui.add_space(6.0);
                        let on = !self.tracks.snap_off;
                        let tip = if on {
                            "Snapping is on (N): edges, clips and the playhead line up with nearby clips, markers, titles and the playhead. Hold Shift while dragging to place freely"
                        } else {
                            "Snapping is off (N): click to turn it back on"
                        };
                        if tool_text(ui, "Snap", on).on_hover_text(tip).clicked() {
                            self.toggle_snapping();
                        }
                    }
                    if ui.available_width() >= 40.0 {
                        ui.add_space(4.0);
                        let sub_on = self.tracks.integrated_audio;
                        let sub_tip = if sub_on {
                            "Integrated audio sublayer is ON (FCPX style): clip audio is tucked into the bottom of each video clip. Click to show separate A1 / A2+ rows"
                        } else {
                            "Integrated audio sublayer is OFF: clip audio is shown on separate A1 / A2+ rows. Click to tuck audio inside video clips"
                        };
                        if tool_text(ui, "Sub", sub_on).on_hover_text(sub_tip).clicked() {
                            self.tracks.integrated_audio = !self.tracks.integrated_audio;
                        }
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
        const HEAD: f32 = 184.0;
        const RULER: f32 = 28.0;
        const SECT: f32 = 20.0;
        const AVATAR: f32 = 24.0;
        let avatar_lanes = self.avatar_lanes();
        let avatar_height = avatar_lanes.len() as f32 * AVATAR;
        let (title_rows, _) = self.title_lane_layout();
        #[allow(non_snake_case)]
        let TITLES: f32 = (title_rows as f32) * 24.0;
        let layout = self.track_layout();
        // The sub-layer rows open under each track (see `sublayers.rs`).
        let open = self.open_sublayers(layout);
        let total = self.project.timeline.duration().secs() as f32;
        // Room for every row plus a little below, or the whole panel.
        let height = ui.available_height().max(RULER + SECT + TITLES + avatar_height + layout.height() + 34.0).max(190.0);
        // The ruler, sections and titles rows: pinned at the top of the view
        // while the track rows scroll up and down under them.
        #[allow(non_snake_case)]
        let BANDS: f32 = RULER + SECT + TITLES + avatar_height;

        // Ctrl + mouse wheel over the lanes zooms around the pointer. Done
        // before anything is drawn so this frame already uses the new zoom.
        if let Some(lanes) = self.tracks.lanes_view {
            let (zoom, pointer) = ui.input(|i| (i.zoom_delta(), i.pointer.hover_pos()));
            if zoom != 1.0 {
                if let Some(at) = pointer.filter(|p| lanes.contains(*p)) {
                    self.zoom_timeline(zoom, Some(at.x - lanes.left()));
                }
            }
        }
        let pps = self.px_per_sec;
        let viewport_height = (ui.available_height() - 22.0).max(1.0);

        egui::ScrollArea::vertical()
            .max_height(viewport_height)
            .id_salt("tracks")
            .drag_to_scroll(false)
            .auto_shrink(false)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                // Track headers: fixed while the lanes scroll sideways, and
                // scrolled up and down with them so they stay in line.
                let (hr, full_hp) = ui.allocate_painter(Vec2::new(HEAD, height), Sense::hover());
                let h = hr.rect;
                let visible = ui.clip_rect();
                let band_top = visible.top().max(h.top());
                let rows_clip = Rect::from_min_max(Pos2::new(h.left(), band_top + BANDS), Pos2::new(h.right(), visible.bottom().max(band_top + BANDS)));
                full_hp.rect_filled(h, 0.0, BG1);
                self.paint_track_headers(&full_hp.with_clip_rect(rows_clip), layout, &open, h.left(), h.top() + BANDS, HEAD);
                let hp = full_hp;
                let corner = Rect::from_min_size(Pos2::new(h.left(), band_top), Vec2::new(HEAD, RULER));
                hp.rect_filled(corner, 0.0, BG2);
                hp.text(corner.center(), Align2::CENTER_CENTER, self.playhead.timecode(), FontId::monospace(15.0), Color32::WHITE);
                let sect = Rect::from_min_size(Pos2::new(h.left(), band_top + RULER), Vec2::new(HEAD, SECT));
                hp.rect_filled(sect, 0.0, Color32::from_rgb(23, 23, 27));
                hp.text(sect.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, "Sections", FontId::proportional(10.5), DIM);
                let trow = Rect::from_min_size(Pos2::new(h.left(), band_top + RULER + SECT), Vec2::new(HEAD, TITLES));
                hp.rect_filled(trow, 0.0, Color32::from_rgb(22, 20, 26));
                let t_edge = Stroke::new(1.0_f32, Color32::from_rgb(38, 38, 43));
                hp.line_segment([trow.left_top(), trow.right_top()], t_edge);
                let row_height = TITLES / title_rows as f32;
                for lane in 0..title_rows {
                    let top = trow.top() + lane as f32 * row_height;
                    if lane > 0 {
                        hp.line_segment([Pos2::new(trow.left(), top), Pos2::new(trow.right(), top)], t_edge);
                    }
                    let row_rect = Rect::from_min_size(Pos2::new(trow.left(), top), Vec2::new(HEAD, row_height));
                    let track = tracks::Track::Title(lane as i32 + 1);
                    let parts = sublayers::header_parts(row_rect, sublayers::toggles_for(track));
                    self.title_lane_badge(ui, &hp, parts.badge, lane);
                    let colour = if self.track_hidden(track) { DIM } else { TEXT };
                    hp.with_clip_rect(parts.name).text(parts.name.left_center(), Align2::LEFT_CENTER, self.track_name(track), FontId::proportional(11.0), colour);
                    self.paint_toggles(&hp, &parts, track);
                    self.handle_toggles(ui, &parts, track, trow);
                }
                hp.line_segment([trow.left_bottom(), trow.right_bottom()], t_edge);
                for lane in 0..avatar_lanes.len() {
                    let top = trow.left_bottom() + Vec2::new(0.0, lane as f32 * AVATAR);
                    let avatar_row = Rect::from_min_size(top, Vec2::new(HEAD, AVATAR));
                    self.avatar_header(ui, &hp, avatar_row, lane);
                }
                if band_top > h.top() {
                    // A soft shadow under the pinned rows, so it reads that the tracks go under them.
                    let y = band_top + BANDS;
                    hp.rect_filled(Rect::from_min_max(Pos2::new(h.left(), y), Pos2::new(h.right(), y + 4.0)), 0.0, Color32::from_black_alpha(90));
                }
                let plus = Rect::from_min_size(Pos2::new(h.right() - 24.0, sect.top() + 2.0), Vec2::new(20.0, SECT - 4.0));
                self.track_header_controls(ui, layout, Pos2::new(h.left(), h.top() + BANDS), HEAD, plus, rows_clip);
                hp.line_segment([h.right_top(), h.right_bottom()], Stroke::new(1.0_f32, LINE));

                // Keeps its height to the rows, so the outer area scrolls them.
                let mut lanes_area = egui::ScrollArea::horizontal()
                    .id_salt("lanes")
                    .drag_to_scroll(false)
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
                // Keep the playhead in sight: while playing, page along when it
                // nears the right edge; after a jump (End, a marker, J/K/L), bring
                // it back if it landed off screen. Scrolling away while stopped
                // is left alone until the playhead moves again.
                if self.s.scroll_to.is_none() && self.s.view_width > 50.0 {
                    let x = self.playhead.secs() as f32 * self.px_per_sec - self.tracks.scroll_x;
                    let width = self.s.view_width;
                    let moved = ui.ctx().data_mut(|d| {
                        let last = d.get_temp_mut_or(egui::Id::new("follow-playhead"), self.playhead);
                        let moved = *last != self.playhead;
                        *last = self.playhead;
                        moved
                    });
                    let playing = self.player.is_playing();
                    if (playing && (x > width * 0.92 || x < 0.0)) || (!playing && moved && !(0.0..=width).contains(&x)) {
                        let lead = if playing { width * 0.08 } else { width * 0.3 };
                        self.s.scroll_to = Some((self.playhead.secs() as f32 * self.px_per_sec - lead).max(0.0));
                    }
                }
                if let Some(x) = self.s.scroll_to.take() {
                    lanes_area = lanes_area.horizontal_scroll_offset(x);
                }
                lanes_area.show(ui, |ui| {
                    self.s.view_width = ui.clip_rect().width();
                    let size = Vec2::new((total * pps + 300.0).max(ui.available_width()), height);
                    let view = ui.clip_rect();
                    let (resp, full) = ui.allocate_painter(size, Sense::click_and_drag());
                    let o = resp.rect.min;
                    self.tracks.scroll_x = view.left() - o.x;
                    self.tracks.lanes_view = Some(view);
                    let x_of = |t: Time| o.x + t.secs() as f32 * pps;
                    full.rect_filled(resp.rect, 0.0, BG0);
                    // The ruler, sections and titles stay at the top of the
                    // view; everything on the rows is drawn clipped below them,
                    // so the rows scroll under the pinned bands.
                    let band_top = view.top().max(o.y);
                    let rows_view = Rect::from_min_max(Pos2::new(view.left(), band_top + BANDS), Pos2::new(view.right(), view.bottom().max(band_top + BANDS)));
                    let p = full.with_clip_rect(rows_view);
                    let over_rows = |pos: &Pos2| pos.y >= rows_view.top();
                    // Snapping: on unless turned off (N); holding Shift while
                    // dragging places freely. (Alt is taken: it starts a Slip.)
                    let snapping = !self.tracks.snap_off && !ui.input(|i| i.modifiers.shift);
                    let mut guide: Option<f64> = None;

                    // Lanes. Everything that needs a row's place asks `layout`.
                    let rows_top = o.y + BANDS;
                    tracks::paint_rows(&p, layout, rows_top, o.x, resp.rect.max.x);
                    let row_span = |t: tracks::Track| layout.span(t, rows_top).unwrap_or((rows_top, 0.0));
                    let lane_rect = |t: tracks::Track, a: Time, b: Time| {
                        let (top, h) = row_span(t);
                        Rect::from_min_max(Pos2::new(x_of(a), top), Pos2::new(x_of(b), top + h))
                    };
                    let (v1_top, v1_h) = row_span(tracks::Track::V1);
                    let (a1_top, a1_h) = row_span(tracks::Track::A1);
                    // V1's own row or A1's: not the sub-layers open between them.
                    let storyline = |pos: &Pos2| ((pos.y >= v1_top && pos.y <= v1_top + v1_h) || (pos.y >= a1_top && pos.y <= a1_top + a1_h)) && over_rows(pos);

                    // Ruler: labelled ticks about 90 px apart, with 4 small ticks between.
                    let p_rows = p;
                    let p = &full;
                    let ruler = Rect::from_min_size(Pos2::new(o.x, band_top), Vec2::new(size.x, RULER));
                    p.rect_filled(ruler, 0.0, BG1);
                    p.line_segment([ruler.left_bottom(), ruler.right_bottom()], Stroke::new(1.0_f32, LINE));
                    let step = [0.1, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0, 600.0, 1800.0, 3600.0]
                        .into_iter()
                        .find(|s| s * pps >= 90.0)
                        .unwrap_or_else(|| (90.0 / pps.max(1e-4)).ceil());
                    let tick_width = step * pps / 5.0;
                    let first = ((view.left() - o.x - 72.0) / tick_width).floor() as usize;
                    let last = ((view.right().min(resp.rect.max.x) - o.x) / tick_width).ceil() as usize;
                    for n in first..last {
                        let x = o.x + n as f32 * tick_width;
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
                    }

                    let p = p_rows;
                    let click = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged());
                    // Clicks on the pinned bands never reach clips scrolled under them.
                    let row_click = click.filter(over_rows);
                    let shift = ui.input(|i| i.modifiers.shift);
                    let alt = ui.input(|i| i.modifiers.alt);
                    let sel = self.selection();

                    // Edge-drag trimming on storyline clips, connected clips, and titles.
                    let edge_px = 8.0f32;
                    let spans_now = self.project.timeline.spans();
                    let title_row = Rect::from_min_size(Pos2::new(o.x, band_top + RULER + SECT), Vec2::new(size.x, TITLES));
                    let title_edge_hit = |pos: Pos2, this: &App| -> Option<(retrocut_core::titles::TitleId, edit_tools::TrimKind)> {
                        if !title_row.contains(pos) {
                            return None;
                        }
                        let tl = &this.project.timeline;
                        let (rows, placed) = this.title_lane_layout();
                        let lane_h = (title_row.height() / rows.max(1) as f32).max(16.0);
                        let mut fallback = None;
                        for (t, lane) in tl.titles.iter().rev().filter_map(|t| {
                            let lane = placed.iter().find(|(id, _)| *id == t.id)?.1;
                            Some((t, lane))
                        }) {
                            let Some(start) = tl.title_start(t) else { continue };
                            let top = title_row.top() + lane as f32 * lane_h;
                            if pos.y < top || pos.y > top + lane_h {
                                continue;
                            }
                            let lx = x_of(start);
                            let rx = x_of(start + t.duration);
                            let te = edge_px.min(((rx - lx).abs() * 0.28).max(3.0));
                            if pos.x >= lx && pos.x <= rx {
                                if pos.x - lx <= te && pos.x - lx <= rx - pos.x {
                                    return Some((t.id, edit_tools::TrimKind::TitleStart));
                                }
                                if rx - pos.x <= te {
                                    return Some((t.id, edit_tools::TrimKind::TitleEnd));
                                }
                            } else if fallback.is_none() {
                                if (pos.x - lx).abs() <= te {
                                    fallback = Some((t.id, edit_tools::TrimKind::TitleStart));
                                } else if (pos.x - rx).abs() <= te {
                                    fallback = Some((t.id, edit_tools::TrimKind::TitleEnd));
                                }
                            }
                        }
                        fallback
                    };
                    // The cut between two clips that Trim would move (Roll): marked while the
                    // pointer is near it and for as long as it is being dragged.
                    let mut roll_x: Option<f32> = None;
                    if let Some(d) = self.trim_drag.as_ref().filter(|d| d.kind == edit_tools::TrimKind::Roll) {
                        roll_x = spans_now.iter().find(|s| s.id == d.clip_id).map(|s| x_of(s.end));
                    }
                    if let Some(hover) = ui.ctx().pointer_hover_pos() {
                        if title_row.contains(hover) {
                            if self.tracks.drag.is_none() && self.trim_drag.is_none() && self.tracks.title_drag.is_none() && title_edge_hit(hover, self).is_some() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            }
                        } else if over_rows(&hover) {
                            if storyline(&hover) {
                                for s in &spans_now {
                                    let lx = x_of(s.start);
                                    let rx = x_of(s.end);
                                    if (hover.x - lx).abs() <= edge_px && s.index > 0 && !ui.input(|i| i.modifiers.shift) && matches!(self.tool, edit_tools::EditTool::Trim | edit_tools::EditTool::Select) {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
                                        roll_x.get_or_insert(lx);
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
                                    let (top, h) = row_span(tracks::Track::from_lane(lane));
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
                    }
                    // The red playhead can be grabbed and dragged: anywhere on the ruler
                    // near it, or within a few pixels of its line down through the rows.
                    {
                        let ph_x = x_of(self.playhead);
                        if let Some(hover) = ui.ctx().pointer_hover_pos() {
                            let in_band = hover.y < rows_top;
                            if (hover.x - ph_x).abs() <= if in_band { 8.0 } else { 3.0 } && resp.rect.contains(hover) && self.tracks.drag.is_none() && self.trim_drag.is_none() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            }
                        }
                        if resp.drag_started() {
                            let origin = ui.input(|i| i.pointer.press_origin());
                            self.tracks.playhead_drag = origin.is_some_and(|q| {
                                let in_band = q.y < rows_top;
                                (q.x - ph_x).abs() <= if in_band { 8.0 } else { 3.0 }
                                    && resp.rect.contains(q)
                                    && title_edge_hit(q, self).is_none()
                            });
                        }
                        if self.tracks.playhead_drag {
                            if resp.dragged() {
                                if let Some(q) = resp.interact_pointer_pos() {
                                    let mut secs = ((q.x - o.x) / pps).clamp(0.0, total.max(0.0)) as f64;
                                    if snapping {
                                        let points = tracks::snap_points(&self.project.timeline, None, None);
                                        if let Some(at) = tracks::snap(secs, &points, pps, tracks::SNAP_PX) {
                                            guide = Some(at);
                                            secs = at;
                                        }
                                    }
                                    self.seek(Time::from_secs(secs));
                                }
                            } else {
                                self.tracks.playhead_drag = false;
                            }
                        }
                    }
                    // A transition's edges can be dragged to change its length.
                    {
                        let on_edge = |pos: Pos2, this: &App| -> Option<(retrocut_core::TransitionId, f32)> {
                            this.project.timeline.transition_windows().into_iter().find_map(|w| {
                                let (top, h) = layout.span(tracks::Track::from_lane(w.lane), rows_top)?;
                                if pos.y < top || pos.y > top + h {
                                    return None;
                                }
                                let (l, r) = (x_of(w.start), x_of(w.end));
                                let near = if w.to_clip_id.is_some() {
                                    (pos.x - l).abs() <= 5.0 || (pos.x - r).abs() <= 5.0
                                } else if w.edge == retrocut_core::TransitionEdge::Start {
                                    (pos.x - r).abs() <= 5.0
                                } else {
                                    (pos.x - l).abs() <= 5.0
                                };
                                (near && r - l > 12.0).then(|| (w.id, x_of(w.cut)))
                            })
                        };
                        if let Some(hover) = ui.ctx().pointer_hover_pos().filter(over_rows) {
                            if on_edge(hover, self).is_some() && self.tracks.drag.is_none() && self.trim_drag.is_none() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            }
                        }
                        if resp.drag_started() && !self.tracks.playhead_drag {
                            if let Some((id, cut_x)) = ui.input(|i| i.pointer.press_origin()).and_then(|q| on_edge(q, self)) {
                                self.t.resize = Some((id, cut_x, self.project.timeline.clone()));
                                self.t.selected = Some(id);
                            }
                        }
                        if self.t.resize.is_some() {
                            if resp.dragged() {
                                if let (Some((id, cut_x, _)), Some(q)) = (self.t.resize.as_ref().map(|r| (r.0, r.1, ())), resp.interact_pointer_pos()) {
                                    let is_open_edge = self
                                        .project
                                        .timeline
                                        .transition_windows()
                                        .into_iter()
                                        .find(|w| w.id == id)
                                        .is_some_and(|w| w.to_clip_id.is_none());
                                    let mult = if is_open_edge { 1.0 } else { 2.0 };
                                    let secs = (mult * (q.x - cut_x).abs() / pps).clamp(0.1, 4.0) as f64;
                                    if let Some(x) = self.project.timeline.transitions.iter_mut().find(|x| x.id == id) {
                                        x.duration = Time::from_secs(secs);
                                        self.rev += 1;
                                    }
                                    self.status = format!("Transition length {secs:.2} s");
                                }
                            } else if let Some((_, _, before)) = self.t.resize.take() {
                                if self.project.timeline != before {
                                    self.history.record_named(before, "Changed a transition's length");
                                    self.dirty = true;
                                    self.rev += 1;
                                }
                            }
                        }
                    }
                    if resp.drag_started() && !self.tracks.playhead_drag && self.t.resize.is_none() && self.tool != edit_tools::EditTool::BoxSelect {
                        // Which edge was grabbed is decided where the button went down, not
                        // where the pointer is a few pixels into the drag: dragging inward
                        // to shorten a clip would otherwise miss its edge.
                        if let Some(pos) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
                            if title_row.contains(pos) {
                                if let Some((tid, kind)) = title_edge_hit(pos, self) {
                                    if self.title_locked(tid) {
                                        self.status = "That title layer is locked. Unlock it on its header to change it.".into();
                                    } else {
                                        self.trim_drag = Some(edit_tools::TrimDrag {
                                            kind,
                                            clip_id: tid,
                                            start_x: pos.x,
                                            media_duration: Time::ZERO,
                                            snapshot: self.project.timeline.clone(),
                                        });
                                        self.ti.selected = Some(tid);
                                        self.selected = None;
                                    }
                                }
                            } else if over_rows(&pos) {
                                if storyline(&pos) {
                                    // A cut between two clips only moves both (Roll) when both
                                    // are selected, or with the Trim tool; otherwise dragging an
                                    // edge changes just the clip grabbed, so a clip that isn't
                                    // selected is never changed by surprise.
                                    let picked = self.selection();
                                    let roll_with = |a: ClipId, b: ClipId| self.tool == edit_tools::EditTool::Trim || (picked.contains(&a) && picked.contains(&b));
                                    for s in &spans_now {
                                        let lx = x_of(s.start);
                                        let rx = x_of(s.end);
                                        // Prefer the clip whose interior the cursor is on when two clips meet at a cut.
                                        let near_left = (pos.x - lx).abs() <= edge_px && (s.index == 0 || pos.x >= lx);
                                        let near_right = (pos.x - rx).abs() <= edge_px && (s.index + 1 == spans_now.len() || pos.x < rx);
                                        // Like Resolve and Final Cut: the cut between two clips MOVES (one
                                        // clip shorter, the other longer, nothing pushed). Hold Shift to ripple
                                        // just the clip you grabbed. The outer ends of the first and last
                                        // clip always ripple.
                                        let kind = if near_left {
                                            let before = s.index.checked_sub(1).map(|i| self.project.timeline.clips[i].id);
                                            if let Some(before) = before.filter(|b| !shift && roll_with(*b, s.id)) {
                                                Some((edit_tools::TrimKind::Roll, before))
                                            } else {
                                                Some((edit_tools::TrimKind::RippleStart, s.id))
                                            }
                                        } else if near_right {
                                            let after = self.project.timeline.clips.get(s.index + 1).map(|c| c.id);
                                            if after.is_some_and(|a| !shift && roll_with(s.id, a)) {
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
                                            if self.clip_locked(clip_id) {
                                                self.status = "That clip's track is locked. Unlock it on its header to change it.".into();
                                                break;
                                            }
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
                                        let (top, h) = row_span(tracks::Track::from_lane(lane));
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
                                                if self.clip_locked(c.id) {
                                                    self.status = "That clip's track is locked. Unlock it on its header to change it.".into();
                                                    break;
                                                }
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
                    }
                    if resp.dragged() {
                        if let (Some(drag), Some(pos)) = (&self.trim_drag, resp.interact_pointer_pos()) {
                            let mut dt = Time::from_secs(((pos.x - drag.start_x) / pps) as f64);
                            // Line the dragged edge up with a nearby point. Points are
                            // taken from the timeline as it was before the drag, which
                            // is what every frame of the trim is worked out from.
                            if let Some(edge) = trim_edge(&drag.snapshot, drag.kind, drag.clip_id).filter(|_| snapping) {
                                let mut points = tracks::snap_points(&drag.snapshot, Some(self.playhead), Some(drag.clip_id));
                                // Caption edges follow the clip as it is now; the ones at
                                // its moving edge would hold the edge where it is.
                                let live = trim_edge(&self.project.timeline, drag.kind, drag.clip_id);
                                points.extend(
                                    self.caption_lines()
                                        .iter()
                                        .flat_map(|l| [l.start.secs(), l.end.secs()])
                                        .filter(|p| live.is_none_or(|e| (p - e.secs()).abs() > 0.02)),
                                );
                                // On the storyline the next clip starts where this edge
                                // was; snapping to that would only make the edge sticky.
                                if !matches!(
                                    drag.kind,
                                    edit_tools::TrimKind::ConnStart
                                        | edit_tools::TrimKind::ConnEnd
                                        | edit_tools::TrimKind::TitleStart
                                        | edit_tools::TrimKind::TitleEnd
                                ) {
                                    points.retain(|p| (p - edge.secs()).abs() > 1e-6);
                                }
                                if let Some(at) = tracks::snap(edge.secs() + dt.secs(), &points, pps, tracks::SNAP_PX) {
                                    dt = Time::from_secs(at - edge.secs());
                                    guide = Some(at);
                                }
                            }
                            let apply = |dt: Time| -> (Timeline, Result<(), retrocut_core::EditError>) {
                                let mut next = drag.snapshot.clone();
                                let res = match drag.kind {
                                    edit_tools::TrimKind::RippleStart => next.trim_start(drag.clip_id, dt),
                                    edit_tools::TrimKind::RippleEnd => next.trim_end(drag.clip_id, dt),
                                    edit_tools::TrimKind::Roll => next.roll_edit(drag.clip_id, dt),
                                    edit_tools::TrimKind::Slip => next.slip_clip(drag.clip_id, dt),
                                    edit_tools::TrimKind::Slide => next.slide_clip(drag.clip_id, dt),
                                    edit_tools::TrimKind::ConnStart => next.trim_connected_start_ext(drag.clip_id, dt, drag.media_duration),
                                    edit_tools::TrimKind::ConnEnd => next.trim_connected_end(drag.clip_id, dt, drag.media_duration),
                                    edit_tools::TrimKind::TitleStart => next.trim_title_start(drag.clip_id, dt),
                                    edit_tools::TrimKind::TitleEnd => next.trim_title_end(drag.clip_id, dt),
                                };
                                (next, res)
                            };
                            let (mut next, mut res) = apply(dt);
                            let mut limit_hit = false;
                            self.tracks.trim_limit = false;
                            if res.is_err() && dt != Time::ZERO {
                                // Past the end of the footage (or a clip would vanish): go as far as it
                                // can instead of not moving at all.
                                let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
                                for _ in 0..14 {
                                    let mid = (lo + hi) * 0.5;
                                    if apply(Time::from_secs(dt.secs() * mid)).1.is_ok() {
                                        lo = mid;
                                    } else {
                                        hi = mid;
                                    }
                                }
                                dt = Time::from_secs(dt.secs() * lo);
                                (next, res) = apply(dt);
                                limit_hit = true;
                                self.tracks.trim_limit = true;
                            }
                            if res.is_ok() {
                                self.project.timeline = next;
                                self.rev += 1;
                                self.status = if limit_hit {
                                    if matches!(drag.kind, edit_tools::TrimKind::TitleStart | edit_tools::TrimKind::TitleEnd) {
                                        format!("{} {:+.2}s: reached timeline start or minimum title length", drag.kind.label(), dt.secs())
                                    } else {
                                        format!("{} {:+.2}s: can't go further, a clip's footage ends here", drag.kind.label(), dt.secs())
                                    }
                                } else {
                                    format!("{} {:+.2}s", drag.kind.label(), dt.secs())
                                };
                            }
                        }
                    }
                    if resp.drag_stopped() {
                        self.tracks.trim_limit = false;
                        if let Some(drag) = self.trim_drag.take() {
                            if self.project.timeline != drag.snapshot {
                                self.history.record_named(drag.snapshot, drag.kind.label());
                                self.dirty = true;
                                self.rev += 1;
                            }
                        }
                    }
                    let sect_row = Rect::from_min_size(Pos2::new(o.x, band_top + RULER), Vec2::new(size.x, SECT));
                    let lanes_rect = Rect::from_min_max(Pos2::new(o.x, rows_view.top()), resp.rect.max);
                    for (lane, clips) in avatar_lanes.iter().enumerate() {
                        let top = title_row.left_bottom() + Vec2::new(0.0, lane as f32 * AVATAR);
                        let avatar_row = Rect::from_min_size(top, Vec2::new(size.x, AVATAR));
                        self.avatar_row(ui, &full, avatar_row, pps, lane, clips);
                    }
                    // Where things are, for the windowless tests that replay drags.
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("timeline-spots"), tracks::Spots { origin_x: o.x, pps, rows_top, layout, title_row, rows_view }));
                    let section_hit = self.paint_sections(&full, sect_row, lanes_rect, x_of, click.filter(|_| resp.clicked() || resp.double_clicked()));
                    let mut hit: Option<ClipId> = None;
                    let draw = |lane: Rect, name: &str, fill: Color32, selected: bool| {
                        // A fixed half-pixel off each side leaves the same gap between clips at any
                        // zoom, and swallows clips narrower than a pixel when zoomed far out. Take off
                        // less from narrow clips, and never draw one thinner than 2 px.
                        let side = (lane.width() * 0.2).min(0.5);
                        let mut r = lane.shrink2(Vec2::new(side, 2.0));
                        if r.width() < 2.0 {
                            r = Rect::from_min_size(Pos2::new(lane.center().x - 1.0, r.top()), Vec2::new(2.0, r.height()));
                        }
                        p.rect_filled(r, 3.0, fill);
                        // Darker title band along the top of the clip.
                        let band = Rect::from_min_size(r.min, Vec2::new(r.width(), r.height().min(15.0)));
                        p.rect_filled(band, 3.0, Color32::from_black_alpha(70));
                        let edge = if selected { Stroke::new(2.0_f32, accent()) } else { Stroke::new(1.0_f32, Color32::from_black_alpha(190)) };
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
                            (Some(l), true) => Some(format!("{l} · ducks")),
                            (None, true) => Some("ducks".into()),
                            (l, false) => l,
                        };
                        if let Some(l) = label.filter(|_| r.width() > 50.0) {
                            p.with_clip_rect(r).text(r.right_top() + Vec2::new(-6.0, 1.5), Align2::RIGHT_TOP, l, FontId::proportional(10.0), Color32::WHITE);
                        }
                    };
                    // Keyframes as small diamonds along the bottom of the clip.
                    let keys = |r: Rect, m: &retrocut_core::Motion, fx: &[retrocut_core::Effect]| {
                        if r.width() < 4.0 {
                            return;
                        }
                        for at in m.keys.iter().map(|k| k.at).chain(fx.iter().flat_map(|e| e.keys.iter().map(|k| k.at))) {
                            let x = r.left() + at.secs() as f32 * pps;
                            if x >= r.left() - 1.0 && x <= r.right() + 1.0 {
                                let cx = if r.width() >= 8.0 {
                                    x.clamp(r.left() + 4.0, r.right() - 4.0)
                                } else {
                                    r.center().x
                                };
                                let c = Pos2::new(cx, r.bottom() - 7.0);
                                let d = 4.0;
                                p.add(egui::Shape::convex_polygon(vec![c + Vec2::new(0.0, -d), c + Vec2::new(d, 0.0), c + Vec2::new(0.0, d), c + Vec2::new(-d, 0.0)], Color32::WHITE, Stroke::new(1.0_f32, Color32::BLACK)));
                            }
                        }
                    };
                    // A small colour dot on clips that have a look.
                    let graded = |r: Rect| {
                        if r.width() > 24.0 {
                            let c = Pos2::new(r.right() - 9.0, r.top() + 9.0);
                            p.circle(c, 4.0, accent(), Stroke::new(1.0_f32, Color32::from_black_alpha(200)));
                        }
                    };
                    // A small "fx" tag on clips with effects (dim when all are off).
                    let fx_badge = |r: Rect, on: bool| {
                        if r.width() > 48.0 {
                            let tag = Rect::from_min_size(Pos2::new(r.right() - 36.0, r.top() + 3.0), Vec2::new(18.0, 12.0));
                            p.rect_filled(tag, 3.0, Color32::from_black_alpha(170));
                            p.text(tag.center(), Align2::CENTER_CENTER, "fx", FontId::proportional(9.5), if on { Color32::WHITE } else { Color32::from_gray(130) });
                        }
                    };
                    // Visual overlay for freeze-frame hold areas: icy frost tint,
                    // diagonal hatch pattern, cyan border, and a "❄ FREEZE · X.Xs" pill.
                    let paint_freeze_area = |r: Rect, dur_secs: f64, selected: bool| {
                        let inner = r.shrink2(Vec2::new(0.5, 2.0));
                        let body = clip_body(r);
                        if body.width() > 2.0 && body.height() > 2.0 {
                            let vis_body = body.intersect(view);
                            if vis_body.width() > 0.0 {
                                let hp = p.with_clip_rect(vis_body);
                                hp.rect_filled(vis_body, 2.0, Color32::from_rgba_unmultiplied(56, 189, 248, 44));
                                let step = 12.0_f32;
                                let h = body.height();
                                let mut x = ((vis_body.left() - h - body.left()) / step).floor() * step + body.left();
                                let end_x = vis_body.right();
                                while x < end_x {
                                    hp.line_segment(
                                        [Pos2::new(x, body.bottom()), Pos2::new(x + h, body.top())],
                                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(125, 211, 252, 70)),
                                    );
                                    x += step;
                                }
                            }
                        }
                        if !selected {
                            p.rect_stroke(inner, 3.0, Stroke::new(1.5_f32, Color32::from_rgb(56, 189, 248)), StrokeKind::Inside);
                        }
                        if inner.width() >= 24.0 && body.height() >= 14.0 {
                            let (badge_w, label): (f32, String) = if inner.width() >= 104.0 {
                                (90.0_f32, format!("❄ FREEZE · {dur_secs:.1}s"))
                            } else if inner.width() >= 66.0 {
                                (58.0_f32, "❄ FREEZE".to_string())
                            } else {
                                (18.0_f32, "❄".to_string())
                            };
                            let pill = Rect::from_center_size(
                                Pos2::new(inner.center().x, body.center().y.max(inner.top() + 18.0)),
                                Vec2::new(badge_w.min(inner.width() - 6.0), 14.0),
                            );
                            p.rect_filled(pill, 4.0, Color32::from_rgba_unmultiplied(12, 38, 62, 228));
                            p.rect_stroke(pill, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)), StrokeKind::Inside);
                            p.with_clip_rect(pill).text(
                                pill.center(),
                                Align2::CENTER_CENTER,
                                label,
                                FontId::proportional(9.5),
                                Color32::from_rgb(186, 230, 253),
                            );
                        }
                    };
                    // What is under the pointer, for right-click menus and
                    // dragging connected clips between rows.
                    let mut story_rects: Vec<(ClipId, Rect)> = Vec::new();
                    let mut a1_detach_rects: Vec<(ClipId, Rect, Time, Time)> = Vec::new();
                    let mut conn_rects: Vec<(ClipId, Rect, i32, bool)> = Vec::new();
                    // Storyline: picture on V1, its sound on A1, always edge to edge.
                    let story_locked = self.track_locked(tracks::Track::V1) || self.track_locked(tracks::Track::A1);
                    let story_has_audio = self.project.timeline.clips.iter().any(|c| self.project.media(c.media).is_some_and(|m| m.has_audio));
                    for s in self.project.timeline.spans() {
                        let c = &self.project.timeline.clips[s.index];
                        let (video, audio, still, secs) = match self.project.media(c.media) {
                            Some(m) => (m.has_video, m.has_audio, m.still, m.duration.secs()),
                            None => (true, false, false, 0.0),
                        };
                        let on = sel.contains(&c.id);
                        let layer = self.project.media(c.media).is_some_and(|m| retrocut_core::effects::is_layer(&m.path));
                        let is_gap = c.name == "Gap";
                        let is_freeze = c.name.starts_with('❄') || c.name.contains("(Freeze)");
                        let picture_fill = if is_gap {
                            Color32::from_rgb(44, 44, 52)
                        } else if is_freeze {
                            Color32::from_rgb(28, 92, 138)
                        } else if layer {
                            fx_ui::FX_LAYER
                        } else if still {
                            CLIP_STILL
                        } else {
                            CLIP_VIDEO
                        };
                        let v1_open = self.project.tracks.get("V1").is_some_and(|s| s.open);
                        let integrated = self.tracks.integrated_audio && video && audio && !c.audio_detached;
                        let inline_audio = integrated && !v1_open;
                        for (track, show, fill) in [
                            (tracks::Track::V1, video, picture_fill),
                            (tracks::Track::A1, (audio && !c.audio_detached && !integrated) || (is_gap && story_has_audio), if is_gap { Color32::from_rgb(38, 46, 46) } else { CLIP_AUDIO }),
                        ] {
                            if show {
                                let picture = track == tracks::Track::V1;
                                let fill = self.track_fill(track, fill);
                                let rect = lane_rect(track, s.start, s.end);
                                story_rects.push((c.id, rect));
                                if !picture && video && !is_gap {
                                    a1_detach_rects.push((c.id, rect, s.start, c.duration));
                                }
                                let shown = if is_gap { c.name.clone() } else { tracks::clip_label(&c.name, video.then_some(c.source_in)) };
                                let clip_label = if is_gap && !picture { "Gap (silence)" } else { shown.as_str() };
                                draw(rect, clip_label, fill, on);
                                if picture && !c.grade.is_neutral() {
                                    graded(rect);
                                }
                                if picture && !c.effects.is_empty() {
                                    fx_badge(rect, c.effects.iter().any(|e| e.on));
                                }
                                if picture {
                                    keys(rect, &c.motion, &c.effects);
                                }
                                if !picture && !c.sound.is_neutral() {
                                    sound_marks(rect, &c.sound);
                                }
                                let body = clip_body(rect);
                                if picture {
                                    let (video_body, wave_strip) = if inline_audio {
                                        let sub_h = (body.height() * 0.30).clamp(8.0, 22.0);
                                        let vb = Rect::from_min_max(body.min, Pos2::new(body.max.x, (body.max.y - sub_h).max(body.min.y)));
                                        let ws = Rect::from_min_max(Pos2::new(body.min.x, body.max.y - sub_h), body.max);
                                        (vb, Some(ws))
                                    } else {
                                        (body, None)
                                    };
                                    if let Some(strip) = self.strips.get(&c.media) {
                                        paint_filmstrip(&p, video_body, view, strip, c.source_in.secs(), secs, pps);
                                    }
                                    if let Some(ws) = wave_strip {
                                        let sub_fill = CLIP_AUDIO.linear_multiply(if c.sound.mute { 0.35 } else { 0.85 });
                                        p.rect_filled(ws, 0.0, sub_fill);
                                        p.line_segment([ws.left_top(), ws.right_top()], Stroke::new(1.0_f32, Color32::from_rgb(20, 74, 52)));
                                        if !c.sound.mute {
                                            if let Some(peaks) = self.waves.get(&c.media) {
                                                paint_wave(&p, ws, view, peaks, c.source_in.secs(), pps, WAVE);
                                            }
                                        }
                                        if !c.sound.is_neutral() {
                                            sound_marks(ws, &c.sound);
                                        }
                                        a1_detach_rects.push((c.id, ws, s.start, c.duration));
                                    }
                                    if is_freeze {
                                        paint_freeze_area(rect, c.duration.secs(), on);
                                    }
                                } else if let Some(peaks) = self.waves.get(&c.media) {
                                    paint_wave(&p, body, view, peaks, c.source_in.secs(), pps, WAVE);
                                }
                                if story_locked {
                                    sublayers::paint_locked(&p, rect.shrink2(Vec2::new(0.5, 2.0)));
                                }
                                if row_click.is_some_and(|pos| rect.contains(pos)) {
                                    hit = Some(c.id);
                                }
                            }
                        }
                    }
                    // Collapsed Compound Clips (Alt+G): drawn as one unified container over their span on V1.
                    for (g, gspan) in self.project.timeline.groups_in_order() {
                        if g.compound {
                            let crect = lane_rect(tracks::Track::V1, gspan.start, gspan.end).shrink2(Vec2::new(0.5, 2.0));
                            let col = sections::colour(g.colour);
                            p.rect_filled(crect, 4.0, Color32::from_rgb(34, 38, 48));
                            let header = Rect::from_min_max(crect.min, Pos2::new(crect.right(), (crect.top() + 18.0).min(crect.bottom())));
                            p.rect_filled(header, 4.0, col.linear_multiply(0.85));
                            p.rect_stroke(crect, 4.0, Stroke::new(1.5_f32, col), StrokeKind::Inside);
                            let label = format!("▣ {}  ({} clips · {})", g.name, g.clips.len(), (gspan.end - gspan.start).timecode());
                            p.with_clip_rect(crect.shrink2(Vec2::new(6.0, 2.0))).text(
                                crect.left_top() + Vec2::new(8.0, 3.0),
                                Align2::LEFT_TOP,
                                label,
                                FontId::proportional(11.0),
                                Color32::WHITE,
                            );
                        }
                    }
                    // Connected clips, each on its own lane's row, with a short
                    // stem showing where they are attached.
                    for c in &self.project.timeline.connected {
                        let Some(start) = self.project.timeline.connected_start(c) else { continue };
                        let m = self.project.media(c.media);
                        let video = m.is_some_and(|m| m.has_video) && retrocut_core::timeline::lane_is_picture(c.lane);
                        let lane = tracks::shown_lane(c.lane, video);
                        let above = retrocut_core::timeline::is_picture_lane(lane);
                        let is_freeze = above && (c.name.starts_with('❄') || c.name.contains("(Freeze)"));
                        let fill = match m {
                            _ if !above => CLIP_AUDIO,
                            _ if is_freeze => Color32::from_rgb(28, 92, 138),
                            Some(m) if retrocut_core::effects::is_layer(&m.path) => fx_ui::FX_LAYER,
                            Some(m) if m.still => CLIP_STILL,
                            _ => CLIP_VIDEO,
                        };
                        let rect = lane_rect(tracks::Track::from_lane(lane), start, start + c.duration);
                        conn_rects.push((c.id, rect, lane, video));
                        // A linked clip lights up with its picture.
                        let on = sel.contains(&c.id) || (c.linked && sel.contains(&c.anchor));
                        let track = tracks::Track::from_lane(lane);
                        // A hidden track's clips are drawn faded: they are left out of the picture.
                        let fill = self.track_fill(track, fill).linear_multiply(if self.track_hidden(track) { 0.35 } else { 0.85 });
                        let moving = self.project.media(c.media).is_some_and(|m| m.has_video && !m.still && !retrocut_media::background::is_generated(&m.path));
                        draw(rect, &tracks::clip_label(&c.name, (video && moving).then_some(c.source_in)), fill, on);
                        if self.track_locked(track) {
                            sublayers::paint_locked(&p, rect.shrink2(Vec2::new(0.5, 2.0)));
                        }
                        if above && !c.grade.is_neutral() {
                            graded(rect);
                        }
                        if above && !c.effects.is_empty() {
                            fx_badge(rect, c.effects.iter().any(|e| e.on));
                        }
                        if above {
                            keys(rect, &c.motion, &c.effects);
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
                            let has_audio = m.is_some_and(|m| m.has_audio);
                            let track_open = self.project.tracks.get(&track.short_name()).is_some_and(|s| s.open);
                            let integrated_conn = self.tracks.integrated_audio && has_audio && !track_open;
                            let (video_body, wave_strip) = if integrated_conn {
                                let sub_h = (body.height() * 0.30).clamp(8.0, 22.0);
                                let vb = Rect::from_min_max(body.min, Pos2::new(body.max.x, (body.max.y - sub_h).max(body.min.y)));
                                let ws = Rect::from_min_max(Pos2::new(body.min.x, body.max.y - sub_h), body.max);
                                (vb, Some(ws))
                            } else {
                                (body, None)
                            };
                            if let Some(strip) = self.strips.get(&c.media) {
                                let secs = m.map_or(0.0, |m| m.duration.secs());
                                paint_filmstrip(&p, video_body, view, strip, c.source_in.secs(), secs, pps);
                            }
                            if let Some(ws) = wave_strip {
                                let sub_fill = CLIP_AUDIO.linear_multiply(if c.sound.mute { 0.35 } else { 0.85 });
                                p.rect_filled(ws, 0.0, sub_fill);
                                p.line_segment([ws.left_top(), ws.right_top()], Stroke::new(1.0_f32, Color32::from_rgb(20, 74, 52)));
                                if !c.sound.mute {
                                    if let Some(peaks) = self.waves.get(&c.media) {
                                        paint_wave(&p, ws, view, peaks, c.source_in.secs(), pps, WAVE);
                                    }
                                }
                                if !c.sound.is_neutral() {
                                    sound_marks(ws, &c.sound);
                                }
                            }
                            if is_freeze {
                                paint_freeze_area(rect, c.duration.secs(), on);
                            }
                        } else if let Some(peaks) = self.waves.get(&c.media) {
                            paint_wave(&p, body, view, peaks, c.source_in.secs(), pps, WAVE);
                        }
                        let x = rect.left() + 3.0;
                        let v1_rect = lane_rect(tracks::Track::V1, start, start + c.duration);
                        let line = if lane > 0 {
                            [Pos2::new(x, rect.bottom() - 2.0), Pos2::new(x, v1_rect.top() + 2.0)]
                        } else {
                            [Pos2::new(x, v1_rect.bottom() - 2.0), Pos2::new(x, rect.top() + 2.0)]
                        };
                        let col = if c.linked { Color32::from_gray(210) } else { Color32::from_gray(115) };
                        p.line_segment(line, Stroke::new(2.0_f32, col));
                        if row_click.is_some_and(|pos| rect.contains(pos)) {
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
                        let on = sel.contains(&c.id);
                        // Coloured like the picture track it belongs to, or else its own row.
                        let picture_track = tracks::Track::Connected(tracks::shown_lane(c.lane, true));
                        let row_track = tracks::Track::Connected(row);
                        let own = if self.project.tracks.get(&picture_track.short_name()).is_some_and(|s| s.colour.is_some()) { picture_track } else { row_track };
                        draw(rect, &tracks::clip_label(&c.name, None), self.track_fill(own, CLIP_AUDIO).linear_multiply(0.85), on);
                        if self.track_locked(picture_track) {
                            sublayers::paint_locked(&p, rect.shrink2(Vec2::new(0.5, 2.0)));
                        }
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
                        if row_click.is_some_and(|pos| rect.contains(pos)) {
                            hit = Some(c.id);
                        }
                    }

                    // Transitions sit over their cuts, on top of the clips.
                    // A right-click finds them too, for the menu.
                    let right = resp.interact_pointer_pos().filter(|_| resp.secondary_clicked());
                    let a1_span = row_span(tracks::Track::A1);
                    let transition_hit = self.paint_transitions(
                        &p,
                        |lane| layout.span(tracks::Track::from_lane(lane), rows_top),
                        a1_span,
                        x_of,
                        row_click.filter(|_| resp.clicked()).or(right.filter(over_rows)),
                    );
                    // Red marker where a trim can't go any further (the footage ends there).
                    if let (Some(d), true) = (self.trim_drag.as_ref(), self.tracks.trim_limit) {
                        use edit_tools::TrimKind as K;
                        let tl = &self.project.timeline;
                        let x = match d.kind {
                            K::Roll | K::RippleEnd => spans_now.iter().find(|s| s.id == d.clip_id).map(|s| x_of(s.end)),
                            K::RippleStart => spans_now.iter().find(|s| s.id == d.clip_id).map(|s| x_of(s.start)),
                            K::ConnStart | K::ConnEnd => tl.connected.iter().find(|c| c.id == d.clip_id).and_then(|c| {
                                let s = tl.connected_start(c)?;
                                Some(x_of(if d.kind == K::ConnStart { s } else { s + c.duration }))
                            }),
                            _ => None,
                        };
                        if let Some(x) = x {
                            let red = Color32::from_rgb(235, 60, 60);
                            p.line_segment([Pos2::new(x, rows_top), Pos2::new(x, rows_top + layout.height())], Stroke::new(3.0_f32, red));
                            let pill = Rect::from_center_size(Pos2::new(x, v1_top - 8.0), Vec2::new(104.0, 14.0));
                            p.rect_filled(pill, 3.0, red);
                            p.text(pill.center(), Align2::CENTER_CENTER, "END OF FOOTAGE", FontId::proportional(9.0), Color32::WHITE);
                        }
                    }
                    if let Some(x) = roll_x {
                        // Gold brackets round the cut and a label, so it is clear which cut moves.
                        self.paint_cut_brackets(&p, x, v1_top, v1_top + v1_h);
                        let pill = Rect::from_center_size(Pos2::new(x, v1_top - 8.0), Vec2::new(64.0, 14.0));
                        p.rect_filled(pill, 3.0, Color32::from_rgb(255, 214, 48));
                        p.text(pill.center(), Align2::CENTER_CENTER, "◀ MOVE CUT ▶", FontId::proportional(9.0), Color32::BLACK);
                    }
                    let mut title_rects: Vec<(retrocut_core::titles::TitleId, Rect)> = Vec::new();
                    let title_hit = self.paint_title_row(&full, title_row, x_of, click.filter(|_| resp.clicked() || resp.double_clicked()), &mut title_rects);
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
                    // Where a clip `len` long put at `at` lands: lined up by its
                    // start or end with a nearby point in `points` while snapping.
                    let snap_place = |at: Time, len: Time, points: &[f64], guide: &mut Option<f64>| -> Time {
                        match tracks::snap_span(at.secs(), len.secs(), points, pps, tracks::SNAP_PX).filter(|_| snapping) {
                            Some((start, point)) => {
                                *guide = Some(point);
                                Time::from_secs(start)
                            }
                            None => at,
                        }
                    };
                    // Use the same snap targets as dragging, including audio clip edges.
                    // The blade pulls harder than other snapping: a cut needs to land exactly.
                    const BLADE_SNAP_PX: f32 = 16.0;
                    let blade = self.tool == edit_tools::EditTool::Blade;
                    let blade_points: Vec<f64> = if blade && snapping {
                        tracks::snap_points(&self.project.timeline, Some(self.playhead), None)
                    } else {
                        Vec::new()
                    };
                    if blade {
                        if let Some(pos) = ui.ctx().pointer_hover_pos().filter(over_rows) {
                            let s = ((pos.x - o.x) / pps).max(0.0) as f64;
                            let snapped = tracks::snap(s, &blade_points, pps, BLADE_SNAP_PX);
                            if let Some(at) = snapped {
                                guide = Some(at);
                            }
                            // The mouse becomes the blade: a cut line down the rows
                            // where the cut will land, and a razor riding on it.
                            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                            let x = snapped.map_or(pos.x, |at| o.x + at as f32 * pps);
                            let tip = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("blade-cursor")));
                            tip.line_segment([Pos2::new(x, rows_top), Pos2::new(x, rows_top + layout.height())], Stroke::new(1.5_f32, Color32::from_rgb(255, 70, 70)));
                            let blade_at = Pos2::new(x, pos.y);
                            let body = [
                                blade_at,
                                blade_at + Vec2::new(9.0, -13.0),
                                blade_at + Vec2::new(9.0, -30.0),
                                blade_at + Vec2::new(-1.0, -30.0),
                                blade_at + Vec2::new(-1.0, -4.0),
                            ];
                            tip.add(egui::Shape::convex_polygon(body.to_vec(), Color32::from_rgb(235, 235, 240), Stroke::new(1.0_f32, Color32::BLACK)));
                            tip.rect_filled(Rect::from_min_size(blade_at + Vec2::new(-1.0, -30.0), Vec2::new(10.0, 9.0)), 1.5, Color32::from_rgb(230, 0, 18));
                        }
                    }
                    if resp.dnd_hover_payload::<transitions_ui::Dragged>().is_some() {
                        if let Some(pos) = ui.ctx().pointer_hover_pos() {
                            let lane = layout
                                .row_at(pos.y - rows_top)
                                .and_then(|r| layout.track(r))
                                .filter(|_| over_rows(&pos))
                                .and_then(|t| match t {
                                    tracks::Track::V1 => Some(0),
                                    tracks::Track::Connected(l) if retrocut_core::timeline::lane_is_picture(l) => Some(l),
                                    _ => None,
                                });
                            if let Some((_, edge, target_lane, cut, two_clip)) = self.project.timeline.cut_or_edge_near(time_at(pos.x), lane) {
                                let (t_top, t_h) = row_span(tracks::Track::from_lane(target_lane));
                                self.paint_drop_target(&p, x_of(cut), rows_top, rows_top + layout.height());
                                self.paint_edge_brackets(&p, x_of(cut), t_top, t_top + t_h, (!two_clip).then_some(edge));
                            }
                        }
                    } else if resp.dnd_hover_payload::<captions_ui::StyleDrag>().is_some() {
                        // Outline the clip whose captions the style would go on.
                        if let Some(pos) = ui.ctx().pointer_hover_pos() {
                            let under = conn_rects.iter().rev().find(|r| r.1.contains(pos)).map(|r| r.1).or_else(|| story_rects.iter().find(|r| r.1.contains(pos)).map(|r| r.1));
                            if let Some(r) = under {
                                p.rect_stroke(r.expand(1.0), 3.0, Stroke::new(2.0_f32, accent()), StrokeKind::Outside);
                            }
                        }
                    } else if resp.dnd_hover_payload::<fx_ui::Dragged>().is_some() {
                        // Outline the clip the effect would go on.
                        if let Some((_, r)) = ui.ctx().pointer_hover_pos().and_then(|pos| self.effect_target(pos, &story_rects, &conn_rects)) {
                            p.rect_stroke(r.expand(1.0), 3.0, Stroke::new(2.0_f32, accent()), StrokeKind::Outside);
                        }
                    } else if let Some(payload) = resp.dnd_hover_payload::<tracks::MediaDrag>() {
                        if let (Some(pos), Some(m)) = (ui.ctx().pointer_hover_pos(), self.project.media(payload.0)) {
                            let track = layout.row_at(pos.y - rows_top).and_then(|r| layout.track(r)).filter(|_| over_rows(&pos));
                            let at = time_at(pos.x);
                            let drop = self.main_drop_at(at, m, pps);
                            let points = if snapping { tracks::snap_points(&self.project.timeline, Some(self.playhead), None) } else { Vec::new() };
                            let gap_hover = self.project.timeline.span_at(at).filter(|sp| self.project.timeline.clips[sp.index].name == "Gap" && m.has_video);
                            // The same decision the drop itself makes (see `tracks::media_drop`),
                            // so the outline always shows what letting go will do.
                            let dur = Self::placement_duration(m);
                            let action = tracks::media_drop(
                                track,
                                title_row.contains(pos),
                                gap_hover.is_some(),
                                drop,
                                tracks::Dropped { has_video: m.has_video, is_background: retrocut_media::background::parse(&m.path).is_some() },
                            );
                            // The outline of a clip about to sit on `row`. A row that
                            // does not exist yet is shown as a thin strip on the main track.
                            let ghost_on = |row: tracks::Track, start: Time, len: Time, fill: f32| -> Rect {
                                let (top, h) = layout.span(row, rows_top).unwrap_or_else(|| {
                                    let (top, h) = row_span(tracks::Track::V1);
                                    (top, h.min(12.0))
                                });
                                let ghost = Rect::from_min_max(Pos2::new(x_of(start), top), Pos2::new(x_of(start + len), top + h)).shrink2(Vec2::new(0.5, 2.0));
                                p.rect_filled(ghost, 3.0, accent().linear_multiply(fill));
                                p.rect_stroke(ghost, 3.0, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
                                ghost
                            };
                            match action {
                                tracks::MediaDrop::FillGap => {
                                    if let Some(sp) = gap_hover {
                                        let len = dur.min(sp.end - sp.start);
                                        let start = at.max(sp.start).min(sp.end - len);
                                        let ghost = ghost_on(tracks::Track::V1, start, len, 0.25);
                                        let pill = Rect::from_min_size(Pos2::new(ghost.left() + 3.0, ghost.top() + 1.0), Vec2::new(70.0, 15.0));
                                        p.rect_filled(pill, 3.0, accent());
                                        p.text(pill.center(), Align2::CENTER_CENTER, "FILL GAP", FontId::proportional(9.5), Color32::WHITE);
                                    }
                                }
                                tracks::MediaDrop::Background => {
                                    ghost_on(tracks::Track::from_lane(self.free_bg_lane(at, dur)), at, dur, 0.18);
                                }
                                tracks::MediaDrop::Cover(lane) => {
                                    ghost_on(tracks::Track::Connected(lane), at, dur, 0.18);
                                }
                                tracks::MediaDrop::Connect { lane, snap } => {
                                    let at = if snap { snap_place(at, dur, &points, &mut guide) } else { at };
                                    ghost_on(tracks::Track::from_lane(lane), at, dur, 0.18);
                                }
                                tracks::MediaDrop::Insert => {
                                    let (_, drop_x) = insert_spot(pos.x);
                                    let dx = drop_x.max(o.x + 3.0);
                                    let (top, h) = row_span(tracks::Track::V1);
                                    self.paint_drop_target(&p, dx, top, top + h);
                                    let pill = Rect::from_min_size(Pos2::new(dx + 4.0, top + 3.0), Vec2::new(56.0, 15.0));
                                    p.rect_filled(pill, 3.0, accent());
                                    p.text(pill.center(), Align2::CENTER_CENTER, "+ INSERT", FontId::proportional(9.5), Color32::WHITE);
                                }
                            }
                            // In words, by the pointer: what letting go will do.
                            let says = match action {
                                tracks::MediaDrop::FillGap => "Fills the gap; nothing else moves".to_string(),
                                tracks::MediaDrop::Background => format!("Goes on {}, under the main track", tracks::Track::from_lane(self.free_bg_lane(at, dur)).long_name()),
                                tracks::MediaDrop::Cover(lane) => format!("Stacks on {}, over the clip below; nothing is erased", tracks::Track::Connected(lane).long_name()),
                                tracks::MediaDrop::Connect { lane, .. } => format!("Goes on {}", tracks::Track::from_lane(lane).long_name()),
                                tracks::MediaDrop::Insert => "Inserts into the main track; later clips move right".to_string(),
                            };
                            drop_hint(&p, pos, &says);
                        }
                    }
                    // The open sub-layers: keyframes, effects and captions.
                    let sub = self.paint_sublayers(ui, &p, &resp, layout, &open, rows_top, o.x, pps, rows_view, snapping);
                    if sub.guide.is_some() {
                        guide = sub.guide;
                    }
                    // Dragging a connected clip moves it in time and/or between rows;
                    // dragging A1 down detaches its audio to A2+;
                    // dragging a storyline clip body reorders it along the storyline.
                    if resp.drag_started_by(egui::PointerButton::Primary) && self.trim_drag.is_none() && !self.tracks.playhead_drag && self.t.resize.is_none() && !alt && !sub.claimed && self.tool != edit_tools::EditTool::Range {
                        let press = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
                        let from_any = press.filter(|p| over_rows(p) || title_row.contains(*p));
                        let from = press.filter(over_rows);
                        if let Some(pos) = from_any.filter(|_| self.tool == edit_tools::EditTool::BoxSelect || (self.tool == edit_tools::EditTool::Select && shift)) {
                            // Box Select tool (or Shift+drag in Select mode) draws a marquee selection box anywhere, even starting on top of a clip or title.
                            self.tracks.box_select = Some((pos, pos));
                            if !shift {
                                self.tracks.multi.clear();
                                self.selected = None;
                            }
                        } else if let Some(&(tid, _)) = press.filter(|p| title_row.contains(*p)).and_then(|pos| title_rects.iter().rev().find(|r| r.1.contains(pos))) {
                            if self.title_locked(tid) {
                                self.status = "That title layer is locked. Unlock it on its header to change it.".into();
                            } else if let Some(orig_start) = self.project.timeline.title(tid).and_then(|t| self.project.timeline.title_start(t)) {
                                let from_lane = self.title_lane(tid).unwrap_or(0).max(0) as usize;
                                self.tracks.title_drag = Some((tid, press.map_or(0.0, |p| p.x), orig_start, orig_start, from_lane, from_lane));
                                self.ti.selected = Some(tid);
                                if !self.tracks.multi.contains(&tid) {
                                    self.tracks.multi.push(tid);
                                }
                            }
                        } else {
                            // Clips on a locked track stay where they are.
                            let locked = from.is_some_and(|pos| {
                                conn_rects
                                    .iter()
                                    .rev()
                                    .find(|r| r.1.contains(pos))
                                    .map(|r| r.0)
                                    .or_else(|| sound_rects.iter().find(|r| r.1.contains(pos)).map(|r| r.0))
                                    .or_else(|| story_rects.iter().find(|r| r.1.contains(pos)).map(|r| r.0))
                                    .is_some_and(|id| self.clip_locked(id))
                            });
                            if locked {
                                self.status = "That clip's track is locked. Unlock it on its header to change it.".into();
                            }
                            let from = from.filter(|_| !locked);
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
                                            to_a1: None,
                                        });
                                        if !self.tracks.multi.contains(&id) {
                                            self.click_clip(Some(id), false);
                                        } else {
                                            self.selected = Some(id);
                                        }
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
                                    to_a1: None,
                                });
                                if !self.tracks.multi.contains(&id) {
                                    self.click_clip(Some(id), false);
                                } else {
                                    self.selected = Some(id);
                                }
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
                                            to_a1: None,
                                        });
                                        if !self.tracks.multi.contains(&id) {
                                            self.click_clip(Some(id), false);
                                        } else {
                                            self.selected = Some(id);
                                        }
                                        self.t.selected = None;
                                        self.ti.selected = None;
                                    }
                                }
                            } else if let Some(&(id, _)) = from.and_then(|pos| story_rects.iter().find(|r| r.1.contains(pos))) {
                                if let Ok(orig_index) = self.project.timeline.index_of(id) {
                                    let duration = self.project.timeline.clips[orig_index].duration;
                                    let orig_start = spans_now.iter().find(|s| s.index == orig_index).map_or(Time::ZERO, |s| s.start);
                                    self.tracks.story_drag = Some(tracks::StoryDrag {
                                        id,
                                        orig_index,
                                        target_index: orig_index,
                                        duration,
                                        start_x: from.map_or(0.0, |p| p.x),
                                        orig_start,
                                        target_lane: None,
                                        target_pos_time: None,
                                    });
                                    if !self.tracks.multi.contains(&id) {
                                        self.click_clip(Some(id), false);
                                    } else {
                                        self.selected = Some(id);
                                    }
                                    self.t.selected = None;
                                    self.ti.selected = None;
                                }
                            } else if let Some(pos) = from.filter(|_| self.tool == edit_tools::EditTool::Select) {
                                // Dragging in empty space inside the track rows starts a marquee / box selection.
                                self.tracks.box_select = Some((pos, pos));
                                if !shift {
                                    self.tracks.multi.clear();
                                    self.selected = None;
                                }
                            }
                        }
                    }
                    let was_box_selecting = self.tracks.box_select.is_some();
                    if let Some((start_pos, _)) = self.tracks.box_select {
                        let cur_pos = ui.ctx().pointer_latest_pos().or_else(|| resp.interact_pointer_pos()).unwrap_or(start_pos);
                        self.tracks.box_select = Some((start_pos, cur_pos));
                        let box_rect = Rect::from_two_pos(start_pos, cur_pos);
                        let mut picked: Vec<ClipId> = Vec::new();
                        for &(id, r) in &story_rects {
                            if r.intersects(box_rect) && !self.clip_locked(id) && !picked.contains(&id) {
                                picked.push(id);
                            }
                        }
                        for &(id, r, _, _) in &conn_rects {
                            if r.intersects(box_rect) && !self.clip_locked(id) && !picked.contains(&id) {
                                picked.push(id);
                            }
                        }
                        for &(id, r, _) in &sound_rects {
                            if r.intersects(box_rect) && !self.clip_locked(id) && !picked.contains(&id) {
                                picked.push(id);
                            }
                        }
                        for &(tid, r) in &title_rects {
                            if r.intersects(box_rect) && !self.clip_locked(tid) && !picked.contains(&tid) {
                                picked.push(tid);
                            }
                        }
                        self.tracks.multi = picked;
                        self.selected = self.tracks.multi.first().copied();
                        // Paint crisp marquee selection rectangle + live counter badge on top of clips and title rows
                        let box_clip = Rect::from_min_max(Pos2::new(view.left(), title_row.top()), view.max);
                        let bp = full.with_clip_rect(box_clip);
                        bp.rect_filled(box_rect, 3.0, Color32::from_rgba_unmultiplied(64, 175, 255, 52));
                        bp.rect_stroke(box_rect, 3.0, Stroke::new(2.0_f32, Color32::from_rgb(110, 205, 255)), StrokeKind::Inside);
                        let count = self.tracks.multi.len();
                        if box_rect.width() > 12.0 || box_rect.height() > 12.0 {
                            let badge_txt = format!("▣ {count} clip{} selected", if count == 1 { "" } else { "s" });
                            let badge_pos = Pos2::new(box_rect.left() + 6.0, (box_rect.top() - 20.0).max(box_clip.top() + 4.0));
                            let badge_r = Rect::from_min_size(badge_pos, Vec2::new(118.0, 18.0));
                            bp.rect_filled(badge_r, 4.0, Color32::from_rgba_unmultiplied(8, 28, 68, 230));
                            bp.rect_stroke(badge_r, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(110, 205, 255)), StrokeKind::Inside);
                            bp.text(badge_r.center(), Align2::CENTER_CENTER, badge_txt, FontId::proportional(10.5), Color32::WHITE);
                        }
                        if !resp.dragged() && !ui.input(|i| i.pointer.primary_down()) {
                            self.tracks.box_select = None;
                            if count > 0 {
                                self.status = format!("Selected {count} clip{} — press Del to delete, G to group, or Ctrl+Alt+V to paste attributes", if count == 1 { "" } else { "s" });
                            }
                        }
                    }
                    if let Some(pos) = resp.interact_pointer_pos() {
                        if let Some(drag) = self.tracks.drag {
                            let over = layout.row_at(pos.y - rows_top).and_then(|r| layout.track(r));
                            let reattach_parent = if !drag.from_a1 && !drag.video && drag.from < 0 && over == Some(tracks::Track::A1) {
                                self.reattach_target_for(drag.id)
                            } else {
                                None
                            };
                            let to = tracks::drop_lane(layout, pos.y - rows_top, drag.from, drag.video);
                            let target_time = if drag.from_a1 {
                                drag.orig_start
                            } else if let Some(parent_id) = reattach_parent {
                                spans_now
                                    .iter()
                                    .find(|s| self.project.timeline.clips[s.index].id == parent_id)
                                    .map_or(drag.orig_start, |s| s.start)
                            } else {
                                const CROSS_TRACK_LOCK_PX: f32 = 32.0;
                                let cross_track = to.is_some_and(|l| l != drag.from);
                                let dx = pos.x - drag.start_x;
                                if cross_track && dx.abs() < CROSS_TRACK_LOCK_PX {
                                    guide = Some(drag.orig_start.secs());
                                    drag.orig_start
                                } else {
                                    let effective_dx = if cross_track { dx - dx.signum() * CROSS_TRACK_LOCK_PX } else { dx };
                                    let raw = Time::from_secs((drag.orig_start.secs() + effective_dx as f64 / pps as f64).max(0.0));
                                    let mut points = if snapping { tracks::snap_points(&self.project.timeline, Some(self.playhead), Some(drag.id)) } else { Vec::new() };
                                    if snapping {
                                        points.extend(self.caption_lines().iter().flat_map(|l| [l.start.secs(), l.end.secs()]));
                                    }
                                    if cross_track {
                                        points.push(drag.orig_start.secs());
                                    }
                                    snap_place(raw, drag.duration, &points, &mut guide)
                                }
                            };
                            // Over V1, a video clip only goes INTO the main track at an insert
                            // spot (beside a cut, in a gap, or past the end), or with Shift held.
                            // Anywhere else on a V1 clip it stays stacked on top: nothing
                            // underneath is split, pushed or erased.
                            let in_insert_zone = {
                                let at = time_at(pos.x);
                                match self.project.timeline.span_at(at) {
                                    None => true,
                                    Some(s) => {
                                        let margin = Time::from_secs(tracks::insert_margin((s.end - s.start).secs(), pps));
                                        at - s.start <= margin || s.end - at <= margin
                                    }
                                }
                            };
                            let onto_main = !drag.from_a1
                                && reattach_parent.is_none()
                                && ((drag.video && over == Some(tracks::Track::V1) && (in_insert_zone || ui.input(|i| i.modifiers.shift)))
                                    || (drag.sound_part && over == Some(tracks::Track::A1))
                                    || (!drag.video && drag.from < 0 && over == Some(tracks::Track::A1)));
                            let to_main = onto_main.then(|| insert_spot(pos.x).0);
                            if let Some(d) = &mut self.tracks.drag {
                                d.target_time = target_time;
                                d.to = to;
                                d.to_a1 = reattach_parent;
                                d.to_main = to_main;
                            }
                        }
                    }
                    if let Some(drag) = self.tracks.drag {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        if let Some(index) = drag.to_main {
                            let x = spans_now.iter().find(|s| s.index == index).map_or_else(|| spans_now.last().map_or(o.x, |s| x_of(s.end)), |s| x_of(s.start));
                            let (top, _) = row_span(tracks::Track::V1);
                            let (a1_top, a1_h) = row_span(tracks::Track::A1);
                            self.paint_drop_target(&p, x, top, a1_top + a1_h);
                            let pill = Rect::from_min_size(Pos2::new(x + 4.0, top + 3.0), Vec2::new(56.0, 15.0));
                            p.rect_filled(pill, 3.0, accent());
                            p.text(pill.center(), Align2::CENTER_CENTER, "+ INSERT", FontId::proportional(9.5), Color32::WHITE);
                        }
                        let target_track = if drag.to_a1.is_some() {
                            tracks::Track::A1
                        } else {
                            match drag.to {
                                Some(l) => tracks::Track::from_lane(l),
                                None if drag.from_a1 => tracks::Track::A1,
                                None => tracks::Track::from_lane(drag.from),
                            }
                        };
                        let (top, h) = row_span(target_track);
                        let ghost = Rect::from_min_max(
                            Pos2::new(x_of(drag.target_time), top),
                            Pos2::new(x_of(drag.target_time + drag.duration), top + h),
                        ).shrink2(Vec2::new(0.5, 2.0));
                        p.rect_filled(ghost, 3.0, accent().linear_multiply(0.18));
                        p.rect_stroke(ghost, 3.0, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
                        let delta_secs = drag.target_time.secs() - drag.orig_start.secs();
                        let mut group_ids: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&drag.id) {
                            self.tracks.multi.clone()
                        } else {
                            vec![drag.id]
                        };
                        for peer in self.project.timeline.link_peers(drag.id) {
                            if !group_ids.contains(&peer) {
                                group_ids.push(peer);
                            }
                        }
                        let multi_conn = group_ids.len() > 1 && !drag.from_a1 && !drag.sound_part;
                        if multi_conn {
                            for &cid in &group_ids {
                                if cid == drag.id {
                                    continue;
                                }
                                if let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == cid) {
                                    if let Some(orig_s) = self.project.timeline.connected_start(c) {
                                        let shifted = Time::from_secs((orig_s.secs() + delta_secs).max(0.0));
                                        let video = self.has_picture(c.media) && retrocut_core::timeline::lane_is_picture(c.lane);
                                        let lane = tracks::shown_lane(c.lane, video);
                                        let (m_top, m_h) = row_span(tracks::Track::from_lane(lane));
                                        let m_ghost = Rect::from_min_max(
                                            Pos2::new(x_of(shifted), m_top),
                                            Pos2::new(x_of(shifted + c.duration), m_top + m_h),
                                        ).shrink2(Vec2::new(0.5, 2.0));
                                        p.rect_filled(m_ghost, 3.0, accent().linear_multiply(0.15));
                                        p.rect_stroke(m_ghost, 3.0, Stroke::new(1.5_f32, accent()), StrokeKind::Inside);
                                    }
                                } else if let Some(ti) = self.project.timeline.title(cid) {
                                    if let Some(orig_s) = self.project.timeline.title_start(ti) {
                                        let shifted = Time::from_secs((orig_s.secs() + delta_secs).max(0.0));
                                        let lane_idx = self.title_lane(cid).unwrap_or(0).max(0) as usize;
                                        let lane_h = (title_row.height() / title_rows.max(1) as f32).max(16.0);
                                        let top = title_row.top() + lane_idx as f32 * lane_h;
                                        let m_ghost = Rect::from_min_max(
                                            Pos2::new(x_of(shifted), top + 2.0),
                                            Pos2::new(x_of(shifted + ti.duration), top + lane_h - 2.0),
                                        );
                                        p.rect_filled(m_ghost, 3.0, titles_ui::CLIP_TITLE.linear_multiply(0.25));
                                        p.rect_stroke(m_ghost, 3.0, Stroke::new(1.5_f32, accent()), StrokeKind::Inside);
                                    }
                                }
                            }
                        }
                        if !resp.dragged() {
                            self.tracks.drag = None;
                            if let Some(parent_id) = drag.to_a1 {
                                self.reattach_audio_to_main(drag.id, parent_id);
                            } else if let Some(index) = drag.to_main {
                                let len = self.project.timeline.connected.iter().find(|c| c.id == drag.id).and_then(|c| self.project.media(c.media)).map_or(drag.duration, Self::media_len);
                                let split_at_t = self.project.timeline.span_at(drag.target_time).and_then(|s| {
                                    let tol = Time::from_secs(0.15);
                                    if drag.target_time - s.start > tol && s.end - drag.target_time > tol {
                                        Some((drag.target_time, s.index + 1))
                                    } else {
                                        None
                                    }
                                });
                                if let Some(new) = self.edit("Moved to the main track", |t| {
                                    let target_idx = if let Some((split_t, idx)) = split_at_t {
                                        t.split_at(split_t)?;
                                        idx
                                    } else {
                                        index
                                    };
                                    t.move_connected_to_storyline(drag.id, target_idx, len)
                                }) {
                                    self.selected = Some(new);
                                }
                            } else if drag.from_a1 {
                                if let Some(to) = drag.to {
                                    self.detach_audio_to_lane(drag.id, to);
                                }
                            } else if drag.sound_part {
                                let time_changed = delta_secs.abs() > 0.01;
                                if time_changed || drag.to.is_some() {
                                    self.detach_connected_audio(drag.id, drag.to, Some(drag.target_time));
                                }
                            } else if multi_conn && (delta_secs.abs() > 0.01 || drag.to.is_some()) {
                                // Clips that share the dragged clip's row change rows with it;
                                // selected clips on other rows only move in time.
                                let from_lane = self.project.timeline.connected.iter().find(|c| c.id == drag.id).map(|c| c.lane);
                                let mut conn_moves: Vec<(ClipId, Time, Option<i32>)> = Vec::new();
                                let mut title_moves: Vec<(retrocut_core::titles::TitleId, Time)> = Vec::new();
                                for &cid in &group_ids {
                                    if let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == cid) {
                                        if let Some(orig_s) = self.project.timeline.connected_start(c) {
                                            let lane_to = if Some(c.lane) == from_lane { drag.to } else { None };
                                            conn_moves.push((cid, Time::from_secs((orig_s.secs() + delta_secs).max(0.0)), lane_to));
                                        }
                                    } else if let Some(ti) = self.project.timeline.title(cid) {
                                        if let Some(orig_s) = self.project.timeline.title_start(ti) {
                                            title_moves.push((cid, Time::from_secs((orig_s.secs() + delta_secs).max(0.0))));
                                        }
                                    }
                                }
                                let count = conn_moves.len() + title_moves.len();
                                if count > 0 {
                                    self.edit(&format!("Moved {count} clips"), |t| {
                                        for &(cid, new_t, lane_to) in &conn_moves {
                                            let _ = t.move_connected(cid, new_t, lane_to);
                                        }
                                        for &(tid, new_t) in &title_moves {
                                            let _ = t.move_title(tid, new_t);
                                        }
                                        Ok(())
                                    });
                                }
                            } else {
                                let time_changed = delta_secs.abs() > 0.01;
                                if time_changed || drag.to.is_some() {
                                    self.edit("Moved clip", |t| t.move_connected(drag.id, drag.target_time, drag.to));
                                }
                            }
                        }
                    }
                    if let Some((tid, start_x, orig_start, mut target_time, from_lane, mut target_lane)) = self.tracks.title_drag {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        let lane_h = (title_row.height() / title_rows.max(1) as f32).max(16.0);
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let dt = ((pos.x - start_x) / pps) as f64;
                            target_time = Time::from_secs((orig_start.secs() + dt).max(0.0));
                            // Allow dragging onto any visible title row, or slightly above T1 / below the bottom T row to create one more row.
                            let rel_y = pos.y - title_row.top();
                            let raw_lane = (rel_y / lane_h).floor() as i32;
                            target_lane = raw_lane.clamp(0, title_rows as i32) as usize;
                            self.tracks.title_drag = Some((tid, start_x, orig_start, target_time, from_lane, target_lane));
                        }
                        if let Some(ti) = self.project.timeline.title(tid) {
                            let shown_lane = target_lane.min(title_rows.saturating_sub(1));
                            let top = title_row.top() + shown_lane as f32 * lane_h;
                            let ghost = Rect::from_min_max(
                                Pos2::new(x_of(target_time), top + 2.0),
                                Pos2::new(x_of(target_time + ti.duration), top + lane_h - 2.0),
                            );
                            p.rect_filled(ghost, 3.0, titles_ui::CLIP_TITLE.linear_multiply(0.35));
                            p.rect_stroke(ghost, 3.0, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
                        }
                        if !resp.dragged() {
                            self.tracks.title_drag = None;
                            let delta_secs = target_time.secs() - orig_start.secs();
                            let lane_changed = target_lane != from_lane;
                            if delta_secs.abs() > 0.01 || lane_changed {
                                let new_lane = lane_changed.then_some(target_lane + 1);
                                let mut peers = self.project.timeline.link_peers(tid);
                                if self.tracks.multi.contains(&tid) {
                                    for &id in &self.tracks.multi {
                                        if id != tid && !peers.contains(&id) {
                                            peers.push(id);
                                        }
                                    }
                                }
                                let mut conn_moves = Vec::new();
                                let mut title_moves = vec![(tid, target_time, new_lane)];
                                for cid in peers {
                                    if let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == cid) {
                                        if let Some(os) = self.project.timeline.connected_start(c) {
                                            conn_moves.push((cid, Time::from_secs((os.secs() + delta_secs).max(0.0))));
                                        }
                                    } else if let Some(ti) = self.project.timeline.title(cid) {
                                        if let Some(os) = self.project.timeline.title_start(ti) {
                                            let peer_lane = if self.title_lane(cid) == Some(from_lane as i32) { new_lane } else { None };
                                            title_moves.push((cid, Time::from_secs((os.secs() + delta_secs).max(0.0)), peer_lane));
                                        }
                                    }
                                }
                                let count = conn_moves.len() + title_moves.len();
                                let label = if count > 1 { format!("Moved {count} clips") } else { "Moved title".into() };
                                self.edit(&label, |t| {
                                    for &(cid, nt) in &conn_moves {
                                        let _ = t.move_connected(cid, nt, None);
                                    }
                                    for &(t_id, nt, lane_to) in &title_moves {
                                        let _ = t.move_title_to(t_id, nt, lane_to);
                                    }
                                    Ok(())
                                });
                            }
                        }
                    }
                    if let Some(mut drag) = self.tracks.story_drag {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        let multi_story: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&drag.id) {
                            self.project.timeline.clips.iter().filter(|c| self.tracks.multi.contains(&c.id)).map(|c| c.id).collect()
                        } else {
                            Vec::new()
                        };
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let track = layout.row_at(pos.y - rows_top).and_then(|r| layout.track(r));
                            let can_lift = self.project.timeline.clip(drag.id).is_some_and(|c| self.has_picture(c.media));
                            // A main-track clip can be lifted onto an overlay row (V2+) or down onto a
                            // background row (BG1, BG2...).
                            let lift_lane = track.filter(|_| can_lift).and_then(|t| match t {
                                tracks::Track::Connected(l) => Some(l.max(1)),
                                tracks::Track::Bg(n) => Some(retrocut_core::timeline::bg_lane(n)),
                                _ => None,
                            });
                            if let Some(lane) = lift_lane {
                                const CROSS_TRACK_LOCK_PX: f32 = 32.0;
                                let dx = pos.x - drag.start_x;
                                let at = if dx.abs() < CROSS_TRACK_LOCK_PX {
                                    guide = Some(drag.orig_start.secs());
                                    drag.orig_start
                                } else {
                                    let effective_dx = dx - dx.signum() * CROSS_TRACK_LOCK_PX;
                                    let raw = Time::from_secs((drag.orig_start.secs() + effective_dx as f64 / pps as f64).max(0.0));
                                    let mut points = if snapping { tracks::snap_points(&self.project.timeline, Some(self.playhead), Some(drag.id)) } else { Vec::new() };
                                    if snapping {
                                        points.extend(self.caption_lines().iter().flat_map(|l| [l.start.secs(), l.end.secs()]));
                                    }
                                    points.push(drag.orig_start.secs());
                                    snap_place(raw, drag.duration, &points, &mut guide)
                                };
                                drag.target_lane = Some((lane, at));
                                drag.target_pos_time = None;
                                self.tracks.story_drag = Some(drag);
                                let (top, h) = row_span(tracks::Track::from_lane(lane));
                                if multi_story.len() > 1 {
                                    let base_start = self.project.timeline.span_of(drag.id).map_or(Time::ZERO, |s| s.start);
                                    for &cid in &multi_story {
                                        if let Ok(sp) = self.project.timeline.span_of(cid) {
                                            let shifted = Time::from_secs((at.secs() + (sp.start.secs() - base_start.secs())).max(0.0));
                                            let m_ghost = Rect::from_min_max(
                                                Pos2::new(x_of(shifted), top),
                                                Pos2::new(x_of(shifted + (sp.end - sp.start)), top + h),
                                            ).shrink2(Vec2::new(0.5, 2.0));
                                            p.rect_filled(m_ghost, 3.0, accent().linear_multiply(0.18));
                                            p.rect_stroke(m_ghost, 3.0, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
                                        }
                                    }
                                } else {
                                    let ghost = Rect::from_min_max(
                                        Pos2::new(x_of(at), top),
                                        Pos2::new(x_of(at + drag.duration), top + h),
                                    ).shrink2(Vec2::new(0.5, 2.0));
                                    p.rect_filled(ghost, 3.0, accent().linear_multiply(0.18));
                                    p.rect_stroke(ghost, 3.0, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
                                }
                            } else if self.tool == edit_tools::EditTool::Position {
                                drag.target_lane = None;
                                let raw = Time::from_secs((drag.orig_start.secs() + (pos.x - drag.start_x) as f64 / pps as f64).max(0.0));
                                let points = if snapping { tracks::snap_points(&self.project.timeline, Some(self.playhead), Some(drag.id)) } else { Vec::new() };
                                let at = snap_place(raw, drag.duration, &points, &mut guide);
                                drag.target_pos_time = Some(at);
                                self.tracks.story_drag = Some(drag);
                                let (top, h) = row_span(tracks::Track::V1);
                                let ghost = Rect::from_min_max(
                                    Pos2::new(x_of(at), top),
                                    Pos2::new(x_of(at + drag.duration), top + h),
                                ).shrink2(Vec2::new(0.5, 2.0));
                                p.rect_filled(ghost, 3.0, Color32::from_rgb(245, 158, 11).linear_multiply(0.22));
                                p.rect_stroke(ghost, 3.0, Stroke::new(2.0_f32, Color32::from_rgb(245, 158, 11)), StrokeKind::Inside);
                            } else {
                                drag.target_lane = None;
                                drag.target_pos_time = None;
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
                                let base_start = self.project.timeline.span_of(drag.id).map_or(Time::ZERO, |s| s.start);
                                let delta_s = at.secs() - base_start.secs();
                                // Also move any selected/linked connected clips up a lane together!
                                let mut companion_conn: Vec<(ClipId, Time, i32)> = Vec::new();
                                let mut peers = self.project.timeline.link_peers(drag.id);
                                if self.tracks.multi.contains(&drag.id) {
                                    for &id in &self.tracks.multi {
                                        if !peers.contains(&id) {
                                            peers.push(id);
                                        }
                                    }
                                }
                                for cid in peers {
                                    if let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == cid) {
                                        if let Some(os) = self.project.timeline.connected_start(c) {
                                            let new_t = Time::from_secs((os.secs() + delta_s).max(0.0));
                                            let new_lane = if lane > 0 && c.lane >= lane { c.lane + 1 } else { c.lane };
                                            companion_conn.push((cid, new_t, new_lane));
                                        }
                                    }
                                }
                                let min_keep = if multi_story.len() > 1 { multi_story.len() } else { 1 };
                                let needs_gap = self.project.timeline.clips.len() <= min_keep;
                                let gap_media = needs_gap.then(|| self.add_background(retrocut_media::background::Background::Color([0, 0, 0])));
                                if multi_story.len() > 1 {
                                    let mut moves: Vec<(ClipId, Time)> = Vec::new();
                                    for &cid in &multi_story {
                                        if let Ok(sp) = self.project.timeline.span_of(cid) {
                                            let new_at = Time::from_secs((at.secs() + (sp.start.secs() - base_start.secs())).max(0.0));
                                            moves.push((cid, new_at));
                                        }
                                    }
                                    if !moves.is_empty() {
                                        let count = moves.len() + companion_conn.len();
                                        self.edit(&format!("Moved {count} clips to overlay track"), |t| {
                                            if let Some(gm) = gap_media {
                                                let dur = drag.duration.max(Time::from_secs(1.0));
                                                let _ = t.append(gm, "Gap", Time::ZERO, dur, dur);
                                            }
                                            for &(cid, new_at) in &moves {
                                                let _ = t.move_storyline_to_connected(cid, new_at, lane);
                                            }
                                            for &(cid, nt, nl) in &companion_conn {
                                                let _ = t.move_connected(cid, nt, Some(nl));
                                            }
                                            Ok(())
                                        });
                                    }
                                } else {
                                    self.edit("Moved to overlay track", |t| {
                                        if let Some(gm) = gap_media {
                                            let dur = drag.duration.max(Time::from_secs(1.0));
                                            let _ = t.append(gm, "Gap", Time::ZERO, dur, dur);
                                        }
                                        t.move_storyline_to_connected(drag.id, at, lane)?;
                                        for &(cid, nt, nl) in &companion_conn {
                                            let _ = t.move_connected(cid, nt, Some(nl));
                                        }
                                        Ok(())
                                    });
                                }
                            } else if let Some(at) = drag.target_pos_time {
                                let orig_start = self.project.timeline.span_of(drag.id).map_or(Time::ZERO, |s| s.start);
                                if (at.secs() - orig_start.secs()).abs() > 0.01 {
                                    let gap = self.add_background(retrocut_media::background::Background::Color([0, 0, 0]));
                                    if let Some(new_id) = self.edit("Positioned clip (with gap)", |t| t.position_clip(drag.id, at, gap)) {
                                        self.selected = Some(new_id);
                                    }
                                }
                            } else if drag.target_index != drag.orig_index {
                                if multi_story.len() > 1 {
                                    let count = multi_story.len();
                                    let drop_raw = if drag.target_index > drag.orig_index { drag.target_index + 1 } else { drag.target_index };
                                    self.edit(&format!("Moved {count} storyline clips"), |t| {
                                        let before_non_member = t.clips.iter().take(drop_raw.min(t.clips.len())).filter(|c| !multi_story.contains(&c.id)).count();
                                        let (mut block, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut t.clips).into_iter().partition(|c| multi_story.contains(&c.id));
                                        t.clips = rest;
                                        let at = before_non_member.min(t.clips.len());
                                        t.clips.splice(at..at, block.drain(..));
                                        Ok(())
                                    });
                                } else if let Some(gid) = self.project.timeline.compound_of(drag.id).map(|g| g.id) {
                                    self.edit("Moved compound clip", |t| t.move_group(gid, drag.target_index));
                                } else {
                                    self.edit("Moved clip", |t| t.move_clip(drag.id, drag.target_index));
                                }
                            }
                        }
                    }
                    if let Some(pos) = right {
                        // Clips scrolled under the pinned ruler can't be right-clicked through it.
                        let on_rows = over_rows(&pos);
                        let target = if let Some(t) = sub.menu {
                            t
                        } else if let Some(id) = transition_hit {
                            tracks::MenuTarget::Transition(id)
                        } else if let Some(r) = title_rects.iter().rev().find(|r| title_row.contains(pos) && r.1.contains(pos)) {
                            tracks::MenuTarget::Title(r.0)
                        } else if let Some(r) = conn_rects.iter().rev().find(|r| on_rows && r.1.contains(pos)) {
                            tracks::MenuTarget::Connected(r.0)
                        } else if let Some(r) = sound_rects.iter().find(|r| on_rows && r.1.contains(pos)) {
                            tracks::MenuTarget::Connected(r.0)
                        } else if let Some(r) = story_rects.iter().find(|r| on_rows && r.1.contains(pos)) {
                            tracks::MenuTarget::Storyline(r.0, time_at(pos.x))
                        } else {
                            tracks::MenuTarget::Empty(time_at(pos.x))
                        };
                        self.open_timeline_menu(target);
                    }
                    resp.context_menu(|ui| self.timeline_menu(ui));
                    if let Some(dropped) = resp.dnd_hover_payload::<tracks::MediaDrag>().and_then(|_| resp.dnd_release_payload::<tracks::MediaDrag>()) {
                        if let Some(pos) = ui.ctx().pointer_latest_pos() {
                            let track = layout.row_at(pos.y - rows_top).and_then(|r| layout.track(r)).filter(|_| over_rows(&pos));
                            let at = time_at(pos.x);
                            // Lands where its outline showed while hovering: the same
                            // decision (`tracks::media_drop`) and the same snapping.
                            let len = self.project.media(dropped.0).map_or(Time::ZERO, Self::placement_duration);
                            let points = if snapping { tracks::snap_points(&self.project.timeline, Some(self.playhead), None) } else { Vec::new() };
                            let placed = snap_place(at, len, &points, &mut guide);
                            // A Gap clip on V1 can be filled: the picture goes into the gap, where
                            // it was dropped, and nothing else moves.
                            let over_gap = self.project.timeline.span_at(at).is_some_and(|sp| self.project.timeline.clips[sp.index].name == "Gap");
                            let action = self.project.media(dropped.0).map_or(tracks::MediaDrop::Insert, |m| {
                                tracks::media_drop(
                                    track,
                                    title_row.contains(pos),
                                    over_gap,
                                    self.main_drop_at(at, m, pps),
                                    tracks::Dropped { has_video: m.has_video, is_background: retrocut_media::background::parse(&m.path).is_some() },
                                )
                            });
                            match action {
                                tracks::MediaDrop::FillGap => {
                                    if let Some(m) = self.project.media(dropped.0).cloned() {
                                        let len = Self::placement_duration(&m);
                                        if let Some(new) = self.edit("Filled the gap", |t| t.fill_gap(at, m.id, &m.name, len, Self::media_len(&m))) {
                                            self.selected = Some(new);
                                            self.status = "Filled the gap. The rest of the gap is still there, and nothing else moved.".into();
                                        }
                                    }
                                }
                                tracks::MediaDrop::Background => {
                                    // Not at an insert spot: it goes on a free background row.
                                    let lane = self.free_bg_lane(at, len);
                                    self.connect_media_at(dropped.0, at, lane);
                                    self.status = format!("Background placed on BG{}, under the main track.", retrocut_core::timeline::bg_row(lane).unwrap_or(1));
                                }
                                tracks::MediaDrop::Cover(lane) => self.cover_with(dropped.0, at, lane),
                                tracks::MediaDrop::Connect { lane, snap } => self.connect_media_at(dropped.0, if snap { placed } else { at }, lane),
                                tracks::MediaDrop::Insert => {
                                    let (index, _) = insert_spot(pos.x);
                                    self.insert_media_at(dropped.0, index);
                                }
                            }
                        } else {
                            self.append_media(dropped.0);
                        }
                    } else if let Some(dropped) = resp.dnd_hover_payload::<titles_ui::TitleDrag>().and_then(|_| resp.dnd_release_payload::<titles_ui::TitleDrag>()) {
                        let at = ui.ctx().pointer_latest_pos().map_or(self.playhead, |pos| time_at(pos.x));
                        self.add_title_at(dropped.0, at);
                    } else if let Some(dropped) = resp.dnd_hover_payload::<captions_ui::StyleDrag>().and_then(|_| resp.dnd_release_payload::<captions_ui::StyleDrag>()) {
                        let clip = ui.ctx().pointer_latest_pos().and_then(|pos| {
                            conn_rects.iter().rev().find(|r| r.1.contains(pos)).map(|r| r.0).or_else(|| story_rects.iter().find(|r| r.1.contains(pos)).map(|r| r.0))
                        });
                        self.use_caption_style(dropped.0, clip);
                    } else if let Some(dropped) = resp.dnd_hover_payload::<fx_ui::Dragged>().and_then(|_| resp.dnd_release_payload::<fx_ui::Dragged>()) {
                        match ui.ctx().pointer_latest_pos().and_then(|pos| self.effect_target(pos, &story_rects, &conn_rects)) {
                            Some((clip, _)) => self.add_effect(clip, &dropped.0, &ui.ctx().clone()),
                            None => self.status = "Drop an effect onto a clip with a picture.".into(),
                        }
                    } else if let Some(dropped) = resp.dnd_hover_payload::<transitions_ui::Dragged>().and_then(|_| resp.dnd_release_payload::<transitions_ui::Dragged>()) {
                        let ptr = ui.ctx().pointer_latest_pos();
                        let at = ptr.map_or(self.playhead, |pos| time_at(pos.x));
                        let lane = ptr.and_then(|pos| {
                            layout
                                .row_at(pos.y - rows_top)
                                .and_then(|r| layout.track(r))
                                .filter(|_| over_rows(&pos))
                                .and_then(|t| match t {
                                    tracks::Track::V1 => Some(0),
                                    tracks::Track::Connected(l) if retrocut_core::timeline::lane_is_picture(l) => Some(l),
                                    _ => None,
                                })
                        });
                        match self.project.timeline.cut_or_edge_near(at, lane) {
                            Some((clip, edge, _, cut, _)) if (cut.secs() - at.secs()).abs() * f64::from(pps) <= 60.0 => {
                                self.apply_transition_edge(clip, edge, &dropped.0);
                                // Park the playhead just before the transition so Play shows it.
                                self.seek(Time::from_secs((cut.secs() - 0.5).max(0.0)));
                                self.status = format!("Added the transition at {}. Press Play to see it.", cut.timecode());
                            }
                            Some(_) => self.status = "Drop the transition right on a clip edge or cut (the gold brackets show where it will go).".into(),
                            None => self.status = "Put a clip on the timeline first.".into(),
                        }
                    } else if let Some(id) = section_hit {
                        self.jump_to_group(id, resp.double_clicked());
                        if resp.double_clicked() {
                            self.s.focus = Some(id);
                        }
                    } else if let Some(id) = title_hit {
                        if shift || ui.input(|i| i.modifiers.command) {
                            if let Some(index) = self.tracks.multi.iter().position(|item| *item == id) {
                                self.tracks.multi.remove(index);
                                self.ti.selected = self.tracks.multi.iter().rev()
                                    .copied().find(|item| self.project.timeline.title(*item).is_some());
                            } else {
                                if let Some(previous) = self.ti.selected.filter(|previous| !self.tracks.multi.contains(previous)) {
                                    self.tracks.multi.push(previous);
                                }
                                self.tracks.multi.push(id);
                                self.select_title(id, false);
                            }
                        } else {
                            self.tracks.multi.clear();
                            self.select_title(id, resp.double_clicked());
                        }
                    } else if let Some(id) = transition_hit.filter(|_| right.is_none()) {
                        self.t.selected = Some(id);
                        self.ti.selected = None;
                        self.selected = None;
                        if resp.double_clicked() {
                            self.t.props_open = true;
                        }
                    } else if let Some(pos) = click.filter(|_| self.trim_drag.is_none() && self.tracks.drag.is_none() && self.tracks.story_drag.is_none() && self.tracks.box_select.is_none() && !was_box_selecting && !sub.claimed) {
                        let secs = ((pos.x - o.x) / pps).clamp(0.0, total.max(0.0)) as f64;
                        if self.tool == edit_tools::EditTool::Blade && resp.clicked() && over_rows(&pos) {
                            let secs = tracks::snap(secs, &blade_points, pps, BLADE_SNAP_PX).unwrap_or(secs);
                            let cut_t = Time::from_secs(secs);
                            if hit.is_some() {
                                self.click_clip(hit, false);
                            }
                            self.seek(cut_t);
                            self.split_clip_or_playhead(hit, cut_t);
                        } else if self.tool == edit_tools::EditTool::Range && over_rows(&pos) {
                            let t = Time::from_secs(secs);
                            if resp.drag_started() && !self.tracks.playhead_drag && self.tool != edit_tools::EditTool::BoxSelect {
                                self.tracks.range_anchor = Some(t);
                                self.tracks.range = Some((t, t));
                            } else if resp.dragged() {
                                if let Some(a) = self.tracks.range_anchor {
                                    self.tracks.range = Some((a.min(t), a.max(t)));
                                }
                            } else if resp.clicked() {
                                self.tracks.range = None;
                                self.tracks.range_anchor = None;
                                self.seek(t);
                            }
                        } else {
                            // Scrubbing snaps the playhead to clip edges, markers and titles.
                            let secs = if resp.dragged() && snapping {
                                let points = tracks::snap_points(&self.project.timeline, None, None);
                                match tracks::snap(secs, &points, pps, tracks::SNAP_PX) {
                                    Some(at) => {
                                        guide = Some(at);
                                        at
                                    }
                                    None => secs,
                                }
                            } else {
                                secs
                            };
                            self.seek(Time::from_secs(secs));
                            if resp.clicked() {
                                // A click right on the cut between two clips selects BOTH of them, so
                                // it is clear which cut you have and it can be rolled or slid.
                                let cut = spans_now.iter().find(|s| s.index > 0 && (pos.x - x_of(s.start)).abs() <= edge_px).map(|s| (self.project.timeline.clips[s.index - 1].id, s.id));
                                match cut.filter(|_| !shift && storyline(&pos)) {
                                    Some((left, right)) => {
                                        self.tracks.multi = vec![left, right];
                                        self.selected = Some(left);
                                        self.status = "Selected the cut between two clips: drag it to roll it, or hold Shift to ripple one side.".into();
                                    }
                                    None => self.click_clip(hit, shift),
                                }
                                self.t.selected = None;
                                self.ti.selected = None;
                            }
                            // Double-click a clip: pick which part of its footage it uses.
                            if resp.double_clicked() {
                                if let Some(id) = hit {
                                    self.open_footage_picker(ui.ctx(), id);
                                }
                            }
                        }
                    }
                    if !resp.dragged() {
                        self.tracks.range_anchor = None;
                    }

                    // From here on everything sits on the pinned ruler or runs
                    // down from it, so it is drawn over the rows.
                    let p = &full;
                    if let Some(span) = self.s.focus.and_then(|g| self.project.timeline.group_span(g)) {
                        let shift = self.s.focus_drag.map_or(0.0, |d| d.1);
                        let (sx, ex) = (x_of(span.start), x_of(span.end));
                        let (sx_shown, ex_shown) = match self.s.focus_drag {
                            Some((false, _)) => (sx + shift as f32 * pps, ex),
                            Some((true, _)) => (sx, ex + shift as f32 * pps),
                            None => (sx, ex),
                        };
                        let dim = Color32::from_black_alpha(140);
                        p.rect_filled(Rect::from_x_y_ranges(rows_view.left()..=sx_shown.max(rows_view.left()), rows_view.y_range()), 0.0, dim);
                        p.rect_filled(Rect::from_x_y_ranges(ex_shown.min(rows_view.right())..=rows_view.right(), rows_view.y_range()), 0.0, dim);
                        for (end, x) in [(false, sx_shown), (true, ex_shown)] {
                            p.line_segment([Pos2::new(x, rows_view.top()), Pos2::new(x, rows_view.bottom())], Stroke::new(3.0_f32, accent()));
                            let grip = Rect::from_center_size(Pos2::new(x, rows_view.top() + 14.0), Vec2::new(12.0, 22.0));
                            p.rect_filled(grip, 3.0, accent());
                            let hit = ui.interact(
                                Rect::from_x_y_ranges((x - 6.0)..=(x + 6.0), rows_view.y_range()),
                                ui.id().with(("focus-line", end)),
                                Sense::drag(),
                            );
                            if hit.hovered() || hit.dragged() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            }
                            if hit.dragged() {
                                let d = (hit.drag_delta().x / pps) as f64;
                                let cur = self.s.focus_drag.filter(|f| f.0 == end).map_or(0.0, |f| f.1);
                                self.s.focus_drag = Some((end, cur + d));
                            }
                            if hit.drag_stopped() {
                                if let Some((is_end, secs)) = self.s.focus_drag.take() {
                                    let tl = &self.project.timeline;
                                    let (first, last) = (tl.clips[span.first].id, tl.clips[span.last].id);
                                    let delta = Time::from_secs(secs);
                                    // The end line lengthens or shortens the last clip, the
                                    // start line the first; later clips move to follow.
                                    let what = if is_end { "Changed where the section ends" } else { "Changed where the section starts" };
                                    if self.edit(what, |t| if is_end { t.trim_end(last, delta) } else { t.trim_start(first, delta) }).is_none() {
                                        self.status = "There isn't that much more footage in the clip at that end; pick more with a double-click on the clip.".into();
                                    }
                                }
                            }
                        }
                    }
                    if band_top > o.y {
                        // A soft shadow under the pinned rows, so it reads that the tracks go under them.
                        p.rect_filled(Rect::from_min_size(Pos2::new(view.left(), rows_view.top()), Vec2::new(view.width(), 4.0)), 0.0, Color32::from_black_alpha(90));
                    }

                    // The precision line: the point a drag has snapped to.
                    if let Some(at) = guide {
                        let gx = x_of(Time::from_secs(at)).round() + 0.5;
                        let bottom = rows_top + layout.height();
                        p.line_segment([Pos2::new(gx, ruler.bottom()), Pos2::new(gx, bottom.max(ruler.bottom()))], Stroke::new(1.0_f32, SNAP_GUIDE));
                    }

                    // Markers along the bottom of the ruler: bright blue vertical line + draggable/editable flag pill.
                    let marker_blue = Color32::from_rgb(56, 189, 248);
                    let marker_count = self.project.timeline.markers.len();
                    let mut move_marker: Option<(usize, Time)> = None;
                    let mut seek_marker: Option<Time> = None;
                    let mut delete_marker: Option<usize> = None;
                    let mut open_edit_marker: Option<(usize, String)> = None;

                    for mi in 0..marker_count {
                        let mk = self.project.timeline.markers[mi].clone();
                        let mx = x_of(mk.at);
                        if mx < o.x - 40.0 || mx > ruler.right() + 40.0 {
                            continue;
                        }
                        let label_w = if mk.name.is_empty() { 14.0 } else { (mk.name.len() as f32 * 6.2 + 16.0).clamp(24.0, 110.0) };
                        let pill = Rect::from_min_size(Pos2::new(mx - 4.0, ruler.bottom() - 16.0), Vec2::new(label_w, 15.0));
                        let m_resp = ui.interact(pill.expand(2.0), ui.id().with(("tl_marker", mi)), Sense::click_and_drag());
                        let hot = m_resp.hovered() || m_resp.dragged();

                        // Full-height blue line through the timeline tracks
                        p.line_segment(
                            [Pos2::new(mx, ruler.bottom()), Pos2::new(mx, resp.rect.max.y)],
                            Stroke::new(if hot { 2.5_f32 } else { 1.5_f32 }, if hot { Color32::from_rgb(125, 211, 252) } else { marker_blue }),
                        );
                        // Noticeable blue pill flag on the ruler
                        p.rect_filled(
                            pill,
                            3.0,
                            if hot { Color32::from_rgb(14, 116, 184) } else { Color32::from_rgb(12, 74, 110) },
                        );
                        p.rect_stroke(pill, 3.0, Stroke::new(1.0_f32, marker_blue), StrokeKind::Inside);
                        let txt = if mk.name.is_empty() { "◆".into() } else { format!("◆ {}", mk.name) };
                        p.with_clip_rect(pill.shrink2(Vec2::new(3.0, 0.0))).text(
                            Pos2::new(pill.left() + 4.0, pill.center().y),
                            Align2::LEFT_CENTER,
                            txt,
                            FontId::proportional(9.5),
                            Color32::WHITE,
                        );

                        if m_resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            if let Some(pos) = m_resp.interact_pointer_pos() {
                                let raw = time_at(pos.x).max(Time::ZERO);
                                let snapped = if snapping {
                                    let pts = tracks::snap_points(&self.project.timeline, Some(self.playhead), None);
                                    let mut snap_g = None;
                                    let s = snap_place(raw, Time::ZERO, &pts, &mut snap_g);
                                    if let Some(gx_t) = snap_g {
                                        let gx = x_of(Time::from_secs(gx_t));
                                        p.line_segment([Pos2::new(gx, ruler.bottom()), Pos2::new(gx, resp.rect.max.y)], Stroke::new(1.0_f32, SNAP_GUIDE));
                                    }
                                    s
                                } else {
                                    raw
                                };
                                move_marker = Some((mi, snapped));
                            }
                        } else if m_resp.double_clicked() {
                            open_edit_marker = Some((mi, mk.name.clone()));
                        } else if m_resp.clicked() {
                            seek_marker = Some(mk.at);
                        }
                        m_resp.clone().on_hover_text(format!("Marker: {}\n{}\nDrag to move (Shift = free place) · Double-click or Right-click to rename", mk.name, mk.at.timecode()));
                        m_resp.context_menu(|ui| {
                            if ui.button("Jump to Marker").clicked() {
                                seek_marker = Some(mk.at);
                                ui.close_menu();
                            }
                            if ui.button("✎ Rename Marker...").clicked() {
                                open_edit_marker = Some((mi, mk.name.clone()));
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("Delete Marker").clicked() {
                                delete_marker = Some(mi);
                                ui.close_menu();
                            }
                        });
                    }
                    if let Some((mi, new_t)) = move_marker {
                        // One undo step per drag: the timeline from before the
                        // drag is kept until the marker is let go.
                        let start = ui.ctx().data(|d| d.get_temp::<Timeline>(egui::Id::new("marker-drag-before")));
                        if start.is_none() {
                            let before = self.project.timeline.clone();
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("marker-drag-before"), before));
                        }
                        if let Some(m) = self.project.timeline.markers.get_mut(mi) {
                            m.at = new_t;
                            self.dirty = true;
                            self.rev += 1;
                        }
                    }
                    if !ui.input(|i| i.pointer.any_down()) {
                        if let Some(before) = ui.ctx().data_mut(|d| d.remove_temp::<Timeline>(egui::Id::new("marker-drag-before"))) {
                            if before != self.project.timeline {
                                self.history.record_named(before, "Moved a marker");
                            }
                        }
                    }
                    if let Some(t) = seek_marker {
                        self.seek(t);
                    }
                    if let Some(mi) = delete_marker {
                        self.edit("Deleted marker", |t| {
                            if mi < t.markers.len() {
                                t.markers.remove(mi);
                            }
                            Ok(())
                        });
                    }
                    let edit_id = egui::Id::new("tl_marker_edit_state");
                    if let Some((mi, name)) = open_edit_marker {
                        ui.ctx().data_mut(|d| d.insert_temp(edit_id, Some((mi, name))));
                    }
                    let editing_mk: Option<(usize, String)> = ui.ctx().data_mut(|d| d.get_temp(edit_id).flatten());
                    if let Some((mi, mut draft)) = editing_mk {
                        let mut keep = true;
                        let mut save_name = false;
                        egui::Window::new("Edit Marker")
                            .collapsible(false)
                            .resizable(false)
                            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                            .show(ui.ctx(), |ui| {
                                ui.label("Marker / Chapter name:");
                                let r = ui.add(egui::TextEdit::singleline(&mut draft).desired_width(220.0));
                                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    save_name = true;
                                    keep = false;
                                }
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui.button("Save").clicked() {
                                        save_name = true;
                                        keep = false;
                                    }
                                    if ui.button("Delete").clicked() {
                                        if mi < self.project.timeline.markers.len() {
                                            self.edit("Deleted marker", |t| {
                                                if mi < t.markers.len() { t.markers.remove(mi); }
                                                Ok(())
                                            });
                                        }
                                        keep = false;
                                    }
                                    if ui.button("Cancel").clicked() {
                                        keep = false;
                                    }
                                });
                            });
                        if save_name {
                            self.edit("Renamed marker", |t| {
                                if let Some(m) = t.markers.get_mut(mi) {
                                    m.name = draft.trim().to_string();
                                }
                                Ok(())
                            });
                        }
                        ui.ctx().data_mut(|d| d.insert_temp(edit_id, if keep { Some((mi, draft)) } else { None::<(usize, String)> }));
                    }

                    // FCPX/DaVinci-style Range Selection highlight box + quick Retime & Freeze action bar.
                    if let Some((ra, rb)) = self.tracks.range {
                        if rb > ra + Time::from_secs(0.05) {
                            let rx0 = x_of(ra);
                            let rx1 = x_of(rb);
                            let rr = Rect::from_min_max(Pos2::new(rx0, rows_view.top()), Pos2::new(rx1, resp.rect.max.y));
                            p.rect_filled(rr, 0.0, Color32::from_rgba_unmultiplied(255, 214, 64, 34));
                            p.rect_stroke(rr, 0.0, Stroke::new(1.5_f32, Color32::from_rgb(255, 214, 64)), StrokeKind::Inside);

                            let mut action: Option<(Option<f32>, bool, bool)> = None; // (retime_speed, freeze, clear)
                            let bar_cx = ((rx0 + rx1) * 0.5).clamp(view.left() + 140.0, (view.right() - 140.0).max(view.left() + 140.0));
                            let bar_y = (rows_view.top() + 4.0).min(resp.rect.max.y - 26.0);
                            egui::Area::new(egui::Id::new("timeline_range_actions"))
                                .fixed_pos(Pos2::new(bar_cx - 135.0, bar_y))
                                .order(egui::Order::Foreground)
                                .show(ui.ctx(), |ui| {
                                    egui::Frame::new()
                                        .fill(Color32::from_rgba_unmultiplied(18, 22, 30, 238))
                                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(255, 214, 64)))
                                        .corner_radius(6.0)
                                        .inner_margin(egui::Margin::symmetric(6, 3))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                if ui.small_button("Freeze").on_hover_text("Freeze this highlighted range").clicked() {
                                                    action = Some((None, true, false));
                                                }
                                                if ui.small_button("0.25×").on_hover_text("Snail slow-motion on highlighted range").clicked() {
                                                    action = Some((Some(0.25), false, false));
                                                }
                                                if ui.small_button("0.5×").on_hover_text("Half speed on highlighted range").clicked() {
                                                    action = Some((Some(0.5), false, false));
                                                }
                                                if ui.small_button("2×").on_hover_text("Fast 2× on highlighted range").clicked() {
                                                    action = Some((Some(2.0), false, false));
                                                }
                                                if ui.small_button("4×").on_hover_text("Fire 4× on highlighted range").clicked() {
                                                    action = Some((Some(4.0), false, false));
                                                }
                                                if ui.small_button("◀ Rev").on_hover_text("Reverse highlighted range").clicked() {
                                                    action = Some((Some(-1.0), false, false));
                                                }
                                                if ui.small_button("✕").on_hover_text("Clear range (Alt+X)").clicked() {
                                                    action = Some((None, false, true));
                                                }
                                            });
                                        });
                                });
                            if let Some((spd, frz, clr)) = action {
                                if frz {
                                    self.freeze_range(ra, rb);
                                } else if let Some(s) = spd {
                                    self.retime_range(ra, rb, s);
                                } else if clr {
                                    self.tracks.range = None;
                                    self.tracks.range_anchor = None;
                                }
                            }
                        }
                    }

                    // Individual clip skimming (FCPX-style): hovering over a clip shows
                    // the skimmer line confined to that clip's height and previews its frame.
                    if ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                        self.skim_paused_for_step = false;
                    }
                    let can_skim = !self.skim_paused_for_step
                        && !self.player.is_playing()
                        && self.trim_drag.is_none()
                        && self.tracks.drag.is_none()
                        && self.tracks.story_drag.is_none()
                        && !resp.dragged();
                    let skim_hit = if can_skim {
                        ui.ctx()
                            .pointer_hover_pos()
                            .filter(|pos| rows_view.contains(*pos))
                            .and_then(|pos| {
                                conn_rects
                                    .iter()
                                    .find(|(_, r, ..)| r.contains(pos))
                                    .map(|(_, r, ..)| (pos, *r))
                                    .or_else(|| {
                                        story_rects
                                            .iter()
                                            .find(|(_, r)| r.contains(pos))
                                            .map(|(_, r)| (pos, *r))
                                    })
                            })
                    } else {
                        None
                    };
                    if let Some((pos, clip_rect)) = skim_hit {
                        // With the Blade, the white line shows where the cut will land, so it snaps
                        // to the same targets as the cut.
                        let mut t = time_at(pos.x).clamp(Time::ZERO, self.project.timeline.duration());
                        let mut sx = pos.x.round() + 0.5;
                        if blade {
                            if let Some(at) = tracks::snap(t.secs(), &blade_points, pps, BLADE_SNAP_PX) {
                                t = Time::from_secs(at);
                                sx = x_of(t).round() + 0.5;
                            }
                        }
                        self.skim = Some(t);
                        p.line_segment(
                            [Pos2::new(sx, clip_rect.top()), Pos2::new(sx, clip_rect.bottom())],
                            Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 195)),
                        );
                        p.line_segment(
                            [Pos2::new(sx, band_top + 10.0), Pos2::new(sx, band_top + 22.0)],
                            Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 140)),
                        );
                    } else {
                        self.skim = None;
                    }

                    // Export End Line: dims scratchpad clips past `export_end`.
                    if let Some(end_t) = self.project.timeline.export_end {
                        let ex = x_of(end_t);
                        if ex < resp.rect.max.x {
                            let dim_rect = Rect::from_min_max(
                                Pos2::new(ex.max(rows_view.left()), band_top + RULER),
                                resp.rect.max,
                            );
                            p.rect_filled(dim_rect, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 95));
                        }
                        if ex >= rows_view.left() && ex <= resp.rect.max.x {
                            let end_col = Color32::from_rgb(245, 165, 65);
                            p.line_segment([Pos2::new(ex, band_top + 14.0), Pos2::new(ex, resp.rect.max.y)], Stroke::new(2.0_f32, end_col));
                            let flag = Rect::from_center_size(Pos2::new(ex, band_top + 9.0), Vec2::new(30.0, 14.0));
                            p.rect_filled(flag, 3.0, end_col);
                            p.text(flag.center(), Align2::CENTER_CENTER, "END", FontId::proportional(9.5), Color32::BLACK);
                        }
                    }

                    // Playhead: red line with a marker on the ruler.
                    let x = x_of(self.playhead);
                    p.line_segment([Pos2::new(x, band_top + 10.0), Pos2::new(x, resp.rect.max.y)], Stroke::new(1.5_f32, PLAYHEAD));
                    p.add(egui::Shape::convex_polygon(
                        vec![
                            Pos2::new(x - 6.0, band_top + 2.0),
                            Pos2::new(x + 6.0, band_top + 2.0),
                            Pos2::new(x + 6.0, band_top + 10.0),
                            Pos2::new(x, band_top + 17.0),
                            Pos2::new(x - 6.0, band_top + 10.0),
                        ],
                        PLAYHEAD,
                        Stroke::NONE,
                    ));

                    if self.project.timeline.clips.is_empty() {
                        p.with_clip_rect(rows_view).text(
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
        let max_offset = (total * pps + 300.0 - self.s.view_width).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(HEAD);
            let mut offset = self.tracks.scroll_x.clamp(0.0, max_offset);
            ui.spacing_mut().slider_width = (ui.available_width() - 12.0).max(1.0);
            if ui.add_enabled(max_offset > 0.0, egui::Slider::new(&mut offset, 0.0..=max_offset).show_value(false))
                .on_hover_text("Scroll timeline horizontally")
                .changed()
            {
                self.s.scroll_to = Some(offset);
                ui.ctx().request_repaint();
            }
        });
    }
}

/// A short label by the pointer saying what letting go of a drag will do.
fn drop_hint(p: &egui::Painter, pointer: Pos2, says: &str) {
    let font = FontId::proportional(11.0);
    let galley = p.layout_no_wrap(says.to_string(), font, Color32::WHITE);
    let at = pointer + Vec2::new(16.0, 18.0);
    let pill = Rect::from_min_size(at, galley.size() + Vec2::new(12.0, 6.0));
    // Kept inside the timeline, so it never disappears off its right edge.
    let shift = (pill.right() - p.clip_rect().right() + 4.0).max(0.0);
    let pill = pill.translate(Vec2::new(-shift, 0.0));
    p.rect_filled(pill, 4.0, Color32::from_rgba_unmultiplied(12, 12, 16, 235));
    p.rect_stroke(pill, 4.0, Stroke::new(1.0_f32, accent()), StrokeKind::Inside);
    p.galley(pill.min + Vec2::new(6.0, 3.0), galley, Color32::WHITE);
}
