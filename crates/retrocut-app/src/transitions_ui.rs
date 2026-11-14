//! Transitions on the Edit page: the browser (with moving previews), the
//! boxes drawn over cuts on the timeline, and the controls for the selected
//! transition.
//!
//! Drag a transition onto a cut, double-click one to put it on the cut
//! nearest the playhead, or press Ctrl+T for a cross dissolve (like Resolve).

use crate::{App, accent, BG2, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::transitions::{self, DEFAULT_KIND, DEFAULT_SECS, FAVOURITES, KINDS};
use retrocut_core::{ClipId, Time, TransitionId};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::mpsc::{channel, Receiver, Sender};

const PREVIEW: (u32, u32) = (96, 54);
const PREVIEW_FRAMES: usize = 14;

/// A transition's id and its preview frames (RGBA).
type Preview = (String, Vec<Vec<u8>>);

/// What is dragged from the browser onto the timeline.
#[derive(Clone)]
pub struct Dragged(pub String);

pub struct State {
    /// Show the transitions browser instead of the media pool.
    pub browsing: bool,
    pub selected: Option<TransitionId>,
    search: String,
    previews: HashMap<String, Vec<egui::TextureHandle>>,
    asked: bool,
    rx: Receiver<Preview>,
    tx: Sender<Preview>,
    /// When the pointer started resting on a preview, to animate it.
    hover_since: Option<(String, f64)>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel();
        State { browsing: false, selected: None, search: String::new(), previews: HashMap::new(), asked: false, rx, tx, hover_since: None }
    }
}

/// Renders a small looping preview of every transition with ffmpeg, from a
/// gradient to colour bars, on one background thread.
fn make_previews(tx: Sender<Preview>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let (w, h) = PREVIEW;
        let rate = PREVIEW_FRAMES as f64 / 1.2;
        for (kind, ..) in KINDS {
            // Looks rebuilt from Resolve's Fusion templates draw themselves.
            let look = retrocut_core::fusion_fx::graph(kind, "a", "b", (w as u32, h as u32), ((rate * 1000.0).round() as u32, 1000), 1.1)
                .unwrap_or_else(|| format!("[a][b]xfade=transition={kind}:duration=1:offset=0.1"));
            let graph = format!(
                "gradients=s={w}x{h}:c0=0x1d2a44:c1=0xff7a1a:x0=0:y0=0:x1={w}:y1={h}:r={rate}:d=2,format=gbrap[a];\
                 smptehdbars=s={w}x{h}:r={rate}:d=2,format=gbrap[b];\
                 {look},trim=duration=1.2,format=rgba[out]"
            );
            let out = retrocut_media::command("ffmpeg")
                .args(["-v", "error", "-nostdin", "-filter_complex", &graph, "-map", "[out]", "-f", "rawvideo", "-"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            let Ok(out) = out else { return };
            let size = (w * h * 4) as usize;
            let frames: Vec<Vec<u8>> = out.stdout.chunks_exact(size).map(<[u8]>::to_vec).collect();
            if !frames.is_empty() {
                tx.send((kind.to_string(), frames)).ok();
                ctx.request_repaint();
            }
        }
    });
}

impl App {
    /// Once per UI frame: take in finished previews.
    pub(crate) fn collect_transition_previews(&mut self, ctx: &egui::Context) {
        while let Ok((kind, frames)) = self.t.rx.try_recv() {
            let textures = frames
                .iter()
                .enumerate()
                .map(|(i, rgba)| {
                    let image = egui::ColorImage::from_rgba_unmultiplied([PREVIEW.0 as usize, PREVIEW.1 as usize], rgba);
                    ctx.load_texture(format!("tr-{kind}-{i}"), image, egui::TextureOptions::LINEAR)
                })
                .collect();
            self.t.previews.insert(kind, textures);
        }
    }

    /// Put a transition on the cut after `clip`.
    pub(crate) fn apply_transition(&mut self, clip: ClipId, kind: &str) {
        // Keep the length of one already there.
        let secs = self.project.timeline.transition_after(clip).map_or(Time::from_secs(DEFAULT_SECS), |t| t.duration);
        let name = transitions::name_of(kind).to_string();
        if let Some(id) = self.edit(&format!("Added {name}"), |t| t.set_transition(clip, kind, secs)) {
            self.t.selected = Some(id);
        }
    }

    /// Ctrl+T: a cross dissolve at both ends of the selected clip, or on the
    /// cut nearest the playhead.
    pub(crate) fn add_default_transition(&mut self) {
        let tl = &self.project.timeline;
        let mut cuts: Vec<ClipId> = Vec::new();
        if let Some(Ok(i)) = self.selected.map(|id| tl.index_of(id)) {
            if i > 0 {
                cuts.push(tl.clips[i - 1].id);
            }
            if i + 1 < tl.clips.len() {
                cuts.push(tl.clips[i].id);
            }
        } else if let Some((clip, _)) = tl.cut_near(self.playhead) {
            cuts.push(clip);
        }
        if cuts.is_empty() {
            self.status = "A transition needs a cut: put at least two clips on the timeline.".into();
            return;
        }
        let added = self.edit("Added Cross Dissolve", |t| {
            cuts.iter().map(|c| t.set_transition(*c, DEFAULT_KIND, Time::from_secs(DEFAULT_SECS))).collect::<Result<Vec<_>, _>>()
        });
        if let Some(ids) = added {
            self.t.selected = ids.last().copied();
        }
    }

    pub(crate) fn delete_selected_transition(&mut self) -> bool {
        let Some(id) = self.t.selected.take() else { return false };
        self.edit("Removed transition", |t| t.remove_transition(id).map(|_| ()));
        true
    }

    /// Transition boxes over their cuts on V1 (and A1 when they crossfade
    /// sound). Returns the one clicked.
    pub(crate) fn paint_transitions(&self, p: &egui::Painter, rows: [(f32, f32); 2], x_of: impl Fn(Time) -> f32, click: Option<Pos2>) -> Option<TransitionId> {
        let tl = &self.project.timeline;
        let mut hit = None;
        for w in tl.transition_windows() {
            let Some(t) = tl.transition(w.id) else { continue };
            let on = self.t.selected == Some(w.id);
            for (k, (top, height)) in rows.into_iter().enumerate() {
                if k == 1 && !t.audio {
                    continue;
                }
                let r = Rect::from_min_max(Pos2::new(x_of(w.start), top + 3.0), Pos2::new(x_of(w.end), top + height - 3.0));
                p.rect_filled(r, 4.0, Color32::from_rgba_unmultiplied(28, 28, 34, 225));
                p.line_segment([r.left_bottom(), r.right_top()], Stroke::new(1.0_f32, Color32::from_gray(120)));
                let edge = if on { Stroke::new(2.0_f32, accent()) } else { Stroke::new(1.0_f32, Color32::from_gray(150)) };
                p.rect_stroke(r, 4.0, edge, StrokeKind::Inside);
                if k == 0 && r.width() > 40.0 {
                    p.with_clip_rect(r.shrink(2.0)).text(r.center(), Align2::CENTER_CENTER, transitions::name_of(&t.kind), FontId::proportional(10.0), Color32::WHITE);
                }
                if click.is_some_and(|pos| r.expand(2.0).contains(pos)) {
                    hit = Some(w.id);
                }
            }
        }
        hit
    }

    /// While a transition is dragged over the timeline: mark the cut it would land on.
    pub(crate) fn paint_drop_target(&self, p: &egui::Painter, cut_x: f32, top: f32, bottom: f32) {
        p.line_segment([Pos2::new(cut_x, top), Pos2::new(cut_x, bottom)], Stroke::new(3.0_f32, accent()));
        p.circle_filled(Pos2::new(cut_x, top + 4.0), 5.0, accent());
    }

    /// FCPX-style yellow `[ ]` brackets straddling the cut when dragging a transition onto it.
    pub(crate) fn paint_cut_brackets(&self, p: &egui::Painter, cut_x: f32, top: f32, bottom: f32) {
        let gold = Color32::from_rgb(255, 214, 48);
        let stroke = Stroke::new(2.5_f32, gold);
        let gap = 3.0;
        let arm = 6.0;
        let lx = cut_x - gap;
        let rx = cut_x + gap;
        // Left bracket `]`
        p.line_segment([Pos2::new(lx - arm, top + 2.0), Pos2::new(lx, top + 2.0)], stroke);
        p.line_segment([Pos2::new(lx, top + 2.0), Pos2::new(lx, bottom - 2.0)], stroke);
        p.line_segment([Pos2::new(lx - arm, bottom - 2.0), Pos2::new(lx, bottom - 2.0)], stroke);
        // Right bracket `[`
        p.line_segment([Pos2::new(rx, top + 2.0), Pos2::new(rx + arm, top + 2.0)], stroke);
        p.line_segment([Pos2::new(rx, top + 2.0), Pos2::new(rx, bottom - 2.0)], stroke);
        p.line_segment([Pos2::new(rx, bottom - 2.0), Pos2::new(rx + arm, bottom - 2.0)], stroke);
    }

    /// The selected transition's controls in the timeline tool strip, on
    /// the pages without the Inspector.
    pub(crate) fn transition_controls(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.t.selected.filter(|id| self.project.timeline.transition(*id).is_some()) else {
            self.t.selected = None;
            return;
        };
        ui.add_space(6.0);
        ui.separator();
        ui.label(egui::RichText::new("Transition").color(DIM));
        self.transition_look(ui, id, 150.0);
        self.transition_length(ui, id);
        if ui.small_button("Remove").on_hover_text("Delete").clicked() {
            self.delete_selected_transition();
        }
    }

    /// The selected transition as folding sections, for the Inspector.
    pub(crate) fn transition_sections(&mut self, ui: &mut egui::Ui, id: TransitionId) {
        let Some(t) = self.project.timeline.transition(id).cloned() else { return };
        for (i, part) in TransitionPart::ALL.into_iter().enumerate() {
            let open = crate::inspector_ui::starts_open(false, i);
            let reset = crate::inspector_ui::section(ui, "inspector-transition", part.title(), open, Some(part.differs(&t)), |ui| match part {
                TransitionPart::Look => {
                    crate::theme::prop_row(ui, "Look", true, |ui| {
                        let w = ui.available_width() - 8.0;
                        self.transition_look(ui, id, w);
                    });
                }
                TransitionPart::Length => {
                    crate::theme::prop_row(ui, "Length", true, |ui| {
                        // Leave room for the Sound tick box beside the slider.
                        ui.spacing_mut().slider_width = (ui.spacing().slider_width - 70.0).max(40.0);
                        self.transition_length(ui, id);
                    });
                }
            });
            if reset {
                let mut x = t.clone();
                part.reset(&mut x);
                self.change_transition(id, &x.kind, x.duration, x.audio);
            }
        }
        ui.add_space(6.0);
        if ui.button("Remove transition").clicked() {
            self.delete_selected_transition();
        }
    }

    /// Put a new look, length and sound on a transition, as one undo step.
    fn change_transition(&mut self, id: TransitionId, kind: &str, len: Time, audio: bool) {
        let Some(clip) = self.project.timeline.transition(id).map(|t| t.after) else { return };
        self.edit("Changed transition", |tl| {
            let id = tl.set_transition(clip, kind, len)?;
            if let Some(x) = tl.transitions.iter_mut().find(|x| x.id == id) {
                x.audio = audio;
            }
            Ok(())
        });
    }

    /// The menu of transition looks.
    fn transition_look(&mut self, ui: &mut egui::Ui, id: TransitionId, width: f32) {
        let Some(t) = self.project.timeline.transition(id).cloned() else { return };
        let mut kind = t.kind.clone();
        egui::ComboBox::from_id_salt("tr-kind").selected_text(transitions::name_of(&kind)).width(width).height(400.0).show_ui(ui, |ui| {
            let mut group = "";
            for (k, name, g) in KINDS {
                if *g != group {
                    group = g;
                    ui.label(egui::RichText::new(*g).color(DIM).small());
                }
                ui.selectable_value(&mut kind, k.to_string(), *name);
            }
        });
        if kind != t.kind {
            self.change_transition(id, &kind, t.duration, t.audio);
        }
    }

    /// The length slider and whether the sound crossfades too.
    fn transition_length(&mut self, ui: &mut egui::Ui, id: TransitionId) {
        let Some(t) = self.project.timeline.transition(id).cloned() else { return };
        let window = self.project.timeline.transition_windows().into_iter().find(|w| w.id == id);
        let mut secs = t.duration.secs() as f32;
        let slider = ui.add(egui::Slider::new(&mut secs, 0.1..=4.0).suffix(" s").max_decimals(2).step_by(0.05)).on_hover_text("Length. It can't take more than half of either clip.");
        let mut audio = t.audio;
        ui.checkbox(&mut audio, "Sound").on_hover_text("Crossfade the two clips' sound too");
        if let Some(w) = window.filter(|w| (w.end - w.start) < t.duration) {
            ui.label(egui::RichText::new(format!("shown {:.2} s", (w.end - w.start).secs())).color(DIM)).on_hover_text("A clip next to it is short, so the transition is shortened to fit");
        }
        let new_len = Time::from_secs(secs as f64);
        // Dragging the slider makes one undo step, not one per frame.
        let changed_len = slider.drag_stopped() || (slider.changed() && !slider.dragged());
        if changed_len || audio != t.audio {
            self.change_transition(id, &t.kind, if changed_len { new_len } else { t.duration }, audio);
        } else if slider.dragged() {
            // Live while dragging, recorded on release.
            if let Some(x) = self.project.timeline.transitions.iter_mut().find(|x| x.id == id) {
                x.duration = new_len;
                self.rev += 1;
            }
        }
    }

    /// The transitions browser, in place of the media pool.
    pub(crate) fn transitions_browser(&mut self, ui: &mut egui::Ui) {
        if !self.t.asked {
            self.t.asked = true;
            make_previews(self.t.tx.clone(), ui.ctx().clone());
        }
        let now = ui.input(|i| i.time);
        let mut apply: Option<String> = None;
        // Keep the grid to the panel's width; wrapped tiles must never widen it.
        let width = ui.available_width();
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.set_max_width(width - 16.0);
            ui.add(egui::TextEdit::singleline(&mut self.t.search).hint_text("Search transitions").desired_width(f32::INFINITY));
            ui.add_space(4.0);
            ui.add(egui::Label::new(egui::RichText::new("Drag onto a cut. Double-click for the cut nearest the playhead. Ctrl+T adds a cross dissolve.").color(DIM).small()).wrap());
            ui.add_space(4.0);
            let query = self.t.search.to_lowercase();
            let matches = |k: &(&str, &str, &str)| query.is_empty() || k.1.to_lowercase().contains(&query) || k.2.to_lowercase().contains(&query);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(width - 16.0);
                let mut sections: Vec<(&str, Vec<&(&str, &str, &str)>)> = Vec::new();
                if query.is_empty() {
                    sections.push(("Your favourites", FAVOURITES.iter().filter_map(|f| KINDS.iter().find(|k| k.0 == *f)).collect()));
                }
                for k in KINDS.iter().filter(|k| matches(k)) {
                    match sections.iter_mut().find(|s| s.0 == k.2) {
                        Some(s) => s.1.push(k),
                        None => sections.push((k.2, vec![k])),
                    }
                }
                for (title, kinds) in sections {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(title).color(TEXT).strong());
                    ui.add_space(2.0);
                    // Rows sized to the panel, so the grid can never push it wider.
                    let cols = (((width - 16.0 + 8.0) / 108.0).floor() as usize).max(1);
                    for row in kinds.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            for (kind, name, _) in row {
                                let id = egui::Id::new(("tr-tile", title, kind));
                                let tile = ui.dnd_drag_source(id, Dragged(kind.to_string()), |ui| {
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(100.0, 78.0), Sense::hover());
                                    let p = ui.painter();
                                    let thumb = Rect::from_min_size(rect.min, Vec2::new(100.0, 56.0));
                                    p.rect_filled(thumb, 3.0, BG2);
                                    if let Some(frames) = self.t.previews.get(*kind) {
                                        // Still on the middle frame; it plays while the pointer rests on it.
                                        let frame = match &self.t.hover_since {
                                            Some((k, since)) if k == kind => ((now - since) * PREVIEW_FRAMES as f64 / 1.2) as usize % frames.len(),
                                            _ => frames.len() / 2,
                                        };
                                        p.image(frames[frame].id(), thumb.shrink(1.0), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                                    }
                                    p.rect_stroke(thumb, 3.0, Stroke::new(1.0_f32, Color32::from_gray(70)), StrokeKind::Inside);
                                    p.with_clip_rect(rect).text(Pos2::new(rect.left() + 1.0, thumb.bottom() + 4.0), Align2::LEFT_TOP, *name, FontId::proportional(10.5), TEXT);
                                });
                                let resp = ui.interact(tile.response.rect, id.with("click"), Sense::click());
                                if resp.hovered() {
                                    if self.t.hover_since.as_ref().is_none_or(|(k, _)| k != kind) {
                                        self.t.hover_since = Some((kind.to_string(), now));
                                    }
                                    ui.painter().rect_stroke(
                                        Rect::from_min_size(resp.rect.min, Vec2::new(100.0, 56.0)),
                                        3.0,
                                        Stroke::new(1.5_f32, accent()),
                                        StrokeKind::Inside,
                                    );
                                    ui.ctx().request_repaint();
                                }
                                if resp.double_clicked() {
                                    apply = Some(kind.to_string());
                                } else if resp.clicked() {
                                    if self.project.timeline.cut_near(self.playhead).is_none() {
                                        self.status = "A transition needs a cut between two clips — split a clip (B) or add another clip first.".into();
                                    } else {
                                        self.status = format!("{name}: drag onto a cut on the timeline, or double-click to apply to the nearest cut.");
                                    }
                                }
                                resp.on_hover_text(format!("{name}\nDrag onto a cut between two clips, or double-click"));
                            }
                        });
                        ui.add_space(2.0);
                    }
                }
            });
        });
        if !ui.ui_contains_pointer() {
            self.t.hover_since = None;
        }
        if let Some(kind) = apply {
            match self.project.timeline.cut_near(self.playhead) {
                Some((clip, _)) => self.apply_transition(clip, &kind),
                None => self.status = "A transition needs a cut: put at least two clips on the timeline.".into(),
            }
        }
    }
}

impl App {
    /// The tabs at the top of the left panel on the Edit page.
    pub(crate) fn left_tabs(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let media = !self.t.browsing && !self.ti.browsing && !self.bg.browsing && !self.fx.browsing && !self.el_browsing;
                if ui.selectable_label(media, "Media").clicked() {
                    (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (false, false, false, false, false);
                }
                if ui.selectable_label(self.t.browsing, "Transitions").clicked() {
                    (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (true, false, false, false, false);
                }
                if ui.selectable_label(self.ti.browsing, "Titles").clicked() {
                    (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (false, true, false, false, false);
                }
                if ui.selectable_label(self.bg.browsing, "Backgrounds").clicked() {
                    (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (false, false, true, false, false);
                }
                if ui.selectable_label(self.fx.browsing, "FX").on_hover_text("Effects: drag one onto a clip").clicked() {
                    (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (false, false, false, true, false);
                }
                if ui.selectable_label(self.el_browsing, "Elements").on_hover_text("Subscribe animations, paper stills, SFX, and overlays").clicked() {
                    (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing) = (false, false, false, false, true);
                }
            });
        });
    }
}

/// The parts of a transition, one folding section each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum TransitionPart {
    Look,
    Length,
}

impl TransitionPart {
    pub(crate) const ALL: [TransitionPart; 2] = [TransitionPart::Look, TransitionPart::Length];

    pub(crate) fn title(self) -> &'static str {
        match self {
            TransitionPart::Look => "Look",
            TransitionPart::Length => "Length and sound",
        }
    }

    /// Put this part back to a new transition's: a one-second cross
    /// dissolve that crossfades the sound.
    pub(crate) fn reset(self, t: &mut retrocut_core::transitions::Transition) {
        match self {
            TransitionPart::Look => t.kind = DEFAULT_KIND.into(),
            TransitionPart::Length => (t.duration, t.audio) = (Time::from_secs(DEFAULT_SECS), true),
        }
    }

    pub(crate) fn differs(self, t: &retrocut_core::transitions::Transition) -> bool {
        let mut d = t.clone();
        self.reset(&mut d);
        d != *t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrocut_core::transitions::Transition;

    fn dissolve() -> Transition {
        Transition { id: 1, after: 1, kind: DEFAULT_KIND.into(), duration: Time::from_secs(DEFAULT_SECS), audio: true }
    }

    #[test]
    fn a_new_cross_dissolve_has_no_changed_sections() {
        assert!(TransitionPart::ALL.iter().all(|p| !p.differs(&dissolve())));
    }

    #[test]
    fn a_longer_silent_transition_marks_length_and_sound() {
        let mut t = Transition { duration: Time::from_secs(2.0), audio: false, ..dissolve() };
        assert!(TransitionPart::Length.differs(&t));
        assert!(!TransitionPart::Look.differs(&t));
        TransitionPart::Length.reset(&mut t);
        assert_eq!(t, dissolve());
    }
}
