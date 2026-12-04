//! The Check tab: watch the video through before shipping it. The parts
//! played here turn green on a bar, so it is plain what has and hasn't been
//! looked at. Changing a clip later turns just that clip back to unwatched
//! (see `retrocut_core::review`). Under the bar is a list of problems,
//! grouped by kind: the edit checks, found without rendering, and after
//! "Check the finished video", what the last export itself shows (black or
//! frozen picture, silence, loudness; see `retrocut_playback::quality`).

use crate::{App, BG0, BG1, BG2, DIM, PLAYHEAD, TEXT};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use retrocut_core::review::{self, Problem, Severity};
use retrocut_core::Time;
use retrocut_playback::quality::{self, RenderCheck};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

const GREEN: Color32 = Color32::from_rgb(110, 210, 120);
const AMBER: Color32 = Color32::from_rgb(240, 190, 70);
const RED: Color32 = Color32::from_rgb(240, 120, 110);
const BLUE: Color32 = Color32::from_rgb(130, 170, 230);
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
    /// Clipped word ends, and the timeline revision they were measured at.
    clipped: Option<(u64, Vec<Problem>)>,
    /// The check of the finished video running now, and how far it is.
    render_rx: Option<Receiver<RenderMsg>>,
    render_progress: f32,
    /// What the last check of the finished video found.
    render: Option<Rendered>,
}

enum RenderMsg {
    Progress(f32),
    Done(Result<RenderCheck, String>),
}

/// A check of an exported file, and the timeline revision it was made at,
/// so the list can say when the edit has changed since.
struct Rendered {
    file: PathBuf,
    rev: u64,
    outcome: Result<RenderCheck, String>,
}

/// The colour for how bad a problem is.
fn colour(s: Severity) -> Color32 {
    match s {
        Severity::Serious => RED,
        Severity::Warning => AMBER,
        Severity::Info => BLUE,
    }
}

/// Problems grouped under their headings: the worst groups first, then by
/// where their first problem is.
fn grouped(problems: &[Problem]) -> Vec<(&'static str, Vec<&Problem>)> {
    let mut groups: Vec<(&'static str, Vec<&Problem>)> = Vec::new();
    for p in problems {
        let heading = review::kind_heading(p.kind);
        match groups.iter_mut().find(|g| g.0 == heading) {
            Some(g) => g.1.push(p),
            None => groups.push((heading, vec![p])),
        }
    }
    let worst = |g: &[&Problem]| g.iter().map(|p| p.severity).max().unwrap_or(Severity::Info);
    groups.sort_by(|a, b| worst(&b.1).cmp(&worst(&a.1)).then(a.1[0].at.total_cmp(&b.1[0].at)));
    groups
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
    CheckRender,
    CheckShots,
    SlideShots,
}

impl App {
    /// The problems with the project now, looked up again when the
    /// timeline changes or every couple of seconds (a file may go missing).
    fn check_problems(&mut self, now: f64) -> &[Problem] {
        let fresh = self.h.check.problems_at.is_some_and(|(rev, at)| rev == self.rev && now - at < RECHECK_SECS);
        if !fresh {
            self.h.check.problems = review::problems(&self.project, &|p| p.exists() || retrocut_media::background::is_generated(p) || retrocut_core::effects::is_layer(p));
            self.h.check.problems_at = Some((self.rev, now));
        }
        &self.h.check.problems
    }

    /// Voice clips that end while a word is still sounding: the soft tail of
    /// an S, F, X, SH or TH (or any word) cut off. Measured on the waveform,
    /// so it catches cuts made any way: by hand, by a tool or by the AI.
    pub(crate) fn clipped_word_problems(&self) -> Vec<Problem> {
        clipped_words(&self.project, &self.waves)
    }
}

/// See [`App::clipped_word_problems`]. `waves` are the loaded waveforms;
/// any other is read from its file.
pub(crate) fn clipped_words(project: &retrocut_core::Project, waves: &std::collections::HashMap<retrocut_core::MediaId, Vec<f32>>) -> Vec<Problem> {
    {
        use retrocut_core::review::Fix;
        let tl = &project.timeline;
        let rate = retrocut_media::thumbs::WAVE_RATE as f64;
        // (clip, media, lane, timeline start, source in, duration) of every clip.
        let mut all: Vec<(retrocut_core::ClipId, retrocut_core::MediaId, i32, f64, f64, f64)> = Vec::new();
        let mut at = 0.0;
        for c in &tl.clips {
            all.push((c.id, c.media, 0, at, c.source_in.secs(), c.duration.secs()));
            at += c.duration.secs();
        }
        for c in &tl.connected {
            if let Some(s) = tl.connected_start(c) {
                all.push((c.id, c.media, c.lane, s.secs(), c.source_in.secs(), c.duration.secs()));
            }
        }
        let mut loaded: std::collections::HashMap<retrocut_core::MediaId, Option<Vec<f32>>> = Default::default();
        let mut out = Vec::new();
        for &(id, media, lane, start, src_in, dur) in &all {
            let Some(item) = project.media(media).filter(|m| m.has_audio) else { continue };
            let (end, src_out) = (start + dur, src_in + dur);
            // Only sound that is heard: not a muted clip or row (the phone
            // footage on a muted V2 isn't a cut-off word).
            if tl.sound(id).is_some_and(|s| s.mute) || tl.mix.track_gain(lane) == 0.0 {
                continue;
            }
            // Only a voice: a clip marked as one, or a word said near the cut.
            // Music with a stray transcript ("la la") is not a voice.
            let near_word = project.transcripts.get(&media).is_some_and(|w| w.iter().any(|w| w.end.secs() > src_out - 0.6 && w.start.secs() < src_out + 0.3));
            if !(tl.sound(id).is_some_and(|s| s.voice) || near_word) {
                continue;
            }
            // The recording carries straight on in the next clip: not a cut.
            if all.iter().any(|o| o.1 == media && o.2 == lane && (o.3 - end).abs() < 0.02 && (o.4 - src_out).abs() < 0.02) {
                continue;
            }
            let peaks = loaded.entry(media).or_insert_with(|| waves.get(&media).cloned().or_else(|| retrocut_media::thumbs::cached_waveform(&item.path)));
            let Some(peaks) = peaks.as_deref() else { continue };
            let lost = retrocut_core::takes::sound_past_cut(peaks, rate, src_out, retrocut_core::takes::quiet_level(peaks));
            if lost < 0.06 {
                continue;
            }
            let add = ((lost + 0.04) * 100.0).ceil() / 100.0;
            let mut p = Problem::new(
                end,
                "clipped_word",
                Severity::Warning,
                format!("A word is cut off here: the voice still sounds for {lost:.2} s after the clip ends (often the soft S, F or X at the end of a word)."),
            );
            p.fix = Some(Fix {
                text: format!("lengthen the voice clip by {add:.2} s (move what follows on its row later first if it is right behind)"),
                tool: Some(("trim_clip", serde_json::json!({ "clip_id": id, "end_delta": add }))),
            });
            out.push(p);
        }
        out.sort_by(|a, b| a.at.total_cmp(&b.at));
        out
    }
}

impl App {

    /// The edit problems and, once the finished video has been checked,
    /// what that found too.
    fn all_problems(&mut self, now: f64) -> Vec<Problem> {
        let mut all = self.check_problems(now).to_vec();
        if self.h.check.clipped.as_ref().is_none_or(|(rev, _)| *rev != self.rev) {
            self.h.check.clipped = Some((self.rev, self.clipped_word_problems()));
        }
        all.extend(self.h.check.clipped.as_ref().map(|c| c.1.clone()).unwrap_or_default());
        all.extend(self.shot_problems());
        if let Some(Rendered { outcome: Ok(found), .. }) = &self.h.check.render {
            quality::merge(&mut all, found.problems.clone());
        }
        all
    }

    /// Check the last export in the background.
    fn start_render_check(&mut self, ctx: &egui::Context) {
        let Some(file) = self.last_export() else {
            self.status = "Export the video first on the Ship page, then check it here.".into();
            return;
        };
        let plan = retrocut_playback::plan(&self.project);
        let target = self.project.timeline.mix.loudness.lufs().unwrap_or(-14.0);
        let (tx, rx) = channel();
        self.h.check.render_rx = Some(rx);
        self.h.check.render_progress = 0.0;
        self.h.check.render = Some(Rendered { file: file.clone(), rev: self.rev, outcome: Err("checking".into()) });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = quality::check_file(&file, Some(&plan), target, |p| {
                tx.send(RenderMsg::Progress(p as f32)).ok();
                ctx.request_repaint();
                true
            });
            tx.send(RenderMsg::Done(result)).ok();
            ctx.request_repaint();
        });
    }

    /// Pick up progress and the result of a check of the finished video.
    fn poll_render_check(&mut self) {
        let Some(rx) = &self.h.check.render_rx else { return };
        let mut done = None;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                RenderMsg::Progress(p) => self.h.check.render_progress = p,
                RenderMsg::Done(r) => done = Some(r),
            }
        }
        if let Some(result) = done {
            self.h.check.render_rx = None;
            self.status = match &result {
                Ok(r) => format!("Checked the finished video in {:.1} s: {}.", r.took, if r.problems.is_empty() { "nothing wrong".to_string() } else { plural(r.problems.len(), "problem") }),
                Err(why) => format!("Couldn't check the finished video: {why}"),
            };
            if let Some(r) = &mut self.h.check.render {
                r.outcome = result;
            }
        }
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
        self.poll_render_check();
        self.poll_shot_check();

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
                Act::CheckRender => self.start_render_check(ctx),
                Act::CheckShots => self.start_shot_check(ctx),
                Act::SlideShots => self.slide_bad_shots(),
            }
        }
    }

    fn check_panel(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let total = self.project.timeline.duration().secs();
        let ranges = review::watched_ranges(&self.project);
        let fraction = if total > 0.0 { (ranges.iter().map(|r| r.1 - r.0).sum::<f64>() / total).clamp(0.0, 1.0) } else { 0.0 };
        let now = ui.input(|i| i.time);
        let problems = self.all_problems(now);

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
            p.rect_filled(tick, 0.0, colour(pr.severity));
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
        self.render_check_row(ui, acts);
        if problems.is_empty() {
            ui.label(egui::RichText::new("No problems found.").color(DIM));
            return;
        }
        let count = |s: Severity| problems.iter().filter(|p| p.severity == s).count();
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(plural(problems.len(), "problem")).strong().color(TEXT));
            for s in [Severity::Serious, Severity::Warning, Severity::Info] {
                if count(s) > 0 {
                    ui.label(egui::RichText::new(format!("{} {}", count(s), s.name())).color(colour(s)));
                }
            }
        });
        egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
            for (heading, list) in grouped(&problems) {
                let worst = list.iter().map(|p| p.severity).max().unwrap_or(Severity::Info);
                let title = egui::RichText::new(format!("{heading} ({})", list.len())).strong().color(colour(worst));
                egui::CollapsingHeader::new(title).id_salt(heading).default_open(worst > Severity::Info || list.len() <= 3).show(ui, |ui| {
                    for pr in list {
                        let text = egui::RichText::new(format!("{}   {}", review::clock(pr.at), pr.text)).color(colour(pr.severity));
                        let hover = match &pr.fix {
                            Some(f) => format!("Jump there. To fix: {}", f.text),
                            None => "Jump there".to_string(),
                        };
                        if ui.add(egui::Label::new(text).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hover).clicked() {
                            acts.push(Act::Seek(pr.at));
                        }
                    }
                });
            }
        });
    }

    /// The "Check the finished video" button, and how that check went.
    fn render_check_row(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
        let running = self.h.check.render_rx.is_some();
        let file = self.last_export();
        ui.horizontal(|ui| {
            if running {
                ui.add(egui::ProgressBar::new(self.h.check.render_progress).desired_width(200.0).text("Checking the finished video…"));
            } else {
                let button = ui
                    .add_enabled(file.is_some(), egui::Button::new("Check the finished video"))
                    .on_hover_text("Look through the last export for black or frozen picture, silence and the sound level")
                    .on_disabled_hover_text("Export the video on the Ship page first");
                if button.clicked() {
                    acts.push(Act::CheckRender);
                }
            }
            match &self.h.check.render {
                Some(Rendered { file, rev, outcome }) if !running => {
                    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let note = match outcome {
                        Ok(r) => format!("{name}: {} found in {:.1} s", plural(r.problems.len(), "problem"), r.took),
                        Err(why) => format!("{name}: couldn't be checked ({why})"),
                    };
                    let stale = if *rev != self.rev { ". The edit has changed since; export again to check the latest" } else { "" };
                    ui.label(egui::RichText::new(format!("{note}{stale}")).small().color(DIM));
                }
                _ if file.is_none() && !running => {
                    ui.label(egui::RichText::new("Export first to check the finished file too.").small().color(DIM));
                }
                _ => {}
            }
        });
        // Every shot, without exporting: black or blank moments, and menus.
        ui.horizontal(|ui| {
            if self.h.shots.rx.is_some() {
                ui.add(egui::ProgressBar::new(self.h.shots.progress).desired_width(200.0).text("Checking every shot…"));
            } else {
                if ui
                    .button("Check the shots")
                    .on_hover_text("Look at five points along every video shot for black screens and fades, and at its middle for menus, results and title screens (when the menu spotter is installed). Runs in the background.")
                    .clicked()
                {
                    acts.push(Act::CheckShots);
                }
                let current = self.h.shots.found.as_ref().filter(|(tl, _)| *tl == self.project.timeline);
                match current {
                    Some((_, found)) if found.is_empty() => {
                        ui.label(egui::RichText::new("Every shot looks right.").small().color(GREEN));
                    }
                    Some((_, found)) => {
                        let slidable = found.iter().filter(|b| b.slide_to.is_some()).count();
                        ui.label(egui::RichText::new(format!("{} with a black, blank or menu moment", plural(found.len(), "shot"))).small().color(AMBER));
                        if slidable > 0
                            && ui
                                .button(format!("Slide {} to a good moment", if slidable == 1 { "it".to_string() } else { format!("{slidable} of them") }))
                                .on_hover_text("Moves each a few seconds along the same video, to where the whole shot looks right. Same length and place; one undo step.")
                                .clicked()
                        {
                            acts.push(Act::SlideShots);
                        }
                    }
                    None if self.h.shots.found.is_some() => {
                        ui.label(egui::RichText::new("The edit has changed since the last check.").small().color(DIM));
                    }
                    None => {}
                }
            }
        });
        ui.add_space(4.0);
    }

    /// One line on the Ship page: how much has been watched and how many
    /// problems there are. It never stops the export.
    pub(crate) fn check_summary(&mut self, ui: &mut egui::Ui) {
        if self.project.timeline.clips.is_empty() {
            return;
        }
        let fraction = review::fraction(&self.project);
        let now = ui.input(|i| i.time);
        // Notes (info) are for the Check tab; the Ship page counts what is likely wrong.
        let found = self.all_problems(now).iter().filter(|p| p.severity > Severity::Info).count();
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
