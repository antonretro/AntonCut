//! Prompter: read the script aloud one sentence at a time while recording.
//!
//! By default it is a plain teleprompter: you move on with → (or Space)
//! when you're happy with a line, and nothing listens or changes the script.
//! Because it knows when each line was on screen, the last thing you said
//! before moving on is that line's keeper and anything earlier a retake: at
//! the end the Voice Editor opens with those keepers highlighted (nothing is
//! cut until you press Apply), and each line gets a marker on the timeline.
//!
//! Live checking (below) is optional and off unless turned on. Anthony's own
//! test with his voice found it ticked lines he hadn't said right, so it is
//! not trusted to move on or to change the script by itself.
//!
//! Get ready (microphone level, the listener loading), a 3-2-1 countdown,
//! then the script a sentence at a time in big letters. What you say is
//! heard in short pieces as you go (`retrocut_media::listen`, Whisper kept
//! loaded on the graphics card) and matched to the sentence on screen
//! (`retrocut_core::prompter`). Said well: a check mark and the next one.
//! A stumble or a skipped part: nothing happens, so you say it again.
//!
//! At the end, each sentence's last good take goes on the timeline (laid out
//! by the Voice Editor, which opens so the joins can be checked by ear).
//! The whole recording stays in the project's media, so nothing is lost.
//!
//! No sounds are played while recording: they would be in the recording.

use crate::theme::{OK, WARN};
use crate::{accent, App, BG0, BG1, DIM, TEXT};
use eframe::egui::{self, Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, Vec2};
use retrocut_core::prompter::Prompter;
use retrocut_core::takes::{Said, PAD_IN, PAD_OUT};
use retrocut_media::listen::{Event, Listener, Resampler, RATE};
use retrocut_playback::record::RecordingSession;
use std::path::PathBuf;
use std::time::Instant;

/// A level this high is peaking (as on the Script page).
const PEAKING: f32 = 0.98;
/// Seconds of sound in each piece of the voice-activity check.
const FRAME: f64 = 0.02;
/// A pause this long after speech sends what was said to be checked.
const PAUSE: f64 = 0.35;
/// While talking without a pause, a check this often.
const EVERY: f64 = 1.5;
/// A miss is pointed out only after a pause this long.
const MISS_PAUSE: f64 = 1.2;
/// The most sound sent in one piece.
const LONGEST: f64 = 25.0;
/// How long the check mark shows.
const CHEER: f32 = 0.9;

/// The keys while reading, as shown on screen.
const KEYS: &str = "While reading:   → or Space next line   ← back a line   E change a line   Del remove it   + − text size   Esc Esc finish";

/// Seconds the "press Esc again" note waits for the second press.
const ESC_AGAIN: f32 = 2.5;

const PRAISE: [&str; 8] = ["Nice!", "Got it!", "Smooth.", "Perfect.", "Nailed it!", "Lovely.", "Great read!", "Yes!"];
const AGAIN: [&str; 3] = ["Almost! Say that line again.", "Not quite. Have another go.", "Take a breath, then try it again."];

enum Stage {
    Ready,
    Countdown(Instant),
    Reading,
    Done,
}

enum Ear {
    /// Live checking is off (the default).
    Off,
    Loading(Instant),
    Ready(String),
    Failed(String),
}

pub(crate) struct Prompting {
    p: Prompter,
    stage: Stage,
    /// Every line still to record, before a section is picked.
    all: Vec<retrocut_core::prompter::Line>,
    /// The script's headings in order, for "Start at".
    headings: Vec<String>,
    /// The heading picked to start at, and whether to read only that section.
    pick: usize,
    only: bool,
    /// When Esc was pressed once while reading (a second press finishes).
    esc_at: Option<Instant>,
    /// Lines left out because they are already in the recordings.
    skipped_recorded: usize,
    /// Microphone level before recording starts (a scratch recording).
    preview: Option<RecordingSession>,
    rec: Option<RecordingSession>,
    wav: Option<PathBuf>,
    listener: Option<Listener>,
    ear: Ear,
    resampler: Resampler,
    /// Sound at [`RATE`]; `sound[0]` is sample `base` of the recording.
    sound: Vec<f32>,
    base: usize,
    /// Leftover samples not yet a whole frame.
    partial: Vec<f32>,
    /// Speech or not, per [`FRAME`] of the recording.
    voiced: Vec<bool>,
    floor: f32,
    /// Seconds into the recording: speech last heard, piece last sent, the go.
    last_voice: f64,
    last_sent: f64,
    go: f64,
    unsent: bool,
    next_id: u64,
    /// The newest piece sent at a pause, and whether its reply was a miss.
    pause_piece: u64,
    missed: bool,
    /// Said when a line wasn't checked off after a pause.
    hint: Option<String>,
    /// What was heard of the line on screen, shown faintly with the hint.
    heard_now: String,
    /// The same, as words with times: what Enter keeps when a line was reworded.
    heard_words: Vec<Said>,
    /// The line on screen being retyped.
    editing: Option<String>,
    /// Live checking on (off by default).
    checking: bool,
    /// Each time a line came on screen: (line, seconds into the recording).
    shown: Vec<(usize, f64)>,
    cheer: Option<(Instant, &'static str)>,
    /// When the sentence on screen came up (for its slide-in).
    shown_at: Instant,
    /// Seconds from the end of a sentence to its check mark.
    delays: Vec<f64>,
    hearing_ms: Vec<u32>,
    peak: f32,
}

/// Where the next Prompter recording is saved.
fn new_file(app: &App) -> PathBuf {
    let dir = app.path.as_ref().and_then(|p| p.parent()).map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("AntonCut-Voiceovers"));
    crate::library::new_recording_path(&dir, "Prompter")
}

/// Eases 0..1 to 0..1 with a small overshoot, for things that pop in.
fn pop(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + t * t * (2.7 * t + 1.7)
}

impl Prompting {
    fn new(p: Prompter, skipped_recorded: usize) -> Self {
        let preview = RecordingSession::start(std::env::temp_dir().join("AntonCut-prompter-level.wav")).ok();
        let all = p.lines.clone();
        let mut headings: Vec<String> = Vec::new();
        for l in &all {
            if headings.last() != Some(&l.heading) && !headings.contains(&l.heading) {
                headings.push(l.heading.clone());
            }
        }
        Self {
            p,
            stage: Stage::Ready,
            all,
            headings,
            pick: 0,
            only: false,
            esc_at: None,
            skipped_recorded,
            preview,
            rec: None,
            wav: None,
            listener: None,
            ear: Ear::Off,
            resampler: Resampler::new(RATE),
            sound: Vec::new(),
            base: 0,
            partial: Vec::new(),
            voiced: Vec::new(),
            floor: 0.003,
            last_voice: 0.0,
            last_sent: 0.0,
            go: 0.0,
            unsent: false,
            next_id: 0,
            pause_piece: 0,
            missed: false,
            hint: None,
            heard_now: String::new(),
            heard_words: Vec::new(),
            editing: None,
            checking: false,
            shown: Vec::new(),
            cheer: None,
            shown_at: Instant::now(),
            delays: Vec::new(),
            hearing_ms: Vec::new(),
            peak: 0.0,
        }
    }

    /// Seconds of the recording heard so far.
    fn now(&self) -> f64 {
        (self.base + self.sound.len()) as f64 / RATE as f64
    }

    pub(crate) fn is_recording(&self) -> bool {
        self.rec.is_some()
    }

    fn start_recording(&mut self, file: PathBuf) -> Result<(), String> {
        if let Some(p) = self.preview.take() {
            let _ = p.finish();
        }
        let rec = RecordingSession::start_listening(file)?;
        self.resampler = Resampler::new(rec.sample_rate());
        self.rec = Some(rec);
        Ok(())
    }

    /// Takes in what the microphone heard and checks for speech and pauses.
    fn listen(&mut self) {
        let Some(rec) = &self.rec else { return };
        self.peak = rec.peak_level();
        let fresh = self.resampler.push(&rec.take_heard());
        self.partial.extend_from_slice(&fresh);
        self.sound.extend_from_slice(&fresh);
        let n = (FRAME * RATE as f64) as usize;
        while self.partial.len() >= n {
            let frame: Vec<f32> = self.partial.drain(..n).collect();
            let rms = (frame.iter().map(|s| s * s).sum::<f32>() / n as f32).sqrt();
            // The room's own level: the quietest lately, creeping up slowly.
            self.floor = (self.floor * 1.002).min(rms.max(0.0005).max(self.floor * 0.5)).max(0.0005);
            if rms < self.floor {
                self.floor = rms.max(0.0005);
            }
            let voice = rms > (self.floor * 4.0).max(0.008);
            self.voiced.push(voice);
            if voice {
                self.last_voice = self.voiced.len() as f64 * FRAME;
                if self.last_voice > self.go {
                    self.unsent = true;
                    self.hint = None;
                }
            }
        }
        if !matches!(self.stage, Stage::Reading) {
            return;
        }
        let now = self.now();
        let paused = now - self.last_voice >= PAUSE;
        if self.unsent && (paused || now - self.last_sent >= EVERY) {
            self.send(now, paused);
        }
        if self.missed && now - self.last_voice >= MISS_PAUSE && self.hint.is_none() {
            let tries = self.p.current().map_or(0, |l| l.tries);
            if let Some(l) = self.p.lines.get_mut(self.p.at) {
                l.tries += 1;
            }
            let say = if tries >= 3 { "Tricky one! Skip it with → and come back to it later.".to_string() } else { AGAIN[tries as usize % AGAIN.len()].to_string() };
            self.hint = Some(say);
        }
        // Sound from before the sentence on screen is never needed again.
        let keep_from = ((self.p.from - 1.0).max(now - LONGEST - 1.0).max(0.0) * RATE as f64) as usize;
        if keep_from > self.base + RATE as usize {
            let cut = (keep_from - self.base).min(self.sound.len());
            self.sound.drain(..cut);
            self.base += cut;
        }
    }

    fn send(&mut self, now: f64, at_pause: bool) {
        self.unsent = false;
        self.last_sent = now;
        let Some(l) = &self.listener else { return };
        if !matches!(self.ear, Ear::Ready(_)) {
            // Still loading: the piece is sent again once it is ready.
            self.unsent = true;
            return;
        }
        // Start in the quiet after the last line: a piece that begins with
        // the tail of a word makes Whisper hear only that word.
        let after_last = if self.p.from > self.go { self.speech_end(self.p.from, 0.6) } else { self.go };
        let from = after_last.max(now - LONGEST).max(self.base as f64 / RATE as f64);
        // Whisper makes up words for silence ("Thank you.", "We'll be right
        // back."): a piece without a quarter of a second of speech isn't sent.
        if self.voiced_between(from, now) < 0.25 {
            return;
        }
        let a = ((from * RATE as f64) as usize).saturating_sub(self.base).min(self.sound.len());
        self.next_id += 1;
        if at_pause {
            self.pause_piece = self.next_id;
        }
        l.hear(self.next_id, (self.base + a) as f64 / RATE as f64, self.sound[a..].to_vec());
    }

    /// Seconds of speech heard between `a` and `b`.
    fn voiced_between(&self, a: f64, b: f64) -> f64 {
        let (i, j) = (((a.max(0.0)) / FRAME) as usize, ((b.max(0.0) / FRAME).ceil() as usize).min(self.voiced.len()));
        (i..j).filter(|k| self.voiced[*k]).count() as f64 * FRAME
    }

    /// The end of the speech around `t`: through any voiced frames after it.
    fn speech_end(&self, t: f64, reach: f64) -> f64 {
        let mut i = (t / FRAME) as usize;
        let last = ((t + reach) / FRAME) as usize;
        while i < last && self.voiced.get(i).copied().unwrap_or(false) {
            i += 1;
        }
        (i as f64 * FRAME).max(t)
    }

    /// What the listener said back.
    fn hear_back(&mut self) {
        let Some(l) = &self.listener else { return };
        for e in l.events() {
            match e {
                Event::Ready(on) => {
                    self.ear = Ear::Ready(on);
                    if matches!(self.stage, Stage::Reading) && self.last_voice > self.go {
                        self.unsent = true;
                    }
                }
                Event::Failed(why) => self.ear = Ear::Failed(why),
                Event::Heard { id, words, ms } => {
                    self.hearing_ms.push(ms);
                    let heard: Vec<Said> = words
                        .into_iter()
                        .map(|(text, start, end)| Said { text, start, end })
                        .filter(|w| self.voiced_between(w.start - 0.1, w.end + 0.1) > 0.0)
                        .collect();
                    // A tick only shows that it sounded right: you still move
                    // on yourself, so a wrong tick can't skip a line.
                    let (at, from) = (self.p.at, self.p.from);
                    let checked: Vec<usize> = self.p.hear(&heard).into_iter().filter(|i| *i == at).collect();
                    for l in self.p.lines.iter_mut().skip(at + 1) {
                        if l.take.is_some_and(|t| t.0 >= from) {
                            l.take = None;
                        }
                    }
                    self.p.at = at;
                    if let Some(&last) = checked.last() {
                        let now = self.now();
                        if let Some(take) = self.p.lines[last].take {
                            self.delays.push((now - self.speech_end(take.1, 0.6)).max(0.0));
                        }
                        let word = PRAISE[(self.p.done() + last) % PRAISE.len()];
                        self.cheer = Some((Instant::now(), word));
                        self.missed = false;
                        self.hint = None;
                        self.heard_now.clear();
                        self.heard_words.clear();
                    } else {
                        self.heard_words = heard.iter().filter(|w| w.start >= self.p.from - 0.05).cloned().collect();
                        let said: Vec<&str> = self.heard_words.iter().map(|w| w.text.as_str()).collect();
                        self.heard_now = said.join(" ");
                        if id == self.pause_piece && !said.is_empty() {
                            self.missed = true;
                        }
                    }
                }
            }
        }
    }
}

/// Text laid out centred within `width`, for painting.
fn centred(ui: &egui::Ui, text: &str, size: f32, colour: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), FontId::proportional(size), colour, width);
    job.halign = egui::Align::Center;
    ui.fonts(|f| f.layout_job(job))
}

/// A check mark in a filled circle.
fn check_mark(p: &egui::Painter, c: Pos2, r: f32, fill: Color32) {
    p.circle_filled(c, r, fill);
    let pts = [c + Vec2::new(-0.45, 0.02) * r, c + Vec2::new(-0.12, 0.35) * r, c + Vec2::new(0.48, -0.32) * r];
    p.add(egui::Shape::line(pts.to_vec(), Stroke::new(r * 0.2, Color32::WHITE)));
}

impl App {
    /// Opens the Prompter on the project's script.
    pub(crate) fn open_prompter(&mut self) {
        if self.vo.rec.is_some() || self.vo.check.is_some() {
            self.status = "Stop the recording or mic check first.".into();
            return;
        }
        let mut p = Prompter::new(&self.project.script);
        if p.lines.is_empty() {
            self.status = "Write or open a script first: the Prompter reads it a sentence at a time.".into();
            return;
        }
        // Lines already in the captioned recordings are left out, so a
        // video recorded in parts carries on where it stopped.
        let mut skipped = 0;
        if !self.project.transcripts.is_empty() {
            let heard: Vec<String> = retrocut_core::captions::spoken(&self.project).0.into_iter().map(|w| w.text).collect();
            let cover = retrocut_core::script::coverage(&self.project.script, &heard);
            let recorded = |heading: &str, text: &str| cover.iter().any(|c| c.heading == heading && c.lines.iter().any(|l| l.text == text && l.said && !l.redo()));
            let before = p.lines.len();
            p.lines.retain(|l| !recorded(&l.heading, &l.text));
            skipped = before - p.lines.len();
            if p.lines.is_empty() {
                self.status = "Every line of the script is already in your recordings.".into();
                return;
            }
        }
        self.vo.prompter = Some(Box::new(Prompting::new(p, skipped)));
    }

    /// Draws the Prompter, if it is open, over everything.
    pub(crate) fn prompter_window(&mut self, ctx: &egui::Context) {
        let Some(mut pr) = self.vo.prompter.take() else { return };
        // About 60 a second is plenty for scrolling text and the mic meter;
        // redrawing at the monitor's full rate kept the graphics card (and
        // its fan) busy the whole time the Prompter was open.
        // 30 a second while recording (quiet mode), to keep the fans down.
        let every = if pr.is_recording() { 33 } else { 16 };
        ctx.request_repaint_after(std::time::Duration::from_millis(every));
        pr.hear_back();
        pr.listen();
        let mut close = false;
        let mut place = false;
        let mut again = false;
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("prompter")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter().rect_filled(rect, 0.0, BG0);
            // The Prompter's keys are its own: the timeline underneath never
            // sees them. While a line is being retyped they are the text box's.
            let typing = pr.editing.is_some();
            let keys = ui.input_mut(|i| {
                let k = |i: &mut egui::InputState, key| !typing && i.consume_key(egui::Modifiers::NONE, key);
                let space = k(i, Key::Space);
                (k(i, Key::Enter), k(i, Key::Escape), k(i, Key::ArrowRight) || space, k(i, Key::ArrowLeft), k(i, Key::E), k(i, Key::Delete))
            });
            match pr.stage {
                Stage::Ready => {
                    let (start, cancel, free) = self.prompter_ready(ui, rect, &mut pr);
                    if free {
                        if let Some(p) = pr.preview.take() {
                            let _ = p.finish();
                        }
                        match RecordingSession::start(self.new_voiceover_file()) {
                            Ok(session) => {
                                self.vo.loudest = 0.0;
                                self.vo.rec = Some(session);
                                self.status = "Recording… press \"Stop and add to the timeline\" on the Script page when you're done.".into();
                                close = true;
                            }
                            Err(e) => self.status = format!("Could not start the microphone: {e}"),
                        }
                    }
                    if start || keys.0 {
                        pr.apply_pick();
                        if let Some(p) = pr.preview.take() {
                            let _ = p.finish();
                        }
                        match pr.start_recording(new_file(self)) {
                            Ok(()) => pr.stage = Stage::Countdown(Instant::now()),
                            Err(e) => self.status = format!("Could not start the microphone: {e}"),
                        }
                    }
                    if cancel || keys.1 {
                        close = true;
                    }
                }
                Stage::Countdown(at) => {
                    let t = at.elapsed().as_secs_f32();
                    if t >= 3.0 {
                        pr.go = pr.now();
                        pr.p.from = pr.go;
                        pr.last_sent = pr.go;
                        pr.shown_at = Instant::now();
                        pr.stage = Stage::Reading;
                    } else {
                        let p = ui.painter();
                        let c = rect.center();
                        let n = 3 - t.floor() as i32;
                        let f = t.fract();
                        p.circle_stroke(c, 90.0, Stroke::new(6.0_f32, BG1));
                        let arc: Vec<Pos2> = (0..=48)
                            .map(|i| {
                                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * (1.0 - f) * i as f32 / 48.0;
                                c + Vec2::angled(a) * 90.0
                            })
                            .collect();
                        p.add(egui::Shape::line(arc, Stroke::new(6.0_f32, accent())));
                        let size = 96.0 * (0.85 + 0.15 * pop(f * 3.0));
                        p.text(c, Align2::CENTER_CENTER, n.to_string(), FontId::proportional(size), TEXT);
                        p.text(c + Vec2::new(0.0, 140.0), Align2::CENTER_CENTER, "Get ready to read", FontId::proportional(20.0), DIM);
                    }
                }
                Stage::Reading => {
                    let now = pr.now();
                    if keys.2 {
                        pr.skip(now);
                    }
                    if keys.3 {
                        pr.back(now);
                    }
                    if keys.4 {
                        pr.edit();
                    }
                    if keys.5 {
                        pr.remove(now);
                    }
                    // Text size, live: + and − (or =).
                    if pr.editing.is_none() {
                        let (bigger, smaller) = ui.input_mut(|i| {
                            let b = i.consume_key(egui::Modifiers::NONE, Key::Plus) || i.consume_key(egui::Modifiers::NONE, Key::Equals) || i.consume_key(egui::Modifiers::SHIFT, Key::Equals);
                            (b, i.consume_key(egui::Modifiers::NONE, Key::Minus))
                        });
                        if bigger {
                            self.vo.text_size = (self.vo.text_size + 2.0).min(44.0);
                        }
                        if smaller {
                            self.vo.text_size = (self.vo.text_size - 2.0).max(14.0);
                        }
                    }
                    // Esc twice to finish, so one stray press doesn't end the take.
                    let mut esc_finish = false;
                    if keys.1 {
                        if pr.esc_at.is_some_and(|t| t.elapsed().as_secs_f32() < ESC_AGAIN) {
                            esc_finish = true;
                        } else {
                            pr.esc_at = Some(Instant::now());
                        }
                    }
                    let finish = self.prompter_reading(ui, rect, &mut pr);
                    if let Some(t) = pr.esc_at.filter(|t| t.elapsed().as_secs_f32() < ESC_AGAIN) {
                        let a = 1.0 - (t.elapsed().as_secs_f32() / ESC_AGAIN).powi(3);
                        ui.painter().text(Pos2::new(rect.center().x, rect.min.y + 80.0), Align2::CENTER_CENTER, "Press Esc again to finish", FontId::proportional(18.0), WARN.gamma_multiply(a));
                    }
                    // Note when each line comes on screen: that is what
                    // finds the takes and places the markers later.
                    if !pr.p.finished() && pr.shown.last().map(|s| s.0) != Some(pr.p.at) {
                        let t = pr.now();
                        pr.shown.push((pr.p.at, t));
                    }
                    let all_done = pr.p.finished() && pr.cheer.is_none_or(|c| c.0.elapsed().as_secs_f32() > CHEER * 1.5);
                    if finish || esc_finish || all_done {
                        if let Some(rec) = pr.rec.take() {
                            match rec.finish() {
                                Ok(wav) => pr.wav = Some(wav),
                                Err(e) => self.status = format!("Recording error: {e}"),
                            }
                        }
                        pr.listener = None;
                        pr.stage = Stage::Done;
                    }
                }
                Stage::Done => {
                    let (put, more) = self.prompter_done(ui, rect, &mut pr);
                    if put || keys.0 || keys.1 {
                        place = true;
                    }
                    if more {
                        place = true;
                        again = true;
                    }
                }
            }
        });
        if place {
            self.place_prompter_takes(&pr, ctx);
            close = true;
        }
        if close {
            if let Some(p) = pr.preview.take() {
                let _ = p.finish();
            }
            if let Some(rec) = pr.rec.take() {
                // Cancelled while recording: the file is kept, not placed.
                let _ = rec.finish();
            }
        } else {
            self.vo.prompter = Some(pr);
        }
        if again {
            self.open_prompter();
        }
    }

    /// The first screen: what's about to happen, the microphone level, and
    /// whether the listener is ready. Returns (start, cancel).
    fn prompter_ready(&mut self, ui: &mut egui::Ui, rect: Rect, pr: &mut Prompting) -> (bool, bool, bool) {
        let level = pr.preview.as_ref().map_or(0.0, |r| r.peak_level());
        let card = Rect::from_center_size(rect.center(), Vec2::new(560.0, 500.0));
        ui.painter().rect_filled(card, 10.0, BG1);
        let mut start = false;
        let mut cancel = false;
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card.shrink(28.0)).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut inner;
        ui.label(egui::RichText::new("Prompter").size(24.0).strong().color(TEXT));
        ui.add_space(6.0);
        ui.add(egui::Label::new(egui::RichText::new("Your script, one line at a time, big. Say a line as many times as you like, then press → for the next one. Afterwards the last take of each line is highlighted for you to keep, and the retakes are easy to cut.").size(14.0).color(DIM)).wrap());
        ui.add_space(14.0);
        // Where to start, and whether to read just that section.
        if pr.headings.len() > 1 {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Start at").color(TEXT));
                let name = |h: &str| if h.is_empty() { "Start of the script".to_string() } else { h.to_string() };
                egui::ComboBox::from_id_salt("prompter-start").width(300.0).selected_text(name(pr.picked())).show_ui(ui, |ui| {
                    for (i, h) in pr.headings.clone().iter().enumerate() {
                        let n = pr.all.iter().filter(|l| &l.heading == h).count();
                        ui.selectable_value(&mut pr.pick, i, format!("{}   ({n})", name(h)));
                    }
                });
            });
            ui.checkbox(&mut pr.only, "Only this section").on_hover_text("Stop at the end of this section. The recording goes at the start of its section on the timeline.");
            ui.add_space(6.0);
        }
        let h = pr.picked().to_string();
        let first = pr.all.iter().position(|l| l.heading == h).unwrap_or(0);
        let reading: Vec<&retrocut_core::prompter::Line> = pr.all[first..].iter().filter(|l| !pr.only || l.heading == h).collect();
        let n = reading.len();
        let words: usize = reading.iter().map(|l| l.text.split_whitespace().count()).sum();
        ui.label(egui::RichText::new(format!("{n} sentences · about {} min", ((words as f32 / 160.0).ceil() as u32).max(1))).size(15.0).color(TEXT));
        if pr.skipped_recorded > 0 {
            ui.label(egui::RichText::new(format!("{} lines already in your recordings are left out.", pr.skipped_recorded)).color(DIM));
        }
        ui.add_space(14.0);
        ui.label(egui::RichText::new("Microphone").color(DIM));
        let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 10.0), Sense::hover());
        ui.painter().rect_filled(bar, 5.0, BG0);
        let fill = if level >= PEAKING { WARN } else { OK };
        ui.painter().rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * level.sqrt().min(1.0), bar.height())), 5.0, fill);
        ui.add_space(12.0);
        let mut on = pr.checking;
        if ui.checkbox(&mut on, "Check my lines as I read (test)").on_hover_text("Listens and ticks lines said word for word. It can tick a line you didn't say right, so it never moves on by itself or changes your script.").changed() {
            pr.checking = on;
            if on && pr.listener.is_none() {
                pr.listener = Some(Listener::start());
                pr.ear = Ear::Loading(Instant::now());
            } else if !on {
                pr.listener = None;
                pr.ear = Ear::Off;
            }
        }
        let (text, colour) = match &pr.ear {
            Ear::Off => (String::new(), DIM),
            Ear::Loading(at) => (format!("Getting the listener ready… {} s", at.elapsed().as_secs()), DIM),
            Ear::Ready(on) => (if on == "cuda" { "Listening on the graphics card. Ready.".to_string() } else { "Listening on the processor (slower). Ready.".to_string() }, OK),
            Ear::Failed(why) => (format!("Live checking isn't available ({why}). You can still record and move on with →."), WARN),
        };
        ui.add(egui::Label::new(egui::RichText::new(text).color(colour)).wrap());
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            let go = egui::Button::new(egui::RichText::new("●  Start recording").size(15.0).color(Color32::WHITE)).fill(accent()).min_size(Vec2::new(200.0, 34.0));
            start = ui.add(go).on_hover_text("Enter").clicked();
            cancel = ui.add(egui::Button::new("Cancel").min_size(Vec2::new(90.0, 34.0))).on_hover_text("Esc").clicked();
        });
        ui.add_space(6.0);
        // A line that isn't in the script ("Would you try it?"): no need to
        // write it in first. It goes at the playhead, like the Record button.
        let free = ui
            .add(egui::Button::new("●  Just record (no script)").min_size(Vec2::new(200.0, 28.0)))
            .on_hover_text("Record whatever you say, without the script. It goes on the timeline at the playhead when you stop")
            .clicked();
        ui.add_space(12.0);
        ui.label(egui::RichText::new(KEYS).size(12.0).color(DIM));
        (start, cancel, free)
    }

    /// The reading screen. Returns true to finish.
    fn prompter_reading(&mut self, ui: &mut egui::Ui, rect: Rect, pr: &mut Prompting) -> bool {
        let mut finish = false;
        let size = (self.vo.text_size * 2.0).clamp(30.0, 64.0);
        let width = (rect.width() * 0.72).min(1100.0);
        let now = pr.now();
        let p = ui.painter().clone();

        // Top strip: recording time and level, the section, progress, controls.
        let top = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 52.0));
        p.rect_filled(top, 0.0, BG1);
        let red = Color32::from_rgb(235, 80, 70);
        let blink = (now * 2.0).fract() < 0.6;
        p.circle_filled(top.left_center() + Vec2::new(24.0, 0.0), 6.0, if blink { red } else { red.gamma_multiply(0.4) });
        let secs = (now - pr.go).max(0.0) as u32;
        p.text(top.left_center() + Vec2::new(38.0, 0.0), Align2::LEFT_CENTER, format!("{:02}:{:02}", secs / 60, secs % 60), FontId::monospace(16.0), TEXT);
        let meter = Rect::from_min_size(top.left_center() + Vec2::new(100.0, -4.0), Vec2::new(120.0, 8.0));
        p.rect_filled(meter, 4.0, BG0);
        let fill = if pr.peak >= PEAKING { WARN } else { OK };
        p.rect_filled(Rect::from_min_size(meter.min, Vec2::new(meter.width() * pr.peak.sqrt().min(1.0), meter.height())), 4.0, fill);
        let heading = pr.p.current().map(|l| l.heading.clone()).unwrap_or_default();
        p.text(top.center(), Align2::CENTER_CENTER, heading.to_uppercase(), FontId::proportional(14.0), accent());
        let mut buttons = ui.new_child(egui::UiBuilder::new().max_rect(top.shrink2(Vec2::new(16.0, 10.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        if buttons.add(egui::Button::new("Finish").min_size(Vec2::new(70.0, 28.0))).on_hover_text("Esc: stop and put the good takes on the timeline").clicked() {
            finish = true;
        }
        if buttons.add(egui::Button::new("Skip  →").min_size(Vec2::new(70.0, 28.0))).on_hover_text("Leave this line for now").clicked() {
            pr.skip(now);
        }
        if buttons.add_enabled(pr.p.at > 0, egui::Button::new("←  Redo last").min_size(Vec2::new(70.0, 28.0))).on_hover_text("Say the line before again: the new take replaces the old one").clicked() {
            pr.back(now);
        }
        if buttons.add(egui::Button::new("Remove").min_size(Vec2::new(70.0, 28.0))).on_hover_text("Del: take this line out of the script (you can put it back at the end)").clicked() {
            pr.remove(now);
        }
        if buttons.add(egui::Button::new("Change").min_size(Vec2::new(70.0, 28.0))).on_hover_text("E: retype this line, then read it as you wrote it").clicked() {
            pr.edit();
        }
        buttons.add_space(12.0);
        buttons.label(egui::RichText::new(format!("{} of {} done", pr.p.done(), pr.p.total())).size(14.0).color(TEXT));

        // The sentence before (small), the one to read (big), the next (small).
        let mid = rect.center() - Vec2::new(0.0, 20.0);
        let slide = pop(pr.shown_at.elapsed().as_secs_f32() / 0.35);
        if let Some(mut text) = pr.editing.take() {
            let area = Rect::from_center_size(mid, Vec2::new(width, size * 1.6));
            let edit = egui::TextEdit::singleline(&mut text).font(FontId::proportional(size * 0.8)).horizontal_align(egui::Align::Center).desired_width(width);
            let r = ui.put(area, edit);
            if !r.has_focus() && !r.lost_focus() {
                r.request_focus();
            }
            p.text(Pos2::new(rect.center().x, area.max.y + 24.0), Align2::CENTER_CENTER, "Enter: read it like this   Esc: leave it as it was", FontId::proportional(15.0), DIM);
            let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
            if esc {
                pr.moved();
            } else if enter && r.lost_focus() {
                if !text.trim().is_empty() {
                    if let Some(l) = pr.p.lines.get_mut(pr.p.at) {
                        l.set_text(&text);
                        l.tries = 0;
                    }
                    // Only what is said from now on counts for the new words.
                    pr.p.from = now;
                }
                pr.moved();
            } else {
                pr.editing = Some(text);
            }
        } else if let Some(line) = pr.p.current() {
            let g = centred(ui, &line.text, size, TEXT.gamma_multiply(slide.clamp(0.0, 1.0)), width);
            let h = g.size().y;
            p.galley(Pos2::new(rect.center().x, mid.y - h / 2.0 + (1.0 - slide) * 24.0), g, TEXT);
            if let Some(prev) = pr.p.lines[..pr.p.at].iter().rev().find(|l| !l.removed) {
                let g = centred(ui, &prev.text, 18.0, DIM.gamma_multiply(0.7), width);
                let y = mid.y - h / 2.0 - 40.0 - g.size().y;
                if prev.take.is_some() {
                    check_mark(&p, Pos2::new(rect.center().x, y - 16.0), 9.0, OK);
                }
                p.galley(Pos2::new(rect.center().x, y), g, DIM);
            }
            if let Some(next) = pr.p.lines.iter().skip(pr.p.at + 1).find(|l| !l.removed && l.take.is_none()) {
                let g = centred(ui, &next.text, 18.0, DIM.gamma_multiply(0.7), width);
                p.galley(Pos2::new(rect.center().x, mid.y + h / 2.0 + 150.0), g, DIM);
            }
            // Under it: listening, a cheer, or a gentle "again".
            let below = Pos2::new(rect.center().x, mid.y + h / 2.0 + 60.0);
            if let Some((at, word)) = pr.cheer.filter(|c| c.0.elapsed().as_secs_f32() < CHEER) {
                let t = at.elapsed().as_secs_f32();
                let a = 1.0 - ((t - CHEER * 0.6) / (CHEER * 0.4)).clamp(0.0, 1.0);
                check_mark(&p, below - Vec2::new(60.0, 0.0), 20.0 * pop(t / 0.25), OK.gamma_multiply(a));
                p.text(below - Vec2::new(30.0, 0.0), Align2::LEFT_CENTER, word, FontId::proportional(24.0), OK.gamma_multiply(a));
            } else if let Some(hint) = &pr.hint {
                p.text(below, Align2::CENTER_CENTER, hint, FontId::proportional(20.0), WARN);
                if !pr.heard_now.is_empty() {
                    let g = centred(ui, &format!("I heard: \"{}\"", pr.heard_now), 14.0, DIM, width);
                    let h = g.size().y;
                    p.galley(Pos2::new(rect.center().x, below.y + 20.0), g, DIM);
                    p.text(Pos2::new(rect.center().x, below.y + 34.0 + h), Align2::CENTER_CENTER, "Said it differently on purpose? Enter keeps it the way you said it.", FontId::proportional(14.0), DIM);
                }
            } else {
                let (text, colour) = match &pr.ear {
                    Ear::Off => ("Press → when you're happy with this line", DIM),
                    Ear::Ready(_) => ("Listening…", DIM),
                    Ear::Loading(_) => ("Still getting the listener ready. Keep reading: checks catch up.", DIM),
                    Ear::Failed(_) => ("Live checking is off. Press → for the next line.", WARN),
                };
                let g = centred(ui, text, 16.0, colour, width);
                let pulse = if now - pr.last_voice < 0.3 { 1.0 } else { 0.5 };
                let w = g.rect.width();
                p.circle_filled(Pos2::new(rect.center().x - w / 2.0 - 12.0, below.y), 4.0, accent().gamma_multiply(pulse));
                p.galley(Pos2::new(rect.center().x, below.y - g.size().y / 2.0), g, colour);
            }
        } else if let Some((_, word)) = pr.cheer {
            check_mark(&p, mid - Vec2::new(0.0, 30.0), 34.0, OK);
            p.text(mid + Vec2::new(0.0, 30.0), Align2::CENTER_TOP, word, FontId::proportional(30.0), OK);
        }

        // Progress along the bottom: a dot per sentence.
        p.text(Pos2::new(rect.center().x, rect.max.y - 56.0), Align2::CENTER_CENTER, KEYS.trim_start_matches("While reading:").trim(), FontId::proportional(13.0), DIM.gamma_multiply(0.8));
        let n = pr.p.total();
        let gap = ((rect.width() - 80.0) / n.max(1) as f32).min(16.0);
        let y = rect.max.y - 30.0;
        let x0 = rect.center().x - gap * (n as f32 - 1.0) / 2.0;
        for (k, (i, l)) in pr.p.lines.iter().enumerate().filter(|(_, l)| !l.removed).enumerate() {
            let c = Pos2::new(x0 + gap * k as f32, y);
            let r = (gap * 0.3).clamp(1.5, 4.0);
            if l.take.is_some() {
                p.circle_filled(c, r, OK);
            } else if i == pr.p.at {
                p.circle_stroke(c, r + 1.0, Stroke::new(1.5_f32, accent()));
            } else {
                p.circle_filled(c, r, crate::theme::LINE);
            }
        }
        finish
    }

    /// The end: what was read, and one button. Returns (put on the timeline, unused).
    fn prompter_done(&mut self, ui: &mut egui::Ui, rect: Rect, pr: &mut Prompting) -> (bool, bool) {
        let card = Rect::from_center_size(rect.center(), Vec2::new(640.0, (rect.height() - 120.0).min(620.0)));
        ui.painter().rect_filled(card, 10.0, BG1);
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card.shrink(28.0)).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut inner;
        let keep = pr.keepers();
        let n = pr.p.total();
        ui.label(egui::RichText::new("Done").size(24.0).strong().color(TEXT));
        ui.label(egui::RichText::new(format!("You read {} of {n} lines.", keep.len())).size(15.0).color(TEXT));
        ui.add_space(6.0);
        ui.add(egui::Label::new(egui::RichText::new("Next, the Voice Editor opens. The last take of each line is highlighted to keep; the retakes before it are dark. Nothing is cut until you press Apply there.").color(DIM)).wrap());
        let removed = pr.p.lines.iter().filter(|l| l.removed).count();
        let changed = pr.p.lines.iter().filter(|l| l.changed() && !l.removed).count();
        if removed + changed > 0 {
            ui.label(egui::RichText::new(format!("Your script will be updated: {changed} line(s) changed, {removed} removed.")).color(DIM));
        }
        ui.add_space(10.0);
        let put = ui.add(egui::Button::new(egui::RichText::new("Open in the Voice Editor").color(Color32::WHITE)).fill(accent()).min_size(Vec2::new(250.0, 32.0))).on_hover_text("Enter").clicked();
        ui.add_space(12.0);
        let mut put_back = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let mut heading: Option<&String> = None;
            for (i, l) in pr.p.lines.iter().enumerate() {
                if heading != Some(&l.heading) && !l.heading.is_empty() {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(l.heading.to_uppercase()).size(12.0).color(accent()));
                }
                heading = Some(&l.heading);
                ui.horizontal_wrapped(|ui| {
                    if l.removed {
                        ui.label(egui::RichText::new("\u{E4F6}").color(DIM));
                        ui.label(egui::RichText::new(&l.original).color(DIM).strikethrough());
                        if ui.small_button("Put back").clicked() {
                            put_back = Some(i);
                        }
                        return;
                    }
                    let read = keep.iter().any(|k| k.0 == i);
                    let (mark, colour) = if read { ("●", OK) } else { ("○", DIM) };
                    ui.label(egui::RichText::new(mark).color(colour));
                    ui.label(egui::RichText::new(&l.text).color(if read { TEXT } else { DIM }));
                });
            }
        });
        if let Some(i) = put_back {
            pr.p.put_back(i);
        }
        (put, false)
    }

    /// The whole recording goes on the timeline with a marker where each line
    /// starts, and the Voice Editor opens with each line's last take
    /// highlighted to keep. Nothing is cut until Apply is pressed there.
    fn place_prompter_takes(&mut self, pr: &Prompting, ctx: &egui::Context) {
        // Lines changed (E) or removed (Del) on purpose change the script,
        // so the Script page's missing and redo lists match.
        let (script, not_found) = pr.p.script_with_changes(&self.project.script);
        if script != self.project.script {
            self.project.script = script;
            self.dirty = true;
        }
        let Some(wav) = pr.wav.clone() else { return };
        // Started at a section: the recording goes at the start of that
        // section on the timeline (wherever the playhead was).
        let first_heading = pr.p.lines.first().map(|l| l.heading.clone()).unwrap_or_default();
        if !first_heading.is_empty() {
            if let Some(span) = retrocut_core::voice_drop::section_for(&self.project.timeline, &first_heading).and_then(|g| self.project.timeline.group_span(g)) {
                self.playhead = span.start;
            }
        }
        // Where the recording will start on the timeline (see place_voice_recording).
        let at = self.playhead;
        let start = if self.project.timeline.span_at(at).is_some() { at } else { self.project.timeline.duration() };
        let Some(mid) = self.place_voice_recording(wav, ctx) else {
            self.status = "The recording could not be added.".into();
            return;
        };
        let len = self.project.media(mid).map_or(f64::MAX, |m| m.duration.secs());
        let keep = pr.keepers();
        // For tests with a file played in as the microphone: what was noted.
        if std::env::var_os("ANTONCUT_FAKE_MIC").is_some() {
            eprintln!("prompter shown {:?}", pr.shown);
            eprintln!("prompter keepers {keep:?}");
        }
        // A marker where each line was said, named by its first words.
        let marks: Vec<(f64, String)> = keep
            .iter()
            .map(|(i, a, _)| {
                let words: Vec<&str> = pr.p.lines[*i].text.split_whitespace().collect();
                let first = words.iter().take(6).copied().collect::<Vec<_>>().join(" ");
                (*a, format!("{}. {first}{}", i + 1, if words.len() > 6 { "…" } else { "" }))
            })
            .collect();
        if !marks.is_empty() {
            self.edit("Prompter: line markers", |t| {
                for (a, name) in &marks {
                    t.add_marker(start + retrocut_core::Time::from_secs(*a), name, 0);
                }
                Ok(())
            });
        }
        let mut sections: Vec<(f64, f64)> = Vec::new();
        for (_, a, b) in &keep {
            let mut s0 = (a - PAD_IN).max(0.0);
            if let Some(prev) = sections.last() {
                if prev.0 < *a && s0 < prev.1 {
                    s0 = prev.1;
                }
            }
            sections.push((s0, (b + PAD_OUT).min(len)));
        }
        let not_found = if not_found.is_empty() { String::new() } else { format!(" {} changed lines couldn't be found in the script; change them on the Script page.", not_found.len()) };
        if sections.is_empty() {
            self.status = format!("The recording is on the timeline.{not_found}");
            return;
        }
        // A draft, not applied: the Voice Editor shows it highlighted.
        self.c.voice_drafts.insert(mid, sections);
        self.open_voice_editor(Some(mid));
        self.status = format!("Prompter: the recording is on the timeline with a marker per line. In the Voice Editor, the last take of each line is highlighted; press Apply to cut the retakes.{not_found}");
    }
}

impl Prompting {
    /// The heading picked to start at ("" for none).
    fn picked(&self) -> &str {
        self.headings.get(self.pick).map_or("", |h| h.as_str())
    }

    /// The lines to read: from the picked section on, or only that section.
    fn apply_pick(&mut self) {
        let h = self.picked().to_string();
        let first = self.all.iter().position(|l| l.heading == h).unwrap_or(0);
        self.p.lines = self.all[first..].iter().filter(|l| !self.only || l.heading == h).cloned().collect();
        self.p.at = 0;
    }

    fn skip(&mut self, now: f64) {
        self.p.skip(now);
        self.moved();
    }

    fn back(&mut self, now: f64) {
        self.p.back(now);
        self.moved();
    }

    /// Each line's last take, from when it was on screen (see `prompter::keepers`).
    fn keepers(&self) -> Vec<(usize, f64, f64)> {
        retrocut_core::prompter::keepers(&self.shown, &self.voiced, FRAME).into_iter().filter(|k| !self.p.lines[k.0].removed).collect()
    }

    fn edit(&mut self) {
        if let Some(l) = self.p.current() {
            self.editing = Some(l.text.clone());
        }
    }

    fn remove(&mut self, now: f64) {
        self.p.remove(now);
        self.moved();
    }

    fn moved(&mut self) {
        self.shown_at = Instant::now();
        self.hint = None;
        self.missed = false;
        self.heard_now.clear();
        self.heard_words.clear();
        self.unsent = false;
    }
}
