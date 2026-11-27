//! Take Picker on the Captions page: finds retakes, throwaways and stumbles
//! in what was said (see `retrocut_core::takes`) and cuts them out.
//!
//! It works from the captions' words, so "Make captions" comes first.

use crate::{App, accent, DIM, TEXT};
use eframe::egui::{self, Color32};
use retrocut_core::captions;
use retrocut_core::takes::{long_pauses, natural_cut, pick, quiet_level, Levels, Phrase, Said, Verdict};
use retrocut_core::Time;

/// The stretch of timeline to remove for phrase `i`: from silence to
/// silence (see `takes::natural_cut`), leaving a natural pause.
fn cut_range(phrases: &[Phrase], i: usize, levels: Option<&Levels>) -> (f64, f64) {
    let p = &phrases[i];
    let prev_end = if i > 0 { phrases[i - 1].end } else { 0.0 };
    natural_cut(p.start, p.end, prev_end, phrases.get(i + 1).map(|n| n.start), levels)
}

/// Last safety check before any cut: a word is never split. A cut edge
/// that lands partway through a word moves to that word's edge, so the word
/// stays whole if it is mostly outside the cut and goes whole if inside.
fn keep_words_whole((mut a, mut b): (f64, f64), words: &[(f64, f64)]) -> (f64, f64) {
    for &(s, e) in words {
        if s < a && a < e {
            // Starts inside a word: keep the word (it is before the cut).
            a = e;
        }
        if s < b && b < e {
            // Ends inside a word: keep the word (it is after the cut).
            b = s;
        }
    }
    (a, b.max(a))
}

/// The words of the phrases inside a cut, for the list of cuts.
fn phrases_text(phrases: &[Phrase], a: f64, b: f64) -> String {
    let t: Vec<&str> = phrases.iter().filter(|p| p.start >= a - 0.2 && p.end <= b + 0.2).map(|p| p.text.as_str()).collect();
    if t.is_empty() { "take".into() } else { format!("\"{}\"", t.join(" ")) }
}

impl App {
    /// The loudness of the spoken sound at timeline time `t` (20 ms steps),
    /// from the waveforms already worked out for the timeline. `None` where
    /// no transcribed sound plays or its waveform isn't ready yet.
    fn voice_level(&self, t: f64) -> Option<f32> {
        let tl = &self.project.timeline;
        let rate = retrocut_media::thumbs::WAVE_RATE as f64;
        let at = Time::from_secs(t);
        let peak = |media, source: f64| {
            let peaks = self.waves.get(&media)?;
            let p = peaks.get((source * rate).floor().max(0.0) as usize).copied()?;
            // Talking (Silero VAD) is never silence, even when it is quiet.
            let path = &self.project.media(media)?.path;
            let talking = retrocut_media::vad::speech_soon(path).is_some_and(|sp| {
                [source - retrocut_media::vad::HOP, source, source + retrocut_media::vad::HOP].iter().any(|s| retrocut_media::vad::at(&sp, *s).is_some_and(|v| v > retrocut_media::vad::SPEECH))
            });
            Some(if talking { p.max(1.0) } else { p })
        };
        for c in tl.connected.iter().filter(|c| self.project.transcripts.contains_key(&c.media)) {
            let Some(s) = tl.connected_start(c) else { continue };
            if s <= at && at < s + c.duration {
                return peak(c.media, c.source_in.secs() + (t - s.secs()));
            }
        }
        let span = tl.span_at(at)?;
        let clip = &tl.clips[span.index];
        if !self.project.transcripts.contains_key(&clip.media) {
            return None;
        }
        peak(clip.media, clip.source_in.secs() + (t - span.start.secs()))
    }

    /// Silero VAD listens to every transcribed recording now (once each),
    /// so the cuts that follow can trust it.
    fn listen_for_speech(&self) {
        for m in self.project.transcripts.keys().filter_map(|m| self.project.media(*m)) {
            retrocut_media::vad::speech(&m.path);
        }
    }

    /// What counts as silence in the spoken sound on the timeline.
    fn voice_quiet(&self) -> f32 {
        let all: Vec<f32> = self.project.transcripts.keys().filter_map(|m| self.waves.get(m)).flatten().copied().collect();
        quiet_level(&all)
    }
    pub(crate) fn find_takes(&mut self) {
        let words: Vec<Said> = captions::spoken(&self.project).0.into_iter().map(|w| Said { text: w.text, start: w.start, end: w.end }).collect();
        self.c.takes = Some(pick(&words));
    }

    /// Remove the given phrases (by number) from the timeline, as one undo step.
    fn cut_takes(&mut self, which: &[usize]) {
        let Some(phrases) = self.c.takes.clone() else { return };
        self.listen_for_speech();
        let level = |t: f64| self.voice_level(t);
        let levels = Levels { level: &level, quiet: self.voice_quiet() };
        let words: Vec<(f64, f64)> = captions::spoken(&self.project).0.into_iter().map(|w| (w.start, w.end)).collect();
        let ranges: Vec<(f64, f64)> = which.iter().map(|i| keep_words_whole(cut_range(&phrases, *i, Some(&levels)), &words)).collect();
        self.c.last_cuts = ranges.iter().map(|(a, b)| (*a, *b, phrases_text(&phrases, *a, *b))).collect();
        let cut_count = self.cut_time_ranges(ranges, "Take Picker cut");
        self.status = if cut_count == 0 {
            "Take Picker found no matching clip to cut at those times.".into()
        } else {
            format!("Take Picker cut {cut_count} bad take{}; what is left is glued together. Undo brings them back.", if cut_count == 1 { "" } else { "s" })
        };
        // The words have moved: look again.
        self.find_takes();
    }

    /// Shorten every pause longer than a second or so to a natural breath.
    fn tighten_pauses(&mut self) {
        self.listen_for_speech();
        let words: Vec<Said> = captions::spoken(&self.project).0.into_iter().map(|w| Said { text: w.text, start: w.start, end: w.end }).collect();
        let level = |t: f64| self.voice_level(t);
        let levels = Levels { level: &level, quiet: self.voice_quiet() };
        // Only where the waveform agrees it is silent all the way across.
        let ranges: Vec<(f64, f64)> = long_pauses(&words)
            .into_iter()
            .filter(|(a, b)| {
                let steps = ((b - a) / 0.02) as usize;
                (0..steps).all(|k| (levels.level)(a + k as f64 * 0.02).is_none_or(|v| v < levels.quiet))
            })
            .collect();
        if ranges.is_empty() {
            self.status = "No long pauses to shorten.".into();
            return;
        }
        let saved: f64 = ranges.iter().map(|(a, b)| b - a).sum();
        self.c.last_cuts = ranges.iter().map(|(a, b)| (*a, *b, "pause".to_string())).collect();
        let n = self.cut_time_ranges(ranges, "Tightened pauses");
        self.status = format!("Shortened {n} long pause{} to a natural breath ({saved:.1} s saved). Undo brings them back.", if n == 1 { "" } else { "s" });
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

    /// Gives every selected voice clip (or every sound-only clip, with none
    /// selected) the same short breath before and after its sound, and keeps a
    /// word that was cut while still fading. Never grows into the clip next to
    /// it on its row. One undo step.
    pub(crate) fn even_voice_cuts(&mut self) {
        let picked: Vec<u64> = if self.tracks.multi.is_empty() { self.selected.into_iter().collect() } else { self.tracks.multi.clone() };
        let tl = &self.project.timeline;
        let mut jobs = Vec::new();
        for c in tl.connected.iter().filter(|c| c.lane < 0 && (picked.is_empty() || picked.contains(&c.id))) {
            let Some(m) = self.project.media(c.media).filter(|m| m.has_audio && !m.has_video) else { continue };
            let Some(start) = tl.connected_start(c) else { continue };
            let end = start + c.duration;
            // Room up to the neighbours on the same row.
            let before = tl.connected.iter().filter(|o| o.id != c.id && o.lane == c.lane).filter_map(|o| tl.connected_start(o).map(|s| s + o.duration)).filter(|e| *e <= start).max();
            let after = tl.connected.iter().filter(|o| o.id != c.id && o.lane == c.lane).filter_map(|o| tl.connected_start(o)).filter(|s| *s >= end).min();
            // Grow only into the gap beyond a 0.35 s breath: the pause between
            // two pieces is kept, never swallowed.
            const BREATH: f64 = 0.35;
            let room = (
                before.map_or(0.5, |b| ((start - b).secs() - BREATH).max(0.0)).min(0.5),
                after.map_or(0.5, |a| ((a - end).secs() - BREATH).max(0.0)).min(0.8),
            );
            jobs.push((c.id, m.path.clone(), Self::media_len(m), c.source_in.secs(), (c.source_in + c.duration).secs(), room));
        }
        let mut changed = 0;
        let mut plan = Vec::new();
        for (id, path, len, from, to, room) in jobs {
            let Some(peaks) = retrocut_media::thumbs::cached_waveform(&path) else { continue };
            let rate = retrocut_media::thumbs::WAVE_RATE as f64;
            let (a, b) = crate::voice_takes::even_cut(from, to, &peaks, rate, room, 0.1, 0.15);
            if (a - from).abs() > 0.015 || (b - to).abs() > 0.015 {
                plan.push((id, len, a - from, b - to));
            }
        }
        if plan.is_empty() {
            self.status = "The voice cuts are already even.".into();
            return;
        }
        self.edit("Evened out voice cuts", |t| {
            for &(id, len, d_start, d_end) in &plan {
                if d_end.abs() > 0.015 {
                    t.trim_connected_end(id, retrocut_core::Time::from_secs(d_end), len)?;
                }
                if d_start.abs() > 0.015 {
                    t.trim_connected_start_ext(id, retrocut_core::Time::from_secs(d_start), len)?;
                }
                changed += 1;
            }
            Ok(())
        });
        self.status = format!("Evened out {changed} voice cut{}: a short breath before and after each, no word cut off. Undo puts them back.", if changed == 1 { "" } else { "s" });
    }

    pub(crate) fn take_picker(&mut self, ui: &mut egui::Ui) {
        let have_words = !self.project.transcripts.is_empty();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Takes").strong().color(accent()))
                .on_hover_text("Picking the best takes needs an AI that understands sentences and rewordings. Connect Claude or ChatGPT to AntonCut's AI tools and ask it to \"pick my takes\": it reads the recording, keeps the last full version of each line, and lays it out here as one undo step.");
            if ui.add_enabled(have_words, egui::Button::new(egui::RichText::new("Open Voice Editor").strong())).on_hover_text("Work on one recording by ear: see its waveform and words, drag where each cut goes, play the result, then apply").clicked() {
                self.open_voice_editor(None);
            }
            if ui.button("Even out voice cuts").on_hover_text("Every selected voice clip (or all of them) gets the same short breath before and after its sound, and a word cut while still fading is kept. Never runs into the next clip").clicked() {
                self.even_voice_cuts();
            }
            if ui.add_enabled(have_words, egui::Button::new("Tighten pauses")).on_hover_text("Shortens pauses longer than about a second to half a second, so it still breathes. Only where the sound is really silent").clicked() {
                self.tighten_pauses();
            }
            if self.c.takes.is_some() && ui.small_button("Hide").clicked() {
                self.c.takes = None;
            }
        });
        // What the last cut did, so it can be checked by ear and undone.
        if !self.c.last_cuts.is_empty() {
            let mut seek = None;
            egui::CollapsingHeader::new(egui::RichText::new(format!("Last cuts ({}): listen to each join", self.c.last_cuts.len())).small().color(TEXT)).id_salt("last-cuts").show(ui, |ui| {
                // Later cuts moved by the ones before them: where each join is now.
                let mut removed = 0.0;
                let mut cuts = self.c.last_cuts.clone();
                cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (a, b, what) in &cuts {
                    let join = a - removed;
                    ui.horizontal(|ui| {
                        if ui.small_button("▶ Hear the join").on_hover_text("Plays from a second before this cut").clicked() {
                            seek = Some((join - 1.0).max(0.0));
                        }
                        ui.label(egui::RichText::new(format!("{}  ·  {:.2} s removed  ·  {what}", Time::from_secs(join).timecode(), b - a)).small().color(DIM));
                    });
                    removed += b - a;
                }
                ui.label(egui::RichText::new("Not right? Undo (Ctrl+Z) puts every cut back, or trim the clip edges on the timeline.").small().color(DIM));
            });
            if let Some(t) = seek {
                self.seek(Time::from_secs(t));
                self.toggle_play();
            }
        }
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
    fn a_cut_never_splits_a_word() {
        let words = [(1.0, 2.0), (3.0, 4.0)];
        assert_eq!(keep_words_whole((1.5, 3.5), &words), (2.0, 3.0));
        assert_eq!(keep_words_whole((2.1, 2.9), &words), (2.1, 2.9));
    }

    #[test]
    fn a_cut_takes_the_pause_after_a_bad_take_but_not_a_long_one() {
        let p = [phrase(1.0, 2.0), phrase(3.0, 4.0), phrase(12.0, 13.0)];
        // Up to just before the next phrase.
        assert_eq!(cut_range(&p, 0, None), (0.92, 2.92));
        // A long pause after it is left; and it never starts before the phrase before ends.
        assert_eq!(cut_range(&p, 1, None), (2.92, 4.08));
        assert_eq!(cut_range(&p, 2, None), (11.92, 13.08));
        let close = [phrase(1.0, 2.0), phrase(2.02, 3.0)];
        assert_eq!(cut_range(&close, 1, None).0, 2.0);
    }
}
