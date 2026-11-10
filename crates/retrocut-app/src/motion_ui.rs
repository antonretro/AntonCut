//! The Motion page: move, size, turn, fade and crop a clip, and animate it
//! with keyframes and eased curves.
//!
//! A clip with motion is drawn over what is below it (picture in picture).
//! The viewer and the export both draw it with the same ffmpeg filters.

use crate::{App, ACCENT, BG2, DIM, TEXT};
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

fn n(v: &mut f32, ui: &mut egui::Ui, range: std::ops::RangeInclusive<f32>, speed: f32, suffix: &str) -> bool {
    ui.add(egui::DragValue::new(v).range(range).speed(speed).suffix(suffix).max_decimals(3)).changed()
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
    painter.add(egui::Shape::line(line, Stroke::new(2.0_f32, ACCENT)));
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
            .filter(|c| c.lane > 0 && video(c.media))
            .filter(|c| tl.connected_start(c).is_some_and(|s| s <= self.playhead && self.playhead < s + c.duration))
            .max_by_key(|c| c.lane)
            .map(|c| c.id);
        top.or_else(|| self.look_target())
    }

    /// The clip's start on the timeline and its length.
    fn clip_span(&self, id: ClipId) -> Option<(Time, Time)> {
        let tl = &self.project.timeline;
        if let Ok(s) = tl.span_of(id) {
            return Some((s.start, s.end - s.start));
        }
        let c = tl.connected.iter().find(|c| c.id == id)?;
        Some((tl.connected_start(c)?, c.duration))
    }

    /// The source picture's size, for drawing its box.
    fn source_size(&self, id: ClipId) -> (u32, u32) {
        let tl = &self.project.timeline;
        let media = tl.clips.iter().find(|c| c.id == id).map(|c| c.media).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.media));
        media.and_then(|m| self.project.media(m)).map_or((16, 9), |m| (m.width.max(1), m.height.max(1)))
    }

    fn tweak_motion(&mut self, id: ClipId, m: Motion) {
        if self.mo.before.is_none() {
            self.mo.before = Some(self.project.timeline.clone());
        }
        if let Some(slot) = self.project.timeline.motion_mut(id) {
            *slot = m;
            self.rev += 1;
            self.dirty = true;
        }
    }

    pub(crate) fn settle_motion_edits(&mut self, ctx: &egui::Context) {
        if self.mo.before.is_some() && !ctx.is_using_pointer() && !ctx.wants_keyboard_input() {
            let before = self.mo.before.take().unwrap();
            if before != self.project.timeline {
                self.history.record(before);
                self.status = "Changed the motion".into();
            }
        }
    }

    /// The box the clip's picture fills in the viewer, at the playhead:
    /// (centre, half size before turning, angle in radians).
    fn motion_box(&self, id: ClipId, canvas: Rect) -> Option<(Pos2, Vec2, f32, Transform)> {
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
        p.add(egui::Shape::line(outline, Stroke::new(1.5_f32, ACCENT)));
        let size_at = corners[2];
        let turn_at = c + rot(Vec2::new(0.0, -half.y - 22.0));
        p.line_segment([c + rot(Vec2::new(0.0, -half.y)), turn_at], Stroke::new(1.0_f32, ACCENT));
        p.circle(size_at, 6.0, Color32::WHITE, Stroke::new(1.0_f32, Color32::BLACK));
        p.circle(turn_at, 6.0, ACCENT, Stroke::new(1.0_f32, Color32::BLACK));
        p.circle(c, 3.0, ACCENT, Stroke::NONE);

        let body = ui.interact(Rect::from_center_size(c, (half * 2.0).abs().max(Vec2::splat(20.0))).intersect(canvas.expand(40.0)), ui.id().with("mo-body"), Sense::drag());
        let size = ui.interact(Rect::from_center_size(size_at, Vec2::splat(18.0)), ui.id().with("mo-size"), Sense::drag());
        let turn = ui.interact(Rect::from_center_size(turn_at, Vec2::splat(18.0)), ui.id().with("mo-turn"), Sense::drag());
        for (r, h) in [(&turn, Handle::Turn), (&size, Handle::Size), (&body, Handle::Move)] {
            if r.drag_started() && self.mo.drag.is_none() {
                self.mo.drag = Some(h);
            }
        }
        let mut v = t;
        let pointer = ui.input(|i| i.pointer.interact_pos());
        match (self.mo.drag, pointer) {
            (Some(Handle::Move), _) if body.dragged() => {
                let d = body.drag_delta();
                v.pos = [v.pos[0] + d.x / canvas.width(), v.pos[1] + d.y / canvas.height()];
            }
            (Some(Handle::Size), Some(q)) if size.dragged() => {
                let base = (half / t.scale.max(0.01)).length().max(1.0);
                v.scale = ((q - c).length() / base).clamp(0.02, 5.0);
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
        if !body.dragged() && !size.dragged() && !turn.dragged() {
            self.mo.drag = None;
        }
        body.on_hover_cursor(egui::CursorIcon::Move);
        size.on_hover_cursor(egui::CursorIcon::ResizeNwSe);
        turn.on_hover_cursor(egui::CursorIcon::Grab);
        if v != t {
            self.set_transform(id, v);
        }
    }

    /// Change the clip's picture at the playhead (a keyframe when animated).
    fn set_transform(&mut self, id: ClipId, v: Transform) {
        let Some((start, len)) = self.clip_span(id) else { return };
        let Some(mut m) = self.project.timeline.motion(id).cloned() else { return };
        let local = (self.playhead - start).max(Time::ZERO).min(len);
        m.set_at(local, v);
        self.tweak_motion(id, m);
    }

    pub(crate) fn motion_inspector(&mut self, ui: &mut egui::Ui) {
        let head = crate::strip(ui, 26.0, BG2);
        let target = self.motion_target();
        let name = target.map(|id| {
            let tl = &self.project.timeline;
            tl.clips.iter().find(|c| c.id == id).map(|c| c.name.clone()).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.name.clone())).unwrap_or_default()
        });
        ui.painter().text(head.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, name.as_ref().map_or("Motion".into(), |n| format!("Motion  ·  {n}")), FontId::proportional(12.0), TEXT);
        let (Some(id), Some((start, len))) = (target, target.and_then(|id| self.clip_span(id))) else {
            egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new("Click a video clip on the timeline (or move the playhead over one) to move, size, turn or animate it. Clips on V2 with motion sit on top of the main picture: picture in picture.").color(DIM)).wrap());
            });
            return;
        };
        let old = self.project.timeline.motion(id).cloned().unwrap_or_default();
        let mut m = old.clone();
        let local = (self.playhead - start).max(Time::ZERO).min(len);
        let now = m.at(local.secs());
        let mut v = now;
        let mut seek: Option<Time> = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("Quick moves").color(TEXT).strong());
                ui.horizontal_wrapped(|ui| {
                    for p in Motion::presets() {
                        if ui.button(p).clicked() {
                            if let Some(x) = Motion::preset(p, len) {
                                m = x;
                            }
                        }
                    }
                });
                ui.add_space(10.0);
                ui.label(egui::RichText::new(if m.keys.is_empty() { "Picture" } else { "Picture at the playhead" }).color(TEXT).strong());
                egui::Grid::new("motion-values").num_columns(2).spacing([10.0, 7.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new("Position").color(DIM));
                    ui.horizontal(|ui| {
                        let (mut x, mut y) = (v.pos[0] * 100.0, v.pos[1] * 100.0);
                        let a = n(&mut x, ui, -150.0..=150.0, 0.2, " %");
                        let b = n(&mut y, ui, -150.0..=150.0, 0.2, " %");
                        if a || b {
                            v.pos = [x / 100.0, y / 100.0];
                        }
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Size").color(DIM));
                    let mut s = v.scale * 100.0;
                    if ui.add(egui::Slider::new(&mut s, 2.0..=300.0).suffix(" %").logarithmic(true)).changed() {
                        v.scale = s / 100.0;
                    }
                    ui.end_row();
                    ui.label(egui::RichText::new("Turn").color(DIM));
                    ui.add(egui::DragValue::new(&mut v.rotation).range(-3600.0..=3600.0).speed(0.5).suffix("°"));
                    ui.end_row();
                    ui.label(egui::RichText::new("Opacity").color(DIM));
                    let mut o = v.opacity * 100.0;
                    if ui.add(egui::Slider::new(&mut o, 0.0..=100.0).suffix(" %")).changed() {
                        v.opacity = o / 100.0;
                    }
                    ui.end_row();
                    ui.label(egui::RichText::new("Crop").color(DIM));
                    ui.horizontal(|ui| {
                        for (i, tip) in ["Left", "Top", "Right", "Bottom"].iter().enumerate() {
                            let mut c = v.crop[i] * 100.0;
                            if ui.add(egui::DragValue::new(&mut c).range(0.0..=45.0).speed(0.2).suffix(" %")).on_hover_text(*tip).changed() {
                                v.crop[i] = c / 100.0;
                            }
                        }
                    });
                    ui.end_row();
                });
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Or drag the box in the viewer: inside to move, the white corner to size, the orange dot to turn (Shift for 15° steps).").color(DIM).small());
                ui.add_space(10.0);

                ui.label(egui::RichText::new("Keyframes").color(TEXT).strong());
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
                        m.add_key(local, v);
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
                        let label = egui::RichText::new(format!("Key {:.2} s", k.at.secs())).color(if here { ACCENT } else { TEXT }).monospace();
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
                ui.add_space(12.0);
                if ui.add_enabled(!m.is_identity(), egui::Button::new("Reset motion")).clicked() {
                    m = Motion::default();
                }
            });
        });
        if v != now {
            m.set_at(local, v);
        }
        if m != old {
            self.tweak_motion(id, m);
        }
        if let Some(at) = seek {
            self.seek(start + at);
        }
    }
}
