//! The Look page: colour grade and retro filters for one clip at a time.
//!
//! The grade is drawn by the same ffmpeg filters in the viewer and the
//! export, so the viewer here shows exactly what will be shipped.

use crate::{App, ACCENT, BG2, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::grade::{curve_at, wheel_rgb, Mask, MaskShape, RANGES};
use retrocut_core::{ClipId, Grade, Palette, Timeline};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct State {
    /// The timeline before a run of slider drags, recorded as one undo step.
    before: Option<Timeline>,
    /// Copied grade, for Paste.
    copied: Option<Grade>,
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
fn wheel(ui: &mut egui::Ui, label: &str, p: &mut [f32; 2]) -> bool {
    let size = 104.0;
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
    painter.text(Pos2::new(c.x, rect.bottom() - 7.0), Align2::CENTER_CENTER, label, FontId::proportional(11.5), if on { ACCENT } else { TEXT });
    resp.on_hover_text("Drag the dot towards a colour to add it. Double-click to reset.");
    changed
}

/// A labelled slider row with a reset on double-click of the label.
fn row(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, fmt: fn(f32) -> String, tip: &str) {
    let l = ui.add(egui::Label::new(egui::RichText::new(label).color(if *v != 0.0 { TEXT } else { DIM })).sense(Sense::click()));
    if l.on_hover_text(format!("{tip}\nDouble-click to reset.")).double_clicked() {
        *v = 0.0;
    }
    ui.add(egui::Slider::new(v, range).custom_formatter(move |x, _| fmt(x as f32)));
    ui.end_row();
}

fn signed(x: f32) -> String {
    format!("{:+.0}", x * 100.0)
}

fn pct(x: f32) -> String {
    format!("{:.0} %", x * 100.0)
}

/// Checks a `.cube` file and returns a path that's safe to hand to ffmpeg
/// (a copy in RetroCut's LUT folder when the name has a quote in it).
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
            if tl.clips.iter().any(|c| c.id == id && has_video(c.media)) || tl.connected.iter().any(|c| c.id == id && c.lane > 0 && has_video(c.media)) {
                return Some(id);
            }
        }
        let span = tl.span_at(self.playhead.min(tl.duration() - retrocut_core::Time::from_frames(1, 600, 1)))?;
        tl.clip(span.id).filter(|c| has_video(c.media)).map(|c| c.id)
    }

    fn clip_name(&self, id: ClipId) -> String {
        let tl = &self.project.timeline;
        tl.clips.iter().find(|c| c.id == id).map(|c| c.name.clone()).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.name.clone())).unwrap_or_default()
    }

    /// A small change to a grade; a run of them is one undo step.
    fn tweak_grade(&mut self, id: ClipId, g: Grade) {
        if self.lk.before.is_none() {
            self.lk.before = Some(self.project.timeline.clone());
        }
        if let Some(slot) = self.project.timeline.grade_mut(id) {
            *slot = g;
            self.rev += 1;
            self.dirty = true;
            if self.lk.compare {
                self.lk.compare = false;
            }
        }
    }

    pub(crate) fn settle_look_edits(&mut self, ctx: &egui::Context) {
        if self.lk.before.is_some() && !ctx.is_using_pointer() && !ctx.wants_keyboard_input() {
            let before = self.lk.before.take().unwrap();
            if before != self.project.timeline {
                self.history.record(before);
                self.status = "Changed the look".into();
            }
        }
    }

    /// A one-step change to many grades at once.
    fn grade_all(&mut self, what: &str, f: impl Fn(&mut Grade)) {
        let ids: Vec<ClipId> = {
            let tl = &self.project.timeline;
            let video = |m| self.project.media(m).is_some_and(|x| x.has_video);
            tl.clips.iter().filter(|c| video(c.media)).map(|c| c.id).chain(tl.connected.iter().filter(|c| c.lane > 0 && video(c.media)).map(|c| c.id)).collect()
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

    pub(crate) fn look_inspector(&mut self, ui: &mut egui::Ui) {
        let head = crate::strip(ui, 26.0, BG2);
        let target = self.look_target();
        let title = match target {
            Some(id) => format!("Look  ·  {}", self.clip_name(id)),
            None => "Look".into(),
        };
        ui.painter().text(head.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, title, FontId::proportional(12.0), TEXT);
        let Some(id) = target else {
            egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new("Move the playhead over a video clip, or click one on the timeline, to give it a look.").color(DIM)).wrap());
            });
            return;
        };
        let old = self.project.timeline.grade(id).cloned().unwrap_or_default();
        let mut g = old.clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let mut compare = self.lk.compare;
                    if ui.toggle_value(&mut compare, "Before / after").on_hover_text("Show every clip without its look, to compare (\\)").changed() {
                        self.lk.compare = compare;
                        self.rev += 1;
                    }
                    if self.lk.compare {
                        ui.label(egui::RichText::new("showing the original").color(ACCENT).small());
                    }
                });
                ui.add_space(6.0);

                section(ui, "Quick looks");
                ui.horizontal_wrapped(|ui| {
                    for (name, look) in colour_looks() {
                        if ui.button(name).clicked() {
                            let lut = g.lut.take();
                            let mut n = look.clone();
                            n.take_retro(&g);
                            n.lut = lut;
                            g = n;
                        }
                    }
                });
                ui.add_space(8.0);

                section(ui, "Colour wheels");
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    wheel(ui, "Shadows", &mut g.shadows);
                    wheel(ui, "Midtones", &mut g.midtones);
                    wheel(ui, "Highlights", &mut g.highlights);
                });
                ui.add_space(6.0);

                section(ui, "Light and colour");
                egui::Grid::new("look-sliders").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    row(ui, "Exposure", &mut g.exposure, -2.0..=2.0, |x| format!("{x:+.2} stops"), "Brighter or darker, like a camera's exposure.");
                    row(ui, "Contrast", &mut g.contrast, -1.0..=1.0, signed, "Flatter or punchier.");
                    row(ui, "Saturation", &mut g.saturation, -1.0..=1.0, signed, "Less or more colour. All the way left is black and white.");
                    row(ui, "Temperature", &mut g.temperature, -1.0..=1.0, signed, "Cooler (blue) or warmer (orange).");
                    row(ui, "Tint", &mut g.tint, -1.0..=1.0, signed, "Greener or more magenta.");
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("LUT").color(if g.lut.is_some() { TEXT } else { DIM }));
                    match &g.lut {
                        Some(p) => {
                            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            ui.label(egui::RichText::new(name).color(ACCENT)).on_hover_text(p.display().to_string());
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
                ui.add_space(10.0);

                section(ui, "Curves");
                ui.horizontal(|ui| {
                    for (i, (name, colour)) in CURVE_NAMES.iter().enumerate() {
                        let bent = !g.curves.channel(i).is_empty();
                        let text = egui::RichText::new(*name).color(if bent { *colour } else { TEXT });
                        if ui.selectable_label(self.lk.curve_ch == i, text).clicked() {
                            self.lk.curve_ch = i;
                        }
                    }
                    if ui.add_enabled(!g.curves.channel(self.lk.curve_ch).is_empty(), egui::Button::new("Reset").small()).clicked() {
                        g.curves.channel_mut(self.lk.curve_ch).clear();
                    }
                });
                let ch = self.lk.curve_ch;
                let mut drag = self.lk.curve_drag;
                curve_editor(ui, g.curves.channel_mut(ch), CURVE_NAMES[ch].1, &mut drag);
                self.lk.curve_drag = drag;
                ui.add_space(10.0);

                section(ui, "Colour ranges");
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
                egui::Grid::new("look-range").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    row(ui, "Hue", &mut g.ranges[ri][0], -1.0..=1.0, |x| format!("{:+.0}°", x * 180.0), "Turn these colours towards another colour.");
                    row(ui, "Saturation", &mut g.ranges[ri][1], -1.0..=1.0, signed, "Less or more of these colours. All the way left takes them out.");
                    row(ui, "Lightness", &mut g.ranges[ri][2], -1.0..=1.0, signed, "Darker or lighter, for these colours only.");
                });
                ui.add_space(10.0);

                section(ui, "Mask");
                let mut on = g.mask.is_some();
                if ui.checkbox(&mut on, "Only grade part of the picture").on_hover_text("A power window: the colour part of the look shows inside the shape (or outside it). Drag the shape in the viewer.").changed() {
                    g.mask = on.then(Mask::default);
                }
                if let Some(m) = &mut g.mask {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut m.shape, MaskShape::Oval, "Oval");
                        ui.selectable_value(&mut m.shape, MaskShape::Box, "Box");
                        ui.checkbox(&mut m.invert, "Grade the outside");
                    });
                    egui::Grid::new("look-mask").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        ui.label(egui::RichText::new("Width").color(TEXT));
                        ui.add(egui::Slider::new(&mut m.size[0], 0.02..=1.0).custom_formatter(|x, _| format!("{:.0} %", x * 200.0)));
                        ui.end_row();
                        ui.label(egui::RichText::new("Height").color(TEXT));
                        ui.add(egui::Slider::new(&mut m.size[1], 0.02..=1.0).custom_formatter(|x, _| format!("{:.0} %", x * 200.0)));
                        ui.end_row();
                        ui.label(egui::RichText::new("Soft edge").color(TEXT));
                        ui.add(egui::Slider::new(&mut m.feather, 0.0..=1.0).custom_formatter(|x, _| format!("{:.0} %", x * 100.0)));
                        ui.end_row();
                    });
                    ui.label(egui::RichText::new("Drag the shape in the viewer to move it; drag its corner dot to resize.").color(DIM).small());
                }
                ui.add_space(10.0);

                section(ui, "Retro");
                ui.horizontal_wrapped(|ui| {
                    for (name, preset) in Grade::retro_presets() {
                        let on = g.has_retro() && {
                            let mut a = Grade::default();
                            a.take_retro(&g);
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
                egui::Grid::new("look-retro").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new("Colours").color(if g.palette != Palette::Full { TEXT } else { DIM }));
                    egui::ComboBox::from_id_salt("look-palette").selected_text(g.palette.name()).width(160.0).show_ui(ui, |ui| {
                        for (p, name) in Palette::ALL {
                            ui.selectable_value(&mut g.palette, p, name);
                        }
                    });
                    ui.end_row();
                    let l = ui.add(egui::Label::new(egui::RichText::new("Big pixels").color(if g.pixel_rows > 0 { TEXT } else { DIM })).sense(Sense::click()));
                    if l.on_hover_text("Rows of chunky pixels: 144 is a Game Boy, 240 an old console. Double-click to turn off.").double_clicked() {
                        g.pixel_rows = 0;
                    }
                    ui.horizontal(|ui| {
                        let mut on = g.pixel_rows > 0;
                        if ui.checkbox(&mut on, "").changed() {
                            g.pixel_rows = if on { 240 } else { 0 };
                        }
                        if g.pixel_rows > 0 {
                            ui.add(egui::Slider::new(&mut g.pixel_rows, 60..=480).suffix(" rows").logarithmic(true));
                        }
                    });
                    ui.end_row();
                    row(ui, "Scanlines", &mut g.scanlines, 0.0..=1.0, pct, "Dark lines across the picture, like an old TV.");
                    row(ui, "Vignette", &mut g.vignette, 0.0..=1.0, pct, "Darker corners.");
                    row(ui, "Grain", &mut g.grain, 0.0..=1.0, pct, "Film grain or tape noise.");
                });
                ui.add_space(12.0);

                section(ui, "This clip");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Copy look").clicked() {
                        self.lk.copied = Some(g.clone());
                        self.status = "Copied the look".into();
                    }
                    let copied = self.lk.copied.clone();
                    if ui.add_enabled(copied.is_some(), egui::Button::new("Paste")).on_hover_text("Give this clip the copied look").clicked() {
                        g = copied.clone().unwrap();
                    }
                    if ui.add_enabled(copied.is_some(), egui::Button::new("Paste to all clips")).clicked() {
                        let c = copied.unwrap();
                        self.grade_all("Pasted the look to every clip", |x| *x = c.clone());
                    }
                    if ui.add_enabled(!g.is_neutral(), egui::Button::new("Reset")).on_hover_text("Remove this clip's whole look").clicked() {
                        g = Grade::default();
                    }
                });
                ui.add_space(6.0);
                ui.add(egui::Label::new(egui::RichText::new("Tip: double-click a wheel or a slider's name to reset it. The viewer shows exactly what the export will look like.").color(DIM).small()).wrap());
            });
        });
        if g != old {
            self.tweak_grade(id, g);
        }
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
        let stroke = Stroke::new(1.5_f32, ACCENT);
        let soft = Stroke::new(1.0_f32, ACCENT.gamma_multiply(0.5));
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
        p.circle(c, 4.0, ACCENT, Stroke::new(1.0_f32, Color32::BLACK));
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

fn section(ui: &mut egui::Ui, name: &str) {
    ui.label(egui::RichText::new(name).color(TEXT).strong());
    let r = ui.available_rect_before_wrap();
    ui.painter().line_segment([Pos2::new(r.left(), r.top()), Pos2::new(r.right(), r.top())], Stroke::new(1.0_f32, crate::LINE));
    ui.add_space(4.0);
}
