//! The Cutting Board tab: the step before editing. Open a long recording
//! (an hour of gameplay, say), drag across it to find the good bits, and
//! keep each one on the board. Later, put them on the timeline one by one
//! or all at once.
//!
//! The pieces are part of the project (`Project::pieces`), so the board is
//! saved with it. This page only picks them out and places them.

use crate::{App, accent, BG0, BG1, BG2, DIM, TEXT};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::{MediaId, Piece, Time};
use retrocut_media::thumbs;
use std::sync::mpsc::{channel, Receiver, Sender};

/// Height of the scrubber strip.
const STRIP_H: f32 = 90.0;
/// The shortest piece the In and Out boxes allow, so a slip of the mouse
/// can't make a piece with nothing in it.
const MIN_PIECE: f64 = 0.1;
/// How far In has to move before the preview is fetched again; ffmpeg is
/// slow next to a frame, so tiny nudges reuse the picture on screen.
const STILL_STEP: f64 = 0.1;
/// When a file is picked, the first few seconds are selected to start with,
/// so the boxes have something sensible in them.
const FIRST_PICK: f64 = 10.0;

/// A loaded preview of the In point: which file, where in it, and the RGBA
/// bytes with their size (`None` when ffmpeg could not make one).
type Still = (MediaId, f64, Option<((u32, u32), Vec<u8>)>);

pub struct State {
    /// The file shown in the scrubber.
    media: Option<MediaId>,
    /// The selection, in seconds of the file.
    a: f64,
    b: f64,
    /// Additional selections held with Shift+drag.
    extra_ranges: Vec<(f64, f64)>,
    /// Where the current drag on the strip began, in seconds.
    drag_from: Option<f64>,
    name: String,
    /// The preview on screen, and where it was taken.
    still: Option<(MediaId, f64, egui::TextureHandle)>,
    /// The last (file, In) a preview was asked for.
    asked: Option<(MediaId, f64)>,
    loading: bool,
    tx: Sender<Still>,
    rx: Receiver<Still>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel();
        State { media: None, a: 0.0, b: 0.0, extra_ranges: Vec::new(), drag_from: None, name: String::new(), still: None, asked: None, loading: false, tx, rx }
    }
}

/// What a click on the page asks for; done after the page is drawn.
enum Act {
    Select(MediaId),
    Keep,
    Place(u64),
    PlaceAll,
    Edit(u64),
    Remove(u64),
    /// Take a recording out of the project (wrong footage).
    Drop(MediaId),
}

/// `m:ss`, with the minutes running past 59 for long recordings.
fn mmss(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The second of the file under `x` on a strip from `left` that is `width` wide.
fn secs_at(x: f32, left: f32, width: f32, length: f64) -> f64 {
    if width <= 0.0 {
        return 0.0;
    }
    (((x - left) / width).clamp(0.0, 1.0) as f64) * length
}

/// Where `secs` sits on the strip, the other way round from `secs_at`.
fn x_at(secs: f64, left: f32, width: f32, length: f64) -> f32 {
    if length <= 0.0 {
        return left;
    }
    left + (secs / length).clamp(0.0, 1.0) as f32 * width
}

/// Which of `count` thumbnails shows `secs`. The worker takes them at the
/// middle of equal slices of the file, so the slice it falls in is nearest.
fn nearest_thumb(secs: f64, length: f64, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    if length <= 0.0 {
        return Some(0);
    }
    Some(((secs / length * count as f64).max(0.0) as usize).min(count - 1))
}

/// A drag can go either way; In is always the earlier end.
fn ordered(from: f64, to: f64) -> (f64, f64) {
    if to < from { (to, from) } else { (from, to) }
}

/// Keep a selection inside the file and at least `MIN_PIECE` long (or the
/// whole file, if it is shorter than that).
fn fit_range(a: f64, b: f64, length: f64) -> (f64, f64) {
    let length = length.max(0.0);
    if length < MIN_PIECE {
        return (0.0, length);
    }
    let (a, b) = ordered(a.clamp(0.0, length), b.clamp(0.0, length));
    if b - a >= MIN_PIECE {
        return (a, b);
    }
    let b = (a + MIN_PIECE).min(length);
    ((b - MIN_PIECE).max(0.0), b)
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl App {
    /// Put pieces at the end of the main storyline, as one undo step.
    fn place_pieces(&mut self, ids: &[u64]) {
        let pieces: Vec<(Piece, Time)> = ids
            .iter()
            .filter_map(|id| {
                let p = self.project.pieces.iter().find(|p| p.id == *id)?.clone();
                let len = App::media_len(self.project.media(p.media)?);
                Some((p, len))
            })
            .collect();
        let Some((first, _)) = pieces.first() else {
            self.status = "Nothing to put on the timeline: the files for these pieces are no longer in the project.".into();
            return;
        };
        let what = match pieces.len() {
            1 => format!("Put \"{}\" at the end of the timeline", first.name),
            n => format!("Put {} at the end of the timeline", plural(n, "piece")),
        };
        let missing = ids.len() - pieces.len();
        let placed = self.edit(&what, |t| {
            for (p, len) in &pieces {
                t.append(p.media, &p.name, p.start, p.duration(), *len)?;
            }
            Ok(())
        });
        // `edit` already said what went wrong if it failed.
        if placed.is_some() {
            self.status = if missing > 0 { format!("{what}. {} skipped: their files are no longer in the project.", plural(missing, "piece")) } else { format!("{what}. Undo takes it off again.") };
        }
    }

    pub(crate) fn open_in_cutting_board(&mut self, id: MediaId) {
        let len = self.project.media(id).map_or(0.0, |m| m.duration.secs());
        self.h.cutting.media = Some(id);
        self.h.cutting.a = 0.0;
        self.h.cutting.b = len.min(FIRST_PICK);
        self.h.cutting.asked = None;
        self.h.cutting.still = None;
        self.page = crate::Page::Cutting;
    }

    /// Fetch a still of the In point off the UI thread, when it has moved
    /// far enough and nothing is loading already.
    fn cutting_still(&mut self, ctx: &egui::Context) {
        let s = &mut self.h.cutting;
        while let Ok((media, at, picture)) = s.rx.try_recv() {
            s.loading = false;
            if let Some(((w, h), bytes)) = picture {
                let (w, h) = (w as usize, h as usize);
                // `from_rgba_unmultiplied` panics on a size mismatch.
                if w > 0 && h > 0 && bytes.len() == w * h * 4 {
                    let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &bytes);
                    s.still = Some((media, at, ctx.load_texture("cutting-still", image, egui::TextureOptions::LINEAR)));
                }
            }
        }
        let Some(m) = s.media.and_then(|id| self.project.media(id)) else { return };
        let fresh = match s.asked {
            Some((id, at)) => id != m.id || (at - s.a).abs() >= STILL_STEP,
            None => true,
        };
        if !fresh || s.loading {
            return;
        }
        s.loading = true;
        s.asked = Some((m.id, s.a));
        let (id, at, path, still) = (m.id, s.a, m.path.clone(), m.still);
        let size = thumbs::thumb_size(m.width, m.height, 270);
        let (tx, ctx) = (s.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let picture = thumbs::thumbnail(&path, still, at, size).map(|bytes| (size, bytes));
            tx.send((id, at, picture)).ok();
            ctx.request_repaint();
        });
    }

    /// Paint the strip of thumbnails for a file, edge to edge, at their own
    /// shape: each picture is the one nearest the time under its middle.
    fn paint_cutting_strip(&self, p: &egui::Painter, rect: Rect, media: MediaId, length: f64) {
        p.rect_filled(rect, 0.0, BG2);
        let Some(strip) = self.strips.get(&media) else { return };
        let Some(first) = strip.iter().flatten().next() else { return };
        let size = first.size_vec2();
        let w = (rect.height() * size.x / size.y.max(1.0)).max(8.0);
        let p = p.with_clip_rect(rect);
        let mut x = rect.left();
        while x < rect.right() {
            let t = secs_at(x + w * 0.5, rect.left(), rect.width(), length);
            let tex = nearest_thumb(t, length, strip.len()).and_then(|i| strip[i].as_ref()).unwrap_or(first);
            let cell = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, rect.height()));
            p.image(tex.id(), cell, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            x += w;
        }
    }

    pub(crate) fn cutting_page(&mut self, ctx: &egui::Context) {
        let mut acts: Vec<Act> = Vec::new();
        let videos: Vec<(MediaId, String, f64)> = self.project.media.iter().filter(|m| m.has_video && !m.still).map(|m| (m.id, m.name.clone(), m.duration.secs())).collect();

        // A file that left the project (or a new project) clears the pick;
        // with nothing picked, start on the first file.
        if !videos.iter().any(|v| Some(v.0) == self.h.cutting.media) {
            self.h.cutting.media = None;
            if let Some(v) = videos.first() {
                acts.push(Act::Select(v.0));
            }
        }

        egui::SidePanel::left("cutting-media").frame(egui::Frame::new().fill(BG1).inner_margin(10.0)).default_width(260.0).width_range(200.0..=400.0).show(ctx, |ui| {
            ui.label(egui::RichText::new("Recordings").font(crate::theme::title_font()).color(TEXT));
            ui.add_space(6.0);
            if videos.is_empty() {
                ui.label(egui::RichText::new("No video in this project yet. Import your footage on the Library tab, then come back to pick out the good bits.").color(DIM));
                return;
            }
            egui::ScrollArea::vertical().id_salt("cutting-files").show(ui, |ui| {
                for (id, name, secs) in &videos {
                    let count = self.project.pieces.iter().filter(|p| p.media == *id).count();
                    let mut job = egui::text::LayoutJob::default();
                    job.append(name, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: TEXT, ..Default::default() });
                    let detail = if count == 0 { format!("\n{}", mmss(*secs)) } else { format!("\n{}  ·  {} kept", mmss(*secs), plural(count, "piece")) };
                    job.append(&detail, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(11.0), color: DIM, ..Default::default() });
                    let on = self.h.cutting.media == Some(*id);
                    ui.horizontal(|ui| {
                        if ui.add_sized([(ui.available_width() - 30.0).max(60.0), 38.0], egui::SelectableLabel::new(on, job)).clicked() && !on {
                            acts.push(Act::Select(*id));
                        }
                        if ui.small_button("\u{E4F6}").on_hover_text("Wrong footage? Take it out of this project. The file on your drive is not deleted.").clicked() {
                            acts.push(Act::Drop(*id));
                        }
                    });
                }
            });
        });

        self.cutting_still(ctx);

        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0).inner_margin(16.0)).show(ctx, |ui| {
            ui.label(egui::RichText::new("Cutting Board").size(18.0).strong().color(Color32::WHITE));
            ui.label(egui::RichText::new("Drag across a recording to pick out a good bit, then keep it. Put the kept pieces on the timeline when you are ready.").color(DIM));
            ui.add_space(8.0);

            let picked = self.h.cutting.media.and_then(|id| videos.iter().find(|v| v.0 == id)).cloned();
            match picked {
                Some((id, name, length)) => self.cutting_scrubber(ui, &mut acts, id, &name, length),
                None => {
                    ui.label(egui::RichText::new("Pick a recording on the left.").color(DIM));
                }
            }

            ui.add_space(12.0);
            ui.separator();
            self.cutting_board(ui, &mut acts);
        });

        for act in acts {
            match act {
                Act::Select(id) => {
                    let length = self.project.media(id).map_or(0.0, |m| m.duration.secs());
                    let s = &mut self.h.cutting;
                    s.media = Some(id);
                    (s.a, s.b) = fit_range(0.0, FIRST_PICK, length);
                    s.extra_ranges.clear();
                    s.drag_from = None;
                }
                Act::Keep => {
                    let s = &self.h.cutting;
                    let Some(media) = s.media else { continue };
                    let mut ranges = s.extra_ranges.clone();
                    ranges.push((s.a, s.b));
                    let base_name = s.name.clone();
                    let mut kept = Vec::new();
                    for (ra, rb) in ranges {
                        if let Some(id) = self.project.add_piece(media, Time::from_secs(ra), Time::from_secs(rb), &base_name) {
                            kept.push(id);
                        }
                    }
                    if kept.is_empty() {
                        self.status = "That piece has nothing in it: move Out after In.".into();
                    } else {
                        self.dirty = true;
                        if kept.len() == 1 {
                            let name = self.project.pieces.iter().find(|p| p.id == kept[0]).map(|p| p.name.clone()).unwrap_or_default();
                            self.status = format!("Kept \"{name}\" on the board.");
                        } else {
                            self.status = format!("Kept {} pieces on the board.", kept.len());
                        }
                        self.h.cutting.extra_ranges.clear();
                        self.h.cutting.name.clear();
                    }
                }
                Act::Drop(id) => {
                    let name = self.project.media(id).map(|m| m.name.clone()).unwrap_or_default();
                    let uses = self.project.uses_of(id);
                    if uses > 0 {
                        self.status = format!("\"{name}\" is used {uses} time{} on the timeline. Delete those clips first, then take it out.", if uses == 1 { "" } else { "s" });
                    } else if self.project.remove_media(id).is_some() {
                        self.strips.remove(&id);
                        self.waves.remove(&id);
                        if self.h.cutting.media == Some(id) {
                            self.h.cutting.media = None;
                        }
                        self.dirty = true;
                        self.status = format!("Took \"{name}\" out of the project. The file is still on your drive.");
                    }
                }
                Act::Place(id) => self.place_pieces(&[id]),
                Act::PlaceAll => {
                    let ids: Vec<u64> = self.project.pieces.iter().map(|p| p.id).collect();
                    self.place_pieces(&ids);
                }
                Act::Edit(id) => {
                    let Some(p) = self.project.pieces.iter().find(|p| p.id == id).cloned() else { continue };
                    let s = &mut self.h.cutting;
                    s.media = Some(p.media);
                    (s.a, s.b) = (p.start.secs(), p.end.secs());
                    s.name = p.name.clone();
                    s.drag_from = None;
                    self.status = format!("\"{}\" is back in the scrubber. Keeping it again adds a new piece; the old one stays until you remove it.", p.name);
                }
                Act::Remove(id) => {
                    if self.project.remove_piece(id) {
                        self.dirty = true;
                        self.status = "Took the piece off the board. The file and the timeline are untouched.".into();
                    }
                }
            }
        }
    }

    /// The picked file: the strip to drag across, the In and Out boxes, the
    /// preview of the In point and the Keep button.
    fn cutting_scrubber(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>, id: MediaId, name: &str, length: f64) {
        ui.label(egui::RichText::new(format!("{name}  ({})", mmss(length))).strong().color(TEXT));
        ui.add_space(4.0);

        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), STRIP_H), Sense::click_and_drag());
        let shift = ui.input(|i| i.modifiers.shift);
        let s = &mut self.h.cutting;
        if response.drag_started() {
            if shift {
                if s.b > s.a + MIN_PIECE {
                    s.extra_ranges.push((s.a, s.b));
                }
            } else {
                s.extra_ranges.clear();
            }
            let from = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
            s.drag_from = from.map(|pos| secs_at(pos.x, rect.left(), rect.width(), length));
        }
        if response.dragged() {
            if let (Some(from), Some(pos)) = (s.drag_from, response.interact_pointer_pos()) {
                let (a, b) = ordered(from, secs_at(pos.x, rect.left(), rect.width(), length));
                (s.a, s.b) = fit_range(a, b, length);
            }
        }
        if response.drag_stopped() {
            s.drag_from = None;
        }
        let (a, b) = (s.a, s.b);
        let extra = s.extra_ranges.clone();

        let p = ui.painter_at(rect);
        self.paint_cutting_strip(&p, rect, id, length);
        let shade = Color32::from_black_alpha(160);
        if extra.is_empty() {
            let (xa, xb) = (x_at(a, rect.left(), rect.width(), length), x_at(b, rect.left(), rect.width(), length));
            p.rect_filled(Rect::from_min_max(rect.min, Pos2::new(xa, rect.bottom())), 0.0, shade);
            p.rect_filled(Rect::from_min_max(Pos2::new(xb, rect.top()), rect.max), 0.0, shade);
        } else {
            p.rect_filled(rect, 0.0, Color32::from_black_alpha(110));
            for (ea, eb) in &extra {
                let (xa, xb) = (x_at(*ea, rect.left(), rect.width(), length), x_at(*eb, rect.left(), rect.width(), length));
                let band = Rect::from_min_max(Pos2::new(xa, rect.top()), Pos2::new(xb, rect.bottom()));
                p.rect_filled(band, 0.0, accent().gamma_multiply(0.16));
                p.rect_stroke(band, 0.0_f32, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
            }
        }
        let (xa, xb) = (x_at(a, rect.left(), rect.width(), length), x_at(b, rect.left(), rect.width(), length));
        let band = Rect::from_min_max(Pos2::new(xa, rect.top()), Pos2::new(xb, rect.bottom()));
        p.rect_filled(band, 0.0, accent().gamma_multiply(0.12));
        p.rect_stroke(band, 0.0_f32, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
        let response = response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        response.on_hover_text("Drag across the recording to pick the part you want (hold Shift + drag to pick multiple parts)");

        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            // The In point's picture, so you can see where the piece starts.
            let shown = Vec2::new(256.0, 144.0);
            match self.h.cutting.still.as_ref().filter(|(m, _, _)| *m == id) {
                Some((_, _, tex)) => {
                    let size = tex.size_vec2();
                    let scale = (shown.x / size.x.max(1.0)).min(shown.y / size.y.max(1.0));
                    ui.add(egui::Image::from_texture(egui::load::SizedTexture::new(tex.id(), size * scale)));
                }
                None => {
                    let (r, _) = ui.allocate_exact_size(shown, Sense::hover());
                    ui.painter().rect_filled(r, 4.0, BG2);
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "Loading the picture…", egui::FontId::proportional(12.0), DIM);
                }
            }
            ui.add_space(12.0);
            ui.vertical(|ui| {
                let s = &mut self.h.cutting;
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("In").color(TEXT));
                    let a = ui.add(egui::DragValue::new(&mut s.a).speed(0.05).range(0.0..=length).max_decimals(2).suffix(" s"));
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("Out").color(TEXT));
                    let b = ui.add(egui::DragValue::new(&mut s.b).speed(0.05).range(0.0..=length).max_decimals(2).suffix(" s"));
                    if a.changed() || b.changed() {
                        // Whichever box moved wins; the other gives way.
                        let (lo, hi) = if a.changed() && s.a >= s.b - MIN_PIECE { (s.a, s.a + MIN_PIECE) } else if b.changed() && s.b <= s.a + MIN_PIECE { (s.b - MIN_PIECE, s.b) } else { (s.a, s.b) };
                        (s.a, s.b) = fit_range(lo, hi, length);
                    }
                });
                ui.label(egui::RichText::new(format!("{} – {}, {} long", mmss(s.a), mmss(s.b), mmss(s.b - s.a))).color(DIM));
                ui.add_space(6.0);
                let field = ui.add(egui::TextEdit::singleline(&mut s.name).hint_text("A name for this piece (optional)").desired_width(260.0));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(4.0);
                let keep_label = if s.extra_ranges.is_empty() {
                    "Keep this piece".to_string()
                } else {
                    format!("Keep {} pieces", s.extra_ranges.len() + 1)
                };
                if ui.add(egui::Button::new(egui::RichText::new(keep_label).color(Color32::BLACK)).fill(accent())).on_hover_text("Adds the picked part(s) to the board below").clicked() || enter {
                    acts.push(Act::Keep);
                }
                if ui.button("Wrong footage, remove it").on_hover_text("Takes this whole recording out of the project. The file on your drive is not deleted.").clicked() {
                    acts.push(Act::Drop(id));
                }
            });
        });
    }

    /// Every kept piece as a card, with buttons to place, edit or remove it.
    fn cutting_board(&self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let pieces = &self.project.pieces;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("The board").strong().color(TEXT));
            ui.label(egui::RichText::new(plural(pieces.len(), "piece")).color(DIM));
            if ui.add_enabled(!pieces.is_empty(), egui::Button::new("Add all to the timeline")).on_hover_text("Puts every piece at the end of the timeline, in board order. One undo takes them all off.").clicked() {
                acts.push(Act::PlaceAll);
            }
        });
        ui.add_space(6.0);
        if pieces.is_empty() {
            ui.label(egui::RichText::new("Nothing kept yet. Pick a part of a recording above and press Keep this piece.").color(DIM));
            return;
        }
        egui::ScrollArea::vertical().id_salt("cutting-board").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                for piece in pieces {
                    let media = self.project.media(piece.media);
                    egui::Frame::new().fill(BG1).stroke(Stroke::new(1.0_f32, BG2)).corner_radius(6.0_f32).inner_margin(8.0).show(ui, |ui| {
                        ui.set_width(200.0);
                        ui.vertical(|ui| {
                            let pic = Vec2::new(200.0, 112.0);
                            let tex = media.and_then(|m| {
                                let strip = self.strips.get(&m.id)?;
                                strip.get(nearest_thumb(piece.start.secs(), m.duration.secs(), strip.len())?)?.as_ref()
                            });
                            match tex {
                                Some(tex) => {
                                    ui.add(egui::Image::from_texture(egui::load::SizedTexture::new(tex.id(), pic)));
                                }
                                None => {
                                    let (r, _) = ui.allocate_exact_size(pic, Sense::hover());
                                    ui.painter().rect_filled(r, 4.0, BG2);
                                }
                            }
                            ui.add(egui::Label::new(egui::RichText::new(&piece.name).strong().color(TEXT)).truncate()).on_hover_text(&piece.name);
                            let source = media.map_or("(file no longer in the project)", |m| m.name.as_str());
                            ui.add(egui::Label::new(egui::RichText::new(source).small().color(DIM)).truncate());
                            ui.label(egui::RichText::new(format!("{} – {}  ·  {} long", mmss(piece.start.secs()), mmss(piece.end.secs()), mmss(piece.duration().secs()))).small().color(DIM));
                            ui.horizontal(|ui| {
                                let there = media.is_some();
                                if ui.add_enabled(there, egui::Button::new("Add to timeline")).on_hover_text("Puts it at the end of the timeline").clicked() {
                                    acts.push(Act::Place(piece.id));
                                }
                                if ui.add_enabled(there, egui::Button::new("Edit")).on_hover_text("Loads it back into the scrubber above").clicked() {
                                    acts.push(Act::Edit(piece.id));
                                }
                                if ui.button("\u{E4F6}").on_hover_text("Take it off the board").clicked() {
                                    acts.push(Act::Remove(piece.id));
                                }
                            });
                        });
                    });
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_minutes_and_seconds_even_past_an_hour() {
        assert_eq!(mmss(0.0), "0:00");
        assert_eq!(mmss(9.4), "0:09");
        assert_eq!(mmss(75.0), "1:15");
        assert_eq!(mmss(3725.0), "62:05");
        assert_eq!(mmss(-3.0), "0:00");
    }

    #[test]
    fn a_spot_on_the_strip_maps_to_a_second_of_the_file_and_back() {
        assert_eq!(secs_at(100.0, 100.0, 400.0, 3600.0), 0.0);
        assert_eq!(secs_at(300.0, 100.0, 400.0, 3600.0), 1800.0);
        assert_eq!(secs_at(500.0, 100.0, 400.0, 3600.0), 3600.0);
        // Dragging off either end stops at the ends of the file.
        assert_eq!(secs_at(20.0, 100.0, 400.0, 3600.0), 0.0);
        assert_eq!(secs_at(900.0, 100.0, 400.0, 3600.0), 3600.0);
        assert_eq!(secs_at(300.0, 100.0, 0.0, 3600.0), 0.0);
        assert_eq!(x_at(1800.0, 100.0, 400.0, 3600.0), 300.0);
        assert_eq!(x_at(5.0, 100.0, 400.0, 0.0), 100.0);
    }

    #[test]
    fn the_nearest_thumbnail_is_the_slice_the_time_falls_in() {
        assert_eq!(nearest_thumb(0.0, 120.0, 12), Some(0));
        assert_eq!(nearest_thumb(9.9, 120.0, 12), Some(0));
        assert_eq!(nearest_thumb(10.0, 120.0, 12), Some(1));
        assert_eq!(nearest_thumb(120.0, 120.0, 12), Some(11));
        assert_eq!(nearest_thumb(500.0, 120.0, 12), Some(11));
        assert_eq!(nearest_thumb(5.0, 120.0, 0), None);
        assert_eq!(nearest_thumb(5.0, 0.0, 1), Some(0));
    }

    #[test]
    fn a_drag_from_right_to_left_still_puts_in_before_out() {
        assert_eq!(ordered(10.0, 30.0), (10.0, 30.0));
        assert_eq!(ordered(30.0, 10.0), (10.0, 30.0));
    }

    #[test]
    fn a_selection_stays_inside_the_file_and_never_shrinks_to_nothing() {
        assert_eq!(fit_range(5.0, 20.0, 60.0), (5.0, 20.0));
        assert_eq!(fit_range(-4.0, 90.0, 60.0), (0.0, 60.0));
        assert_eq!(fit_range(20.0, 5.0, 60.0), (5.0, 20.0));
        // Too short: Out is pushed on, or In back at the end of the file.
        assert_eq!(fit_range(10.0, 10.0, 60.0), (10.0, 10.0 + MIN_PIECE));
        assert_eq!(fit_range(60.0, 60.0, 60.0), (60.0 - MIN_PIECE, 60.0));
        // A file shorter than the smallest piece is taken whole.
        assert_eq!(fit_range(0.0, 0.0, 0.05), (0.0, 0.05));
        // The first pick on a short file is the whole file.
        assert_eq!(fit_range(0.0, FIRST_PICK, 4.0), (0.0, 4.0));
    }
}
