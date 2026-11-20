//! Choose which part of its footage a clip uses: double-click a clip on the
//! timeline and its whole file is shown as a strip of pictures, with its
//! sound under it. A box marks the part the clip uses. Pan: drag the box
//! (or click where it should go) to pick another part of a long recording.
//! Trim: drag either end of the box to use more or less of it. The clip
//! keeps its start on the timeline and grows or shrinks to match. A large
//! preview shows the middle of the chosen part. "Use this part" is one undo
//! step.

use crate::{accent, App, DIM, TEXT};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use retrocut_core::{ClipId, MediaId, Time};
use std::sync::{Arc, Mutex};

/// A frame being made for the preview: (seconds into the file, picture).
type Frame = Arc<Mutex<Option<(f64, (u32, u32), Vec<u8>)>>>;

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Move,
    Start,
    End,
}

/// The shortest part a clip may use, seconds.
const MIN_LEN: f64 = 0.2;

#[derive(Clone)]
struct Picker {
    clip: ClipId,
    /// While dragging: what is dragged, where the pointer started, and the
    /// part (start, length) then.
    drag_from: Option<(Grab, f32, f64, f64)>,
    /// The part (start, length) as chosen here, not applied yet.
    pending: Option<(f64, f64)>,
    /// The preview frame asked for (seconds), and where it arrives.
    asked: Option<f64>,
    frame: Frame,
    texture: Option<(f64, egui::TextureHandle)>,
}

fn key() -> egui::Id {
    egui::Id::new("footage-picker")
}

/// "1:02:33" / "4:05.2".
fn clock(secs: f64) -> String {
    let s = secs.max(0.0);
    let (h, m, r) = ((s / 3600.0) as u64, ((s % 3600.0) / 60.0) as u64, s % 60.0);
    if h > 0 { format!("{h}:{m:02}:{:02}", r as u64) } else { format!("{m}:{r:04.1}") }
}

impl App {
    /// What the clip shows: (file, part start, part length, file length, name).
    pub(crate) fn clip_footage(&self, id: ClipId) -> Option<(MediaId, f64, f64, f64, String)> {
        let tl = &self.project.timeline;
        if let Some(c) = tl.clips.iter().find(|c| c.id == id) {
            let len = self.project.media(c.media).map_or(c.media_duration.secs(), |m| m.duration.secs());
            return Some((c.media, c.source_in.secs(), c.duration.secs(), len, c.name.clone()));
        }
        let c = tl.connected.iter().find(|c| c.id == id)?;
        let len = self.project.media(c.media)?.duration.secs();
        Some((c.media, c.source_in.secs(), c.duration.secs(), len, c.name.clone()))
    }

    /// Opens the picker for a clip with picture or sound from a file.
    pub(crate) fn open_footage_picker(&mut self, ctx: &egui::Context, id: ClipId) {
        let Some((media, ..)) = self.clip_footage(id) else { return };
        if self.project.media(media).is_none_or(|m| m.still) {
            return; // a still picture has no other part to pick
        }
        ctx.data_mut(|d| d.insert_temp(key(), Picker { clip: id, drag_from: None, pending: None, asked: None, frame: Arc::new(Mutex::new(None)), texture: None }));
    }

    pub(crate) fn footage_picker_window(&mut self, ctx: &egui::Context) {
        let Some(mut st) = ctx.data(|d| d.get_temp::<Picker>(key())) else { return };
        let Some((media, src_in, dur, len, name)) = self.clip_footage(st.clip) else {
            ctx.data_mut(|d| d.remove::<Picker>(key()));
            return;
        };
        let path = self.project.media(media).map(|m| m.path.clone());
        let mut apply = false;
        let mut open = true;
        let (chosen, chosen_len) = st.pending.unwrap_or((src_in, dur));
        let chosen_len = chosen_len.clamp(MIN_LEN.min(len), len);
        let chosen = chosen.clamp(0.0, (len - chosen_len).max(0.0));
        let max_in = (len - chosen_len).max(0.0);

        // The preview: a real frame from the middle of the chosen part,
        // made on a thread of its own once the box stops moving.
        let mid = chosen + chosen_len / 2.0;
        if st.drag_from.is_none() && st.asked.is_none_or(|a| (a - mid).abs() > 0.05) {
            if let Some(path) = path.clone() {
                st.asked = Some(mid);
                let slot = st.frame.clone();
                let c = ctx.clone();
                std::thread::spawn(move || {
                    let size = (480, 270);
                    if let Some(rgba) = retrocut_media::thumbs::thumbnail(&path, false, mid, size) {
                        *slot.lock().unwrap() = Some((mid, size, rgba));
                        c.request_repaint();
                    }
                });
            }
        }
        if let Some((at, size, rgba)) = st.frame.lock().unwrap().take() {
            let img = egui::ColorImage::from_rgba_unmultiplied([size.0 as usize, size.1 as usize], &rgba);
            // Update the one picture in place: freeing it and making a new one
            // while the old is still being drawn crashed the renderer.
            match st.texture.as_mut() {
                Some((shown, tex)) => {
                    tex.set(img, Default::default());
                    *shown = at;
                }
                None => st.texture = Some((at, ctx.load_texture("footage-picker-frame", img, Default::default()))),
            }
        }

        egui::Window::new(format!("Choose footage: {name}"))
            .open(&mut open)
            .default_width(940.0)
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "This clip uses {} to {} of {} ({:.1} s{}).",
                        clock(chosen),
                        clock(chosen + chosen_len),
                        clock(len),
                        chosen_len,
                        if (chosen_len - dur).abs() > 0.01 { format!(", was {dur:.1} s") } else { String::new() }
                    ))
                    .color(TEXT),
                );
                ui.label(egui::RichText::new("Pan: drag the box, or click where it should go. Trim: drag either end. The clip keeps its start on the timeline.").small().color(DIM));
                ui.add_space(4.0);
                if let Some((_, tex)) = &st.texture {
                    let w = ui.available_width().min(480.0);
                    ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(w, w * 9.0 / 16.0)));
                }
                ui.add_space(4.0);
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 96.0), Sense::click_and_drag());
                let p = ui.painter_at(rect);
                let strip = Rect::from_min_size(rect.min, Vec2::new(w, 66.0));
                p.rect_filled(rect, 3.0, Color32::from_gray(18));
                if let Some(tiles) = self.strips.get(&media) {
                    let n = tiles.len().max(1) as f32;
                    for (i, t) in tiles.iter().enumerate() {
                        if let Some(tex) = t {
                            let r = Rect::from_min_size(Pos2::new(strip.left() + i as f32 * w / n, strip.top()), Vec2::new(w / n, strip.height()));
                            p.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                        }
                    }
                }
                let x_of = |t: f64| rect.left() + (t / len.max(1e-3)) as f32 * w;
                let t_of = |x: f32| ((x - rect.left()) / w) as f64 * len;
                // The sound under the pictures, 50 peaks a second.
                if let Some(peaks) = self.waves.get(&media) {
                    let wave = Rect::from_min_max(Pos2::new(rect.left(), strip.bottom() + 2.0), rect.max);
                    let rate = retrocut_media::thumbs::WAVE_RATE as f64;
                    let mut x = wave.left();
                    while x < wave.right() {
                        let (a, b) = ((t_of(x) * rate) as usize, (t_of(x + 1.0) * rate).ceil() as usize);
                        let v = peaks.get(a..b.max(a + 1).min(peaks.len())).map_or(0.0, |s| s.iter().copied().fold(0.0, f32::max));
                        let h = (v.sqrt() * wave.height() * 0.5).max(0.5);
                        p.line_segment([Pos2::new(x, wave.center().y - h), Pos2::new(x, wave.center().y + h)], Stroke::new(1.0_f32, Color32::from_gray(110)));
                        x += 1.0;
                    }
                }
                // The part used: everything else is dimmed.
                let (a, b) = (x_of(chosen), x_of(chosen + chosen_len).max(x_of(chosen) + 4.0));
                p.rect_filled(Rect::from_x_y_ranges(rect.left()..=a, rect.y_range()), 0.0, Color32::from_black_alpha(160));
                p.rect_filled(Rect::from_x_y_ranges(b..=rect.right(), rect.y_range()), 0.0, Color32::from_black_alpha(160));
                p.rect_stroke(Rect::from_x_y_ranges(a..=b, rect.y_range()), 2.0, Stroke::new(2.0_f32, accent()), egui::StrokeKind::Inside);
                // The box's ends are handles: drag them to trim.
                for x in [a, b] {
                    p.rect_filled(Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::new(6.0, 34.0)), 2.0, accent());
                }
                let grab_at = |pos: Pos2| {
                    if (pos.x - a).abs() <= 7.0 {
                        Some(Grab::Start)
                    } else if (pos.x - b).abs() <= 7.0 {
                        Some(Grab::End)
                    } else if pos.x > a && pos.x < b {
                        Some(Grab::Move)
                    } else {
                        None
                    }
                };
                if let Some(g) = resp.hover_pos().and_then(grab_at) {
                    ui.ctx().set_cursor_icon(if g == Grab::Move { egui::CursorIcon::Grab } else { egui::CursorIcon::ResizeHorizontal });
                }
                if resp.drag_started() {
                    // What is grabbed is decided where the button went down,
                    // not a few pixels into the drag (that missed the ends).
                    if let Some(pos) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
                        st.drag_from = Some(match grab_at(pos) {
                            Some(g) => (g, pos.x, chosen, chosen_len),
                            None => (Grab::Move, pos.x, (t_of(pos.x) - chosen_len / 2.0).clamp(0.0, max_in), chosen_len),
                        });
                    }
                }
                if let (Some((g, x0, in0, len0)), Some(pos)) = (st.drag_from, resp.interact_pointer_pos()) {
                    if resp.dragged() {
                        let d = (pos.x - x0) as f64 / w as f64 * len;
                        st.pending = Some(match g {
                            Grab::Move => ((in0 + d).clamp(0.0, (len - len0).max(0.0)), len0),
                            // Trimming the start keeps the end of the part where it was.
                            Grab::Start => {
                                let new_in = (in0 + d).clamp(0.0, in0 + len0 - MIN_LEN);
                                (new_in, in0 + len0 - new_in)
                            }
                            Grab::End => (in0, (len0 + d).clamp(MIN_LEN, len - in0)),
                        });
                    }
                }
                if resp.drag_stopped() {
                    st.drag_from = None;
                }
                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        st.pending = Some(((t_of(pos.x) - chosen_len / 2.0).clamp(0.0, max_in), chosen_len));
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    for (label, d) in [("-10 s", -10.0), ("-1 s", -1.0), ("+1 s", 1.0), ("+10 s", 10.0)] {
                        if ui.button(label).clicked() {
                            st.pending = Some(((chosen + d).clamp(0.0, max_in), chosen_len));
                        }
                    }
                    ui.separator();
                    let changed = (chosen - src_in).abs() > 1e-3 || (chosen_len - dur).abs() > 1e-3;
                    if ui.add_enabled(changed, egui::Button::new(egui::RichText::new("Use this part").strong())).clicked() {
                        apply = true;
                    }
                    if ui.add_enabled(changed, egui::Button::new("Back to where it was")).clicked() {
                        st.pending = None;
                    }
                });
            });

        if apply {
            let (slip, grow) = (Time::from_secs(chosen - src_in), Time::from_secs(chosen_len - dur));
            let id = st.clip;
            let media_len = Time::from_secs(len);
            let main = self.project.timeline.clips.iter().any(|c| c.id == id);
            // Same start on the timeline: pan the part, then trim its end.
            // Shrink first and grow last, so it never runs past the file's end.
            let done = self.edit("Picked another part of the footage", |t| {
                let pan = |t: &mut retrocut_core::Timeline| if main { t.slip_clip(id, slip) } else { t.slip_connected(id, slip, media_len) };
                let trim = |t: &mut retrocut_core::Timeline| if main { t.trim_end(id, grow) } else { t.trim_connected_end(id, grow, media_len) };
                if grow < Time::ZERO {
                    trim(t)?;
                    pan(t)
                } else {
                    pan(t)?;
                    trim(t)
                }
            });
            if done.is_some() {
                st.pending = None;
                self.status = format!("The clip now uses {} to {} of its footage ({:.1} s).", clock(chosen), clock(chosen + chosen_len), chosen_len);
            }
        }
        if open {
            ctx.data_mut(|d| d.insert_temp(key(), st));
        } else {
            ctx.data_mut(|d| d.remove::<Picker>(key()));
        }
    }
}
