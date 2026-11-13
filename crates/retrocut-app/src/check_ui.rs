//! The Check tab: watch the video through before shipping it. The parts
//! played here turn green on a bar, so it is plain what has and hasn't been
//! looked at. Changing a clip later turns just that clip back to unwatched
//! (see `retrocut_core::review`). Under the bar is a list of things the
//! export would get wrong, found without rendering.

use crate::{App, BG0, BG1, BG2, DIM, PLAYHEAD, TEXT};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use retrocut_core::review::{self, Problem};
use retrocut_core::Time;

const GREEN: Color32 = Color32::from_rgb(110, 210, 120);
const AMBER: Color32 = Color32::from_rgb(240, 190, 70);
const RED: Color32 = Color32::from_rgb(240, 120, 110);
const BAR_H: f32 = 30.0;
/// A playhead step longer than this between two frames is a jump (a seek
/// or a stall), not something that was watched.
const MAX_STEP: f64 = 0.5;
/// Looking for missing files touches the disk, so it is redone this often
/// (seconds) rather than on every repaint.
const RECHECK_SECS: f64 = 2.0;

#[derive(Default)]
pub struct State {
    /// The playhead on the last frame drawn while playing.
    last: Option<Time>,
    was_playing: bool,
    /// The pass this page was last drawn on; a gap means it was just opened.
    drawn_pass: Option<u64>,
    /// The timeline revision the watched list was last tidied for.
    tidied_rev: Option<u64>,
    /// Whole percent watched when the project was last marked as changed,
    /// so saving happens now and then rather than every frame.
    saved_percent: Option<u32>,
    /// Watched stretches not yet marked for saving.
    unsaved: bool,
    /// Problems found, and the (timeline revision, time) they were found at.
    problems: Vec<Problem>,
    problems_at: Option<(u64, f64)>,
}

/// "72%": rounded down, so 100% only shows when nothing is left.
fn percent(fraction: f64) -> u32 {
    (fraction.clamp(0.0, 1.0) * 100.0 + 1e-9).floor() as u32
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// Where `secs` sits on a bar from `left` that is `width` wide.
fn x_at(secs: f64, left: f32, width: f32, total: f64) -> f32 {
    if total <= 0.0 {
        return left;
    }
    left + (secs / total).clamp(0.0, 1.0) as f32 * width
}

/// The second under `x` on the same bar.
fn secs_at(x: f32, left: f32, width: f32, total: f64) -> f64 {
    if width <= 0.0 {
        return 0.0;
    }
    ((x - left) / width).clamp(0.0, 1.0) as f64 * total
}

/// The one-line summary for the Ship page.
fn summary(fraction: f64, problems: usize) -> String {
    let found = if problems == 0 { "no problems".to_string() } else { plural(problems, "problem") };
    format!("Checked: {}% watched, {found}", percent(fraction))
}

/// What a click on the page asks for; done after the page is drawn.
enum Act {
    Seek(f64),
    PlayNext,
    MarkAll,
    StartOver,
}

impl App {
    /// The problems with the project now, looked up again when the
    /// timeline changes or every couple of seconds (a file may go missing).
    fn check_problems(&mut self, now: f64) -> &[Problem] {
        let fresh = self.h.check.problems_at.is_some_and(|(rev, at)| rev == self.rev && now - at < RECHECK_SECS);
        if !fresh {
            self.h.check.problems = review::problems(&self.project, &|p| p.exists());
            self.h.check.problems_at = Some((self.rev, now));
        }
        &self.h.check.problems
    }

    /// Note what was just played. Only forward play at normal speed counts.
    fn record_watching(&mut self) {
        let playing = self.player.is_playing();
        let s = &mut self.h.check;
        if playing || s.was_playing {
            if let Some(last) = s.last {
                let step = (self.playhead - last).secs();
                if step > 0.0 && step <= MAX_STEP && self.shuttle <= 1 {
                    review::mark(&mut self.project, last.secs(), self.playhead.secs());
                    s.unsaved = true;
                }
            }
        }
        // Saved when a whole percent more is watched, or when playing stops.
        if s.unsaved {
            let now = percent(review::fraction(&self.project));
            if !playing || s.saved_percent.is_none_or(|p| now > p) {
                s.saved_percent = Some(now);
                s.unsaved = false;
                self.dirty = true;
            }
        }
        s.was_playing = playing;
        s.last = playing.then_some(self.playhead);
    }

    pub(crate) fn check_page(&mut self, ctx: &egui::Context) {
        let pass = ctx.cumulative_pass_nr();
        let opened = self.h.check.drawn_pass.is_none_or(|p| p + 1 != pass);
        self.h.check.drawn_pass = Some(pass);
        if opened {
            // Whatever played while another tab showed was not watched here.
            self.h.check.last = None;
            self.h.check.was_playing = false;
            self.h.check.saved_percent = None;
        }
        if opened || self.h.check.tidied_rev != Some(self.rev) {
            let before = self.project.review.clone();
            review::tidy(&mut self.project);
            if self.project.review != before {
                self.dirty = true;
            }
            self.h.check.tidied_rev = Some(self.rev);
        }
        self.record_watching();

        let mut acts = Vec::new();
        let frame = egui::Frame::new().fill(BG1).inner_margin(egui::Margin::symmetric(14, 10));
        egui::TopBottomPanel::bottom("check").frame(frame).resizable(true).default_height(250.0).min_height(170.0).show(ctx, |ui| self.check_panel(ui, &mut acts));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0)).show(ctx, |ui| self.viewer(ui));

        for act in acts {
            match act {
                Act::Seek(at) => self.seek(Time::from_secs(at)),
                Act::PlayNext => {
                    let next = review::next_unwatched(&self.project, self.playhead.secs()).or_else(|| review::next_unwatched(&self.project, 0.0));
                    match next {
                        Some(at) => {
                            self.seek(Time::from_secs(at));
                            self.toggle_play();
                        }
                        None => self.status = "Everything has been watched.".into(),
                    }
                }
                Act::MarkAll => {
                    review::mark_all(&mut self.project);
                    self.dirty = true;
                    self.status = "Marked the whole video as watched.".into();
                }
                Act::StartOver => {
                    self.project.review = Default::default();
                    self.h.check.saved_percent = None;
                    self.dirty = true;
                    self.status = "Starting the check over: nothing is marked as watched now.".into();
                }
            }
        }
    }

    fn check_panel(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let total = self.project.timeline.duration().secs();
        let ranges = review::watched_ranges(&self.project);
        let fraction = if total > 0.0 { (ranges.iter().map(|r| r.1 - r.0).sum::<f64>() / total).clamp(0.0, 1.0) } else { 0.0 };
        let now = ui.input(|i| i.time);
        let problems = self.check_problems(now).to_vec();

        ui.label(egui::RichText::new("Check").size(16.0).strong().color(Color32::WHITE));
        ui.label(egui::RichText::new("Watch the video through before you ship it. What you play here turns green; if you change a clip later, only that clip goes back to unwatched.").color(DIM));
        ui.add_space(8.0);

        // The review bar: the whole timeline, left to right.
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), BAR_H), Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 3.0, BG0);
        let x = |secs: f64| x_at(secs, rect.left(), rect.width(), total);
        for r in &ranges {
            p.rect_filled(Rect::from_min_max(Pos2::new(x(r.0), rect.top()), Pos2::new(x(r.1).max(x(r.0) + 1.0), rect.bottom())), 0.0, GREEN.gamma_multiply(0.85));
        }
        for pr in &problems {
            let px = x(pr.at);
            let tick = Rect::from_min_max(Pos2::new(px - 1.5, rect.top()), Pos2::new(px + 1.5, rect.top() + 9.0));
            p.rect_filled(tick, 0.0, if pr.serious { RED } else { AMBER });
        }
        let head = x(self.playhead.secs());
        p.line_segment([Pos2::new(head, rect.top()), Pos2::new(head, rect.bottom())], Stroke::new(2.0_f32, PLAYHEAD));
        p.rect_stroke(rect, 3.0, Stroke::new(1.0_f32, BG2), egui::StrokeKind::Inside);
        if total > 0.0 && (resp.clicked() || resp.dragged()) {
            if let Some(pos) = resp.interact_pointer_pos() {
                acts.push(Act::Seek(secs_at(pos.x, rect.left(), rect.width(), total)));
            }
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Click to jump there. Green is watched.");

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let colour = if fraction >= 1.0 { GREEN } else { TEXT };
            ui.label(egui::RichText::new(format!("{}% watched", percent(fraction))).size(14.0).strong().color(colour));
            ui.add_space(12.0);
            let left = review::next_unwatched(&self.project, 0.0).is_some();
            if ui.add_enabled(left, egui::Button::new("Play from the next unwatched part")).on_disabled_hover_text("Everything has been watched").clicked() {
                acts.push(Act::PlayNext);
            }
            if ui.add_enabled(total > 0.0 && fraction < 1.0, egui::Button::new("Mark everything as watched")).clicked() {
                acts.push(Act::MarkAll);
            }
            if ui.add_enabled(!self.project.review.is_empty(), egui::Button::new("Start over")).on_hover_text("Forget what has been watched").clicked() {
                acts.push(Act::StartOver);
            }
        });

        ui.add_space(8.0);
        ui.separator();
        if problems.is_empty() {
            ui.label(egui::RichText::new("No problems found. Nothing is missing and nothing runs past the end.").color(DIM));
            return;
        }
        ui.label(egui::RichText::new(plural(problems.len(), "problem")).strong().color(TEXT));
        egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
            for pr in &problems {
                let colour = if pr.serious { RED } else { AMBER };
                let text = egui::RichText::new(format!("{}   {}", Time::from_secs(pr.at).timecode(), pr.text)).color(colour);
                if ui.add(egui::Label::new(text).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Jump there").clicked() {
                    acts.push(Act::Seek(pr.at));
                }
            }
        });
    }

    /// One line on the Ship page: how much has been watched and how many
    /// problems there are. It never stops the export.
    pub(crate) fn check_summary(&mut self, ui: &mut egui::Ui) {
        if self.project.timeline.clips.is_empty() {
            return;
        }
        let fraction = review::fraction(&self.project);
        let now = ui.input(|i| i.time);
        let found = self.check_problems(now).len();
        let colour = if fraction < 1.0 || found > 0 { AMBER } else { DIM };
        ui.label(egui::RichText::new(summary(fraction, found)).small().color(colour)).on_hover_text("Watch it through and see the problems on the Check tab");
        ui.add_space(6.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_rounds_down_so_full_means_everything() {
        assert_eq!(percent(0.729), 72);
        assert_eq!(percent(0.9999), 99);
        assert_eq!(percent(1.0), 100);
        assert_eq!(percent(-0.5), 0);
    }

    #[test]
    fn the_bar_maps_time_and_back() {
        assert_eq!(x_at(5.0, 100.0, 200.0, 10.0), 200.0);
        assert_eq!(secs_at(200.0, 100.0, 200.0, 10.0), 5.0);
        // Off the ends is clamped, and an empty timeline doesn't divide by zero.
        assert_eq!(secs_at(500.0, 100.0, 200.0, 10.0), 10.0);
        assert_eq!(x_at(3.0, 100.0, 200.0, 0.0), 100.0);
    }

    #[test]
    fn the_ship_summary_reads_plainly() {
        assert_eq!(summary(0.72, 1), "Checked: 72% watched, 1 problem");
        assert_eq!(summary(1.0, 0), "Checked: 100% watched, no problems");
        assert_eq!(summary(0.5, 3), "Checked: 50% watched, 3 problems");
    }
}
