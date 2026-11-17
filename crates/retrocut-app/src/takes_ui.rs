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
    pub(crate) fn find_takes(&mut self) {
        let words: Vec<Said> = captions::spoken(&self.project).0.into_iter().map(|w| Said { text: w.text, start: w.start, end: w.end }).collect();
        self.c.takes = Some(pick(&words));
    }

    /// Remove the given phrases (by number) from the timeline, as one undo step.
    fn cut_takes(&mut self, which: &[usize]) {
        let Some(phrases) = self.c.takes.clone() else { return };
        let ranges: Vec<(f64, f64)> = which.iter().map(|i| cut_range(&phrases, *i)).collect();
        let cut_count = self.cut_time_ranges(ranges, "Take Picker cut");
        self.status = if cut_count == 0 {
            "Take Picker found no matching clip to cut at those times.".into()
        } else {
            format!("Take Picker cut {cut_count} bad take{}; what is left is glued together. Undo brings them back.", if cut_count == 1 { "" } else { "s" })
        };
        // The words have moved: look again.
        self.find_takes();
    }

    /// Cut stretches of the timeline (seconds) out of what was said there,
    /// as one undo step, and close the gaps. A voiceover on its own sound row
    /// is cut on that row; anything else is cut on the main track, so picture
    /// and sound stay together. Clips glued to a voiceover move with it.
    /// Returns how many pieces were cut.
    pub(crate) fn cut_time_ranges(&mut self, mut ranges: Vec<(f64, f64)>, what: &str) -> usize {
        // Last first, so the earlier ones don't move.
        ranges.sort_by(|a, b| b.0.total_cmp(&a.0));
        let transcribed: std::collections::HashSet<_> = self.project.transcripts.keys().copied().collect();
        self.edit(what, |t| {
            use retrocut_core::timeline::{is_picture_lane, lane_is_sound};
            let mut removed = 0usize;
            // The sound rows cut, with the file on them, to glue the pieces after.
            let mut voiceovers: Vec<(retrocut_core::MediaId, i32)> = Vec::new();
            for (a, b) in ranges {
                let mid = Time::from_secs((a + b) / 2.0);
                // A voiceover on a sound row of its own, not tied to a picture,
                // is cut where it is. Anything else (sound detached from its
                // video, or sound on the main track) is cut on the main track,
                // so picture and sound stay in sync.
                let tied_to_picture = |t: &retrocut_core::Timeline, c: &retrocut_core::timeline::Connected| {
                    c.linked
                        || t.link_peers(c.id).iter().any(|p| t.clips.iter().any(|k| k.id == *p) || t.connected.iter().any(|k| k.id == *p && is_picture_lane(k.lane)))
                };
                let voice: Vec<_> = t
                    .connected
                    .iter()
                    .filter(|c| transcribed.contains(&c.media) && lane_is_sound(c.lane) && !tied_to_picture(t, c))
                    .filter_map(|c| {
                        let s = t.connected_start(c)?;
                        (s <= mid && mid < s + c.duration).then_some(c.id)
                    })
                    .collect();
                if !voice.is_empty() {
                    for cid in voice {
                        // Split off exactly the take: the piece between `a` and `b`
                        // of this clip (a split on an edge is refused, which is fine).
                        let mut piece = t.split_connected_at(cid, Time::from_secs(b)).map_or(cid, |(left, _)| left);
                        if let Ok((_, right)) = t.split_connected_at(piece, Time::from_secs(a)) {
                            piece = right;
                        }
                        let Some(c) = t.connected.iter().find(|c| c.id == piece).cloned() else { continue };
                        let Some(start) = t.connected_start(&c) else { continue };
                        let (lane, dur, piece_end) = (c.lane, c.duration, start + c.duration);
                        t.remove_connected(piece)?;
                        // Close the gap on that row only: later clips on it move left.
                        let mut followers: Vec<_> = t
                            .connected
                            .iter()
                            .filter(|f| f.lane == lane)
                            .filter_map(|f| {
                                let s = t.connected_start(f)?;
                                (s >= piece_end - Time::from_secs(1e-4)).then_some((f.id, (s - dur).max(Time::ZERO), f.lane))
                            })
                            .collect();
                        // B-roll glued to those words slides with them.
                        let glued: Vec<_> = followers
                            .iter()
                            .flat_map(|f| t.link_peers(f.0))
                            .filter_map(|id| {
                                let c = t.connected.iter().find(|c| c.id == id)?;
                                Some((id, (t.connected_start(c)? - dur).max(Time::ZERO), c.lane))
                            })
                            .collect();
                        for g in glued {
                            if !followers.iter().any(|f| f.0 == g.0) {
                                followers.push(g);
                            }
                        }
                        for (fid, new_start, on) in followers {
                            let _ = t.move_connected(fid, new_start, Some(on));
                        }
                        if !voiceovers.contains(&(c.media, lane)) {
                            voiceovers.push((c.media, lane));
                        }
                        removed += 1;
                    }
                } else {
                    // A split exactly on a cut is refused; that is fine.
                    let _ = t.split_at(Time::from_secs(b));
                    let _ = t.split_at(Time::from_secs(a));
                    if let Some(span) = t.span_at(mid) {
                        if transcribed.contains(&t.clips[span.index].media) {
                            t.remove(span.id)?;
                            removed += 1;
                        }
                    }
                }
            }
            // What is left of each voiceover moves as one block from now on.
            for (media, lane) in voiceovers {
                let pieces: Vec<u64> = t.connected.iter().filter(|c| c.media == media && c.lane == lane).map(|c| c.id).collect();
                t.glue(&pieces);
            }
            Ok(removed)
        })
        .unwrap_or(0)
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
