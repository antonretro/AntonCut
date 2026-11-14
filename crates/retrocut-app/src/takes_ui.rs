//! Take Picker on the Captions page: finds retakes, throwaways and stumbles
//! in what was said (see `retrocut_core::takes`) and cuts them out.
//!
//! It works from the captions' words, so "Make captions" comes first.

use crate::{App, accent, DIM, TEXT};
use eframe::egui::{self, Color32};
use retrocut_core::captions;
use retrocut_core::takes::{pick, Phrase, Said, Verdict};
use retrocut_core::Time;

/// A cut starts this long before the first word and, when the next phrase
/// follows soon, runs up to this long before it, so the pause goes too.
const LEAD: f64 = 0.08;
/// A pause longer than this after a bad take is left alone.
const LONG_PAUSE: f64 = 5.0;

/// The stretch of timeline to remove for phrase `i`.
fn cut_range(phrases: &[Phrase], i: usize) -> (f64, f64) {
    let p = &phrases[i];
    let floor = if i > 0 { phrases[i - 1].end } else { 0.0 };
    let start = (p.start - LEAD).max(floor);
    let end = match phrases.get(i + 1) {
        Some(next) if next.start - p.end <= LONG_PAUSE => (next.start - LEAD).max(p.end),
        _ => p.end + LEAD,
    };
    (start, end)
}

impl App {
    fn find_takes(&mut self) {
        let words: Vec<Said> = captions::spoken(&self.project).0.into_iter().map(|w| Said { text: w.text, start: w.start, end: w.end }).collect();
        self.c.takes = Some(pick(&words));
    }

    /// Remove the given phrases (by number) from the timeline, as one undo step.
    fn cut_takes(&mut self, which: &[usize]) {
        let Some(phrases) = self.c.takes.clone() else { return };
        // Last first, so the earlier ones don't move.
        let mut ranges: Vec<(f64, f64)> = which.iter().map(|i| cut_range(&phrases, *i)).collect();
        ranges.sort_by(|a, b| b.0.total_cmp(&a.0));
        let n = ranges.len();
        self.edit("Take Picker cut", |t| {
            for (a, b) in ranges {
                // A split exactly on a cut is refused; that is fine.
                let _ = t.split_at(Time::from_secs(b));
                let _ = t.split_at(Time::from_secs(a));
                if let Some(span) = t.span_at(Time::from_secs((a + b) / 2.0)) {
                    t.remove(span.id)?;
                }
            }
            Ok(())
        });
        self.status = format!("Take Picker cut {n} bad take{}. Undo brings them back.", if n == 1 { "" } else { "s" });
        // The words have moved: look again.
        self.find_takes();
    }

    pub(crate) fn take_picker(&mut self, ui: &mut egui::Ui) {
        let have_words = !self.project.transcripts.is_empty();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Take Picker").strong().color(accent()));
            if ui.add_enabled(have_words, egui::Button::new("Find retakes")).on_hover_text("Finds lines you said more than once, anything followed by \"cut\" or \"again\", and stumbles").on_disabled_hover_text("Make captions first: Take Picker works from the words").clicked() {
                self.find_takes();
            }
            if self.c.takes.is_some() && ui.small_button("Hide").clicked() {
                self.c.takes = None;
            }
        });
        let Some(phrases) = self.c.takes.clone() else { return };
        let bad: Vec<usize> = (0..phrases.len()).filter(|i| phrases[*i].verdict == Verdict::Cut).collect();
        let check = phrases.iter().filter(|p| p.verdict == Verdict::Check).count();
        if bad.is_empty() && check == 0 {
            ui.label(egui::RichText::new("No retakes or stumbles found.").color(DIM));
            return;
        }
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("{} to cut, {check} to check", bad.len())).color(TEXT));
            if ui.add_enabled(!bad.is_empty(), egui::Button::new(format!("Cut all {}", bad.len()))).on_hover_text("Removes every line marked red. One undo brings them all back.").clicked() {
                self.cut_takes(&bad);
            }
        });
        let (mut seek, mut cut) = (None, None);
        egui::ScrollArea::vertical().id_salt("takes").max_height(190.0).show(ui, |ui| {
            for (i, p) in phrases.iter().enumerate().filter(|(_, p)| p.verdict != Verdict::Keep) {
                let colour = if p.verdict == Verdict::Cut { Color32::from_rgb(235, 90, 80) } else { Color32::from_rgb(240, 190, 70) };
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("●").color(colour));
                    if ui.link(egui::RichText::new(Time::from_secs(p.start).timecode()).monospace().small()).on_hover_text("Jump here to listen").clicked() {
                        seek = Some(p.start);
                    }
                    if ui.small_button("Cut").clicked() {
                        cut = Some(i);
                    }
                    ui.add(egui::Label::new(egui::RichText::new(&p.text).color(TEXT)).truncate()).on_hover_text(&p.text);
                });
                ui.label(egui::RichText::new(format!("      {}", p.reason)).small().color(DIM));
            }
        });
        if let Some(t) = seek {
            self.seek(Time::from_secs(t));
        }
        if let Some(i) = cut {
            self.cut_takes(&[i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrase(start: f64, end: f64) -> Phrase {
        Phrase { start, end, text: String::new(), verdict: Verdict::Cut, reason: String::new() }
    }

    #[test]
    fn a_cut_takes_the_pause_after_a_bad_take_but_not_a_long_one() {
        let p = [phrase(1.0, 2.0), phrase(3.0, 4.0), phrase(12.0, 13.0)];
        // Up to just before the next phrase.
        assert_eq!(cut_range(&p, 0), (0.92, 2.92));
        // A long pause after it is left; and it never starts before the phrase before ends.
        assert_eq!(cut_range(&p, 1), (2.92, 4.08));
        assert_eq!(cut_range(&p, 2), (11.92, 13.08));
        let close = [phrase(1.0, 2.0), phrase(2.02, 3.0)];
        assert_eq!(cut_range(&close, 1).0, 2.0);
    }
}
