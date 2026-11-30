//! The Motion page: move, size, turn, fade and crop a clip, and animate it
//! with keyframes and eased curves.
//!
//! A clip with motion is drawn over what is below it (picture in picture).
//! The viewer and the export both draw it with the same ffmpeg filters.

use crate::{App, accent, BG0, BG1, BG2, DIM, LINE, PLAYHEAD, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use retrocut_core::{ClipId, Ease, Motion, Time, Timeline, Transform};

#[derive(Default)]
pub struct State {
    /// The timeline before a run of drags, recorded as one undo step.
    before: Option<Timeline>,
    /// Where the frame is drawn in the viewer.
    pub canvas: Option<Rect>,
    /// Viewer drag in progress: which handle.
    drag: Option<Handle>,
}

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Move,
    Size,
    Turn,
}

/// A small editor for a custom ease: drag the two control points.
fn bezier_editor(ui: &mut egui::Ui, p: &mut [f32; 4]) -> bool {
    let side = 150.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(side, side), Sense::hover());
    // The curve may overshoot, so the box shows -0.5 .. 1.5 upwards.
    let to = |x: f32, y: f32| Pos2::new(rect.left() + x * side, rect.bottom() - (y + 0.5) / 2.0 * side);
    let from = |q: Pos2| [((q.x - rect.left()) / side).clamp(0.0, 1.0), ((rect.bottom() - q.y) / side * 2.0 - 0.5).clamp(-0.5, 1.5)];
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 3.0, Color32::from_gray(22));
    painter.line_segment([to(0.0, 0.0), to(1.0, 0.0)], Stroke::new(1.0_f32, Color32::from_gray(50)));
    painter.line_segment([to(0.0, 1.0), to(1.0, 1.0)], Stroke::new(1.0_f32, Color32::from_gray(50)));
    let e = Ease::Bezier(*p);
    let line: Vec<Pos2> = (0..=48).map(|k| {
        let x = k as f32 / 48.0;
        to(x, e.at(x))
    }).collect();
    painter.add(egui::Shape::line(line, Stroke::new(2.0_f32, accent())));
    let mut changed = false;
    for (i, start) in [(0usize, to(0.0, 0.0)), (2usize, to(1.0, 1.0))] {
        let at = to(p[i], p[i + 1]);
        painter.line_segment([start, at], Stroke::new(1.0_f32, Color32::from_gray(150)));
        let r = ui.interact(Rect::from_center_size(at, Vec2::splat(14.0)), ui.id().with(("bez", i)), Sense::drag());
        if r.dragged() {
            if let Some(q) = r.interact_pointer_pos() {
                let v = from(q);
                (p[i], p[i + 1]) = (v[0], v[1]);
                changed = true;
            }
        }
        painter.circle(at, 5.0, Color32::WHITE, Stroke::new(1.0_f32, Color32::BLACK));
    }
    changed
}

impl App {
    /// The clip being moved: the selected picture clip, otherwise the
    /// storyline clip under the playhead.
    pub(crate) fn motion_target(&self) -> Option<ClipId> {
        let tl = &self.project.timeline;
        if self.selected.is_some() {
            return self.look_target();
        }
        // Nothing selected: the top picture at the playhead (a clip on V2
        // before the main one).
        let video = |m| self.project.media(m).is_some_and(|x| x.has_video);
        let top = tl
            .connected
            .iter()
            .filter(|c| retrocut_core::timeline::is_picture_lane(c.lane) && video(c.media))
            .filter(|c| tl.connected_start(c).is_some_and(|s| s <= self.playhead && self.playhead < s + c.duration))
            .max_by_key(|c| c.lane)
            .map(|c| c.id);
        top.or_else(|| self.look_target())
    }

    /// The clip's start on the timeline and its length.
    pub(crate) fn clip_span(&self, id: ClipId) -> Option<(Time, Time)> {
        let tl = &self.project.timeline;
        if let Ok(s) = tl.span_of(id) {
            return Some((s.start, s.end - s.start));
        }
        let c = tl.connected.iter().find(|c| c.id == id)?;
        Some((tl.connected_start(c)?, c.duration))
    }

    /// The source picture's size, for drawing its box.
    pub(crate) fn source_size(&self, id: ClipId) -> (u32, u32) {
        let tl = &self.project.timeline;
        let media = tl.clips.iter().find(|c| c.id == id).map(|c| c.media).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.media));
        media.and_then(|m| self.project.media(m)).map_or((16, 9), |m| (m.width.max(1), m.height.max(1)))
    }

    fn tweak_motion(&mut self, id: ClipId, m: Motion) {
        if self.mo.before.is_none() {
            self.mo.before = Some(self.project.timeline.clone());
        }
        let batch_ids: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
            self.tracks.multi.clone()
        } else {
            vec![id]
        };
        let mut changed = false;
        for cid in batch_ids {
            if let Some(slot) = self.project.timeline.motion_mut(cid) {
                *slot = m.clone();
                changed = true;
            }
        }
        if changed {
            self.rev += 1;
            self.dirty = true;
        }
    }

    pub(crate) fn motion_edit_pending(&self) -> bool {
        self.mo.before.is_some()
    }

    pub(crate) fn settle_motion_edits(&mut self, ctx: &egui::Context) {
        if self.mo.before.is_some() && !ctx.is_using_pointer() && !ctx.wants_keyboard_input() {
            let before = self.mo.before.take().unwrap();
            if before != self.project.timeline {
                self.history.record_named(before, "Changed the motion");
                self.status = "Changed the motion".into();
            }
        }
    }

    /// The box the clip's picture fills in the viewer, at the playhead:
    /// (centre, half size before turning, angle in radians).
    pub(crate) fn motion_box(&self, id: ClipId, canvas: Rect) -> Option<(Pos2, Vec2, f32, Transform)> {
        let (start, _) = self.clip_span(id)?;
        let m = self.project.timeline.motion(id)?;
        let t = m.at((self.playhead - start).secs());
        let f = self.project.format();
        let (sw, sh) = self.source_size(id);
        let (fw, fh) = retrocut_playback::decode::fit_inside(sw, sh, (f.width, f.height));
        let k = canvas.width() / f.width.max(1) as f32;
        let [cl, ct, cr, cb] = t.crop;
        let half = Vec2::new(fw as f32 * (1.0 - cl - cr), fh as f32 * (1.0 - ct - cb) * t.stretch) * k * t.scale / 2.0;
        let c = canvas.center() + Vec2::new(t.pos[0] * canvas.width(), t.pos[1] * canvas.height());
        Some((c, half, t.rotation.to_radians(), t))
    }

    /// On the Motion page: the clip's box over the viewer, with handles to
    /// move it (drag inside), size it (corner) and turn it (top dot).
    pub(crate) fn motion_on_canvas(&mut self, ui: &mut egui::Ui) {
        let (Some(canvas), Some(id)) = (self.mo.canvas, self.motion_target()) else { return };
        let Some((c, half, angle, t)) = self.motion_box(id, canvas) else { return };
        let rot = |v: Vec2| Vec2::new(v.x * angle.cos() - v.y * angle.sin(), v.x * angle.sin() + v.y * angle.cos());
        let corners: Vec<Pos2> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(x, y)| c + rot(Vec2::new(half.x * x, half.y * y))).collect();
        let p = ui.painter().with_clip_rect(canvas.expand(40.0));
        let mut outline = corners.clone();
        outline.push(corners[0]);
        p.add(egui::Shape::line(outline, Stroke::new(1.5_f32, accent())));
        let turn_at = c + rot(Vec2::new(0.0, -half.y - 22.0));
        p.line_segment([c + rot(Vec2::new(0.0, -half.y)), turn_at], Stroke::new(1.0_f32, accent()));
        for &corner_pt in &corners {
            p.circle(corner_pt, 6.0, Color32::WHITE, Stroke::new(1.0_f32, Color32::BLACK));
        }
        p.circle(turn_at, 6.0, accent(), Stroke::new(1.0_f32, Color32::BLACK));
        p.circle(c, 3.0, accent(), Stroke::NONE);

        let turn = ui.interact(Rect::from_center_size(turn_at, Vec2::splat(18.0)), ui.id().with("mo-turn"), Sense::drag());
        let corner_resps: Vec<_> = corners
            .iter()
            .enumerate()
            .map(|(i, &pt)| ui.interact(Rect::from_center_size(pt, Vec2::splat(18.0)), ui.id().with(("mo-size", i)), Sense::drag()))
            .collect();
        let body = ui.interact(Rect::from_center_size(c, (half * 2.0).abs().max(Vec2::splat(20.0))).intersect(canvas.expand(40.0)), ui.id().with("mo-body"), Sense::drag());
        if turn.drag_started() && self.mo.drag.is_none() {
            self.mo.drag = Some(Handle::Turn);
        }
        for r in &corner_resps {
            if r.drag_started() && self.mo.drag.is_none() {
                self.mo.drag = Some(Handle::Size);
            }
        }
        if body.drag_started() && self.mo.drag.is_none() {
            self.mo.drag = Some(Handle::Move);
        }
        let mut v = t;
        // Snapping (N toggles it, hold Alt to skip it for one drag): the box
        // lines up with the frame's centre and edges, and sizes to fill it.
        let snapping = !self.tracks.snap_off && !ui.input(|i| i.modifiers.alt);
        const SNAP_PX: f32 = 8.0;
        let mut guides_x: Vec<f32> = Vec::new();
        let mut guides_y: Vec<f32> = Vec::new();
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let any_size_dragged = corner_resps.iter().any(|r| r.dragged());
        match (self.mo.drag, pointer) {
            (Some(Handle::Size), Some(q)) if any_size_dragged => {
                let base = (half / t.scale.max(0.01)).length().max(1.0);
                v.scale = ((q - c).length() / base).clamp(0.02, 5.0);
                if snapping {
                    // Sizes that matter: as imported, filling the frame's width, filling its height.
                    let unit = half / t.scale.max(0.01);
                    let upright = (t.rotation / 360.0 - (t.rotation / 360.0).round()).abs() < 0.001;
                    let mut options = vec![(1.0_f32, 0u8)];
                    if upright {
                        options.push((canvas.width() / 2.0 / unit.x.max(1.0), 1));
                        options.push((canvas.height() / 2.0 / unit.y.max(1.0), 2));
                    }
                    if let Some((s, kind)) = options.into_iter().filter(|(s, _)| (v.scale - s).abs() * base <= SNAP_PX).min_by(|a, b| (v.scale - a.0).abs().total_cmp(&(v.scale - b.0).abs())) {
                        v.scale = s;
                        match kind {
                            1 => guides_x.extend([canvas.left(), canvas.right()]),
                            2 => guides_y.extend([canvas.top(), canvas.bottom()]),
                            _ => {}
                        }
                    }
                }
            }
            (Some(Handle::Move), _) if body.dragged() && !any_size_dragged => {
                let d = body.drag_delta();
                v.pos = [v.pos[0] + d.x / canvas.width(), v.pos[1] + d.y / canvas.height()];
                if snapping {
                    let (sin, cos) = (angle.sin().abs(), angle.cos().abs());
                    let ext = Vec2::new(cos * half.x + sin * half.y, sin * half.x + cos * half.y);
                    let centre = canvas.center() + Vec2::new(v.pos[0] * canvas.width(), v.pos[1] * canvas.height());
                    // (how far the box is from the line, the line)
                    let pick = |options: [(f32, f32); 3]| options.into_iter().filter(|(off, _)| off.abs() <= SNAP_PX).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
                    if let Some((off, line)) = pick([
                        (canvas.left() - (centre.x - ext.x), canvas.left()),
                        (canvas.right() - (centre.x + ext.x), canvas.right()),
                        (canvas.center().x - centre.x, canvas.center().x),
                    ]) {
                        v.pos[0] += off / canvas.width();
                        guides_x.push(line);
                    }
                    if let Some((off, line)) = pick([
                        (canvas.top() - (centre.y - ext.y), canvas.top()),
                        (canvas.bottom() - (centre.y + ext.y), canvas.bottom()),
                        (canvas.center().y - centre.y, canvas.center().y),
                    ]) {
                        v.pos[1] += off / canvas.height();
                        guides_y.push(line);
                    }
                }
            }
            (Some(Handle::Turn), Some(q)) if turn.dragged() => {
                let d = q - c;
                let mut deg = d.x.atan2(-d.y).to_degrees();
                if ui.input(|i| i.modifiers.shift) {
                    deg = (deg / 15.0).round() * 15.0;
                }
                // Keep whole turns already dialled in.
                let turns = (t.rotation / 360.0).round() * 360.0;
                v.rotation = turns + deg;
            }
            _ => {}
        }
        if !body.dragged() && !any_size_dragged && !turn.dragged() {
            self.mo.drag = None;
        }
        let guide = Stroke::new(1.5_f32, Color32::from_rgb(255, 214, 0));
        for x in guides_x {
            p.line_segment([Pos2::new(x, canvas.top()), Pos2::new(x, canvas.bottom())], guide);
        }
        for y in guides_y {
            p.line_segment([Pos2::new(canvas.left(), y), Pos2::new(canvas.right(), y)], guide);
        }
        body.on_hover_cursor(egui::CursorIcon::Move);
        for (i, r) in corner_resps.into_iter().enumerate() {
            let icon = if i == 0 || i == 2 {
                egui::CursorIcon::ResizeNwSe
            } else {
                egui::CursorIcon::ResizeNeSw
            };
            r.on_hover_cursor(icon);
        }
        turn.on_hover_cursor(egui::CursorIcon::Grab);
        if v != t {
            self.set_transform(id, v, ui.ctx());
        }
    }

    /// Change the clip's picture at the playhead (a keyframe when animated).
    fn set_transform(&mut self, id: ClipId, v: Transform, ctx: &egui::Context) {
        let Some((start, len)) = self.clip_span(id) else { return };
        let Some(mut m) = self.project.timeline.motion(id).cloned() else { return };
        let local = (self.playhead - start).max(Time::ZERO).min(len);
        m.set_at(local, v);
        self.preview_motion_drag(ctx, id, v);
        self.tweak_motion(id, m);
    }

    /// The Motion page's panel: the selected clip's (or the one under the
    /// playhead's) motion sections, all open.
    /// After Effects-style keyframe dope sheet for `Page::Motion`, replacing
    /// the traditional clip/audio timeline so you can focus purely on ◆ keys.
    pub(crate) fn motion_dope_sheet(&mut self, ui: &mut egui::Ui) {
        let head = crate::strip(ui, crate::theme::HEADER_H, BG2);
        crate::theme::panel_title(ui.painter(), head, "Motion & FX Keyframe Dope Sheet");
        let Some(id) = self.motion_target() else {
            egui::Frame::new().inner_margin(16.0).show(ui, |ui| {
                ui.label(egui::RichText::new("Select a video clip or move the playhead over one to animate its keyframes here (audio & cuts are locked in Motion view).").color(DIM));
            });
            return;
        };
        let (Some((start, len)), Some(old)) = (self.clip_span(id), self.project.timeline.motion(id).cloned()) else {
            return;
        };
        let clip_name = self.project.timeline.clips.iter().find(|c| c.id == id).map(|c| c.name.clone())
            .or_else(|| self.project.timeline.connected.iter().find(|c| c.id == id).map(|c| c.name.clone()))
            .unwrap_or_else(|| "Clip".into());
        let local = (self.playhead - start).max(Time::ZERO).min(len);
        let dur_s = len.secs().max(0.05) as f32;

        let mut m = old.clone();
        let mut effects = self.project.timeline.effects(id).cloned().unwrap_or_default();
        let mut changed = false;
        let mut fx_changed = false;
        let mut seek_to: Option<Time> = None;

        egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(format!("Clip: {clip_name}")).strong().color(TEXT));
                ui.label(egui::RichText::new(format!("({:.2}s · playhead {:.2}s)", dur_s, local.secs())).small().color(DIM));
                ui.separator();
                if ui.button("+ Keyframe at Playhead").clicked() {
                    let val = m.at(local.secs());
                    if let Some(existing) = m.keys.iter_mut().find(|k| (k.at.secs() - local.secs()).abs() < 0.03) {
                        existing.value = val;
                    } else {
                        m.keys.push(retrocut_core::motion::Keyframe { at: local, value: val, ease: Default::default() });
                        m.keys.sort_by(|a, b| a.at.cmp(&b.at));
                    }
                    changed = true;
                }
                let smooth = m.keys.len() > 1 && m.keys.iter().all(|k| k.ease == Ease::SMOOTH);
                if ui
                    .add_enabled(m.keys.len() > 1 && !smooth, egui::Button::new("Ease"))
                    .on_hover_text(if smooth { "Already smooth" } else { "Smooth every keyframe: a soft start and a soft landing between each keyframe and the next (E on the timeline)" })
                    .clicked()
                {
                    for k in m.keys.iter_mut() {
                        k.ease = Ease::SMOOTH;
                    }
                    changed = true;
                }
                if ui.add_enabled(!m.keys.is_empty(), egui::Button::new("Clear All Keys")).clicked() {
                    m.base = m.at(local.secs());
                    m.keys.clear();
                    changed = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new("Click a diamond to jump · Drag to retime · Right-click to delete").small().color(DIM));
                });
            });
            ui.add_space(4.0);

            let label_w = 152.0;
            let ruler_h = 22.0;
            let row_h = 24.0;
            let rows: [(&str, fn(&retrocut_core::motion::Transform, &retrocut_core::motion::Transform) -> bool); 6] = [
                ("All Keyframes", |_, _| true),
                ("Position (X, Y)", |a, b| a.pos != b.pos),
                ("Scale & Stretch", |a, b| a.scale != b.scale || a.stretch != b.stretch),
                ("Rotation", |a, b| a.rotation != b.rotation),
                ("Opacity", |a, b| a.opacity != b.opacity),
                ("Crop", |a, b| a.crop != b.crop),
            ];
            let fx_rows: Vec<usize> = effects.iter().enumerate().filter(|(_, e)| e.supports_keys()).map(|(i, _)| i).collect();
            let total_h = ruler_h + (rows.len() + fx_rows.len()) as f32 * row_h + 6.0;
            egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
                let avail_w = ui.available_width().max(260.0);
                let (area_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, total_h), egui::Sense::hover());
                let lane_left = area_rect.left() + label_w;
                let lane_w = (area_rect.right() - lane_left - 12.0).max(80.0);
                let x_of = |secs: f32| lane_left + (secs / dur_s).clamp(0.0, 1.0) * lane_w;
                let secs_of = |x: f32| ((x - lane_left) / lane_w).clamp(0.0, 1.0) * dur_s;

                // Ruler scrubbing
                let ruler_rect = Rect::from_min_size(Pos2::new(lane_left, area_rect.top()), Vec2::new(lane_w, ruler_h));
                let scrub = ui.interact(ruler_rect, ui.id().with("dope-ruler"), egui::Sense::click_and_drag());
                if scrub.clicked() || scrub.dragged() {
                    if let Some(pos) = scrub.interact_pointer_pos() {
                        seek_to = Some(start + Time::from_secs(secs_of(pos.x) as f64));
                    }
                }

                let p = ui.painter();
                p.rect_filled(area_rect, 4.0, BG1);
                p.rect_filled(ruler_rect, 2.0, BG2);
                let ticks = 8;
                for ti in 0..=ticks {
                    let frac = ti as f32 / ticks as f32;
                    let tx = lane_left + frac * lane_w;
                    p.line_segment([Pos2::new(tx, ruler_rect.bottom() - 6.0), Pos2::new(tx, ruler_rect.bottom())], Stroke::new(1.0_f32, LINE));
                    p.text(Pos2::new(tx + 2.0, ruler_rect.top() + 3.0), Align2::LEFT_TOP, format!("{:.1}s", frac * dur_s), FontId::monospace(9.5), DIM);
                }

                // Rows + diamonds
                let def = retrocut_core::motion::Transform::default();
                for (ri, (rlabel, _diff_fn)) in rows.iter().enumerate() {
                    let ry = area_rect.top() + ruler_h + ri as f32 * row_h;
                    let row_rect = Rect::from_min_size(Pos2::new(area_rect.left(), ry), Vec2::new(area_rect.width(), row_h));
                    let bg = if ri % 2 == 0 { BG0 } else { BG1 };
                    p.rect_filled(row_rect, 0.0, bg);
                    p.line_segment([Pos2::new(area_rect.left(), row_rect.bottom()), Pos2::new(area_rect.right(), row_rect.bottom())], Stroke::new(1.0_f32, LINE));
                    p.text(
                        Pos2::new(area_rect.left() + 8.0, row_rect.center().y),
                        Align2::LEFT_CENTER,
                        *rlabel,
                        FontId::proportional(if ri == 0 { 11.5 } else { 11.0 }),
                        if ri == 0 { TEXT } else { DIM },
                    );
                    let _ = def;
                }
                for (fi, &fx_idx) in fx_rows.iter().enumerate() {
                    let ri = rows.len() + fi;
                    let ry = area_rect.top() + ruler_h + ri as f32 * row_h;
                    let row_rect = Rect::from_min_size(Pos2::new(area_rect.left(), ry), Vec2::new(area_rect.width(), row_h));
                    let bg = if ri % 2 == 0 { BG0 } else { BG1 };
                    p.rect_filled(row_rect, 0.0, bg);
                    p.line_segment([Pos2::new(area_rect.left(), row_rect.bottom()), Pos2::new(area_rect.right(), row_rect.bottom())], Stroke::new(1.0_f32, LINE));
                    let fx = &effects[fx_idx];
                    let has_keys = !fx.keys.is_empty();
                    p.text(
                        Pos2::new(area_rect.left() + 8.0, row_rect.center().y),
                        Align2::LEFT_CENTER,
                        format!("FX · {}", fx.name()),
                        FontId::proportional(11.0),
                        if has_keys { Color32::from_rgb(196, 152, 255) } else { DIM },
                    );
                }

                // Draw & interact with diamonds on the All Keyframes row and property rows
                let mut del_idx: Option<usize> = None;
                let mut drag_move: Option<(usize, f64)> = None;
                for (ki, key) in m.keys.iter().enumerate() {
                    let kx = x_of(key.at.secs() as f32);
                    let at_ph = (key.at.secs() - local.secs()).abs() < 0.04;
                    let col = if at_ph { Color32::from_rgb(255, 215, 90) } else { accent() };
                    for ri in 0..rows.len() {
                        let show = ri == 0
                            || (ri == 1 && (key.value.pos != def.pos || m.keys.iter().any(|o| o.value.pos != key.value.pos)))
                            || (ri == 2 && (key.value.scale != def.scale || key.value.stretch != def.stretch || m.keys.iter().any(|o| o.value.scale != key.value.scale)))
                            || (ri == 3 && (key.value.rotation != def.rotation || m.keys.iter().any(|o| o.value.rotation != key.value.rotation)))
                            || (ri == 4 && (key.value.opacity != def.opacity || m.keys.iter().any(|o| o.value.opacity != key.value.opacity)))
                            || (ri == 5 && (key.value.crop != def.crop || m.keys.iter().any(|o| o.value.crop != key.value.crop)));
                        if !show {
                            continue;
                        }
                        let cy = area_rect.top() + ruler_h + ri as f32 * row_h + row_h * 0.5;
                        let r = if ri == 0 { 6.5 } else { 5.0 };
                        let drect = Rect::from_center_size(Pos2::new(kx, cy), Vec2::splat(r * 2.4));
                        let resp = ui.interact(drect, ui.id().with(("dope-k", ki, ri)), egui::Sense::click_and_drag());
                        if resp.clicked() {
                            seek_to = Some(start + key.at);
                        }
                        if resp.secondary_clicked() {
                            del_idx = Some(ki);
                        }
                        if resp.dragged() {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                drag_move = Some((ki, secs_of(pos.x) as f64));
                            }
                        }
                        resp.on_hover_text(format!(
                            "Keyframe at {:.2}s ({})\nPos: ({:.2}, {:.2}) · Scale: {:.2} · Rot: {:.1}° · Opacity: {:.0}%\nClick to jump · Drag to retime · Right-click to delete",
                            key.at.secs(),
                            key.ease.name(),
                            key.value.pos[0],
                            key.value.pos[1],
                            key.value.scale,
                            key.value.rotation,
                            key.value.opacity * 100.0
                        ));
                        p.add(egui::Shape::convex_polygon(
                            vec![
                                Pos2::new(kx, cy - r),
                                Pos2::new(kx + r, cy),
                                Pos2::new(kx, cy + r),
                                Pos2::new(kx - r, cy),
                            ],
                            col,
                            Stroke::new(1.0_f32, Color32::BLACK),
                        ));
                    }
                }
                if let Some(i) = del_idx {
                    if i < m.keys.len() {
                        m.keys.remove(i);
                        changed = true;
                    }
                } else if let Some((i, ns)) = drag_move {
                    if let Some(k) = m.keys.get_mut(i) {
                        k.at = Time::from_secs(ns);
                        m.keys.sort_by(|a, b| a.at.cmp(&b.at));
                        changed = true;
                    }
                }

                // Draw & interact with FX keyframe diamonds on FX rows + All Keyframes summary row
                let mut fx_del: Option<(usize, usize)> = None;
                let mut fx_drag: Option<(usize, usize, f64)> = None;
                for (fi, &fx_idx) in fx_rows.iter().enumerate() {
                    let ri = rows.len() + fi;
                    let cy = area_rect.top() + ruler_h + ri as f32 * row_h + row_h * 0.5;
                    let summary_cy = area_rect.top() + ruler_h + row_h * 0.5;
                    let fx = &effects[fx_idx];
                    for (ki, key) in fx.keys.iter().enumerate() {
                        let kx = x_of(key.at.secs() as f32);
                        let at_ph = (key.at.secs() - local.secs()).abs() < 0.04;
                        let col = if at_ph { Color32::from_rgb(255, 215, 90) } else { Color32::from_rgb(168, 120, 240) };
                        for (draw_cy, r, tag) in [(summary_cy, 5.0_f32, 0usize), (cy, 5.5_f32, 1usize)] {
                            let drect = Rect::from_center_size(Pos2::new(kx, draw_cy), Vec2::splat(r * 2.4));
                            let resp = ui.interact(drect, ui.id().with(("dope-fx", fx_idx, ki, tag)), egui::Sense::click_and_drag());
                            if resp.clicked() {
                                seek_to = Some(start + key.at);
                            }
                            if resp.secondary_clicked() {
                                fx_del = Some((fx_idx, ki));
                            }
                            if resp.dragged() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    fx_drag = Some((fx_idx, ki, secs_of(pos.x) as f64));
                                }
                            }
                            resp.on_hover_text(format!(
                                "{} · {:.0}% ({})\n{:.2}s · Click to jump · Drag to retime · Right-click to delete",
                                fx.name(),
                                key.amount * 100.0,
                                key.ease.name(),
                                key.at.secs()
                            ));
                            p.add(egui::Shape::convex_polygon(
                                vec![
                                    Pos2::new(kx, draw_cy - r),
                                    Pos2::new(kx + r, draw_cy),
                                    Pos2::new(kx, draw_cy + r),
                                    Pos2::new(kx - r, draw_cy),
                                ],
                                col,
                                Stroke::new(1.0_f32, Color32::BLACK),
                            ));
                        }
                    }
                }
                if let Some((fi, ki)) = fx_del {
                    if let Some(fx) = effects.get_mut(fi) {
                        if ki < fx.keys.len() {
                            let at = fx.keys[ki].at;
                            fx.remove_key(at);
                            fx_changed = true;
                        }
                    }
                } else if let Some((fi, ki, ns)) = fx_drag {
                    if let Some(fx) = effects.get_mut(fi) {
                        if let Some(k) = fx.keys.get_mut(ki) {
                            k.at = Time::from_secs(ns);
                            fx.keys.sort_by_key(|k| k.at);
                            fx_changed = true;
                        }
                    }
                }

                // Playhead vertical line
                let px = x_of(local.secs() as f32);
                p.line_segment([Pos2::new(px, area_rect.top()), Pos2::new(px, area_rect.bottom())], Stroke::new(1.5_f32, PLAYHEAD));
            });
        });

        if changed {
            self.edit("Edited motion keyframes", |t| {
                if let Some(target_m) = t.motion_mut(id) {
                    *target_m = m;
                }
                Ok(())
            });
        }
        if fx_changed {
            self.edit("Edited effect keyframes", |t| {
                if let Some(list) = t.effects_mut(id) {
                    *list = effects;
                }
                Ok(())
            });
        }
        if let Some(t) = seek_to {
            self.playhead = t;
            self.rev += 1;
        }
    }

    pub(crate) fn motion_inspector(&mut self, ui: &mut egui::Ui) {
        let head = crate::strip(ui, crate::theme::HEADER_H, BG2);
        let target = self.motion_target();
        let name = target.map(|id| {
            let tl = &self.project.timeline;
            tl.clips.iter().find(|c| c.id == id).map(|c| c.name.clone()).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.name.clone())).unwrap_or_default()
        });
        crate::theme::panel_title(ui.painter(), head, name.as_ref().map_or("Motion".into(), |n| format!("Motion  ·  {n}")));
        let Some(id) = target.filter(|id| self.clip_span(*id).is_some()) else {
            egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new("Click a video clip on the timeline (or move the playhead over one) to move, size, turn or animate it. Clips on V2 with motion sit on top of the main picture: picture in picture.").color(DIM)).wrap());
            });
            return;
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.motion_sections(ui, id, true);
                if self.project.timeline.effects(id).is_some_and(|l| !l.is_empty()) {
                    ui.add_space(4.0);
                    self.effects_sections(ui, id);
                }
            });
        });
    }

    /// A clip's motion as folding sections, for the Inspector's Video tab and
    /// the Motion page. Changes are made at the playhead.
    pub(crate) fn motion_sections(&mut self, ui: &mut egui::Ui, id: ClipId, on_page: bool) {
        let (Some((start, len)), Some(old)) = (self.clip_span(id), self.project.timeline.motion(id).cloned()) else { return };
        if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
            ui.label(egui::RichText::new(format!("📐 Transforming {} selected clips together", self.tracks.multi.len())).small().color(accent()));
            ui.add_space(4.0);
        }
        let local = (self.playhead - start).max(Time::ZERO).min(len);
        let scope = if on_page { "motion-page" } else { "inspector-video" };
        let mut m = old.clone();
        let mut seek: Option<Time> = None;
        for (i, part) in MotionPart::ALL.into_iter().enumerate() {
            let open = crate::inspector_ui::starts_open(on_page, i);
            let differs = part.differs(&m);
            let reset = crate::inspector_ui::section(ui, scope, part.title(), open, Some(differs), |ui| match part {
                MotionPart::Transform => motion_transform(ui, &mut m, local, on_page),
                MotionPart::Crop => motion_crop(ui, &mut m, local),
                MotionPart::Opacity => motion_opacity(ui, &mut m, local),
                MotionPart::Animation => seek = motion_animation(ui, &mut m, local, len),
            });
            if reset {
                let now = m.at(local.secs());
                part.reset(&mut m, now);
            }
        }
        let border_batch: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
            self.tracks.multi.clone()
        } else {
            vec![id]
        };
        let cur_border = self
            .project
            .timeline
            .effects(id)
            .and_then(|fx| fx.iter().find(|e| e.on && e.kind == "sticker_border"))
            .map(|e| e.colour.unwrap_or([255, 255, 255]));
        let mut set_border: Option<Option<[u8; 3]>> = None;
        let reset_border = crate::inspector_ui::section(ui, scope, "PiP Border", false, Some(cur_border.is_some()), |ui| {
            crate::theme::prop_row(ui, "Colour", cur_border.is_some(), |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.selectable_label(cur_border.is_none(), "None").clicked() {
                        set_border = Some(None);
                    }
                    for (label, col) in [("White", [255u8, 255, 255]), ("Gold", [255, 210, 64]), ("Cyan Y2K", [64, 224, 255])] {
                        let resp = ui.selectable_label(cur_border == Some(col), format!("     {label}"));
                        let r = resp.rect;
                        ui.painter().circle_filled(egui::pos2(r.left() + 10.0, r.center().y), 4.5, egui::Color32::from_rgb(col[0], col[1], col[2]));
                        if resp.clicked() {
                            set_border = Some(Some(col));
                        }
                    }
                });
            });
        });
        if reset_border {
            set_border = Some(None);
        }
        if let Some(choice) = set_border {
            if choice != cur_border {
                let label = if choice.is_some() { "Set PiP border" } else { "Removed PiP border" };
                let _ = self.edit(label, |t| {
                    for &cid in &border_batch {
                        if let Some(fx) = t.effects_mut(cid) {
                            match choice {
                                None => fx.retain(|e| e.kind != "sticker_border"),
                                Some(col) => {
                                    if let Some(existing) = fx.iter_mut().find(|e| e.kind == "sticker_border") {
                                        existing.on = true;
                                        existing.amount = existing.amount.max(0.45);
                                        existing.colour = Some(col);
                                    } else {
                                        fx.push(retrocut_core::Effect { kind: "sticker_border".into(), amount: 0.45, on: true, colour: Some(col), ..Default::default() });
                                    }
                                }
                            }
                        }
                    }
                    Ok(())
                });
            }
        }
        self.clip_speed_and_duration_section(ui, id, len, scope);
        ui.add_space(6.0);
        let size_id = egui::Id::new("auto_frame_size");
        let mut size: crate::footage_fix::DeviceSize = ui.ctx().data_mut(|d| *d.get_temp_mut_or_default(size_id));
        ui.horizontal(|ui| {
            if ui.button("Auto-frame").on_hover_text("Follow the phone, 3DS or Switch with slow, gentle position keyframes so it stays in the middle. Undo puts it back.").clicked() {
                self.auto_frame_clips(id, ui.ctx(), size);
            }
            egui::ComboBox::from_id_salt("auto_frame_size_pick")
                .selected_text(format!("Device size: {}", size.label()))
                .show_ui(ui, |ui| {
                    for s in crate::footage_fix::DeviceSize::ALL {
                        ui.selectable_value(&mut size, s, s.label());
                    }
                })
                .response
                .on_hover_text("How big the device ends up in the frame. Small, Medium and Large zoom so it fills about half, 56% or two thirds of the height; on a 9:16 video it never goes under the Shorts buttons on the right. Keep zoom leaves the zoom alone.");
        });
        ui.ctx().data_mut(|d| d.insert_temp(size_id, size));
        if ui.add_enabled(!m.is_identity(), egui::Button::new("Reset motion")).on_hover_text("Put every part of the clip's motion back").clicked() {
            m = Motion::default();
        }
        if m != old {
            self.preview_motion_drag(ui.ctx(), id, m.at(local.secs()));
            self.tweak_motion(id, m);
        }
        if let Some(at) = seek {
            self.seek(start + at);
        }
    }

    fn clip_speed_and_duration_section(&mut self, ui: &mut egui::Ui, id: ClipId, len: Time, scope: &str) {
        let batch_ids: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
            self.tracks.multi.clone()
        } else {
            vec![id]
        };
        let media_id = self
            .project
            .timeline
            .clips
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.media)
            .or_else(|| self.project.timeline.connected.iter().find(|c| c.id == id).map(|c| c.media));
        let media_item = media_id.and_then(|mid| self.project.media(mid)).cloned();
        let bg = media_item.as_ref().and_then(|m| retrocut_media::background::parse(&m.path));
        let raw_speed = self
            .project
            .timeline
            .effects(id)
            .and_then(|fx| fx.iter().find(|e| e.on && e.kind == "speed"))
            .map_or(1.0_f32, |e| e.amount);
        let cur_speed = if raw_speed < 0.0 {
            raw_speed.clamp(-8.0, -0.1)
        } else {
            raw_speed.clamp(0.1, 8.0)
        };
        let differs = (cur_speed - 1.0).abs() > 0.01;
        let mut new_dur_secs = len.secs();
        let mut dur_changed = false;
        let mut dur_scale: Option<f64> = None;
        let mut new_speed = cur_speed;
        let mut speed_changed = false;
        let mut new_bg: Option<retrocut_media::background::Background> = None;

        let reset = crate::inspector_ui::section(ui, scope, "Speed & Retime", true, Some(differs), |ui| {
            if batch_ids.len() > 1 {
                ui.label(egui::RichText::new(format!("⚡ Editing {} selected clips together", batch_ids.len())).small().color(accent()));
            }
            // DaVinci-style Retime controls for all video/animated clips
            let is_still = media_item.as_ref().is_some_and(|m| m.still) && bg.is_none();
            if !is_still {
                let mut rev = new_speed < 0.0;
                let mut abs_pct = new_speed.abs() * 100.0;
                crate::theme::prop_row(ui, "Speed", (new_speed - 1.0).abs() > 0.01, |ui| {
                    if ui.add(egui::Slider::new(&mut abs_pct, 10.0..=800.0).logarithmic(true).suffix(" %").max_decimals(0)).changed() {
                        let mag = (abs_pct / 100.0).clamp(0.1, 8.0);
                        new_speed = if rev { -mag } else { mag };
                        speed_changed = true;
                    }
                });
                crate::theme::prop_row(ui, "Direction", rev, |ui| {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(!rev, "▶ Forward").clicked() && rev {
                            new_speed = new_speed.abs();
                            speed_changed = true;
                        }
                        if ui.selectable_label(rev, "◀ Reverse").clicked() && !rev {
                            new_speed = -new_speed.abs();
                            speed_changed = true;
                        }
                    });
                });
                crate::theme::prop_row(ui, "Retime", false, |ui| {
                    ui.menu_button("Choose speed", |ui| {
                        for (label, mult, tip) in [
                            ("0.25×", 0.25_f32, "Snail slow-motion (25%)"),
                            ("0.5×", 0.5, "Half speed (50%)"),
                            ("1×", 1.0, "Normal speed (100%)"),
                            ("2×", 2.0, "Double speed (200%)"),
                            ("4×", 4.0, "Fast-forward (400%)"),
                            ("8×", 8.0, "Turbo (800%)"),
                        ] {
                            let signed = if new_speed < 0.0 && mult != 1.0 { -mult } else { mult };
                            if ui.selectable_label((new_speed - signed).abs() < 0.03, label).on_hover_text(tip).clicked() {
                                new_speed = signed;
                                speed_changed = true;
                            }
                        }
                    });
                });
            }
            crate::theme::prop_row(ui, "Duration", false, |ui| {
                let max_s = media_item.as_ref().map_or(3600.0, |m| Self::media_len(m).secs());
                let resp = crate::theme::wide_drag(
                    ui,
                    egui::DragValue::new(&mut new_dur_secs)
                        .range(0.2..=max_s.max(0.2))
                        .speed(0.1)
                        .custom_formatter(|v, _| {
                            let m = (v / 60.0).floor();
                            format!("{:.0}:{:05.2}", m, v - m * 60.0)
                        })
                        .custom_parser(|s| {
                            let s = s.trim().trim_end_matches('s');
                            match s.split_once(':') {
                                Some((m, sec)) => Some(m.trim().parse::<f64>().ok()? * 60.0 + sec.trim().parse::<f64>().ok()?),
                                None => s.parse::<f64>().ok(),
                            }
                        }),
                );
                if resp.changed() {
                    dur_changed = true;
                }
            });
            crate::theme::prop_row(ui, "Quick length", false, |ui| {
                ui.menu_button("Set length", |ui| {
                    for secs in [1.0, 2.0, 3.0, 5.0, 10.0, 30.0] {
                        if ui.small_button(format!("{secs:.0}s")).clicked() {
                            new_dur_secs = secs;
                            dur_changed = true;
                        }
                    }
                    if ui.small_button("÷2").on_hover_text("Halve clip duration (2× faster pacing)").clicked() {
                        dur_scale = Some(0.5);
                    }
                    if ui.small_button("×2").on_hover_text("Double clip duration (0.5× slower pacing)").clicked() {
                        dur_scale = Some(2.0);
                    }
                });
            });
            crate::theme::prop_row(ui, "Freeze hold", false, |ui| {
                ui.menu_button("Insert hold", |ui| {
                    for secs in [1.0_f64, 2.0, 4.0] {
                        let label = if (secs - 2.0).abs() < 0.01 { "2s (F)".to_string() } else { format!("{secs:.0}s") };
                        if ui.small_button(label).on_hover_text("Freeze the current playhead frame and insert a hold clip into the timeline").clicked() {
                            self.freeze_frame_for_clip(Some(id), self.playhead, secs);
                        }
                    }
                });
            });
            if let Some(cur_bg) = bg {
                match cur_bg {
                    retrocut_media::background::Background::AntonRetro { size } => {
                        let mut s = size;
                        crate::theme::prop_row(ui, "Pattern size", s != retrocut_media::background::DEFAULT_SIZE, |ui| {
                            if ui.add(egui::Slider::new(&mut s, 400..=3000).suffix(" px")).changed() {
                                new_bg = Some(retrocut_media::background::Background::AntonRetro { size: s });
                            }
                        });
                    }
                    retrocut_media::background::Background::CrumpledPaper { moving } => {
                        crate::theme::prop_row(ui, "Animation", false, |ui| {
                            let mut mv = moving;
                            if ui.checkbox(&mut mv, "Animated stop-motion").changed() {
                                new_bg = Some(retrocut_media::background::Background::CrumpledPaper { moving: mv });
                            }
                        });
                    }
                    retrocut_media::background::Background::Wood { moving } => {
                        crate::theme::prop_row(ui, "Animation", false, |ui| {
                            let mut mv = moving;
                            if ui.checkbox(&mut mv, "Drifting camera").changed() {
                                new_bg = Some(retrocut_media::background::Background::Wood { moving: mv });
                            }
                        });
                    }
                    retrocut_media::background::Background::Starburst { preset, moving } => {
                        crate::theme::prop_row(ui, "Animation", false, |ui| {
                            let mut mv = moving;
                            if ui.checkbox(&mut mv, "Spinning rays").changed() {
                                new_bg = Some(retrocut_media::background::Background::Starburst { preset, moving: mv });
                            }
                        });
                    }
                    retrocut_media::background::Background::Gradient { preset, moving } => {
                        crate::theme::prop_row(ui, "Animation", false, |ui| {
                            let mut mv = moving;
                            if ui.checkbox(&mut mv, "Drifting gradient").changed() {
                                new_bg = Some(retrocut_media::background::Background::Gradient { preset, moving: mv });
                            }
                        });
                    }
                    _ => {}
                }
            }
        });
        if reset {
            new_speed = 1.0;
            speed_changed = true;
        }
        if dur_changed || dur_scale.is_some() {
            let mut edits: Vec<(ClipId, bool, Time, Time)> = Vec::new();
            for &cid in &batch_ids {
                if let Some(c) = self.project.timeline.clips.iter().find(|c| c.id == cid) {
                    let avail = (c.media_duration - c.source_in).secs().max(0.2);
                    let target = if let Some(mult) = dur_scale {
                        (c.duration.secs() * mult).clamp(0.2, avail)
                    } else {
                        new_dur_secs.clamp(0.2, avail)
                    };
                    let delta = Time::from_secs(target) - c.duration;
                    if delta.secs().abs() > 0.005 {
                        edits.push((cid, true, delta, c.media_duration));
                    }
                } else if let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == cid) {
                    let max_len = self.project.media(c.media).map_or(Time::from_secs(3600.0), Self::media_len);
                    let avail = (max_len - c.source_in).secs().max(0.2);
                    let target = if let Some(mult) = dur_scale {
                        (c.duration.secs() * mult).clamp(0.2, avail)
                    } else {
                        new_dur_secs.clamp(0.2, avail)
                    };
                    let delta = Time::from_secs(target) - c.duration;
                    if delta.secs().abs() > 0.005 {
                        edits.push((cid, false, delta, max_len));
                    }
                }
            }
            if !edits.is_empty() {
                let label = if edits.len() > 1 {
                    format!("Changed duration of {} clips", edits.len())
                } else {
                    "Changed clip duration".into()
                };
                let _ = self.edit(&label, |t| {
                    for &(cid, is_main, delta, max_len) in &edits {
                        if is_main {
                            let _ = t.trim_end(cid, delta);
                        } else {
                            let _ = t.trim_connected_end(cid, delta, max_len);
                        }
                    }
                    Ok(())
                });
            }
        }
        if speed_changed {
            for &cid in &batch_ids {
                if let Some(fx) = self.project.timeline.effects_mut(cid) {
                    if (new_speed - 1.0).abs() < 0.01 {
                        fx.retain(|e| e.kind != "speed");
                    } else if let Some(existing) = fx.iter_mut().find(|e| e.kind == "speed") {
                        existing.amount = new_speed;
                        existing.on = true;
                    } else {
                        fx.push(retrocut_core::Effect {
                            kind: "speed".into(),
                            amount: new_speed,
                            on: true,
                            ..Default::default()
                        });
                    }
                }
            }
            self.rev += 1;
            self.dirty = true;
        }
        if let Some(target_bg) = new_bg {
            let new_media_id = self.add_background(target_bg);
            let new_name = target_bg.name();
            // Through `edit`, so it is one undo step: without that, the next
            // Undo went back past it and took the edit before it too.
            self.edit("Changed the background", |t| {
                if let Some(c) = t.clips.iter_mut().find(|c| c.id == id) {
                    c.media = new_media_id;
                    c.name = new_name.into();
                } else if let Some(c) = t.connected.iter_mut().find(|c| c.id == id) {
                    c.media = new_media_id;
                    c.name = new_name.into();
                } else {
                    return Err(retrocut_core::timeline::EditError::NoSuchClip(id));
                }
                Ok(())
            });
        }
    }
}

/// The parts of a clip's motion, one folding section each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum MotionPart {
    Transform,
    Crop,
    Opacity,
    Animation,
}

impl MotionPart {
    pub(crate) const ALL: [MotionPart; 4] = [MotionPart::Transform, MotionPart::Crop, MotionPart::Opacity, MotionPart::Animation];

    pub(crate) fn title(self) -> &'static str {
        match self {
            MotionPart::Transform => "Transform",
            MotionPart::Crop => "Crop",
            MotionPart::Opacity => "Opacity",
            MotionPart::Animation => "Animation",
        }
    }

    /// Put this part of one picture back to the default.
    fn reset_in(self, t: &mut Transform) {
        let d = Transform::default();
        match self {
            // Uneven zoom and flips come in from Resolve and belong with
            // the size, so they go back with it.
            MotionPart::Transform => (t.pos, t.scale, t.rotation, t.stretch, t.flip) = (d.pos, d.scale, d.rotation, d.stretch, d.flip),
            MotionPart::Crop => t.crop = d.crop,
            MotionPart::Opacity => t.opacity = d.opacity,
            MotionPart::Animation => {}
        }
    }

    /// True when this part isn't at its default somewhere in the clip.
    pub(crate) fn differs(self, m: &Motion) -> bool {
        if self == MotionPart::Animation {
            return !m.keys.is_empty();
        }
        // Without keyframes the base is the picture; with them it is unused.
        let pictures: Vec<&Transform> = if m.keys.is_empty() { vec![&m.base] } else { m.keys.iter().map(|k| &k.value).collect() };
        pictures.into_iter().any(|t| {
            let mut d = *t;
            self.reset_in(&mut d);
            d != *t
        })
    }

    /// Put this part back to its default, in every keyframe. Taking the
    /// animation off keeps `now`, the picture at the playhead.
    pub(crate) fn reset(self, m: &mut Motion, now: Transform) {
        if self == MotionPart::Animation {
            m.keys.clear();
            m.base = now;
            return;
        }
        self.reset_in(&mut m.base);
        for k in &mut m.keys {
            self.reset_in(&mut k.value);
        }
    }
}

/// Change the picture at the playhead (a keyframe there when animated).
fn edit_picture(m: &mut Motion, local: Time, f: impl FnOnce(&mut Transform)) {
    let now = m.at(local.secs());
    let mut v = now;
    f(&mut v);
    if v != now {
        m.set_at(local, v);
    }
}

fn motion_transform(ui: &mut egui::Ui, m: &mut Motion, local: Time, on_page: bool) {
    let animated = !m.keys.is_empty();
    edit_picture(m, local, |v| {
        let d = Transform::default();
        crate::theme::prop_row(ui, "PiP layout", false, |ui| {
            ui.horizontal_wrapped(|ui| {
                let presets: [(&str, [f32; 2], f32, bool); 8] = [
                    ("Full", [0.0, 0.0], 1.0, true),
                    ("Top-R", [0.31, -0.31], 0.32, false),
                    ("Top-L", [-0.31, -0.31], 0.32, false),
                    ("Bot-R", [0.31, 0.31], 0.32, false),
                    ("Bot-L", [-0.31, 0.31], 0.32, false),
                    ("Split L", [-0.25, 0.0], 0.50, false),
                    ("Split R", [0.25, 0.0], 0.50, false),
                    ("Card", [0.0, 0.0], 0.68, false),
                ];
                for (label, pos, scale, reset_crop) in presets {
                    let on = (v.pos[0] - pos[0]).abs() < 0.015
                        && (v.pos[1] - pos[1]).abs() < 0.015
                        && (v.scale - scale).abs() < 0.02;
                    if ui.selectable_label(on, label).clicked() {
                        v.pos = pos;
                        v.scale = scale;
                        v.rotation = 0.0;
                        if reset_crop {
                            v.crop = [0.0; 4];
                        }
                    }
                }
            });
        });
        crate::theme::prop_row(ui, "Position", v.pos != d.pos, |ui| {
            let (mut x, mut y) = (v.pos[0] * 100.0, v.pos[1] * 100.0);
            let (a, b) = crate::theme::drag_pair(
                ui,
                egui::DragValue::new(&mut x).range(-150.0..=150.0).speed(0.2).prefix("X  ").suffix(" %").max_decimals(3),
                egui::DragValue::new(&mut y).range(-150.0..=150.0).speed(0.2).prefix("Y  ").suffix(" %").max_decimals(3),
            );
            if a.changed() || b.changed() {
                v.pos = [x / 100.0, y / 100.0];
            }
        });
        crate::theme::prop_row(ui, "Size", v.scale != d.scale, |ui| {
            let mut s = v.scale * 100.0;
            if ui.add(egui::Slider::new(&mut s, 2.0..=300.0).suffix(" %").logarithmic(true)).changed() {
                v.scale = s / 100.0;
            }
        });
        crate::theme::prop_row(ui, "Stretch", (v.stretch - d.stretch).abs() > 1e-4, |ui| {
            ui.horizontal(|ui| {
                let mut st = v.stretch * 100.0;
                if ui.add(egui::Slider::new(&mut st, 25.0..=400.0).suffix(" %").logarithmic(true))
                    .on_hover_text("Stretches height relative to width (100% = original shape; <100% = wider, >100% = taller)")
                    .changed()
                {
                    v.stretch = st / 100.0;
                }
                if (v.stretch - 1.0).abs() > 1e-4 && ui.small_button("1:1").on_hover_text("Reset stretch to 100%").clicked() {
                    v.stretch = 1.0;
                }
            });
        });
        crate::theme::prop_row(ui, "Turn", v.rotation != d.rotation, |ui| {
            // Quarter turns are what you want nearly every time (a phone
            // clip on its side), so they're one click, not a dial.
            ui.horizontal(|ui| {
                if ui.button("⟲ 90°").on_hover_text("Turn a quarter turn left").clicked() {
                    v.rotation = quarter_turn(v.rotation, -1);
                }
                if ui.button("⟳ 90°").on_hover_text("Turn a quarter turn right").clicked() {
                    v.rotation = quarter_turn(v.rotation, 1);
                }
                crate::theme::wide_drag(ui, egui::DragValue::new(&mut v.rotation).range(-3600.0..=3600.0).speed(0.5).suffix("°"));
            });
        });
    });
    if animated {
        ui.label(egui::RichText::new("These are the values at the playhead.").color(DIM).small());
    }
    if on_page {
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Or drag the box in the viewer: inside to move, the white corner to size, the orange dot to turn (Shift for 15° steps).").color(DIM).small());
    }
}

fn motion_crop(ui: &mut egui::Ui, m: &mut Motion, local: Time) {
    edit_picture(m, local, |v| {
        for (label, side) in [("Left", 0), ("Right", 2), ("Top", 1), ("Bottom", 3)] {
            crate::theme::prop_row(ui, label, v.crop[side] != 0.0, |ui| {
                let mut percent = v.crop[side] * 100.0;
                if crate::theme::wide_drag(
                    ui,
                    egui::DragValue::new(&mut percent).range(0.0..=45.0).speed(0.2).suffix(" %"),
                ).changed() {
                    v.crop[side] = percent / 100.0;
                }
            });
        }
    });
}

fn motion_opacity(ui: &mut egui::Ui, m: &mut Motion, local: Time) {
    edit_picture(m, local, |v| {
        crate::theme::prop_row(ui, "Opacity", v.opacity != 1.0, |ui| {
            let mut o = v.opacity * 100.0;
            if ui.add(egui::Slider::new(&mut o, 0.0..=100.0).suffix(" %")).changed() {
                v.opacity = o / 100.0;
            }
        });
    });
}

/// Quick moves and keyframes. Returns a time in the clip to go to.
fn motion_animation(ui: &mut egui::Ui, m: &mut Motion, local: Time, len: Time) -> Option<Time> {
    let mut seek = None;
    crate::theme::sub_heading(ui, "Quick moves");
    ui.horizontal_wrapped(|ui| {
        for p in Motion::presets() {
            if ui.button(p).clicked() {
                if let Some(x) = Motion::preset(p, len) {
                    *m = x;
                }
            }
        }
    });
    ui.add_space(8.0);
    crate::theme::sub_heading(ui, "Keyframes");
    let now = m.at(local.secs());
    let on_key = m.keys.iter().any(|k| (k.at - local).secs().abs() < 1e-3);
    ui.horizontal(|ui| {
        let prev = m.keys.iter().rev().find(|k| k.at < local - Time::from_secs(1e-3)).map(|k| k.at);
        let next = m.keys.iter().find(|k| k.at > local + Time::from_secs(1e-3)).map(|k| k.at);
        if ui.add_enabled(prev.is_some(), egui::Button::new("<")).on_hover_text("Previous keyframe").clicked() {
            seek = prev;
        }
        if on_key {
            if ui.button("Remove keyframe").clicked() {
                m.remove_key(local);
            }
        } else if ui.button("Add keyframe here").on_hover_text("Remember the picture as it is at the playhead. With two or more, it moves between them").clicked() {
            if m.keys.is_empty() && local > Time::ZERO {
                // Start from how it is now at the clip's start.
                m.add_key(Time::ZERO, now);
            }
            m.add_key(local, now);
        }
        if ui.add_enabled(next.is_some(), egui::Button::new(">")).on_hover_text("Next keyframe").clicked() {
            seek = next;
        }
    });
    if m.keys.is_empty() {
        ui.label(egui::RichText::new("No keyframes: the picture stays the same for the whole clip.").color(DIM).small());
    } else {
        ui.label(egui::RichText::new("Changes at the playhead go into a keyframe there.").color(DIM).small());
    }
    let mut remove: Option<usize> = None;
    let count = m.keys.len();
    for i in 0..count {
        let k = m.keys[i].clone();
        ui.horizontal(|ui| {
            let here = (k.at - local).secs().abs() < 1e-3;
            let label = egui::RichText::new(format!("Key {:.2} s", k.at.secs())).color(if here { accent() } else { TEXT }).monospace();
            if ui.add(egui::Label::new(label).sense(Sense::click())).on_hover_text("Go to this keyframe").clicked() {
                seek = Some(k.at);
            }
            if i + 1 < count {
                let mut ease = k.ease;
                egui::ComboBox::from_id_salt(("ease", i)).selected_text(ease.name()).width(110.0).show_ui(ui, |ui| {
                    for (e, name) in Ease::PRESETS {
                        ui.selectable_value(&mut ease, e, name);
                    }
                    if ui.selectable_label(matches!(ease, Ease::Bezier(_)), "Custom curve").clicked() {
                        ease = Ease::Bezier(ease.points());
                    }
                });
                if ease != k.ease {
                    m.keys[i].ease = ease;
                }
            } else {
                ui.label(egui::RichText::new("end").color(DIM).small());
            }
            if ui.small_button("Delete").on_hover_text("Delete this keyframe").clicked() {
                remove = Some(i);
            }
        });
        if let Ease::Bezier(mut pts) = m.keys[i].ease {
            if i + 1 < count && bezier_editor(ui, &mut pts) {
                m.keys[i].ease = Ease::Bezier(pts);
            }
        }
    }
    if let Some(i) = remove {
        let at = m.keys[i].at;
        m.remove_key(at);
    }
    seek
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyed(values: &[Transform]) -> Motion {
        let mut m = Motion::default();
        for (i, v) in values.iter().enumerate() {
            m.add_key(Time::from_secs(i as f64), *v);
        }
        m
    }

    #[test]
    fn a_new_clip_has_no_changed_motion_sections() {
        let m = Motion::default();
        assert!(MotionPart::ALL.iter().all(|p| !p.differs(&m)));
    }

    #[test]
    fn a_crop_only_marks_the_crop_section() {
        let m = Motion { base: Transform { crop: [0.1, 0.0, 0.0, 0.0], ..Transform::default() }, keys: vec![] };
        let changed: Vec<MotionPart> = MotionPart::ALL.into_iter().filter(|p| p.differs(&m)).collect();
        assert_eq!(changed, vec![MotionPart::Crop]);
    }

    #[test]
    fn a_flip_counts_as_a_changed_transform() {
        let m = Motion { base: Transform { flip: [true, false], ..Transform::default() }, keys: vec![] };
        assert!(MotionPart::Transform.differs(&m));
    }

    #[test]
    fn resetting_the_crop_clears_it_in_every_keyframe_and_keeps_the_rest() {
        let a = Transform { crop: [0.1; 4], scale: 2.0, ..Transform::default() };
        let b = Transform { crop: [0.2; 4], opacity: 0.5, ..Transform::default() };
        let mut m = keyed(&[a, b]);
        MotionPart::Crop.reset(&mut m, Transform::default());
        assert!(!MotionPart::Crop.differs(&m));
        assert!(MotionPart::Transform.differs(&m));
        assert!(MotionPart::Opacity.differs(&m));
        assert_eq!(m.keys.len(), 2);
    }

    #[test]
    fn taking_the_animation_off_keeps_the_picture_at_the_playhead() {
        let a = Transform::default();
        let b = Transform { pos: [0.3, 0.0], ..Transform::default() };
        let mut m = keyed(&[a, b]);
        assert!(MotionPart::Animation.differs(&m));
        let now = m.at(1.0);
        MotionPart::Animation.reset(&mut m, now);
        assert!(m.keys.is_empty());
        assert_eq!(m.base, b);
        assert!(!MotionPart::Animation.differs(&m));
    }
}

/// The next quarter turn from `degrees` in direction `dir` (-1 left, 1
/// right), landing on an exact multiple of 90 and kept within -180..=180, so
/// "turn right" from 12° goes to 90°, not 102°.
fn quarter_turn(degrees: f32, dir: i32) -> f32 {
    let steps = degrees / 90.0;
    let next = if dir > 0 { (steps + 1e-3).floor() + 1.0 } else { (steps - 1e-3).ceil() - 1.0 };
    let wrapped = (next * 90.0 + 180.0).rem_euclid(360.0) - 180.0;
    if wrapped == -180.0 { 180.0 } else { wrapped }
}

#[cfg(test)]
mod quarter_turn_tests {
    use super::quarter_turn;

    #[test]
    fn quarter_turns_land_on_exact_right_angles() {
        assert_eq!(quarter_turn(0.0, 1), 90.0);
        assert_eq!(quarter_turn(0.0, -1), -90.0);
        assert_eq!(quarter_turn(90.0, 1), 180.0);
        assert_eq!(quarter_turn(180.0, 1), -90.0);
        assert_eq!(quarter_turn(-90.0, -1), 180.0);
        // From an odd angle, to the next right angle that way.
        assert_eq!(quarter_turn(12.0, 1), 90.0);
        assert_eq!(quarter_turn(12.0, -1), 0.0);
    }
}
