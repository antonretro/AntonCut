//! Titles on the Edit page: the Titles tab (ready-made looks), the Titles
//! row on the timeline, the inspector, and drawing titles over the viewer,
//! where the selected one can be dragged into place.

use crate::{fonts, App, ACCENT, BG2, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::titles::{self, anim_state, Anim, TitleLook, DEFAULT_SECS};
use retrocut_core::{Time, Timeline, TitleId};

pub const CLIP_TITLE: Color32 = Color32::from_rgb(196, 84, 140);

/// What is dragged from the Titles tab onto the timeline: a preset id.
#[derive(Clone)]
pub struct TitleDrag(pub &'static str);

#[derive(Default)]
pub struct State {
    pub browsing: bool,
    pub selected: Option<TitleId>,
    /// The timeline before a run of small changes (typing, a slider drag),
    /// recorded as one undo step when the run ends.
    before: Option<Timeline>,
    /// Viewer drag: where the title's anchor point was when the drag began.
    drag_from: Option<[f32; 2]>,
    focus_text: bool,
}

fn rgb(c: [u8; 3], alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Positions offered as a 3×3 grid: (anchor, x, y).
const PLACES: [(u8, f32, f32); 9] = [
    (7, 0.06, 0.08), (8, 0.5, 0.08), (9, 0.94, 0.08),
    (4, 0.06, 0.5), (5, 0.5, 0.5), (6, 0.94, 0.5),
    (1, 0.06, 0.92), (2, 0.5, 0.92), (3, 0.94, 0.92),
];

/// Lays out and draws one title over `canvas`. Returns the text block's
/// rectangle. `local` is seconds since the title started.
fn draw_title(p: &egui::Painter, canvas: Rect, text: &str, look: &TitleLook, local: f64, duration: f64) -> Rect {
    let letters = text.chars().filter(|c| *c != '\n').count();
    let (alpha, scale, lift, shown) = anim_state(look, local, duration, letters);
    let letter = look.size * canvas.width().min(canvas.height());
    let family = fonts::family(&look.font);
    // Each line laid out in full (for its place) and as far as it is shown.
    let mut left = shown;
    let mut lines = Vec::new();
    for (i, line) in text.split('\n').enumerate() {
        let size = letter * scale * if i > 0 { look.sub_size } else { 1.0 };
        let font = FontId::new(size.max(1.0), family.clone());
        let full = p.layout_no_wrap(line.to_string(), font.clone(), Color32::WHITE);
        let n = line.chars().count().min(left);
        left -= n;
        let part: String = line.chars().take(n).collect();
        let seen = p.layout_no_wrap(part, font, Color32::WHITE);
        lines.push((full, seen));
    }
    let w = lines.iter().map(|l| l.0.size().x).fold(0.0, f32::max);
    let h: f32 = lines.iter().map(|l| l.0.size().y).sum();
    let a = look.anchor.clamp(1, 9);
    let (col, row) = ((a - 1) % 3, (a - 1) / 3); // col 0 left; row 0 bottom
    let at = canvas.min + Vec2::new(look.pos[0] * canvas.width(), look.pos[1] * canvas.height() - lift * letter);
    let x0 = at.x - w * [0.0, 0.5, 1.0][col as usize];
    let y0 = at.y - h * [1.0, 0.5, 0.0][row as usize];
    let block = Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(w, h));
    let p = p.with_clip_rect(canvas);
    let pad = letter * look.outline_size;
    let mut y = y0;
    for (full, seen) in &lines {
        let lw = full.size().x;
        let x = x0 + (w - lw) * [0.0, 0.5, 1.0][col as usize];
        let pos = Pos2::new(x, y);
        if seen.size().x > 0.0 {
            if look.boxed {
                p.rect_filled(Rect::from_min_size(pos, full.size()).expand(pad), pad * 0.4, rgb(look.outline, alpha));
            } else {
                if look.shadow {
                    p.galley_with_override_text_color(pos + Vec2::splat(pad + letter * 0.05), seen.clone(), rgb([0, 0, 0], alpha * 0.5));
                }
                if pad > 0.3 {
                    for ring in [pad, pad * 0.5] {
                        for k in 0..16 {
                            let ang = k as f32 / 16.0 * std::f32::consts::TAU;
                            p.galley_with_override_text_color(pos + Vec2::new(ang.cos(), ang.sin()) * ring, seen.clone(), rgb(look.outline, alpha));
                        }
                    }
                }
            }
            p.galley_with_override_text_color(pos, seen.clone(), rgb(look.fill, alpha));
        }
        y += full.size().y;
    }
    block
}

impl App {
    pub(crate) fn add_title_at(&mut self, preset: &str, at: Time) {
        let Some((text, look)) = titles::preset(preset) else { return };
        if self.project.timeline.clips.is_empty() {
            self.status = "Put a clip on the timeline first; titles sit on top of it.".into();
            return;
        }
        if let Some(id) = self.edit("Added title", |t| t.add_title(at, Time::from_secs(DEFAULT_SECS), text, look)) {
            self.ti.selected = Some(id);
            self.ti.focus_text = true;
            self.selected = None;
            self.t.selected = None;
        }
    }

    pub(crate) fn delete_selected_title(&mut self) -> bool {
        let Some(id) = self.ti.selected.take() else { return false };
        self.edit("Deleted title", |t| t.remove_title(id).map(|_| ()));
        true
    }

    /// A small change to the selected title, without its own undo step: the
    /// whole run of changes becomes one step when it ends.
    fn tweak(&mut self, id: TitleId, f: impl FnOnce(&mut retrocut_core::Title)) {
        if self.ti.before.is_none() {
            self.ti.before = Some(self.project.timeline.clone());
        }
        if self.project.timeline.update_title(id, f).is_ok() {
            self.rev += 1;
            self.dirty = true;
        }
    }

    /// Once per frame: close a run of tweaks once nothing is being typed or dragged.
    pub(crate) fn settle_title_edits(&mut self, ctx: &egui::Context) {
        if self.ti.before.is_some() && !ctx.is_using_pointer() && !ctx.wants_keyboard_input() {
            let before = self.ti.before.take().unwrap();
            if before != self.project.timeline {
                self.history.record(before);
                self.status = "Changed title".into();
            }
        }
    }

    // ---- the Titles tab --------------------------------------------------

    pub(crate) fn titles_browser(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let mut add: Option<&'static str> = None;
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.set_max_width(width - 16.0);
            ui.add(egui::Label::new(egui::RichText::new("Drag a title onto the timeline, or double-click to add it at the playhead. Then type your text on the right.").color(DIM).small()).wrap());
            ui.add_space(6.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(width - 16.0);
                let cols = (((width - 16.0 + 8.0) / 138.0).floor() as usize).max(1);
                let all = titles::presets();
                for row in all.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                        for (id, name, text, look) in row {
                            let drag_id = egui::Id::new(("title-tile", id));
                            let tile = ui.dnd_drag_source(drag_id, TitleDrag(id), |ui| {
                                let (rect, _) = ui.allocate_exact_size(Vec2::new(130.0, 92.0), Sense::hover());
                                let p = ui.painter();
                                let thumb = Rect::from_min_size(rect.min, Vec2::new(130.0, 73.0));
                                p.rect_filled(thumb, 4.0, Color32::from_rgb(34, 38, 52));
                                // The look itself, at rest, enlarged so it reads on a small tile.
                                let longest = text.split('\n').map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f32;
                                // Pixel fonts are about twice as wide per letter as normal ones.
                                let fit = if look.font.contains("Press Start") { 1.5 } else { 2.6 };
                                let big = TitleLook { size: (look.size * 2.6).min(0.32).min(fit / longest), ..look.clone() };
                                draw_title(p, thumb.shrink(1.0), text, &big, 30.0, 60.0);
                                p.rect_stroke(thumb, 4.0, Stroke::new(1.0_f32, Color32::from_gray(70)), StrokeKind::Inside);
                                p.text(Pos2::new(rect.left() + 1.0, thumb.bottom() + 4.0), Align2::LEFT_TOP, *name, FontId::proportional(10.5), TEXT);
                            });
                            let resp = ui.interact(tile.response.rect, drag_id.with("click"), Sense::click());
                            if resp.double_clicked() {
                                add = Some(id);
                            }
                            resp.on_hover_text(format!("{name}\nDrag onto the timeline, or double-click"));
                        }
                    });
                    ui.add_space(2.0);
                }
            });
        });
        if let Some(id) = add {
            self.add_title_at(id, self.playhead);
        }
    }

    // ---- the timeline row ------------------------------------------------

    /// Titles in their row above the tracks. Returns the one clicked.
    pub(crate) fn paint_title_row(&self, p: &egui::Painter, row: Rect, x_of: impl Fn(Time) -> f32, click: Option<Pos2>) -> Option<TitleId> {
        p.rect_filled(row, 0.0, Color32::from_rgb(22, 20, 26));
        let tl = &self.project.timeline;
        let mut hit = None;
        for t in &tl.titles {
            let Some(start) = tl.title_start(t) else { continue };
            let r = Rect::from_min_max(Pos2::new(x_of(start), row.top() + 2.0), Pos2::new(x_of(start + t.duration), row.bottom() - 2.0));
            let on = self.ti.selected == Some(t.id);
            p.rect_filled(r, 3.0, CLIP_TITLE.linear_multiply(if on { 1.0 } else { 0.8 }));
            p.rect_stroke(r, 3.0, if on { Stroke::new(2.0_f32, ACCENT) } else { Stroke::new(1.0_f32, Color32::from_black_alpha(180)) }, StrokeKind::Inside);
            let label = format!("T  {}", t.text.replace('\n', " / "));
            p.with_clip_rect(r.shrink2(Vec2::new(4.0, 0.0))).text(r.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(10.5), Color32::WHITE);
            if click.is_some_and(|pos| r.contains(pos)) {
                hit = Some(t.id);
            }
        }
        hit
    }

    pub(crate) fn select_title(&mut self, id: TitleId, double: bool) {
        self.ti.selected = Some(id);
        self.selected = None;
        self.t.selected = None;
        if double {
            self.ti.focus_text = true;
        }
    }

    // ---- the viewer --------------------------------------------------------

    /// Draw the titles showing at the playhead. The selected one gets a
    /// frame and can be dragged to move it; clicking a title selects it.
    pub(crate) fn titles_on_canvas(&mut self, ui: &mut egui::Ui, canvas: Rect) {
        let t = self.playhead;
        let tl = &self.project.timeline;
        let showing: Vec<(TitleId, f64, f64)> = tl
            .titles
            .iter()
            .filter_map(|x| {
                let start = tl.title_start(x)?;
                (t >= start && t < start + x.duration).then(|| (x.id, (t - start).secs(), x.duration.secs()))
            })
            .collect();
        let p = ui.painter().clone();
        let mut picked = None;
        for (id, local, len) in showing {
            let Some(title) = self.project.timeline.title(id).cloned() else { continue };
            // While moving it, show it fully in.
            let local = if self.ti.drag_from.is_some() && self.ti.selected == Some(id) { len / 2.0 } else { local };
            let block = draw_title(&p, canvas, &title.text, &title.look, local, len);
            let resp = ui.interact(block.expand(6.0), ui.id().with(("title-on-canvas", id)), Sense::click_and_drag());
            if self.ti.selected == Some(id) {
                p.rect_stroke(block.expand(6.0), 3.0, Stroke::new(1.5_f32, ACCENT), StrokeKind::Outside);
                if resp.drag_started() {
                    self.ti.drag_from = Some(title.look.pos);
                }
                if resp.dragged() {
                    let d = resp.drag_delta();
                    let (dx, dy) = (d.x / canvas.width(), d.y / canvas.height());
                    self.tweak(id, |x| x.look.pos = [(x.look.pos[0] + dx).clamp(0.0, 1.0), (x.look.pos[1] + dy).clamp(0.0, 1.0)]);
                }
                if resp.drag_stopped() {
                    self.ti.drag_from = None;
                }
                resp.on_hover_cursor(egui::CursorIcon::Move);
            } else if resp.clicked() {
                picked = Some(id);
            }
        }
        if let Some(id) = picked {
            self.select_title(id, false);
        }
    }

    // ---- the inspector -----------------------------------------------------

    pub(crate) fn title_inspector(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.ti.selected else { return };
        let Some(title) = self.project.timeline.title(id).cloned() else {
            self.ti.selected = None;
            return;
        };
        let head = crate::strip(ui, 26.0, BG2);
        ui.painter().text(head.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, "Title", FontId::proportional(12.0), TEXT);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut text = title.text.clone();
                let edit = ui.add(egui::TextEdit::multiline(&mut text).desired_rows(3).desired_width(f32::INFINITY).hint_text("Type your title. Enter makes a smaller second line."));
                if std::mem::take(&mut self.ti.focus_text) {
                    edit.request_focus();
                }
                if edit.changed() {
                    self.tweak(id, |t| t.text = text.clone());
                }
                ui.add_space(8.0);

                let l = title.look.clone();
                let mut look = l.clone();
                egui::Grid::new("title-look").num_columns(2).spacing([10.0, 7.0]).show(ui, |ui| {
                    ui.label(egui::RichText::new("Look").color(DIM));
                    egui::ComboBox::from_id_salt("title-preset").selected_text("Apply a look…").width(170.0).show_ui(ui, |ui| {
                        for (_, name, _, preset) in titles::presets() {
                            if ui.selectable_label(false, name).clicked() {
                                look = preset;
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Font").color(DIM));
                    egui::ComboBox::from_id_salt("title-font").selected_text(&look.font).width(170.0).height(300.0).show_ui(ui, |ui| {
                        for f in fonts::list() {
                            let label = egui::RichText::new(f.name).family(egui::FontFamily::Name(f.family.clone().into())).size(15.0);
                            if ui.selectable_label(look.font == f.name, label).clicked() {
                                look.font = f.name.to_string();
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Size").color(DIM));
                    let mut pct = look.size * 100.0;
                    if ui.add(egui::Slider::new(&mut pct, 2.0..=30.0).suffix(" %").max_decimals(1)).changed() {
                        look.size = pct / 100.0;
                    }
                    ui.end_row();
                    if title.text.contains('\n') {
                        ui.label(egui::RichText::new("Lines 2+").color(DIM));
                        ui.add(egui::Slider::new(&mut look.sub_size, 0.2..=1.0).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)));
                        ui.end_row();
                    }
                    ui.label(egui::RichText::new("Colours").color(DIM));
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgb(&mut look.fill).on_hover_text("Text");
                        ui.color_edit_button_srgb(&mut look.outline).on_hover_text(if look.boxed { "Box" } else { "Outline" });
                        ui.checkbox(&mut look.boxed, "Box");
                        ui.checkbox(&mut look.shadow, "Shadow");
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new(if look.boxed { "Box padding" } else { "Outline" }).color(DIM));
                    ui.add(egui::Slider::new(&mut look.outline_size, 0.0..=0.6).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)));
                    ui.end_row();
                    ui.label(egui::RichText::new("Place").color(DIM));
                    egui::Grid::new("title-place").spacing([3.0, 3.0]).show(ui, |ui| {
                        for (k, (anchor, x, y)) in PLACES.iter().enumerate() {
                            let on = look.anchor == *anchor && (look.pos[0] - x).abs() < 0.01 && (look.pos[1] - y).abs() < 0.01;
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(22.0, 14.0), Sense::click());
                            ui.painter().rect_filled(r, 2.0, if on { ACCENT } else if resp.hovered() { Color32::from_gray(90) } else { Color32::from_gray(55) });
                            if resp.on_hover_text("Move the title here (or drag it in the viewer)").clicked() {
                                (look.anchor, look.pos) = (*anchor, [*x, *y]);
                            }
                            if k % 3 == 2 {
                                ui.end_row();
                            }
                        }
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Animate in").color(DIM));
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("title-anim").selected_text(look.anim.name()).width(100.0).show_ui(ui, |ui| {
                            for a in Anim::ALL {
                                ui.selectable_value(&mut look.anim, a, a.name());
                            }
                        });
                        ui.add(egui::DragValue::new(&mut look.anim_secs).range(0.05..=3.0).speed(0.02).suffix(" s"));
                    });
                    ui.end_row();
                    ui.label(egui::RichText::new("Fade out").color(DIM));
                    ui.checkbox(&mut look.fade_out, "at the end");
                    ui.end_row();
                    ui.label(egui::RichText::new("Length").color(DIM));
                    let mut secs = title.duration.secs() as f32;
                    if ui.add(egui::Slider::new(&mut secs, 0.5..=30.0).suffix(" s").max_decimals(1)).changed() {
                        self.tweak(id, |t| t.duration = Time::from_secs(secs as f64));
                    }
                    ui.end_row();
                });
                if look != l {
                    self.tweak(id, |t| t.look = look.clone());
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Start at playhead").clicked() {
                        let at = self.playhead;
                        self.edit("Moved title", |t| t.move_title(id, at));
                    }
                    if ui.button("Delete").clicked() {
                        self.delete_selected_title();
                    }
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Tip: drag the title in the viewer to place it exactly.").color(DIM).small());
            });
        });
    }
}
