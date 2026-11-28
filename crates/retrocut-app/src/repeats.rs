//! Repeated footage: the same gameplay used twice in one video. Clips whose
//! used part of a recording overlaps another clip's get a red stripe on the
//! timeline, a note saying where else it is used, and a button in the
//! timeline bar that steps from one repeat to the next.

use crate::App;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind, Ui};
use retrocut_core::{ClipId, Time};
use std::collections::HashMap;
use std::sync::Arc;

/// Overlaps shorter than this are a shared frame at a cut, not a repeat.
const MIN_OVERLAP_SECS: f64 = 0.5;
const RED: Color32 = Color32::from_rgb(235, 52, 52);

type Repeats = Arc<HashMap<ClipId, Vec<Time>>>;

impl App {
    /// Each repeated clip and where its other uses start; worked out again
    /// only when the project changes.
    pub(crate) fn repeats(&self, ctx: &egui::Context) -> Repeats {
        let id = egui::Id::new("repeated-footage");
        if let Some((rev, r)) = ctx.data(|d| d.get_temp::<(u64, Repeats)>(id)) {
            if rev == self.rev as u64 {
                return r;
            }
        }
        let r: Repeats = Arc::new(self.project.timeline.repeated_footage(MIN_OVERLAP_SECS, |m| {
            // Gameplay only: stills, logos, FX layers and made-up backgrounds
            // are meant to come back.
            self.project.media(m).is_some_and(|m| {
                m.has_video && !m.still && !retrocut_core::effects::is_layer(&m.path) && !retrocut_media::background::is_generated(&m.path)
            })
        }));
        ctx.data_mut(|d| d.insert_temp(id, (self.rev as u64, r.clone())));
        r
    }

    /// Red stripe and outline on every repeated clip, and a note on hover.
    pub(crate) fn paint_repeats(&self, ui: &Ui, p: &egui::Painter, story: &[(ClipId, Rect)], connected: &[(ClipId, Rect, i32, bool)]) {
        let r = self.repeats(ui.ctx());
        if r.is_empty() {
            return;
        }
        let hover = ui.ctx().pointer_hover_pos();
        let rects = story.iter().copied().chain(connected.iter().filter(|c| c.3).map(|c| (c.0, c.1)));
        for (id, rect) in rects {
            let Some(others) = r.get(&id) else { continue };
            let stripe = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + 3.0));
            p.rect_filled(stripe, 0.0, RED);
            p.rect_stroke(rect, 3.0, Stroke::new(1.5, RED), StrokeKind::Inside);
            if hover.is_some_and(|h| rect.contains(h)) {
                let at: Vec<String> = others.iter().take(4).map(|t| t.timecode()).collect();
                let more = if others.len() > 4 { format!(" and {} more", others.len() - 4) } else { String::new() };
                egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), egui::Id::new(("repeat-tip", id)), |ui| {
                    ui.label(egui::RichText::new("Repeated footage").color(RED).strong());
                    ui.label(format!("This gameplay is also used at {}{more}.", at.join(", ")));
                });
            }
        }
    }

    /// The timeline-bar button: how many clips repeat footage; a click goes
    /// to the next one after the playhead and selects it.
    pub(crate) fn repeats_button(&mut self, ui: &mut Ui) {
        let r = self.repeats(ui.ctx());
        if r.is_empty() {
            return;
        }
        let tl = &self.project.timeline;
        let mut starts: Vec<(Time, ClipId)> = tl.spans().into_iter().filter(|s| r.contains_key(&s.id)).map(|s| (s.start, s.id)).collect();
        starts.extend(tl.connected.iter().filter(|c| r.contains_key(&c.id)).filter_map(|c| tl.connected_start(c).map(|t| (t, c.id))));
        starts.sort();
        let text = egui::RichText::new(format!("⚠ {} repeat{}", starts.len(), if starts.len() == 1 { "" } else { "s" })).color(RED).size(11.5);
        let resp = ui.add(egui::Button::new(text).frame(false)).on_hover_text("Clips that show gameplay already used elsewhere in the video (red on the timeline). Click to go to the next one.");
        if resp.clicked() {
            let after = self.playhead + Time::from_secs(0.01);
            if let Some(&(t, id)) = starts.iter().find(|s| s.0 > after).or(starts.first()) {
                self.seek(t);
                self.selected = Some(id);
                self.s.scroll_to = Some((t.secs() as f32 * self.px_per_sec - 120.0).max(0.0));
            }
        }
    }
}
