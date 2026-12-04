//! Voice Editor: work on one recording at a time, by ear.
//!
//! Take Picker suggests which sections of the recording to keep (green) and
//! which to cut (dark): retakes, throwaways and long pauses. Nothing is
//! final: drag a section's edges until it sounds right (they snap to real
//! silence; hold Alt to drag freely), click a dark gap to bring it back,
//! select a section and press Delete to cut it, pick the best take of a line
//! said more than once, and listen to every join. "Apply to timeline" then
//! lays the kept sections on the timeline in place of the recording, as one
//! undo step.
//!
//! Nothing here can lose work: the editor has its own undo, and work that
//! isn't applied yet is kept as a draft per recording, so closing the window
//! or switching recording brings it back next time.
//!
//! Word times from speech-to-text are only roughly right, which is why the
//! suggestions leave room around every word and the edges are yours to move.

use crate::{accent, App, DIM, TEXT};
use eframe::egui::{self, Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Sense, Stroke, Vec2};
use retrocut_core::takes::{pick, quiet_level, retakes, suggest_sections, Phrase, Said, Verdict, PAD_IN, PAD_OUT};
use retrocut_core::{MediaId, Time};
use retrocut_playback::audition::Audition;
use std::time::Instant;

/// Shortest a section may be dragged to.
const MIN_LEN: f64 = 0.05;
/// How close (pixels) the pointer must be to grab an edge.
const GRAB: f32 = 7.0;
/// How far an edge looks for silence to snap to, seconds.
const SNAP: f64 = 0.3;
/// Seconds either side of a join played by "Hear join".
const JOIN: f64 = 1.5;
/// Pause choices for "Set every pause": name, seconds between lines.
const PAUSES: [(&str, f64); 3] = [("Snappy", 0.18), ("Natural", 0.35), ("Relaxed", 0.6)];

pub(crate) struct VoiceEditor {
    pub media: MediaId,
    /// Kept sections in source seconds, in the order they will play.
    pub sections: Vec<(f64, f64)>,
    selected: Option<usize>,
    /// The edge last grabbed, which [ and ] nudge: (section, is its end).
    edge: Option<(usize, bool)>,
    /// Pixels per second.
    zoom: f32,
    audition: Option<Audition>,
    /// The section edge being dragged.
    drag: Option<(usize, bool)>,
    /// A word being retyped: (its number, the text so far).
    fixing: Option<(usize, String)>,
    /// Changed since it was last laid on the timeline.
    changed: bool,
    open: bool,
    /// Earlier versions of `sections`, for Ctrl+Z.
    undo: Vec<Vec<(f64, f64)>>,
    /// Checking every join: the section whose join (with the one before) is playing.
    checking: Option<usize>,
    pause: usize,
    search: String,
    /// The word last found by search, and when, to highlight it.
    found: Option<(usize, Instant)>,
    /// Scroll the strip to this x on the next frame.
    scroll_to: Option<f32>,
    scroll_x: f32,
    fit: bool,
}

/// Silence near `t` to snap an edge to, from the waveform's peaks (50 a
/// second), never inside a word. `None` if there is none within [`SNAP`].
fn snap_to_quiet(peaks: &[f32], quiet: f32, words: &[Said], t: f64) -> Option<f64> {
    let rate = retrocut_media::thumbs::WAVE_RATE as f64;
    let is_quiet = |i: i64| (i - 1..=i + 1).all(|k| k >= 0 && peaks.get(k as usize).is_some_and(|v| *v < quiet));
    let in_word = |x: f64| words.iter().any(|w| x > w.start + 0.05 && x < w.end - 0.05);
    let at = (t * rate).round() as i64;
    let reach = (SNAP * rate) as i64;
    (0..=reach).flat_map(|k| [at - k, at + k]).find(|i| is_quiet(*i) && !in_word(*i as f64 / rate)).map(|i| i as f64 / rate)
}

/// The peaks with talking (Silero VAD, when it is here and has listened)
/// never quiet, so edges never snap into a word the transcript missed.
fn speech_guarded(peaks: &[f32], path: &std::path::Path, quiet: f32) -> Vec<f32> {
    match retrocut_media::vad::speech_soon(path) {
        Some(sp) => retrocut_media::vad::guard_peaks(peaks, retrocut_media::thumbs::WAVE_RATE as f64, &sp, quiet.max(1e-3) * 2.0),
        None => peaks.to_vec(),
    }
}

/// Where the sound inside `(a, b)` starts and stops, from the peaks.
fn loud_span(peaks: &[f32], quiet: f32, (a, b): (f64, f64)) -> Option<(f64, f64)> {
    let rate = retrocut_media::thumbs::WAVE_RATE as f64;
    let (i0, i1) = ((a * rate).ceil() as usize, ((b * rate).floor() as usize).min(peaks.len()));
    let first = (i0..i1).find(|i| peaks[*i] >= quiet)?;
    let last = (i0..i1).rev().find(|i| peaks[*i] >= quiet)?;
    Some((first as f64 / rate, (last + 1) as f64 / rate))
}

impl VoiceEditor {
    /// Remember how things are before a change, for Ctrl+Z.
    fn before_change(&mut self) {
        self.undo.push(self.sections.clone());
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.changed = true;
        self.checking = None;
    }

    fn play(&mut self, path: &std::path::Path, parts: Vec<(f64, f64)>) {
        if let Some(a) = &self.audition {
            a.stop();
        }
        self.audition = Some(Audition::play(path.to_path_buf(), parts));
    }

    /// The end of the section before `i` and the start of section `i`.
    fn join_parts(&self, i: usize) -> Vec<(f64, f64)> {
        let (p, s) = (self.sections[i - 1], self.sections[i]);
        vec![((p.1 - JOIN).max(p.0), p.1), (s.0, (s.0 + JOIN).min(s.1))]
    }
}

impl App {
    /// Recordings with words (made by "Make captions").
    fn voice_recordings(&self) -> Vec<(MediaId, String)> {
        self.project.transcripts.keys().filter_map(|m| self.project.media(*m).map(|item| (*m, item.name.clone()))).collect()
    }

    fn words_of(&self, media: MediaId) -> Vec<Said> {
        self.project.transcripts.get(&media).map(|w| w.iter().map(|w| Said { text: w.text.clone(), start: w.start.secs(), end: w.end.secs() }).collect()).unwrap_or_default()
    }

    /// The sections of `media` the timeline uses now, in timeline order.
    fn sections_on_timeline(&self, media: MediaId) -> Vec<(f64, f64)> {
        let tl = &self.project.timeline;
        let main: Vec<(f64, f64)> = tl.clips.iter().filter(|c| c.media == media).map(|c| (c.source_in.secs(), (c.source_in + c.duration).secs())).collect();
        if !main.is_empty() {
            return main;
        }
        let mut row: Vec<(Time, (f64, f64))> = tl
            .connected
            .iter()
            .filter(|c| c.media == media && retrocut_core::timeline::lane_is_sound(c.lane))
            .filter_map(|c| Some((tl.connected_start(c)?, (c.source_in.secs(), (c.source_in + c.duration).secs()))))
            .collect();
        row.sort_by_key(|r| r.0);
        row.into_iter().map(|r| r.1).collect()
    }

    /// Keeps unapplied work as a draft, so it is never lost.
    fn keep_voice_draft(&mut self, ed: &VoiceEditor) {
        if ed.changed {
            self.c.voice_drafts.insert(ed.media, ed.sections.clone());
        } else {
            self.c.voice_drafts.remove(&ed.media);
        }
    }

    /// Opens the Voice Editor on `media`, or the first recording with words.
    pub(crate) fn open_voice_editor(&mut self, media: Option<MediaId>) {
        if let Some(ed) = self.c.voice_editor.take() {
            if let Some(a) = &ed.audition {
                a.stop();
            }
            self.keep_voice_draft(&ed);
        }
        let Some(media) = media.or_else(|| self.voice_recordings().first().map(|r| r.0)) else {
            self.status = "Make captions first: the Voice Editor works from the words.".into();
            return;
        };
        let (sections, changed) = match self.c.voice_drafts.get(&media) {
            Some(draft) => (draft.clone(), true),
            None => {
                let on = self.sections_on_timeline(media);
                if on.is_empty() { (suggest_sections(&self.words_of(media)), true) } else { (on, false) }
            }
        };
        self.c.voice_editor = Some(VoiceEditor {
            media,
            sections,
            selected: None,
            edge: None,
            zoom: 90.0,
            audition: None,
            drag: None,
            fixing: None,
            changed,
            open: true,
            undo: Vec::new(),
            checking: None,
            pause: 1,
            search: String::new(),
            found: None,
            scroll_to: None,
            scroll_x: 0.0,
            fit: false,
        });
    }

    /// Lays the kept sections on the timeline in place of the recording.
    pub(crate) fn apply_voice_edit(&mut self) {
        let Some(ed) = &self.c.voice_editor else { return };
        let (media, sections) = (ed.media, ed.sections.clone());
        let Some(item) = self.project.media(media) else { return };
        let (name, media_len) = (item.name.clone(), item.duration);
        let done = self.edit("Voice Editor: applied cuts", |t| {
            use retrocut_core::EditError;
            let main: Vec<_> = t.clips.iter().filter(|c| c.media == media).map(|c| c.id).collect();
            let piece = |(a, b): (f64, f64)| (Time::from_secs(a.max(0.0)), Time::from_secs((b - a).max(MIN_LEN)));
            if let Some(first) = main.first() {
                // On the main track: the sections go where the recording was.
                let at = t.index_of(*first)?;
                for id in &main {
                    t.remove_keep_unlinked(*id)?;
                }
                for (k, s) in sections.iter().enumerate() {
                    let (from, len) = piece(*s);
                    t.insert(at + k, media, &name, from, len, media_len)?;
                }
                return Ok(());
            }
            let row: Vec<_> = t
                .connected
                .iter()
                .filter(|c| c.media == media && retrocut_core::timeline::lane_is_sound(c.lane))
                .filter_map(|c| Some((t.connected_start(c)?, c.id, c.lane)))
                .collect();
            if let Some(&(start, first, lane)) = row.iter().min_by_key(|r| r.0) {
                // The pieces keep the recording's sound settings, with Voice
                // clean-up on: it's a voice, and matches the other takes.
                let mut sound = t.connected.iter().find(|c| c.id == first).map(|c| c.sound.clone()).unwrap_or_default();
                sound.voice = true;
                // On a sound row: the sections go end to end from where it started.
                for (_, id, _) in &row {
                    t.remove_connected(*id)?;
                }
                let mut at = start;
                let mut placed = Vec::new();
                for s in &sections {
                    let (from, len) = piece(*s);
                    let span = t.span_at(at).ok_or(EditError::ZeroLength)?;
                    placed.push(t.connect(span.id, at - span.start, media, &name, from, len, lane)?);
                    at = at + len;
                }
                for c in t.connected.iter_mut().filter(|c| placed.contains(&c.id)) {
                    c.sound = sound.clone();
                }
                t.glue(&placed);
                return Ok(());
            }
            // Not on the timeline yet: add it to the end.
            for s in &sections {
                let (from, len) = piece(*s);
                t.append(media, &name, from, len, media_len)?;
            }
            Ok(())
        });
        if done.is_some() {
            if let Some(ed) = &mut self.c.voice_editor {
                ed.changed = false;
            }
            self.c.voice_drafts.remove(&media);
            let total: f64 = sections.iter().map(|(a, b)| b - a).sum();
            self.status = format!("Voice Editor: {} sections, {total:.1} s, laid on the timeline. Undo brings back what was there.", sections.len());
        }
    }

    pub(crate) fn voice_editor_window(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.c.voice_editor.take() else { return };
        let words = self.words_of(ed.media);
        let recordings = self.voice_recordings();
        let Some(item) = self.project.media(ed.media).cloned() else { return };
        let path = item.path.clone();
        let length = item.duration.secs().max(0.1);
        let peaks = self.waves.get(&ed.media).cloned();
        retrocut_media::vad::speech_soon(&path);
        let quiet = peaks.as_ref().map(|p| quiet_level(p)).unwrap_or(0.02);
        let phrases: Vec<Phrase> = pick(&words);
        let pairs = retakes(&words);
        let (mut apply, mut switch_to) = (false, None);
        let mut open = ed.open;

        // Checking every join: when one finishes, wait for an answer.
        if ed.audition.as_ref().is_some_and(|a| a.finished()) {
            ed.audition = None;
        }
        if ed.audition.is_some() || ed.found.is_some() {
            ctx.request_repaint();
        }

        // ---- keys (taken before the rest of the app sees them) ----
        let typing = ctx.memory(|m| m.focused().is_some());
        if !typing && ed.fixing.is_none() {
            let key = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
            if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
                if let Some(prev) = ed.undo.pop() {
                    ed.sections = prev;
                    ed.changed = true;
                    ed.selected = ed.selected.filter(|k| *k < ed.sections.len());
                }
            }
            if key(Key::Space) {
                if ed.audition.take().map(|a| a.stop()).is_none() {
                    let from = ed.selected.unwrap_or(0).min(ed.sections.len());
                    let parts = ed.sections[from..].to_vec();
                    ed.play(&path, parts);
                }
            }
            if key(Key::K) {
                if let Some(a) = ed.audition.take() {
                    a.stop();
                }
            }
            let n = ed.sections.len();
            if n > 0 && key(Key::J) {
                ed.selected = Some(ed.selected.map_or(0, |k| k.saturating_sub(1)));
            }
            if n > 0 && key(Key::L) {
                ed.selected = Some(ed.selected.map_or(0, |k| (k + 1).min(n - 1)));
            }
            if n > 1 && key(Key::Tab) {
                let i = ed.selected.map_or(1, |k| if k + 1 < n { k + 1 } else { 1 }).max(1);
                ed.selected = Some(i);
                ed.edge = Some((i, false));
                let parts = ed.join_parts(i);
                ed.play(&path, parts);
            }
            let shift = ctx.input(|i| i.modifiers.shift);
            let step = if shift { 0.05 } else { 0.01 };
            for (k, dir) in [(Key::OpenBracket, -1.0), (Key::CloseBracket, 1.0)] {
                let pressed = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k) || i.consume_key(Modifiers::SHIFT, k));
                if let (true, Some((s, end))) = (pressed, ed.edge.filter(|e| e.0 < ed.sections.len())) {
                    ed.before_change();
                    let (a, b) = ed.sections[s];
                    ed.sections[s] = if end { (a, (b + dir * step).clamp(a + MIN_LEN, length)) } else { ((a + dir * step).clamp(0.0, b - MIN_LEN), b) };
                }
            }
            if key(Key::Delete) || key(Key::Backspace) {
                if let Some(k) = ed.selected.take().filter(|k| *k < ed.sections.len()) {
                    ed.before_change();
                    ed.sections.remove(k);
                    ed.edge = None;
                }
            }
        }

        egui::Window::new("Voice Editor").open(&mut open).default_size([1150.0, 430.0]).resizable(true).collapsible(false).show(ctx, |ui| {
            ui.horizontal_top(|ui| {
                // ---- recordings, with how far each has got ----
                ui.vertical(|ui| {
                    ui.set_width(170.0);
                    ui.label(egui::RichText::new("Recordings").strong().color(TEXT));
                    egui::ScrollArea::vertical().id_salt("voice-recs").max_height(330.0).show(ui, |ui| {
                        for (m, name) in &recordings {
                            let state = if *m == ed.media && ed.changed || self.c.voice_drafts.contains_key(m) {
                                "not applied yet"
                            } else if self.c.voice_checked.contains(m) {
                                "checked"
                            } else {
                                ""
                            };
                            let text = if state.is_empty() { name.clone() } else { format!("{name}\n{state}") };
                            if ui.selectable_label(*m == ed.media, text).clicked() && *m != ed.media {
                                switch_to = Some(*m);
                            }
                        }
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    // ---- buttons ----
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Suggest cuts").on_hover_text("Take Picker's suggestion from the words: retakes, throwaways and long pauses left out, with room around every word").clicked() {
                            ed.before_change();
                            ed.sections = suggest_sections(&words);
                            ed.selected = None;
                        }
                        if ui.button("Keep everything").clicked() {
                            ed.before_change();
                            ed.sections = vec![(0.0, length)];
                            ed.selected = None;
                        }
                        if ui.add_enabled(!ed.undo.is_empty(), egui::Button::new("Undo")).on_hover_text("Ctrl+Z").clicked() {
                            if let Some(prev) = ed.undo.pop() {
                                ed.sections = prev;
                                ed.changed = true;
                            }
                        }
                        ui.separator();
                        if ed.audition.is_some() {
                            if ui.button("■ Stop").on_hover_text("Space or K").clicked() {
                                if let Some(a) = ed.audition.take() {
                                    a.stop();
                                }
                                ed.checking = None;
                            }
                        } else {
                            if ui.button("▶ Play result").on_hover_text("Space. Plays only the kept sections, as they will sound once cut (from the selected section, if one is)").clicked() {
                                let from = ed.selected.unwrap_or(0).min(ed.sections.len());
                                let parts = ed.sections[from..].to_vec();
                                ed.play(&path, parts);
                            }
                            let join = ed.selected.filter(|i| *i > 0 && *i < ed.sections.len());
                            if ui.add_enabled(join.is_some(), egui::Button::new("▶ Hear join")).on_hover_text("Tab goes to the next join and plays it").on_disabled_hover_text("Select a section that isn't the first").clicked() {
                                if let Some(i) = join {
                                    let parts = ed.join_parts(i);
                                    ed.play(&path, parts);
                                }
                            }
                        }
                        if ui.add_enabled(ed.sections.len() > 1, egui::Button::new("Check every join")).on_hover_text("Plays each cut in turn; say whether it sounds right").clicked() {
                            ed.checking = Some(1);
                            ed.selected = Some(1);
                            let parts = ed.join_parts(1);
                            ed.play(&path, parts);
                        }
                        ui.separator();
                        egui::ComboBox::from_id_salt("voice-pause").selected_text(format!("Pauses: {}", PAUSES[ed.pause].0)).show_ui(ui, |ui| {
                            for (k, (name, secs)) in PAUSES.iter().enumerate() {
                                ui.selectable_value(&mut ed.pause, k, format!("{name} ({secs:.2} s)"));
                            }
                        });
                        if ui.add_enabled(peaks.is_some(), egui::Button::new("Set every pause")).on_hover_text("Trims the silence at both ends of every section so each pause between lines is about this long. Only silence is trimmed, never a word").clicked() {
                            if let Some(peaks) = peaks.as_ref().map(|p| speech_guarded(p, &path, quiet)) {
                                let peaks = &peaks;
                                ed.before_change();
                                let half = PAUSES[ed.pause].1 / 2.0;
                                for s in ed.sections.iter_mut() {
                                    if let Some((on, off)) = loud_span(peaks, quiet, *s) {
                                        *s = (s.0.max(on - half), s.1.min(off + half));
                                    }
                                }
                            }
                        }
                        ui.separator();
                        if ui.button("Fit").on_hover_text("Show the whole recording. Ctrl+mouse wheel zooms").clicked() {
                            ed.fit = true;
                        }
                        let r = ui.add(egui::TextEdit::singleline(&mut ed.search).hint_text("Find a word…").desired_width(110.0));
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !ed.search.trim().is_empty() {
                            let q = ed.search.trim().to_lowercase();
                            let after = ed.found.map_or(0, |f| f.0 + 1);
                            let hit = (after..words.len()).chain(0..after).find(|i| words[*i].text.to_lowercase().contains(&q));
                            match hit {
                                Some(i) => {
                                    ed.found = Some((i, Instant::now()));
                                    ed.scroll_to = Some((words[i].start * ed.zoom as f64) as f32);
                                }
                                None => self.status = format!("\"{}\" isn't said in this recording.", ed.search.trim()),
                            }
                            r.request_focus();
                        }
                        ui.separator();
                        let label = if ed.changed { "Apply to timeline" } else { "Applied" };
                        if ui.add_enabled(ed.changed, egui::Button::new(egui::RichText::new(label).strong())).on_hover_text("Puts the kept sections on the timeline in place of this recording. One undo brings back what was there").clicked() {
                            apply = true;
                        }
                    });
                    let kept: f64 = ed.sections.iter().map(|(a, b)| b - a).sum();
                    ui.label(
                        egui::RichText::new(format!(
                            "{} sections · {kept:.1} s kept of {length:.1} s.   Drag green edges (they snap to silence; Alt drags freely) · [ ] nudge the edge (Shift: more) · click a dark gap to bring it back · Delete cuts the selected section · J/L previous/next · double-click a word to fix it, or the waveform to play from there",
                            ed.sections.len()
                        ))
                        .small()
                        .color(DIM),
                    );
                    // ---- checking every join ----
                    if let Some(i) = ed.checking.filter(|i| *i < ed.sections.len()) {
                        let mut next = None;
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(format!("Join {} of {}: does it sound right?", i, ed.sections.len() - 1)).strong().color(accent()));
                            if ui.button("Sounds right").clicked() {
                                next = Some(true);
                            }
                            if ui.button("Fix this one").clicked() {
                                next = Some(false);
                            }
                            if ui.button("▶ Again").clicked() {
                                let parts = ed.join_parts(i);
                                ed.play(&path, parts);
                            }
                            if ui.button("Stop checking").clicked() {
                                ed.checking = None;
                            }
                        });
                        match next {
                            Some(true) if i + 1 < ed.sections.len() => {
                                ed.checking = Some(i + 1);
                                ed.selected = Some(i + 1);
                                let parts = ed.join_parts(i + 1);
                                ed.play(&path, parts);
                            }
                            Some(true) => {
                                ed.checking = None;
                                self.c.voice_checked.insert(ed.media);
                                self.status = "Every join okayed. Apply to timeline when you're ready.".into();
                            }
                            Some(false) => {
                                ed.checking = None;
                                ed.selected = Some(i);
                                ed.edge = Some((i, false));
                                if let Some(a) = ed.audition.take() {
                                    a.stop();
                                }
                                ed.scroll_to = Some((ed.sections[i].0 * ed.zoom as f64) as f32);
                                self.status = "Drag the edges either side of the selected join, or nudge with [ and ], then press Tab to hear it again.".into();
                            }
                            None => {}
                        }
                    }
                    // ---- fixing a word ----
                    if let Some((i, text)) = &mut ed.fixing {
                        let i = *i;
                        let mut close = false;
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Fix word:").color(TEXT));
                            let r = ui.text_edit_singleline(text);
                            r.request_focus();
                            if ui.button("Save").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                                if let Some(w) = self.project.transcripts.get_mut(&ed.media).and_then(|w| w.get_mut(i)) {
                                    w.text = text.trim().to_string();
                                    self.dirty = true;
                                    self.rev += 1;
                                }
                                close = true;
                            }
                            if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                                close = true;
                            }
                        });
                        if close {
                            ed.fixing = None;
                        }
                    }
                    // ---- the strip ----
                    if ed.fit {
                        ed.zoom = (((ui.available_width() - 30.0) as f64 / length) as f32).clamp(8.0, 600.0);
                        ed.fit = false;
                        ed.scroll_to = Some(0.0);
                    }
                    let mut area = egui::ScrollArea::horizontal().id_salt("voice-strip").drag_to_scroll(false);
                    if let Some(x) = ed.scroll_to.take() {
                        area = area.horizontal_scroll_offset(x.max(0.0));
                    }
                    let view_w = ui.available_width();
                    let out = area.show(ui, |ui| {
                        let z = ed.zoom as f64;
                        let size = Vec2::new((length * z) as f32 + 24.0, 175.0);
                        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
                        let p = ui.painter_at(rect);
                        let x_of = |t: f64| rect.left() + 12.0 + (t * z) as f32;
                        let t_of = |x: f32| (((x - rect.left() - 12.0) as f64) / z).clamp(0.0, length);
                        let (wave_top, wave_bot) = (rect.top() + 18.0, rect.top() + 112.0);
                        let mid = (wave_top + wave_bot) / 2.0;
                        p.rect_filled(rect, 4.0, Color32::from_gray(18));
                        let inside = |t: f64| ed.sections.iter().any(|(a, b)| t >= *a && t < *b);
                        // Cut stretches Take Picker found, labelled with why.
                        for ph in phrases.iter().filter(|ph| ph.verdict == Verdict::Cut) {
                            let r = Rect::from_x_y_ranges(x_of(ph.start)..=x_of(ph.end), wave_top..=wave_bot);
                            p.rect_filled(r, 2.0, Color32::from_rgba_unmultiplied(235, 90, 80, 22));
                            let short = ph.reason.split(':').next().unwrap_or("cut").to_string();
                            let g = p.layout_no_wrap(short, egui::FontId::proportional(10.0), Color32::from_rgb(235, 120, 110));
                            if g.size().x + 4.0 < r.width() {
                                p.galley(Pos2::new(r.left() + 2.0, wave_top + 2.0), g, Color32::from_rgb(235, 120, 110));
                            }
                        }
                        // Kept sections, numbered in play order.
                        for (k, (a, b)) in ed.sections.iter().enumerate() {
                            let r = Rect::from_x_y_ranges(x_of(*a)..=x_of(*b), (rect.top() + 4.0)..=wave_bot);
                            let sel = ed.selected == Some(k);
                            p.rect_filled(r, 3.0, Color32::from_rgba_unmultiplied(70, 200, 120, if sel { 60 } else { 34 }));
                            p.rect_stroke(r, 3.0, Stroke::new(if sel { 2.0_f32 } else { 1.0 }, Color32::from_rgb(70, 200, 120)), egui::StrokeKind::Inside);
                            for (x, end) in [(r.left(), false), (r.right(), true)] {
                                let grabbed = ed.edge == Some((k, end));
                                let c = if grabbed { accent() } else { Color32::from_rgb(70, 200, 120) };
                                p.rect_filled(Rect::from_center_size(Pos2::new(x, (r.top() + r.bottom()) / 2.0), Vec2::new(if grabbed { 6.0 } else { 4.0 }, 30.0)), 2.0, c);
                            }
                            p.text(Pos2::new(r.left() + 4.0, rect.top() + 5.0), egui::Align2::LEFT_TOP, format!("{}", k + 1), egui::FontId::proportional(11.0), Color32::WHITE);
                        }
                        // Waveform (50 peaks a second), bright where kept.
                        if let Some(peaks) = &peaks {
                            let rate = retrocut_media::thumbs::WAVE_RATE as f64;
                            let visible = ui.clip_rect();
                            let mut x = visible.left().max(rect.left() + 12.0);
                            while x < visible.right().min(rect.right() - 12.0) {
                                let (t0, t1) = (t_of(x), t_of(x + 1.0));
                                let i0 = (t0 * rate) as usize;
                                let i1 = ((t1 * rate).ceil() as usize).max(i0 + 1).min(peaks.len());
                                let v = peaks.get(i0..i1).map(|s| s.iter().copied().fold(0.0f32, f32::max)).unwrap_or(0.0);
                                let h = (v.sqrt() * (wave_bot - wave_top) * 0.48).max(0.5);
                                let c = if inside(t0) { Color32::from_rgb(150, 230, 180) } else { Color32::from_gray(80) };
                                p.line_segment([Pos2::new(x, mid - h), Pos2::new(x, mid + h)], Stroke::new(1.0_f32, c));
                                x += 1.0;
                            }
                        } else {
                            p.text(Pos2::new(rect.left() + 16.0, mid), egui::Align2::LEFT_CENTER, "Reading the recording's sound… usually a few seconds, up to a minute for a long one", egui::FontId::proportional(12.0), DIM);
                        }
                        // Words, on two staggered rows so they don't run together.
                        let mut word_hits: Vec<(Rect, usize)> = Vec::new();
                        let mut row_end = [f32::MIN; 2];
                        let found = ed.found.filter(|f| f.1.elapsed().as_secs_f32() < 2.0).map(|f| f.0);
                        for (i, w) in words.iter().enumerate() {
                            let y = wave_bot + 8.0 + if i % 2 == 0 { 0.0 } else { 22.0 };
                            let kept = inside((w.start + w.end) / 2.0);
                            let colour = if found == Some(i) { accent() } else if kept { TEXT } else { Color32::from_gray(95) };
                            let g = p.layout_no_wrap(w.text.clone(), egui::FontId::proportional(12.0), colour);
                            let at = Pos2::new(x_of(w.start), y);
                            let r = Rect::from_min_size(at, g.size());
                            if r.left() < row_end[i % 2] + 3.0 && found != Some(i) {
                                continue;
                            }
                            row_end[i % 2] = r.right();
                            if found == Some(i) {
                                p.rect_filled(r.expand(3.0), 3.0, Color32::from_rgba_unmultiplied(255, 255, 255, 30));
                            }
                            p.line_segment([Pos2::new(x_of(w.start), wave_bot), Pos2::new(x_of(w.start), y)], Stroke::new(1.0_f32, Color32::from_gray(45)));
                            p.galley(at, g, colour);
                            if !kept {
                                p.line_segment([r.left_center(), r.right_center()], Stroke::new(1.0_f32, Color32::from_gray(95)));
                            }
                            word_hits.push((r, i));
                        }
                        // Where the sound being heard is; the strip follows it.
                        if let Some(t) = ed.audition.as_ref().and_then(|a| a.position()) {
                            let x = x_of(t);
                            p.line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(2.0_f32, accent()));
                            let vis = ui.clip_rect();
                            if x > vis.right() - 40.0 || x < vis.left() {
                                ed.scroll_to = Some(x - rect.left() - view_w * 0.3);
                            }
                        }
                        // ---- zoom with Ctrl+wheel, around the pointer ----
                        if let Some(pos) = resp.hover_pos() {
                            let factor = ui.input(|i| i.zoom_delta());
                            if (factor - 1.0).abs() > 0.001 {
                                let t = t_of(pos.x);
                                let screen = pos.x - ui.clip_rect().left();
                                ed.zoom = (ed.zoom * factor).clamp(8.0, 600.0);
                                ed.scroll_to = Some((t * ed.zoom as f64) as f32 + 12.0 - screen);
                            }
                        }
                        // ---- pointer ----
                        let edge_near = |pos: Pos2| -> Option<(usize, bool)> {
                            if pos.y > wave_bot + 4.0 {
                                return None;
                            }
                            ed.sections
                                .iter()
                                .enumerate()
                                .flat_map(|(k, (a, b))| [(k, false, x_of(*a)), (k, true, x_of(*b))])
                                .filter(|e| (e.2 - pos.x).abs() <= GRAB)
                                .min_by(|a, b| (a.2 - pos.x).abs().total_cmp(&(b.2 - pos.x).abs()))
                                .map(|e| (e.0, e.1))
                        };
                        if let Some(pos) = resp.hover_pos() {
                            if ed.drag.is_some() || edge_near(pos).is_some() {
                                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                            }
                        }
                        if resp.drag_started() {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                ed.drag = edge_near(pos);
                                if let Some((k, end)) = ed.drag {
                                    ed.before_change();
                                    ed.selected = Some(k);
                                    ed.edge = Some((k, end));
                                }
                            }
                        }
                        if let (Some((k, end)), Some(pos)) = (ed.drag, resp.interact_pointer_pos()) {
                            if resp.dragged() && k < ed.sections.len() {
                                let mut t = t_of(pos.x);
                                if !ui.input(|i| i.modifiers.alt) {
                                    if let Some(s) = peaks.as_ref().and_then(|p| snap_to_quiet(&speech_guarded(p, &path, quiet), quiet, &words, t)) {
                                        t = s;
                                    }
                                }
                                let (a, b) = ed.sections[k];
                                ed.sections[k] = if end { (a, t.max(a + MIN_LEN)) } else { (t.min(b - MIN_LEN), b) };
                            }
                        }
                        if resp.drag_stopped() {
                            ed.drag = None;
                        }
                        if resp.double_clicked() {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                if let Some((_, i)) = word_hits.iter().find(|(r, _)| r.expand(2.0).contains(pos)) {
                                    ed.fixing = Some((*i, words[*i].text.clone()));
                                } else {
                                    // Play the result from here.
                                    let t = t_of(pos.x);
                                    let start = ed.sections.iter().position(|(_, b)| t < *b).unwrap_or(ed.sections.len());
                                    let mut parts: Vec<(f64, f64)> = ed.sections[start..].to_vec();
                                    if let Some(first) = parts.first_mut() {
                                        first.0 = first.0.max(t);
                                    }
                                    ed.play(&path, parts);
                                }
                            }
                        } else if resp.clicked() {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                let t = t_of(pos.x);
                                if let Some(k) = ed.sections.iter().position(|(a, b)| t >= *a && t < *b) {
                                    ed.selected = Some(k);
                                } else if pos.y <= wave_bot {
                                    // A dark gap: bring back the line said here.
                                    let lo = ed.sections.iter().map(|s| s.1).filter(|e| *e <= t).fold(0.0f64, f64::max);
                                    let hi = ed.sections.iter().map(|s| s.0).filter(|s| *s > t).fold(length, f64::min);
                                    let (a, b) = phrases.iter().find(|ph| t >= ph.start - PAD_IN && t <= ph.end + PAD_OUT).map(|ph| (ph.start - PAD_IN, ph.end + PAD_OUT)).unwrap_or((t - 0.5, t + 0.5));
                                    let new = (a.max(lo), b.min(hi));
                                    if new.1 - new.0 >= MIN_LEN {
                                        ed.before_change();
                                        let at = ed.sections.iter().rposition(|s| s.1 <= new.0).map_or(0, |k| k + 1);
                                        ed.sections.insert(at, new);
                                        ed.selected = Some(at);
                                    }
                                } else {
                                    ed.selected = None;
                                }
                            }
                        }
                    });
                    ed.scroll_x = out.state.offset.x;
                    // ---- lines said more than once: pick the best take ----
                    if !pairs.is_empty() {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new("Lines said more than once: play each take, keep the best").small().strong().color(TEXT));
                        egui::ScrollArea::vertical().id_salt("voice-takes").max_height(90.0).show(ui, |ui| {
                            for &(i, j) in &pairs {
                                let (pi, pj) = (&phrases[i], &phrases[j]);
                                let using = |ph: &Phrase| ed.sections.iter().any(|(a, b)| ph.start + 0.05 < *b && ph.end - 0.05 > *a);
                                let in_use = [using(pi), using(pj)];
                                let mut choose = None;
                                let mut listen = None;
                                ui.horizontal(|ui| {
                                    for (n, ph) in [(1, pi), (2, pj)] {
                                        let used = in_use[n - 1];
                                        let mark = if used { "● " } else { "○ " };
                                        if ui.small_button(format!("▶ {mark}Take {n}")).on_hover_text(&ph.text).clicked() {
                                            listen = Some((ph.start - PAD_IN, ph.end + PAD_OUT));
                                        }
                                        if !used && ui.small_button("Use this one").clicked() {
                                            choose = Some((n == 1, ph.clone(), if n == 1 { pj.clone() } else { pi.clone() }));
                                        }
                                    }
                                    ui.add(egui::Label::new(egui::RichText::new(&pj.text).small().color(DIM)).truncate());
                                });
                                if let Some(part) = listen {
                                    ed.play(&path, vec![part]);
                                }
                                if let Some((_, take, other)) = choose {
                                    ed.before_change();
                                    // The other take's section is replaced by this one, in its place.
                                    let at = ed.sections.iter().position(|(a, b)| other.start + 0.05 < *b && other.end - 0.05 > *a);
                                    let new = (take.start - PAD_IN, take.end + PAD_OUT);
                                    match at {
                                        Some(k) => {
                                            let (a, b) = ed.sections[k];
                                            // Keep what that section held besides the other take.
                                            let before = (a, (other.start - PAD_IN).max(a));
                                            let after = ((other.end + PAD_OUT).min(b), b);
                                            ed.sections.remove(k);
                                            let mut put = Vec::new();
                                            if before.1 - before.0 > 0.3 {
                                                put.push(before);
                                            }
                                            put.push(new);
                                            if after.1 - after.0 > 0.3 {
                                                put.push(after);
                                            }
                                            for (n, s) in put.into_iter().enumerate() {
                                                ed.sections.insert(k + n, s);
                                            }
                                        }
                                        None => ed.sections.push(new),
                                    }
                                }
                            }
                        });
                    }
                });
            });
        });
        ed.open = open;
        if !open {
            if let Some(a) = &ed.audition {
                a.stop();
            }
            if ed.changed {
                self.status = "Voice Editor closed. Your changes are kept as a draft: open it again to carry on, or apply them.".into();
            }
            self.keep_voice_draft(&ed);
            return;
        }
        self.c.voice_editor = Some(ed);
        if let Some(m) = switch_to {
            self.open_voice_editor(Some(m));
        }
        if apply {
            self.apply_voice_edit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_finds_silence_but_never_inside_a_word() {
        // 50 peaks a second: loud 0-1 s, quiet 1-1.4 s, loud after.
        let mut peaks = vec![0.5f32; 50];
        peaks.extend(vec![0.001; 20]);
        peaks.extend(vec![0.5; 50]);
        let w = |s: f64, e: f64| Said { text: "x".into(), start: s, end: e };
        let t = snap_to_quiet(&peaks, 0.02, &[w(0.0, 1.0), w(1.4, 2.4)], 0.95).unwrap();
        assert!(t >= 1.0 && t <= 1.4, "{t}");
        // The same silence inside one slow word is not a place to snap to.
        assert!(snap_to_quiet(&peaks, 0.02, &[w(0.0, 2.4)], 1.2).is_none());
    }

    #[test]
    fn pauses_trim_only_silence() {
        let mut peaks = vec![0.001f32; 25];
        peaks.extend(vec![0.5; 50]);
        peaks.extend(vec![0.001; 50]);
        let (on, off) = loud_span(&peaks, 0.02, (0.0, 2.5)).unwrap();
        assert!((on - 0.5).abs() < 0.03 && (off - 1.5).abs() < 0.03, "{on} {off}");
    }
}
