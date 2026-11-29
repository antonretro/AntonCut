//! The Look page: colour grade and retro filters for one clip at a time.
//!
//! The grade is drawn by the same ffmpeg filters in the viewer and the
//! export, so the viewer here shows exactly what will be shipped.

use crate::{App, accent, BG2, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::grade::{curve_at, wheel_rgb, Mask, MaskShape, RANGES};
use retrocut_core::{ClipId, Grade, Palette, Timeline};
use std::path::{Path, PathBuf};

pub const SCOPE_COLS: usize = 64;
pub const SCOPE_BINS: usize = 32;

/// Live RGB Parade density bins computed from the current viewer frame.
#[derive(Clone)]
pub struct ScopeData {
    pub cols: [[u16; SCOPE_BINS]; SCOPE_COLS * 3],
    pub max_val: u16,
}

impl ScopeData {
    pub fn from_rgba_params(w: u32, h: u32, rgba: &[u8], params: Option<&crate::gpu_grade::Params>) -> Option<Self> {
        if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
            return None;
        }
        let mut cols = [[0u16; SCOPE_BINS]; SCOPE_COLS * 3];
        let step_y = (h / 90).max(1) as usize;
        let step_x = (w / 128).max(1) as usize;
        let mut max_val = 1u16;
        let wu = w as usize;
        let hu = h as usize;
        for y in (0..hu).step_by(step_y) {
            let row = y * wu * 4;
            for x in (0..wu).step_by(step_x) {
                let i = row + x * 4;
                if rgba[i + 3] < 16 {
                    continue;
                }
                let cx = (x * SCOPE_COLS / wu).min(SCOPE_COLS - 1);
                let rgb = match params {
                    Some(p) => {
                        let c = p.apply_cpu(
                            [rgba[i] as f32 / 255.0, rgba[i + 1] as f32 / 255.0, rgba[i + 2] as f32 / 255.0],
                            [x as f32, y as f32],
                        );
                        [
                            (c[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                            (c[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                            (c[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                        ]
                    }
                    None => [rgba[i], rgba[i + 1], rgba[i + 2]],
                };
                for (ch, val) in rgb.into_iter().enumerate() {
                    let bin = ((val as usize) * (SCOPE_BINS - 1)) / 255;
                    let slot = &mut cols[ch * SCOPE_COLS + cx][bin];
                    *slot = slot.saturating_add(1);
                    if *slot > max_val {
                        max_val = *slot;
                    }
                }
            }
        }
        Some(ScopeData { cols, max_val })
    }
}

#[derive(Clone)]
pub struct CopiedAttributes {
    pub from_name: String,
    pub motion: retrocut_core::Motion,
    pub grade: Grade,
    pub effects: Vec<retrocut_core::Effect>,
    pub sound: retrocut_core::Sound,
}

pub struct State {
    /// The timeline before a run of slider drags, recorded as one undo step.
    before: Option<Timeline>,
    /// Copied grade, for Paste.
    copied: Option<Grade>,
    /// Full copied clip attributes (Motion + Colour Look + FX + Sound).
    pub copied_attrs: Option<CopiedAttributes>,
    /// Which attribute groups to paste: `[motion, grade, effects, sound]`.
    pub paste_flags: [bool; 4],
    /// Show the clips without their grades (before / after).
    pub compare: bool,
    /// Curve being edited: 0 master, 1 red, 2 green, 3 blue.
    curve_ch: usize,
    /// Point being dragged in the curve editor.
    curve_drag: Option<usize>,
    /// Colour range being edited (index into `RANGES`).
    range: usize,
    /// Where the picture is drawn in the viewer, for the mask handles.
    pub picture: Option<Rect>,
    /// Live RGB Parade scope for the current viewer frame.
    pub scope: Option<ScopeData>,
    /// Live GPU grading (wgpu shader on the viewer texture).
    pub live: crate::gpu_grade::Live,
    /// The storyline clip graded on the GPU right now: (id, start, end).
    pub live_target: Option<(ClipId, retrocut_core::Time, retrocut_core::Time)>,
    /// (rev, clip, page-ok) the target was worked out for.
    live_key: Option<(u64, ClipId)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            before: None,
            copied: None,
            copied_attrs: None,
            paste_flags: [true, true, true, true],
            compare: false,
            curve_ch: 0,
            curve_drag: None,
            range: 0,
            picture: None,
            scope: None,
            live: Default::default(),
            live_target: None,
            live_key: None,
        }
    }
}

const CURVE_NAMES: [(&str, Color32); 4] = [
    ("Master", Color32::from_rgb(220, 220, 225)),
    ("Red", Color32::from_rgb(235, 80, 80)),
    ("Green", Color32::from_rgb(80, 210, 100)),
    ("Blue", Color32::from_rgb(90, 140, 245)),
];

/// The curve editor. Click to add a point, drag to move it, double-click a
/// point to remove it. Returns true when the curve changed.
fn curve_editor(ui: &mut egui::Ui, points: &mut Vec<[f32; 2]>, colour: Color32, drag: &mut Option<usize>) -> bool {
    let side = ui.available_width().min(260.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, Color32::from_gray(22));
    for k in 1..4 {
        let t = k as f32 / 4.0;
        let s = Stroke::new(1.0_f32, Color32::from_gray(45));
        p.line_segment([Pos2::new(rect.left() + t * side, rect.top()), Pos2::new(rect.left() + t * side, rect.bottom())], s);
        p.line_segment([Pos2::new(rect.left(), rect.top() + t * side), Pos2::new(rect.right(), rect.top() + t * side)], s);
    }
    p.line_segment([rect.left_bottom(), rect.right_top()], Stroke::new(1.0_f32, Color32::from_gray(60)));
    let to_screen = |q: [f32; 2]| Pos2::new(rect.left() + q[0] * side, rect.bottom() - q[1] * side);
    let from_screen = |s: Pos2| [((s.x - rect.left()) / side).clamp(0.0, 1.0), ((rect.bottom() - s.y) / side).clamp(0.0, 1.0)];
    let line: Vec<Pos2> = (0..=64).map(|k| {
        let x = k as f32 / 64.0;
        to_screen([x, curve_at(points, x)])
    }).collect();
    p.add(egui::Shape::line(line, Stroke::new(2.0_f32, colour)));
    let mut changed = false;
    let pointer = resp.interact_pointer_pos();
    let nearest = |pts: &Vec<[f32; 2]>, at: Pos2| pts.iter().enumerate().map(|(i, q)| (i, to_screen(*q).distance(at))).filter(|(_, d)| *d < 10.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i);
    if resp.double_clicked() {
        if let Some(i) = pointer.and_then(|at| nearest(points, at)) {
            points.remove(i);
            if points.len() == 2 && points.iter().all(|q| (q[0] - q[1]).abs() < 1e-3) {
                points.clear();
            }
            changed = true;
        }
    } else if resp.drag_started() || (resp.clicked() && drag.is_none()) {
        if let Some(at) = pointer {
            *drag = nearest(points, at);
            if drag.is_none() {
                if points.is_empty() {
                    points.extend([[0.0, 0.0], [1.0, 1.0]]);
                }
                points.push(from_screen(at));
                *drag = Some(points.len() - 1);
                changed = true;
            }
        }
    }
    if resp.dragged() {
        if let (Some(i), Some(at)) = (*drag, pointer) {
            if i < points.len() {
                points[i] = from_screen(at);
                changed = true;
            }
        }
    }
    if resp.drag_stopped() || resp.clicked() {
        *drag = None;
    }
    for q in points.iter() {
        p.circle(to_screen(*q), 4.5, colour, Stroke::new(1.0_f32, Color32::BLACK));
    }
    resp.on_hover_text("Click to add a point and drag it. Double-click a point to remove it.");
    changed
}

/// One-click colour looks. They set only the colour part.
pub(crate) fn colour_looks() -> Vec<(&'static str, Grade)> {
    let g = |exposure, contrast, saturation, temperature, tint, shadows, highlights| Grade { exposure, contrast, saturation, temperature, tint, shadows, highlights, ..Grade::default() };
    vec![
        ("Warm", g(0.0, 0.1, 0.1, 0.45, 0.05, [0.0, 0.0], [0.2, 0.15])),
        ("Cool", g(0.0, 0.1, 0.0, -0.45, 0.0, [-0.3, -0.2], [0.0, 0.0])),
        ("Punchy", g(0.1, 0.45, 0.35, 0.0, 0.0, [0.0, 0.0], [0.0, 0.0])),
        ("Faded", g(0.1, -0.45, -0.3, 0.1, 0.0, [-0.2, -0.25], [0.15, 0.1])),
        ("Teal & orange", g(0.0, 0.25, 0.2, 0.1, 0.0, [-0.55, -0.35], [0.45, 0.3])),
        ("Night", g(-0.6, 0.2, -0.35, -0.6, 0.0, [-0.3, -0.4], [0.0, 0.0])),
    ]
}

/// A colour wheel: drag the dot towards a colour to push it in. Double-click
/// to reset. Returns true when it changed.
fn wheel(ui: &mut egui::Ui, label: &str, p: &mut [f32; 2], size: f32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(size, size + 18.0), Sense::click_and_drag());
    let c = Pos2::new(rect.center().x, rect.top() + size / 2.0);
    let r = size / 2.0 - 6.0;
    let painter = ui.painter();
    // A fan of triangles from grey in the middle to full colour at the rim.
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, Color32::from_gray(70));
    let steps = 72;
    for k in 0..=steps {
        let a = k as f32 / steps as f32 * std::f32::consts::TAU;
        let v = wheel_rgb([a.cos(), a.sin()]);
        let ch = |x: f32| ((0.42 + x * 1.3).clamp(0.0, 1.0) * 255.0) as u8;
        mesh.colored_vertex(c + Vec2::new(a.cos(), -a.sin()) * r, Color32::from_rgb(ch(v[0]), ch(v[1]), ch(v[2])));
        if k > 0 {
            mesh.add_triangle(0, k as u32, k as u32 + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.circle_stroke(c, r, Stroke::new(1.0_f32, Color32::from_gray(25)));
    painter.line_segment([c - Vec2::X * 5.0, c + Vec2::X * 5.0], Stroke::new(1.0_f32, Color32::from_gray(140)));
    painter.line_segment([c - Vec2::Y * 5.0, c + Vec2::Y * 5.0], Stroke::new(1.0_f32, Color32::from_gray(140)));
    let mut changed = false;
    if resp.double_clicked() {
        *p = [0.0, 0.0];
        changed = true;
    } else if resp.dragged() || resp.clicked() {
        if let Some(at) = resp.interact_pointer_pos() {
            // Fine control: the dot moves at a third of the pointer's speed
            // while dragging, and jumps to where you click.
            let d = if resp.dragged() && !resp.drag_started() {
                let d = resp.drag_delta() / r / 3.0;
                Vec2::new(p[0] + d.x, p[1] - d.y)
            } else {
                Vec2::new((at.x - c.x) / r, -(at.y - c.y) / r)
            };
            let d = if d.length() > 1.0 { d.normalized() } else { d };
            *p = [d.x, d.y];
            changed = true;
        }
    }
    let dot = c + Vec2::new(p[0], -p[1]) * r;
    painter.circle(dot, 5.0, Color32::WHITE, Stroke::new(1.5_f32, Color32::BLACK));
    let on = p[0] != 0.0 || p[1] != 0.0;
    painter.text(Pos2::new(c.x, rect.bottom() - 7.0), Align2::CENTER_CENTER, label, FontId::proportional(11.5), if on { accent() } else { TEXT });
    resp.on_hover_text("Drag the dot towards a colour to add it. Double-click to reset.");
    changed
}

/// A labelled slider row with a reset on double-click of the label.
fn row(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, fmt: fn(f32) -> String, tip: &str) {
    let on = *v != 0.0;
    let (l, _) = crate::theme::prop_row(ui, label, on, |ui| ui.add(egui::Slider::new(&mut *v, range).custom_formatter(move |x, _| fmt(x as f32))));
    if l.on_hover_text(format!("{tip}\nDouble-click to reset.")).double_clicked() {
        *v = 0.0;
    }
}

fn signed(x: f32) -> String {
    format!("{:+.0}", x * 100.0)
}

fn pct(x: f32) -> String {
    format!("{:.0} %", x * 100.0)
}

/// Checks a `.cube` file and returns a path that's safe to hand to ffmpeg
/// (a copy in AntonCut's LUT folder when the name has a quote in it).
fn usable_lut(path: &Path) -> Result<PathBuf, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("could not read it: {e}"))?;
    if !text.lines().any(|l| l.trim_start().starts_with("LUT_3D_SIZE")) {
        return Err("it isn't a 3D .cube LUT (no LUT_3D_SIZE line)".into());
    }
    if !path.to_string_lossy().contains('\'') {
        return Ok(path.to_path_buf());
    }
    let dir = crate::settings::Settings::file().with_file_name("LUTs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = path.file_name().map(|n| n.to_string_lossy().replace('\'', "")).unwrap_or_else(|| "look.cube".into());
    let copy = dir.join(name);
    std::fs::copy(path, &copy).map_err(|e| e.to_string())?;
    Ok(copy)
}

impl App {
    /// The clip being graded: the selected picture clip, otherwise the
    /// storyline clip under the playhead.
    pub(crate) fn look_target(&self) -> Option<ClipId> {
        let tl = &self.project.timeline;
        let has_video = |media| self.project.media(media).is_some_and(|m| m.has_video);
        if let Some(id) = self.selected {
            if tl.clips.iter().any(|c| c.id == id && has_video(c.media)) || tl.connected.iter().any(|c| c.id == id && retrocut_core::timeline::is_picture_lane(c.lane) && has_video(c.media)) {
                return Some(id);
            }
        }
        // Prefer the topmost visible overlay on V2/V3/V4 at the playhead when nothing is selected.
        let top_overlay = tl
            .connected
            .iter()
            .filter(|c| retrocut_core::timeline::is_picture_lane(c.lane) && has_video(c.media) && !self.track_hidden(crate::tracks::Track::from_lane(c.lane)))
            .filter(|c| {
                tl.connected_start(c)
                    .is_some_and(|s| s <= self.playhead && self.playhead < s + c.duration)
            })
            .max_by_key(|c| c.lane);
        if let Some(c) = top_overlay {
            return Some(c.id);
        }
        let span = tl.span_at(self.playhead.min(tl.duration() - retrocut_core::Time::from_frames(1, 600, 1)))?;
        tl.clip(span.id).filter(|c| has_video(c.media)).map(|c| c.id)
    }

    pub(crate) fn clip_name(&self, id: ClipId) -> String {
        let tl = &self.project.timeline;
        tl.clips.iter().find(|c| c.id == id).map(|c| c.name.clone()).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.name.clone())).unwrap_or_default()
    }

    /// Copy all styling attributes (Motion, Colour Look, FX, Sound) from clip `id`.
    pub(crate) fn copy_attributes(&mut self, id: ClipId) {
        let tl = &self.project.timeline;
        let from_name = self.clip_name(id);
        let motion = tl.motion(id).cloned().unwrap_or_default();
        let grade = tl.grade(id).cloned().unwrap_or_default();
        let effects = tl.effects(id).cloned().unwrap_or_default();
        let sound = tl.sound(id).cloned().unwrap_or_default();
        self.lk.copied = Some(grade.clone());
        self.lk.copied_attrs = Some(CopiedAttributes {
            from_name: from_name.clone(),
            motion,
            grade,
            effects,
            sound,
        });
        self.status = format!("Copied attributes from \"{from_name}\" (Ctrl+Alt+V to paste)");
    }

    /// Paste the copied attributes onto all currently selected clips (or `fallback` if none).
    pub(crate) fn paste_attributes(&mut self, fallback: Option<ClipId>) {
        let Some(attrs) = self.lk.copied_attrs.clone() else {
            self.status = "Copy a clip's attributes first (Ctrl+Alt+C)".into();
            return;
        };
        let mut targets = self.selection();
        if targets.is_empty() {
            if let Some(id) = fallback.or_else(|| self.look_target()) {
                targets.push(id);
            }
        }
        if targets.is_empty() {
            self.status = "Select one or more clips to paste attributes onto.".into();
            return;
        }
        let [do_motion, do_grade, do_fx, do_sound] = self.lk.paste_flags;
        let count = targets.len();
        self.edit(
            &format!("Pasted attributes to {} clip{}", count, if count == 1 { "" } else { "s" }),
            |t| {
                for &id in &targets {
                    if do_motion {
                        if let Some(m) = t.motion_mut(id) {
                            *m = attrs.motion.clone();
                        }
                    }
                    if do_grade {
                        if let Some(g) = t.grade_mut(id) {
                            *g = attrs.grade.clone();
                        }
                    }
                    if do_fx {
                        if let Some(fx) = t.effects_mut(id) {
                            *fx = attrs.effects.clone();
                        }
                    }
                    if do_sound {
                        if let Some(s) = t.sound_mut(id) {
                            *s = attrs.sound.clone();
                        }
                    }
                }
                Ok(())
            },
        );
    }

    /// A small change to a grade; a run of them is one undo step.
    fn tweak_grade(&mut self, id: ClipId, g: Grade) {
        if self.lk.before.is_none() {
            self.lk.before = Some(self.project.timeline.clone());
        }
        let batch_ids: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
            self.tracks.multi.clone()
        } else {
            vec![id]
        };
        let mut changed = false;
        for cid in batch_ids {
            if let Some(slot) = self.project.timeline.grade_mut(cid) {
                *slot = g.clone();
                changed = true;
            }
        }
        if changed {
            self.dirty = true;
            if self.lk.compare {
                self.lk.compare = false;
            }
            self.lk.live_key = None;
            self.update_live_target();
            if let Some(cb) = self.live_callback() {
                self.lk.scope = ScopeData::from_rgba_params(cb.frame.width, cb.frame.height, &cb.frame.rgba, Some(&cb.params));
            } else {
                self.rev += 1;
            }
        }
    }

    /// Work out which clip (if any) the viewer grades on the GPU. Only a
    /// plain storyline clip qualifies: no transition, overlay, motion or
    /// effects on it, and a grade the shader can draw. Anything else is
    /// graded by ffmpeg as before.
    pub(crate) fn update_live_target(&mut self) {
        let eligible = self.lk.live.ready && !self.lk.live.off && !self.lk.compare && self.page == crate::Page::Look;
        let id = if eligible { self.look_target() } else { None };
        let Some(id) = id else {
            self.lk.live_target = None;
            self.lk.live_key = None;
            return;
        };
        if self.lk.live_key == Some((self.rev, id)) {
            return;
        }
        self.lk.live_key = Some((self.rev, id));
        self.lk.live_target = None;
        let tl = &self.project.timeline;
        let Ok(span) = tl.span_of(id) else { return };
        let c = &tl.clips[span.index];
        if !crate::gpu_grade::gpu_ok(&c.grade) || !c.motion.is_identity() || c.effects.iter().any(|e| e.on) {
            return;
        }
        let prev = span.index.checked_sub(1).map(|i| tl.clips[i].id);
        if tl.transitions.iter().any(|t| t.after == id || Some(t.after) == prev) {
            return;
        }
        let plan = retrocut_playback::plan(&self.project);
        let expected = (!c.grade.is_neutral()).then(|| &c.grade);
        let clean = plan
            .video
            .iter()
            .filter(|s| s.start < span.end && s.end > span.start)
            .all(|s| s.blend.is_none() && !s.layered() && s.source.as_ref().is_some_and(|v| v.grade.as_ref() == expected));
        if !clean {
            return;
        }
        let grade = c.grade.clone();
        if self.lk.live.lut(&grade).is_err() {
            return;
        }
        self.lk.live_target = Some((id, span.start, span.end));
    }

    /// The shader inputs for the GPU-graded clip, when the frame on screen
    /// belongs to it.
    pub(crate) fn live_callback(&mut self) -> Option<crate::gpu_grade::Callback> {
        let (id, a, b) = self.lk.live_target?;
        let frame = self.lk.live.frame.clone()?;
        let t = self.lk.live.frame_time;
        if t < a || t >= b {
            return None;
        }
        let grade = self.project.timeline.clip(id)?.grade.clone();
        let lut = self.lk.live.lut(&grade).ok()?;
        let params = crate::gpu_grade::Params::new(&grade, (frame.width, frame.height), lut);
        Some(crate::gpu_grade::Callback { frame, params })
    }

    pub(crate) fn look_edit_pending(&self) -> bool {
        self.lk.before.is_some()
    }

    pub(crate) fn settle_look_edits(&mut self, ctx: &egui::Context) {
        if self.lk.before.is_some() && !ctx.is_using_pointer() && !ctx.wants_keyboard_input() {
            let before = self.lk.before.take().unwrap();
            if before != self.project.timeline {
                self.rev += 1;
                self.history.record_named(before, "Changed the look");
                self.status = "Changed the look".into();
            }
        }
    }

    /// A one-step change to many grades at once.
    fn grade_all(&mut self, what: &str, f: impl Fn(&mut Grade)) {
        let ids: Vec<ClipId> = {
            let tl = &self.project.timeline;
            let video = |m| self.project.media(m).is_some_and(|x| x.has_video);
            tl.clips.iter().filter(|c| video(c.media)).map(|c| c.id).chain(tl.connected.iter().filter(|c| retrocut_core::timeline::is_picture_lane(c.lane) && video(c.media)).map(|c| c.id)).collect()
        };
        self.edit(what, |t| {
            for id in &ids {
                if let Some(g) = t.grade_mut(*id) {
                    f(g);
                }
            }
            Ok(())
        });
    }

    /// The Look page's panel: the graded clip's sections, all open.
    /// The Color page's grading panel: the look's tools side by side, as on
    /// a pro editor's colour page. Wheels; light and LUT; curves; looks and
    /// mask. Saved the same way as the Inspector's Color tab.
    pub(crate) fn grading_panel(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.look_target() else {
            egui::Frame::new().inner_margin(14.0).show(ui, |ui| {
                ui.label(egui::RichText::new("Move the playhead over a video clip, or click one on the timeline, to grade it.").color(DIM));
            });
            return;
        };
        let old = self.project.timeline.grade(id).cloned().unwrap_or_default();
        let mut g = old.clone();
        // The header: what's being graded, then compare, copy, paste, reset.
        egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let who = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
                    format!("Grading: {} selected clips", self.tracks.multi.len())
                } else {
                    format!("Grading: {}", self.clip_name(id))
                };
                ui.label(egui::RichText::new(who).color(TEXT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Match tone").on_hover_text("Match the desk colour (ignoring a bright phone screen) of the selected clips to the first one; with one clip selected, to the first other clip on the timeline. Sets exposure, temperature and tint.").clicked() {
                self.match_tone_clips(id, ui.ctx());
            }
            if ui.add_enabled(!g.is_neutral(), egui::Button::new("Reset")).on_hover_text("Remove this clip's whole look").clicked() {
                        g = Grade::default();
                    }
                    if ui
                        .button("✨ Auto")
                        .on_hover_text("Auto colour: fixes light and contrast by itself, following the video.
On the selected clips, or the whole video when nothing is selected. Each clip gets its own switch in its Effects.")
                        .clicked()
                    {
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("auto-colour-request"), true));
                    }
                    let copied = self.lk.copied.clone();
                    if ui.add_enabled(copied.is_some(), egui::Button::new("Paste")).on_hover_text("Give this clip the copied look").clicked() {
                        if let Some(c) = copied {
                            g = c;
                        }
                    }
                    if ui.button("Copy").clicked() {
                        self.lk.copied = Some(g.clone());
                        self.status = "Copied the look".into();
                    }
                    let mut compare = self.lk.compare;
                    if ui.toggle_value(&mut compare, "Before / after").on_hover_text("Show every clip without its look, to compare (\\)").changed() {
                        self.lk.compare = compare;
                        self.rev += 1;
                    }
                });
            });
        });
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.columns(4, |cols| {
                    crate::theme::sub_heading(&mut cols[0], "Wheels");
                    self.look_ranges(&mut cols[0], &mut g);
                    crate::theme::sub_heading(&mut cols[1], "Light and colour");
                    look_light(&mut cols[1], &mut g);
                    cols[1].add_space(6.0);
                    crate::theme::sub_heading(&mut cols[1], "LUT");
                    self.look_lut(&mut cols[1], &mut g);
                    crate::theme::sub_heading(&mut cols[2], "Curves");
                    self.look_curves(&mut cols[2], &mut g);
                    look_looks(&mut cols[3], &mut g);
                    cols[3].add_space(6.0);
                    crate::theme::sub_heading(&mut cols[3], "Mask");
                    look_mask(&mut cols[3], &mut g);
                });
            });
        });
        if g != old {
            self.tweak_grade(id, g);
        }
    }

    pub(crate) fn look_inspector(&mut self, ui: &mut egui::Ui) {
        let head = crate::strip(ui, crate::theme::HEADER_H, BG2);
        let target = self.look_target();
        let title = match target {
            Some(id) => format!("Look  ·  {}", self.clip_name(id)),
            None => "Look".into(),
        };
        crate::theme::panel_title(ui.painter(), head, title);
        let Some(id) = target else {
            egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new("Move the playhead over a video clip, or click one on the timeline, to give it a look.").color(DIM)).wrap());
            });
            return;
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                Self::paint_rgb_parade(ui, self.lk.scope.as_ref());
                ui.add_space(6.0);
                self.look_sections(ui, id, true);
            });
        });
    }

pub(crate) fn paint_rgb_parade(ui: &mut egui::Ui, scope: Option<&ScopeData>) {
    Self::paint_rgb_parade_sized(ui, scope, 84.0);
}

/// The RGB parade at a chosen height (the right-hand panel draws it big).
pub(crate) fn paint_rgb_parade_sized(ui: &mut egui::Ui, scope: Option<&ScopeData>, height: f32) {
    let w = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 3.0, Color32::from_rgb(16, 16, 20));
    for k in 1..4 {
        let y = rect.top() + rect.height() * (k as f32 / 4.0);
        p.line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(1.0_f32, Color32::from_gray(36)));
    }
    if let Some(sc) = scope {
        let cw = rect.width() / (SCOPE_COLS * 3) as f32;
        let bh = rect.height() / SCOPE_BINS as f32;
        let norm = (sc.max_val as f32).sqrt().max(1.0);
        let base = [[235u8, 65, 65], [65, 220, 95], [75, 135, 250]];
        for ch in 0..3 {
            let col_rgb = base[ch];
            for cx in 0..SCOPE_COLS {
                let x0 = rect.left() + (ch * SCOPE_COLS + cx) as f32 * cw;
                for bin in 0..SCOPE_BINS {
                    let v = sc.cols[ch * SCOPE_COLS + cx][bin];
                    if v == 0 {
                        continue;
                    }
                    let alpha = ((v as f32).sqrt() / norm * 235.0).clamp(45.0, 240.0) as u8;
                    let y1 = rect.bottom() - bin as f32 * bh;
                    let cell = Rect::from_min_max(Pos2::new(x0, y1 - bh.max(1.5)), Pos2::new(x0 + cw.max(1.0), y1));
                    p.rect_filled(cell, 0.0, Color32::from_rgba_unmultiplied(col_rgb[0], col_rgb[1], col_rgb[2], alpha));
                }
            }
        }
    } else {
        p.text(rect.center(), Align2::CENTER_CENTER, "RGB Parade (play or scrub a clip)", FontId::proportional(11.0), DIM);
    }
    p.rect_stroke(rect, 3.0, Stroke::new(1.0_f32, Color32::from_gray(48)), StrokeKind::Inside);
}

    /// A clip's grade as folding sections, for the Inspector's Colour tab
    /// and the Look page.
    pub(crate) fn look_sections(&mut self, ui: &mut egui::Ui, id: ClipId, on_page: bool) {
        if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
            ui.label(egui::RichText::new(format!("🎨 Grading {} selected clips together", self.tracks.multi.len())).small().color(accent()));
            ui.add_space(4.0);
        }
        let old = self.project.timeline.grade(id).cloned().unwrap_or_default();
        let mut g = old.clone();
        ui.horizontal(|ui| {
            let mut compare = self.lk.compare;
            if ui.toggle_value(&mut compare, "Before / after").on_hover_text("Show every clip without its look, to compare (\\)").changed() {
                self.lk.compare = compare;
                self.rev += 1;
            }
            if self.lk.compare {
                ui.label(egui::RichText::new("showing the original").color(accent()).small());
            }
        });
        ui.add_space(6.0);
        let scope = if on_page { "look-page" } else { "inspector-colour" };
        for (i, part) in GradePart::ALL.into_iter().enumerate() {
            let open = crate::inspector_ui::starts_open(on_page, i);
            let differs = part.differs(&g);
            let reset = crate::inspector_ui::section(ui, scope, part.title(), open, Some(differs), |ui| match part {
                GradePart::Looks => look_looks(ui, &mut g),
                GradePart::Light => look_light(ui, &mut g),
                GradePart::Curves => self.look_curves(ui, &mut g),
                GradePart::Ranges => self.look_ranges(ui, &mut g),
                GradePart::Lut => self.look_lut(ui, &mut g),
                GradePart::Mask => look_mask(ui, &mut g),
            });
            if reset {
                part.reset(&mut g);
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Copy look").clicked() {
                self.lk.copied = Some(g.clone());
                self.status = "Copied the look".into();
            }
            let copied = self.lk.copied.clone();
            if ui.add_enabled(copied.is_some(), egui::Button::new("Paste")).on_hover_text("Give this clip the copied look").clicked() {
                if let Some(c) = copied.clone() {
                    g = c;
                }
            }
            if ui.add_enabled(copied.is_some(), egui::Button::new("Paste to all clips")).clicked() {
                if let Some(c) = copied {
                    self.grade_all("Pasted the look to every clip", |x| *x = c.clone());
                }
            }
            if ui.add_enabled(!g.is_neutral(), egui::Button::new("Reset")).on_hover_text("Remove this clip's whole look").clicked() {
                g = Grade::default();
            }
        });
        ui.add_space(6.0);
        ui.add(egui::Label::new(egui::RichText::new("Tip: double-click a wheel or a slider's name to reset it. The viewer shows exactly what the export will look like.").color(DIM).small()).wrap());
        if g != old {
            self.tweak_grade(id, g);
        }
    }

    fn look_curves(&mut self, ui: &mut egui::Ui, g: &mut Grade) {
        ui.horizontal(|ui| {
            for (i, (name, colour)) in CURVE_NAMES.iter().enumerate() {
                let bent = !g.curves.channel(i).is_empty();
                let text = egui::RichText::new(*name).color(if bent { *colour } else { TEXT });
                if ui.selectable_label(self.lk.curve_ch == i, text).clicked() {
                    self.lk.curve_ch = i;
                }
            }
            if ui.add_enabled(!g.curves.channel(self.lk.curve_ch).is_empty(), egui::Button::new("Reset").small()).on_hover_text("Straighten this curve").clicked() {
                g.curves.channel_mut(self.lk.curve_ch).clear();
            }
        });
        let ch = self.lk.curve_ch;
        let mut drag = self.lk.curve_drag;
        curve_editor(ui, g.curves.channel_mut(ch), CURVE_NAMES[ch].1, &mut drag);
        self.lk.curve_drag = drag;
    }

    fn look_ranges(&mut self, ui: &mut egui::Ui, g: &mut Grade) {
        ui.horizontal_wrapped(|ui| {
            for (i, (_, name, c)) in RANGES.iter().enumerate() {
                let used = g.ranges[i].iter().any(|v| *v != 0.0);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(40.0, 20.0), Sense::click());
                ui.painter().rect_filled(r, 3.0, Color32::from_rgb(c[0], c[1], c[2]));
                if self.lk.range == i {
                    ui.painter().rect_stroke(r, 3.0, Stroke::new(2.0_f32, Color32::WHITE), StrokeKind::Outside);
                }
                if used {
                    ui.painter().circle_filled(r.right_top() + Vec2::new(-5.0, 5.0), 3.0, Color32::BLACK);
                }
                if resp.on_hover_text(*name).clicked() {
                    self.lk.range = i;
                }
            }
        });
        let ri = self.lk.range;
        ui.label(egui::RichText::new(format!("Change only the {}", RANGES[ri].1.to_lowercase())).color(DIM).small());
        row(ui, "Hue", &mut g.ranges[ri][0], -1.0..=1.0, |x| format!("{:+.0}°", x * 180.0), "Turn these colours towards another colour.");
        row(ui, "Saturation", &mut g.ranges[ri][1], -1.0..=1.0, signed, "Less or more of these colours. All the way left takes them out.");
        row(ui, "Lightness", &mut g.ranges[ri][2], -1.0..=1.0, signed, "Darker or lighter, for these colours only.");
    }

    fn look_lut(&mut self, ui: &mut egui::Ui, g: &mut Grade) {
        ui.horizontal(|ui| {
            match &g.lut {
                Some(p) => {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    ui.label(egui::RichText::new(name).color(accent())).on_hover_text(p.display().to_string());
                    if ui.small_button("Remove").clicked() {
                        g.lut = None;
                    }
                }
                None => {
                    if ui.button("Load .cube LUT…").on_hover_text("A 3D LUT file, e.g. a camera's log-to-Rec.709 LUT or a film look. It is applied first.").clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("3D LUT", &["cube"]).pick_file() {
                            match usable_lut(&p) {
                                Ok(p) => g.lut = Some(p),
                                Err(e) => self.status = format!("Could not use {}: {e}", p.display()),
                            }
                        }
                    }
                }
            }
        });
        if g.lut.as_ref().is_some_and(|p| !p.exists()) {
            ui.label(egui::RichText::new("This LUT file is missing, so the clip shows no picture. Load it again or remove it.").color(Color32::from_rgb(235, 90, 80)).small());
        }
    }
}

/// The parts of a clip's grade, one folding section each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum GradePart {
    /// One-click colour looks and the retro filters.
    Looks,
    /// Exposure, contrast, saturation, temperature, tint and the wheels.
    Light,
    Curves,
    Ranges,
    Lut,
    Mask,
}

impl GradePart {
    pub(crate) const ALL: [GradePart; 6] = [GradePart::Looks, GradePart::Light, GradePart::Curves, GradePart::Ranges, GradePart::Lut, GradePart::Mask];

    pub(crate) fn title(self) -> &'static str {
        match self {
            GradePart::Looks => "Looks and retro",
            GradePart::Light => "Light and colour",
            GradePart::Curves => "Curves",
            GradePart::Ranges => "Colour ranges",
            GradePart::Lut => "LUT",
            GradePart::Mask => "Mask",
        }
    }

    /// Put this part of the grade back to the default. A quick look only
    /// sets light and colour, so the Looks reset takes off the retro filters.
    pub(crate) fn reset(self, g: &mut Grade) {
        let d = Grade::default();
        match self {
            GradePart::Looks => g.reset_retro(),
            GradePart::Light => {
                (g.exposure, g.contrast, g.saturation, g.temperature, g.tint) = (d.exposure, d.contrast, d.saturation, d.temperature, d.tint);
                (g.shadows, g.midtones, g.highlights) = (d.shadows, d.midtones, d.highlights);
            }
            GradePart::Curves => g.curves = d.curves,
            GradePart::Ranges => g.ranges = d.ranges,
            GradePart::Lut => g.lut = None,
            GradePart::Mask => g.mask = None,
        }
    }

    /// True when this part of the grade isn't at its default.
    pub(crate) fn differs(self, g: &Grade) -> bool {
        let mut d = g.clone();
        self.reset(&mut d);
        d != *g
    }
}

fn look_looks(ui: &mut egui::Ui, g: &mut Grade) {
    crate::theme::sub_heading(ui, "Quick looks");
    ui.horizontal_wrapped(|ui| {
        for (name, look) in colour_looks() {
            if ui.button(name).clicked() {
                let lut = g.lut.take();
                let mut n = look.clone();
                n.take_retro(g);
                n.lut = lut;
                *g = n;
            }
        }
    });
    ui.add_space(8.0);
    crate::theme::sub_heading(ui, "Retro filters");
    ui.horizontal_wrapped(|ui| {
        for (name, preset) in Grade::retro_presets() {
            let on = g.has_retro() && {
                let mut a = Grade::default();
                a.take_retro(g);
                a == preset
            };
            if ui.selectable_label(on, name).clicked() {
                g.take_retro(&preset);
            }
        }
        if ui.add_enabled(g.has_retro(), egui::Button::new("None")).clicked() {
            g.reset_retro();
        }
    });
    ui.add_space(4.0);
    crate::theme::prop_row(ui, "Colours", g.palette != Palette::Full, |ui| {
        egui::ComboBox::from_id_salt("look-palette").selected_text(g.palette.name()).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
            for (p, name) in Palette::ALL {
                ui.selectable_value(&mut g.palette, p, name);
            }
        });
    });
    let (l, _) = crate::theme::prop_row(ui, "Big pixels", g.pixel_rows > 0, |ui| {
        let mut on = g.pixel_rows > 0;
        if ui.checkbox(&mut on, "").changed() {
            g.pixel_rows = if on { 240 } else { 0 };
        }
        if g.pixel_rows > 0 {
            ui.spacing_mut().slider_width = (ui.available_width() - crate::theme::VALUE_W - 20.0).max(40.0);
            ui.add(egui::Slider::new(&mut g.pixel_rows, 60..=480).suffix(" rows").logarithmic(true));
        }
    });
    if l.on_hover_text("Rows of chunky pixels: 144 is a Game Boy, 240 an old console. Double-click to turn off.").double_clicked() {
        g.pixel_rows = 0;
    }
    row(ui, "Scanlines", &mut g.scanlines, 0.0..=1.0, pct, "Dark lines across the picture, like an old TV.");
    row(ui, "Vignette", &mut g.vignette, 0.0..=1.0, pct, "Darker corners.");
    row(ui, "Grain", &mut g.grain, 0.0..=1.0, pct, "Film grain or tape noise.");
}

fn look_light(ui: &mut egui::Ui, g: &mut Grade) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        // Three across, shrinking to fit a narrow Inspector.
        let size = ((ui.available_width() - 8.0) / 3.0).clamp(72.0, 104.0);
        wheel(ui, "Shadows", &mut g.shadows, size);
        wheel(ui, "Midtones", &mut g.midtones, size);
        wheel(ui, "Highlights", &mut g.highlights, size);
    });
    ui.add_space(6.0);
    row(ui, "Exposure", &mut g.exposure, -2.0..=2.0, |x| format!("{x:+.2} stops"), "Brighter or darker, like a camera's exposure.");
    row(ui, "Contrast", &mut g.contrast, -1.0..=1.0, signed, "Flatter or punchier.");
    row(ui, "Saturation", &mut g.saturation, -1.0..=1.0, signed, "Less or more colour. All the way left is black and white.");
    row(ui, "Temperature", &mut g.temperature, -1.0..=1.0, signed, "Cooler (blue) or warmer (orange).");
    row(ui, "Tint", &mut g.tint, -1.0..=1.0, signed, "Greener or more magenta.");
}

fn look_mask(ui: &mut egui::Ui, g: &mut Grade) {
    let mut on = g.mask.is_some();
    if ui.checkbox(&mut on, "Only grade part of the picture").on_hover_text("A power window: the colour part of the look shows inside the shape (or outside it). Drag the shape in the viewer.").changed() {
        g.mask = on.then(Mask::default);
    }
    if let Some(m) = &mut g.mask {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut m.shape, MaskShape::Oval, "Oval");
            ui.selectable_value(&mut m.shape, MaskShape::Box, "Box");
            ui.checkbox(&mut m.invert, "Invert mask");
        });
        crate::theme::prop_row(ui, "Width", true, |ui| ui.add(egui::Slider::new(&mut m.size[0], 0.02..=1.0).custom_formatter(|x, _| format!("{:.0} %", x * 200.0))));
        crate::theme::prop_row(ui, "Height", true, |ui| ui.add(egui::Slider::new(&mut m.size[1], 0.02..=1.0).custom_formatter(|x, _| format!("{:.0} %", x * 200.0))));
        crate::theme::prop_row(ui, "Soft edge", true, |ui| ui.add(egui::Slider::new(&mut m.feather, 0.0..=1.0).custom_formatter(|x, _| format!("{:.0} %", x * 100.0))));
        ui.label(egui::RichText::new("On the Look page, drag the shape in the viewer to move it; drag its corner dot to resize.").color(DIM).small());
    }
}

impl App {
    /// On the Look page: the mask's outline over the viewer, draggable.
    pub(crate) fn mask_on_canvas(&mut self, ui: &mut egui::Ui) {
        let (Some(pic), Some(id)) = (self.lk.picture, self.look_target()) else { return };
        let Some(mask) = self.project.timeline.grade(id).and_then(|g| g.mask.clone()) else { return };
        if self.lk.compare {
            return;
        }
        let at = |x: f32, y: f32| Pos2::new(pic.left() + x * pic.width(), pic.top() + y * pic.height());
        let c = at(mask.center[0], mask.center[1]);
        let half = Vec2::new(mask.size[0] * pic.width(), mask.size[1] * pic.height());
        let p = ui.painter().with_clip_rect(pic);
        let stroke = Stroke::new(1.5_f32, accent());
        let soft = Stroke::new(1.0_f32, accent().gamma_multiply(0.5));
        let inner = (1.0 - mask.feather.clamp(0.0, 1.0)).max(0.0);
        match mask.shape {
            MaskShape::Oval => {
                for (scale, s) in [(1.0, stroke), (inner, soft)] {
                    let pts: Vec<Pos2> = (0..=64).map(|k| {
                        let a = k as f32 / 64.0 * std::f32::consts::TAU;
                        c + Vec2::new(a.cos() * half.x, a.sin() * half.y) * scale
                    }).collect();
                    p.add(egui::Shape::line(pts, s));
                }
            }
            MaskShape::Box => {
                p.rect_stroke(Rect::from_center_size(c, half * 2.0), 0.0, stroke, StrokeKind::Middle);
                p.rect_stroke(Rect::from_center_size(c, half * 2.0 * inner), 0.0, soft, StrokeKind::Middle);
            }
        }
        let corner = c + half;
        p.circle(corner, 5.0, Color32::WHITE, Stroke::new(1.0_f32, Color32::BLACK));
        p.circle(c, 4.0, accent(), Stroke::new(1.0_f32, Color32::BLACK));
        let size_resp = ui.interact(Rect::from_center_size(corner, Vec2::splat(16.0)), ui.id().with("mask-corner"), Sense::drag());
        let move_resp = ui.interact(Rect::from_center_size(c, half * 2.0).intersect(pic), ui.id().with("mask-body"), Sense::drag());
        let mut m = mask.clone();
        if size_resp.dragged() {
            let d = size_resp.drag_delta();
            m.size = [(m.size[0] + d.x / pic.width()).clamp(0.02, 1.0), (m.size[1] + d.y / pic.height()).clamp(0.02, 1.0)];
        } else if move_resp.dragged() {
            let d = move_resp.drag_delta();
            m.center = [(m.center[0] + d.x / pic.width()).clamp(0.0, 1.0), (m.center[1] + d.y / pic.height()).clamp(0.0, 1.0)];
        }
        size_resp.on_hover_cursor(egui::CursorIcon::ResizeNwSe);
        move_resp.on_hover_cursor(egui::CursorIcon::Move);
        if m != mask {
            let mut g = self.project.timeline.grade(id).cloned().unwrap_or_default();
            g.mask = Some(m);
            self.tweak_grade(id, g);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_grade_has_no_changed_sections() {
        let g = Grade::default();
        assert!(GradePart::ALL.iter().all(|p| !p.differs(&g)));
    }

    #[test]
    fn a_quick_look_marks_light_and_colour_only() {
        let g = colour_looks()[0].1.clone();
        let changed: Vec<GradePart> = GradePart::ALL.into_iter().filter(|p| p.differs(&g)).collect();
        assert_eq!(changed, vec![GradePart::Light]);
    }

    #[test]
    fn resetting_the_retro_filters_keeps_the_colour() {
        let mut g = Grade { exposure: 0.5, scanlines: 0.4, ..Grade::default() };
        assert!(GradePart::Looks.differs(&g));
        GradePart::Looks.reset(&mut g);
        assert!(!g.has_retro());
        assert_eq!(g.exposure, 0.5);
    }

    #[test]
    fn a_mask_and_a_lut_each_mark_their_own_section() {
        let g = Grade { mask: Some(Mask::default()), lut: Some(PathBuf::from("a.cube")), ..Grade::default() };
        let changed: Vec<GradePart> = GradePart::ALL.into_iter().filter(|p| p.differs(&g)).collect();
        assert_eq!(changed, vec![GradePart::Lut, GradePart::Mask]);
    }
}
