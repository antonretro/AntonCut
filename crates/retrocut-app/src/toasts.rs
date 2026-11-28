//! Messages that fade. Each new status message also pops up as a small note
//! in the bottom-right corner for a few seconds, so it's seen even when the
//! eye is on the timeline. The status bar keeps showing the latest one.
//!
//! Status messages are set from all over the app, so instead of changing
//! every place, the text is compared once a frame and a change makes a note.

use crate::{App, BG2, TEXT};
use eframe::egui::{self, Align2, Color32, Stroke, Vec2};

/// At most this many notes on screen; the oldest goes first.
const MAX: usize = 3;
/// Seconds a note stays, and longer for a problem.
const LIFE: f64 = 4.0;
const LIFE_PROBLEM: f64 = 8.0;
/// The last part of its life, fading out.
const FADE: f64 = 0.6;
/// A message replaced this quickly is an update of the same thing (a
/// percentage, say), so it changes the newest note instead of adding one.
const SAME_THING: f64 = 0.5;

struct Toast {
    text: String,
    born: f64,
    problem: bool,
    /// A delete or removal: the note gets an Undo button.
    undo: bool,
}

/// Messages about taking something away get an Undo button on their note.
pub(crate) fn can_undo(text: &str) -> bool {
    ["Deleted", "Removed", "Ripple", "Cleared", "Closed the gap"].iter().any(|w| text.starts_with(w))
}

#[derive(Default)]
pub struct State {
    /// The status text last seen, to notice a new one.
    pub seen: String,
    list: Vec<Toast>,
}

/// Messages about something going wrong stay up longer and show in red.
pub(crate) fn is_problem(text: &str) -> bool {
    let t = text.to_lowercase();
    ["failed", "could not", "couldn't", "error", "running low"].iter().any(|w| t.contains(w))
}

fn life(problem: bool) -> f64 {
    if problem { LIFE_PROBLEM } else { LIFE }
}

/// How visible a note is at `age` seconds: fully, then fading to nothing
/// over the last `FADE` seconds of its `life`.
pub(crate) fn opacity(age: f64, life: f64) -> f32 {
    if age < 0.0 || age >= life {
        return 0.0;
    }
    ((life - age) / FADE).min(1.0) as f32
}

impl State {
    /// Take in the status text as it is this frame.
    fn notice(&mut self, status: &str, now: f64) {
        if status == self.seen {
            return;
        }
        self.seen = status.to_string();
        if status.trim().is_empty() {
            return;
        }
        let problem = is_problem(status);
        match self.list.last_mut() {
            Some(last) if now - last.born < SAME_THING => {
                last.text = status.to_string();
                last.born = now;
                last.problem = problem;
                last.undo = can_undo(status);
            }
            _ => {
                self.list.push(Toast { text: status.to_string(), born: now, problem, undo: can_undo(status) });
                if self.list.len() > MAX {
                    self.list.remove(0);
                }
            }
        }
    }

    fn prune(&mut self, now: f64) {
        self.list.retain(|t| now - t.born < life(t.problem));
    }
}

impl App {
    /// Once a frame, after everything else has run: notice a new status
    /// message and draw the notes.
    pub(crate) fn toasts(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.toast.notice(&self.status, now);
        self.toast.prune(now);
        if self.toast.list.is_empty() {
            return;
        }
        let screen = ctx.screen_rect();
        // Above the page bar along the bottom.
        let mut bottom = screen.bottom() - 58.0;
        // Newest at the bottom, nearest the status bar.
        let mut undo_clicked = false;
        for (i, t) in self.toast.list.iter().enumerate().rev() {
            let a = opacity(now - t.born, life(t.problem));
            let edge = if t.problem { Color32::from_rgb(235, 96, 88) } else { crate::accent() };
            let area = egui::Area::new(egui::Id::new(("toast", i)))
                .order(egui::Order::Tooltip)
                .interactable(t.undo)
                .pivot(Align2::RIGHT_BOTTOM)
                .fixed_pos(egui::pos2(screen.right() - 14.0, bottom))
                .show(ctx, |ui| {
                    ui.set_opacity(a);
                    egui::Frame::new()
                        .fill(BG2)
                        .stroke(Stroke::new(1.0_f32, crate::theme::LINE))
                        .corner_radius(crate::theme::RADIUS_CARD)
                        .inner_margin(egui::Margin { left: 12, right: 12, top: 8, bottom: 8 })
                        .shadow(egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(110) })
                        .show(ui, |ui| {
                            ui.set_max_width(360.0);
                            ui.horizontal(|ui| {
                                let (bar, _) = ui.allocate_exact_size(Vec2::new(3.0, 16.0), egui::Sense::hover());
                                ui.painter().rect_filled(bar, 1.5, edge);
                                ui.add(egui::Label::new(egui::RichText::new(&t.text).color(TEXT)).wrap());
                                if t.undo && ui.button("Undo").on_hover_text("Ctrl+Z").clicked() {
                                    undo_clicked = true;
                                }
                            });
                        });
                });
            bottom = area.response.rect.top() - 8.0;
        }
        if undo_clicked {
            self.toast.list.retain(|t| !t.undo);
            self.undo();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn problems_are_spotted_by_their_words() {
        assert!(is_problem("Export failed: no space"));
        assert!(is_problem("Could not open x.rcproj: bad file"));
        assert!(is_problem("Decoder error"));
        assert!(!is_problem("Saved My video.rcproj"));
    }

    #[test]
    fn notes_fade_out_at_the_end_of_their_life() {
        assert_eq!(opacity(0.0, 4.0), 1.0);
        assert_eq!(opacity(3.0, 4.0), 1.0);
        assert!((opacity(3.7, 4.0) - 0.5).abs() < 1e-3);
        assert_eq!(opacity(4.0, 4.0), 0.0);
        assert_eq!(opacity(-1.0, 4.0), 0.0);
    }

    #[test]
    fn at_most_three_notes_and_only_for_new_text() {
        let mut s = State::default();
        for (i, text) in ["one", "two", "two", "three", "four"].into_iter().enumerate() {
            s.notice(text, i as f64);
        }
        let texts: Vec<&str> = s.list.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["two", "three", "four"]);
    }

    #[test]
    fn quick_updates_change_the_newest_note_instead_of_stacking() {
        let mut s = State::default();
        s.notice("Rendering 10%", 0.0);
        s.notice("Rendering 11%", 0.1);
        s.notice("Rendering 12%", 0.2);
        assert_eq!(s.list.len(), 1);
        assert_eq!(s.list[0].text, "Rendering 12%");
    }

    #[test]
    fn problems_stay_longer() {
        let mut s = State::default();
        s.notice("Saved", 0.0);
        s.notice("Save failed: disk full", 1.0);
        s.prune(6.0);
        assert_eq!(s.list.len(), 1);
        assert!(s.list[0].problem);
        s.prune(9.5);
        assert!(s.list.is_empty());
    }
}
