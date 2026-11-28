//! The Check tab's memory: which parts of the video have been watched
//! through before shipping, and quick checks for things that would go wrong
//! in the export.
//!
//! The storyline is magnetic, so trimming one clip moves every clip after
//! it. Watched stretches are therefore kept per storyline clip, in that
//! clip's own seconds, next to a fingerprint of everything that changes how
//! the clip looks and sounds. Moving a clip keeps its green; changing it
//! (or what sits on it) makes the fingerprint differ, and that clip alone
//! has to be watched again.

use crate::captions::{self, Spoken};
use crate::project::Project;
use crate::timeline::{ClipId, MediaId};
use crate::titles::TitleLook;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

/// Shorter than this is a rounding crumb, not something watched.
const TINY: f64 = 1e-3;
/// Gaps this small between watched stretches (a frame or two) don't count
/// as unwatched: nobody can review a stretch that short anyway.
const SLACK: f64 = 0.05;

/// What has been watched, per storyline clip.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub watched: BTreeMap<ClipId, Seen>,
}

impl Review {
    pub fn is_empty(&self) -> bool {
        self.watched.is_empty()
    }
}

/// The watched stretches of one clip, and the clip as it was when they were
/// watched.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub fingerprint: u64,
    /// Seconds from the clip's start: sorted, merged, not overlapping.
    pub ranges: Vec<(f64, f64)>,
}

/// How bad a problem is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Worth a look; often fine on purpose.
    Info,
    /// Probably a mistake.
    Warning,
    /// The video would come out visibly broken.
    Serious,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Serious => "serious",
        }
    }
}

/// A suggested way to fix a problem: in words, and when one tool call can
/// do it, that call (an MCP tool name and its arguments), so an assistant
/// can apply it as it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    pub text: String,
    pub tool: Option<(&'static str, serde_json::Value)>,
}

/// Something wrong with the video, or worth a second look. The edit checks
/// here find them without rendering; `retrocut_playback::quality` adds the
/// ones only a finished file shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// Timeline seconds, to jump to it.
    pub at: f64,
    /// Where the stretch ends, for problems that cover a stretch.
    pub end: Option<f64>,
    /// A short id that stays the same between versions ("no_voice").
    pub kind: &'static str,
    pub severity: Severity,
    /// One plain sentence.
    pub text: String,
    pub fix: Option<Fix>,
}

impl Problem {
    pub fn new(at: f64, kind: &'static str, severity: Severity, text: impl Into<String>) -> Problem {
        Problem { at, end: None, kind, severity, text: text.into(), fix: None }
    }

    pub fn until(mut self, end: f64) -> Problem {
        self.end = Some(end);
        self
    }

    pub fn fix(mut self, text: impl Into<String>, tool: Option<(&'static str, serde_json::Value)>) -> Problem {
        self.fix = Some(Fix { text: text.into(), tool });
        self
    }

    pub fn serious(&self) -> bool {
        self.severity == Severity::Serious
    }
}

/// A heading for each kind of problem, for grouping them in a list.
pub fn kind_heading(kind: &str) -> &'static str {
    match kind {
        "empty_timeline" => "Empty timeline",
        "media_offline" => "Media offline",
        "clip_past_end" | "title_past_end" | "caption_past_end" => "Runs past the end",
        "title_before_start" => "Starts before the video",
        "no_transcript" | "speech_without_transcript" | "voice_not_checked" => "Not transcribed",
        "no_voice" => "No voice",
        "long_talk" => "Long talking without a pause",
        "section_length" => "Section length",
        "missing_transition" => "Missing transitions",
        "missing_title" => "Missing title cards",
        "no_intro" => "Intro",
        "near_gap" => "Clips that almost touch",
        "no_end_screen" => "End screen",
        "empty_title" => "Empty titles",
        "title_off_screen" | "title_outside_safe_area" => "Text near the edge",
        "title_under_app_buttons" | "captions_under_app_buttons" => "Covered by the app's buttons",
        "uncaptioned_speech" => "Speech without captions",
        "no_loudness_target" | "too_loud_clip" | "loudness" | "true_peak" => "Sound level",
        "black" => "Black picture",
        "blank_shot" => "Shots that go black or blank",
        "menu_shot" => "Shots that show a menu or results screen",
        "frozen" => "Frozen picture",
        "silence" => "Silence",
        "render_length" | "render_size" | "render_damaged" => "Finished file",
        _ => "Other",
    }
}

/// "1:12", or "1:02:03" past an hour. Rounded down to the second.
pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0).floor() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// "4.2 s", or "1 min 05 s" for longer stretches.
pub fn length_text(secs: f64) -> String {
    if secs >= 90.0 {
        let s = secs.round() as u64;
        format!("{} min {:02} s", s / 60, s % 60)
    } else {
        format!("{secs:.1} s")
    }
}

/// Settings for the edit checks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckOptions {
    /// A stretch with no voice longer than this is reported (seconds).
    pub voice_gap: f64,
    /// Talking longer than this without a pause is reported (seconds).
    pub long_talk: f64,
}

impl Default for CheckOptions {
    fn default() -> Self {
        CheckOptions { voice_gap: 3.0, long_talk: 45.0 }
    }
}

/// FNV-1a: tiny and the same on every build, unlike `DefaultHasher`, so a
/// saved fingerprint still matches after AntonCut is updated.
fn fnv1a(hash: &mut u64, bytes: &[u8]) {
    for b in bytes {
        *hash ^= *b as u64;
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

fn feed<T: Serialize>(hash: &mut u64, part: &T) {
    fnv1a(hash, serde_json::to_string(part).unwrap_or_default().as_bytes());
    // A separator, so two parts can't run together into the same text.
    fnv1a(hash, &[0xff]);
}

/// Everything that affects how the storyline clip at `index` looks and
/// sounds, boiled down to a number.
pub fn fingerprint(project: &Project, index: usize) -> u64 {
    let tl = &project.timeline;
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let Some(clip) = tl.clips.get(index) else { return h };
    feed(&mut h, clip);
    let attached: Vec<_> = tl.connected.iter().filter(|c| c.anchor == clip.id).collect();
    feed(&mut h, &attached);
    feed(&mut h, &tl.titles.iter().filter(|t| t.anchor == clip.id).collect::<Vec<_>>());
    // A transition shows the neighbour across the cut too, so that clip is
    // part of what is seen.
    let prev = index.checked_sub(1).and_then(|i| tl.clips.get(i));
    let before = prev.and_then(|p| tl.transitions.iter().find(|t| t.after == p.id));
    feed(&mut h, &before.map(|t| (t, prev)));
    let after = tl.transitions.iter().find(|t| t.after == clip.id);
    feed(&mut h, &after.map(|t| (t, tl.clips.get(index + 1))));
    if project.captions.show {
        feed(&mut h, &project.captions);
        // The words drawn over this clip come from its own file and from
        // the sounds attached to it.
        let mut media: Vec<_> = std::iter::once(clip.media).chain(attached.iter().map(|c| c.media)).collect();
        media.sort_unstable();
        media.dedup();
        for m in media {
            feed(&mut h, &project.transcripts.get(&m));
        }
    }
    h
}

/// Sort and join stretches that overlap or nearly touch.
fn merge(mut ranges: Vec<(f64, f64)>, slack: f64) -> Vec<(f64, f64)> {
    ranges.retain(|r| r.1 - r.0 > TINY);
    ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(ranges.len());
    for r in ranges {
        match out.last_mut() {
            Some(last) if r.0 <= last.1 + slack => last.1 = last.1.max(r.1),
            _ => out.push(r),
        }
    }
    out
}

/// Record that timeline seconds `from..to` were watched.
pub fn mark(project: &mut Project, from: f64, to: f64) {
    if !(to - from > TINY) {
        return;
    }
    let spans = project.timeline.spans();
    for s in spans {
        let (start, end) = (s.start.secs(), s.end.secs());
        let (a, b) = (from.max(start), to.min(end));
        if b - a <= TINY {
            continue;
        }
        let fingerprint = fingerprint(project, s.index);
        let seen = project.review.watched.entry(s.id).or_insert(Seen { fingerprint, ranges: Vec::new() });
        if seen.fingerprint != fingerprint {
            // The clip changed since: what was seen before no longer counts.
            *seen = Seen { fingerprint, ranges: Vec::new() };
        }
        let mut ranges = std::mem::take(&mut seen.ranges);
        ranges.push((a - start, b - start));
        seen.ranges = merge(ranges, TINY);
    }
}

/// Forget what was watched on clips that are gone or have changed, and
/// keep the rest inside their clip.
pub fn tidy(project: &mut Project) {
    let current: BTreeMap<ClipId, (u64, f64)> = project
        .timeline
        .clips
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id, (fingerprint(project, i), c.duration.secs())))
        .collect();
    project.review.watched.retain(|id, seen| {
        let Some((fingerprint, length)) = current.get(id) else { return false };
        if seen.fingerprint != *fingerprint {
            return false;
        }
        let clamped = seen.ranges.iter().map(|r| (r.0.max(0.0), r.1.min(*length))).collect();
        seen.ranges = merge(clamped, TINY);
        !seen.ranges.is_empty()
    });
}

/// The watched stretches in timeline seconds, merged, for drawing. Clips
/// that changed since they were watched count as unwatched even before
/// `tidy` has run.
pub fn watched_ranges(project: &Project) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for s in project.timeline.spans() {
        let Some(seen) = project.review.watched.get(&s.id) else { continue };
        if seen.fingerprint != fingerprint(project, s.index) {
            continue;
        }
        let (start, end) = (s.start.secs(), s.end.secs());
        for r in &seen.ranges {
            let (a, b) = ((start + r.0).max(start), (start + r.1).min(end));
            if b > a {
                out.push((a, b));
            }
        }
    }
    let mut merged = merge(out, SLACK);
    // A crumb left at either end is the same as watched to the edge.
    let total = project.timeline.duration().secs();
    if let Some(first) = merged.first_mut() {
        if first.0 <= SLACK {
            first.0 = 0.0;
        }
    }
    if let Some(last) = merged.last_mut() {
        if last.1 >= total - SLACK {
            last.1 = total;
        }
    }
    merged
}

/// How much of the timeline has been watched, 0 to 1.
pub fn fraction(project: &Project) -> f64 {
    let total = project.timeline.duration().secs();
    if total <= 0.0 {
        return 0.0;
    }
    let seen: f64 = watched_ranges(project).iter().map(|r| r.1 - r.0).sum();
    (seen / total).clamp(0.0, 1.0)
}

/// Where the first stretch not yet watched begins, at or after `after`.
pub fn next_unwatched(project: &Project, after: f64) -> Option<f64> {
    let total = project.timeline.duration().secs();
    let mut at = after.max(0.0);
    for r in watched_ranges(project) {
        if r.1 <= at {
            continue;
        }
        if r.0 > at {
            break;
        }
        at = r.1;
    }
    (at < total - SLACK).then_some(at)
}

/// Mark the whole timeline as watched.
pub fn mark_all(project: &mut Project) {
    let total = project.timeline.duration().secs();
    mark(project, 0.0, total);
}

fn quoted(name: &str) -> String {
    let name = name.trim();
    if name.chars().count() > 40 {
        format!("\"{}…\"", name.chars().take(40).collect::<String>())
    } else {
        format!("\"{name}\"")
    }
}

/// The first line of a title with words on it, for naming it.
fn title_name(text: &str) -> &str {
    text.lines().find(|l| !l.trim().is_empty()).unwrap_or_default()
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Everything wrong with the project that can be found without rendering,
/// with the usual settings. `exists` says whether a file is on disk, so
/// tests need no real files.
pub fn problems(project: &Project, exists: &dyn Fn(&Path) -> bool) -> Vec<Problem> {
    problems_with(project, exists, &CheckOptions::default())
}

/// [`problems`] with settings. Sorted by time, the worst first at the same time.
pub fn problems_with(project: &Project, exists: &dyn Fn(&Path) -> bool, opts: &CheckOptions) -> Vec<Problem> {
    if project.timeline.clips.is_empty() {
        return vec![Problem::new(0.0, "empty_timeline", Severity::Serious, "The timeline is empty.")];
    }
    let mut out = Vec::new();
    media_checks(project, exists, &mut out);
    voice_checks(project, opts, &mut out);
    section_checks(project, &mut out);
    text_checks(project, &mut out);
    caption_checks(project, &mut out);
    sound_checks(project, &mut out);
    gap_checks(project, &mut out);
    out.sort_by(|a, b| a.at.total_cmp(&b.at).then(b.severity.cmp(&a.severity)));
    out
}

/// Clips that almost meet but don't: a sliver of a gap or a small overlap
/// between two clips on one row, most likely a slip of the mouse.
fn gap_checks(project: &Project, out: &mut Vec<Problem>) {
    for (lane, at, gap) in project.timeline.near_misses(0.5) {
        let row = format!("A{}", 1 - lane);
        let row = if lane > 0 { format!("V{}", lane + 1) } else { row };
        let text = if gap > 0.0 {
            format!("A {:.2} s gap between two clips on {row}: they don't quite touch.", gap)
        } else {
            format!("Two clips on {row} overlap by {:.2} s.", -gap)
        };
        out.push(Problem::new(at, "near_gap", Severity::Info, text).fix("Close it: Ctrl+K > Close tiny gaps, or select them and right-click > Magnet together.", Some(("close_tiny_gaps", json!({})))));
    }
}

/// Missing files, clips past the end, speech that can't be captioned.
fn media_checks(project: &Project, exists: &dyn Fn(&Path) -> bool, out: &mut Vec<Problem>) {
    let tl = &project.timeline;
    let total = tl.storyline_duration();
    let offline = |media| project.media(media).is_none_or(|m| !exists(&m.path));
    let relink = |p: Problem| p.fix("Find the moved file and link it back.", Some(("relink_missing", json!({}))));
    for s in tl.spans() {
        let c = &tl.clips[s.index];
        if offline(c.media) {
            out.push(relink(Problem::new(s.start.secs(), "media_offline", Severity::Serious, format!("Media offline: {} would show as a red card.", quoted(&c.name))).until(s.end.secs())));
        }
    }
    for c in &tl.connected {
        let Some(start) = tl.connected_start(c) else { continue };
        if offline(c.media) {
            out.push(relink(Problem::new(start.secs(), "media_offline", Severity::Serious, format!("Media offline: {} would show as a red card.", quoted(&c.name))).until((start + c.duration).secs())));
        }
        if start + c.duration > total {
            out.push(
                Problem::new(start.secs(), "clip_past_end", Severity::Warning, format!("{} runs past the end of the video and will be cut short.", quoted(&c.name)))
                    .until((start + c.duration).secs())
                    .fix(format!("Trim clip {} so it ends at {} with the video, or make the video longer.", c.id, clock(total.secs())), None),
            );
        }
    }
    let transcribe = |p: Problem| p.fix("Transcribe the sound.", Some(("transcribe", json!({}))));
    if project.captions.show {
        let has_words = |media| project.transcripts.get(&media).is_some_and(|w| !w.is_empty());
        if !project.transcripts.values().any(|w| !w.is_empty()) {
            out.push(transcribe(Problem::new(0.0, "no_transcript", Severity::Warning, "Captions are on, but nothing has been transcribed yet.")));
        } else {
            // Voice clean-up marks a clip as speech; one with no words gets no captions.
            for s in tl.spans() {
                let c = &tl.clips[s.index];
                if c.sound.voice && !c.sound.mute && !has_words(c.media) {
                    out.push(transcribe(Problem::new(s.start.secs(), "speech_without_transcript", Severity::Warning, format!("{} is speech with no transcript, so it has no captions.", quoted(&c.name)))));
                }
            }
            for c in tl.connected.iter().filter(|c| c.sound.voice && !c.sound.mute && !has_words(c.media)) {
                if let Some(start) = tl.connected_start(c) {
                    out.push(transcribe(Problem::new(start.secs(), "speech_without_transcript", Severity::Warning, format!("{} is speech with no transcript, so it has no captions.", quoted(&c.name)))));
                }
            }
        }
    }
}

/// The transcribed words that are actually heard: not on a muted clip or
/// track, and not from a picture clip whose sound was taken off it.
pub fn heard_words(project: &Project) -> Vec<Spoken> {
    let tl = &project.timeline;
    let mut sources: Vec<(f64, f64, MediaId)> = Vec::new();
    for s in tl.spans() {
        let c = &tl.clips[s.index];
        if !c.sound.mute && !c.audio_detached && tl.mix.track_gain(0) > 0.0 {
            sources.push((s.start.secs(), s.end.secs(), c.media));
        }
    }
    for c in &tl.connected {
        let Some(start) = tl.connected_start(c) else { continue };
        if !c.sound.mute && tl.mix.track_gain(c.lane) > 0.0 {
            sources.push((start.secs(), (start + c.duration).secs(), c.media));
        }
    }
    let (words, _) = captions::spoken(project);
    words.into_iter().filter(|w| sources.iter().any(|(a, b, m)| *m == w.media && w.start >= a - 1e-6 && w.start < *b)).collect()
}

/// A gap between words this long is a pause for breath.
const PAUSE: f64 = 1.0;

/// Stretches with no voice, and long talking with no pause.
fn voice_checks(project: &Project, opts: &CheckOptions, out: &mut Vec<Problem>) {
    if !project.transcripts.values().any(|w| !w.is_empty()) {
        // With captions on this is already reported as "nothing transcribed".
        if !project.captions.show {
            out.push(Problem::new(0.0, "voice_not_checked", Severity::Info, "Nothing has been transcribed, so stretches with no voice can't be found.").fix("Transcribe the sound.", Some(("transcribe", json!({})))));
        }
        return;
    }
    let words = heard_words(project);
    let total = project.timeline.duration().secs();
    let gap = opts.voice_gap.max(0.5);
    let mut gaps = Vec::new();
    let mut cursor = 0.0f64;
    for w in &words {
        if w.start - cursor >= gap {
            gaps.push((cursor, w.start));
        }
        cursor = cursor.max(w.end);
    }
    if total - cursor >= gap {
        gaps.push((cursor, total));
    }
    for (a, b) in gaps {
        let len = b - a;
        let severity = if len >= gap * 2.0 { Severity::Warning } else { Severity::Info };
        out.push(
            Problem::new(a, "no_voice", severity, format!("{} with no voice at {}.", length_text(len), clock(a)))
                .until(b)
                .fix("Add voiceover or music there, or cut the stretch shorter.", None),
        );
    }

    let mut run: Option<(f64, f64)> = None;
    let mut runs = Vec::new();
    for w in &words {
        run = match run {
            Some((s, e)) if w.start - e < PAUSE => Some((s, e.max(w.end))),
            done => {
                runs.extend(done);
                Some((w.start, w.end))
            }
        };
    }
    runs.extend(run);
    for (s, e) in runs.into_iter().filter(|(s, e)| e - s > opts.long_talk) {
        out.push(
            Problem::new(s, "long_talk", Severity::Info, format!("{} of talking with no pause at {}.", length_text(e - s), clock(s)))
                .until(e)
                .fix("A short pause, a cutaway or a title card there helps it breathe.", None),
        );
    }
}

fn named_like(name: &str, words: &[&str]) -> bool {
    let name = name.to_lowercase();
    words.iter().any(|w| name.contains(w))
}

const INTRO_WORDS: &[&str] = &["intro", "opening", "hook", "cold open", "welcome"];
const OUTRO_WORDS: &[&str] = &["outro", "end screen", "endscreen", "end card", "ending", "credits", "subscribe", "the end"];

/// The ready-made title look this is, if any.
fn preset_of(look: &TitleLook) -> Option<&'static str> {
    crate::titles::presets().into_iter().find(|p| p.3 == *look).map(|p| p.0)
}

/// The value seen most often (the first one on a tie).
fn most_common<T: PartialEq + Clone>(items: &[T]) -> Option<T> {
    let mut best: Option<(&T, usize)> = None;
    for x in items {
        let n = items.iter().filter(|y| *y == x).count();
        if best.is_none_or(|(_, m)| n > m) {
            best = Some((x, n));
        }
    }
    best.map(|(x, _)| x.clone())
}

fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(f64::total_cmp);
    xs.get(xs.len() / 2).copied().unwrap_or(0.0)
}

/// Sections (groups): length against the others, and whether they all
/// open the same way (a transition, a title card).
fn section_checks(project: &Project, out: &mut Vec<Problem>) {
    let tl = &project.timeline;
    let sections = tl.groups_in_order();
    if sections.is_empty() {
        return;
    }
    let total = tl.duration().secs();

    if sections.len() >= 3 {
        let typical = median(sections.iter().map(|(_, s)| (s.end - s.start).secs()).collect());
        for (g, s) in &sections {
            let len = (s.end - s.start).secs();
            // An intro or outro is meant to be short.
            let short = len < typical / 2.0 && !named_like(&g.name, INTRO_WORDS) && !named_like(&g.name, OUTRO_WORDS);
            if short || len > typical * 2.0 {
                out.push(
                    Problem::new(s.start.secs(), "section_length", Severity::Info, format!("{} is {} long; most sections are about {}.", quoted(&g.name), length_text(len), length_text(typical)))
                        .until(s.end.secs()),
                );
            }
        }
    }

    // Transitions: each change from one section to the next (or to clips
    // outside any section) is one cut, keyed by the clip before it.
    let mut cuts: Vec<(ClipId, f64, String)> = Vec::new();
    for (g, s) in &sections {
        if s.first > 0 {
            let id = tl.clips[s.first - 1].id;
            if !cuts.iter().any(|c| c.0 == id) {
                cuts.push((id, s.start.secs(), format!("the start of {}", quoted(&g.name))));
            }
        }
        if s.last + 1 < tl.clips.len() {
            let id = tl.clips[s.last].id;
            if !cuts.iter().any(|c| c.0 == id) {
                cuts.push((id, s.end.secs(), format!("the end of {}", quoted(&g.name))));
            }
        }
    }
    let with: Vec<&crate::transitions::Transition> = cuts.iter().filter_map(|c| tl.transition_after(c.0)).collect();
    if cuts.len() >= 3 && with.len() * 2 > cuts.len() && with.len() < cuts.len() {
        let kind = most_common(&with.iter().map(|t| t.kind.clone()).collect::<Vec<_>>()).unwrap_or_else(|| crate::transitions::DEFAULT_KIND.into());
        let secs = round3(median(with.iter().map(|t| t.duration.secs()).collect()));
        for (id, at, label) in cuts.iter().filter(|c| tl.transition_after(c.0).is_none()) {
            out.push(
                Problem::new(*at, "missing_transition", Severity::Warning, format!("No transition at {label} ({}); {} of the other {} section changes have one.", clock(*at), with.len(), cuts.len() - 1))
                    .fix(
                        format!("Add a {} like the others.", crate::transitions::name_of(&kind)),
                        Some(("add_transition", json!({ "after_clip_id": id, "kind": kind, "duration": secs }))),
                    ),
            );
        }
    }

    // Title cards: a title starting within the first 2 s of the section.
    let card = |start: f64| {
        tl.titles.iter().find(|t| !t.text.trim().is_empty() && tl.title_start(t).is_some_and(|ts| ts.secs() >= start - 0.05 && ts.secs() < start + 2.0))
    };
    let cards: Vec<_> = sections.iter().filter_map(|(_, s)| card(s.start.secs())).collect();
    let n = sections.len();
    if n >= 3 && cards.len() * 2 > n && cards.len() < n {
        let preset = most_common(&cards.iter().map(|t| preset_of(&t.look)).collect::<Vec<_>>()).flatten().unwrap_or("basic");
        let secs = round3(median(cards.iter().map(|t| t.duration.secs()).collect()));
        let example = cards.first().map(|t| t.id);
        for (g, s) in sections.iter().filter(|(_, s)| card(s.start.secs()).is_none()) {
            let at = s.start.secs();
            let mut how = format!("Add a title card at {} like the other sections'", clock(at));
            if let Some(id) = example {
                how += &format!(" (title {id} is one to copy; edit_title can match its look)");
            }
            how.push('.');
            out.push(
                Problem::new(at, "missing_title", Severity::Warning, format!("{} has no title card; {} of the {} other sections do.", quoted(&g.name), cards.len(), n - 1))
                    .until(s.end.secs())
                    .fix(how, Some(("add_title", json!({ "text": g.name, "at": round3(at), "duration": secs, "preset": preset })))),
            );
        }
    }

    // An intro: the video opens with a section named like one.
    if let Some((g, s)) = sections.first() {
        if s.first == 0 && !named_like(&g.name, INTRO_WORDS) {
            out.push(
                Problem::new(0.0, "no_intro", Severity::Info, format!("The video opens with {} rather than an intro.", quoted(&g.name)))
                    .fix("If there should be an intro or a hook, put one first, or rename the first section if it is one.", None),
            );
        }
    }
    end_screen_check(project, total, out);
}

/// Nothing in the last 20 s that looks like an end screen. Not for
/// vertical videos (Shorts and Reels have none) or short ones.
fn end_screen_check(project: &Project, total: f64, out: &mut Vec<Problem>) {
    let f = project.format();
    if f.height > f.width || total < 60.0 {
        return;
    }
    let tl = &project.timeline;
    let from = total - 20.0;
    let section = tl.groups_in_order().iter().any(|(g, s)| s.end.secs() > from && named_like(&g.name, OUTRO_WORDS));
    let title = tl.titles.iter().any(|t| tl.title_start(t).is_some_and(|s| (s + t.duration).secs() > from) && named_like(&t.text, &["subscribe", "thanks for watching", "end screen"]));
    let clip = tl.spans().iter().any(|s| s.end.secs() > from && named_like(&tl.clips[s.index].name, OUTRO_WORDS))
        || tl.connected.iter().any(|c| tl.connected_start(c).is_some_and(|s| (s + c.duration).secs() > from) && named_like(&c.name, OUTRO_WORDS));
    if !(section || title || clip) {
        let at = (total - 5.0).max(0.0);
        out.push(
            Problem::new(from.max(0.0), "no_end_screen", Severity::Info, "Nothing in the last 20 s looks like an end screen (an outro, or a subscribe title).")
                .until(total)
                .fix("Add an outro or a subscribe title near the end.", Some(("add_title", json!({ "text": "SUBSCRIBE", "at": round3(at), "duration": 4.0, "preset": "subscribe" })))),
        );
    }
}

/// Where a title's text sits, as shares of the frame: [left, top, right,
/// bottom]. A close guess from the letter size and number of letters, good
/// enough to tell whether it is near an edge.
pub fn title_box(look: &TitleLook, text: &str, frame: (u32, u32)) -> [f32; 4] {
    let (w, h) = (frame.0.max(1) as f32, frame.1.max(1) as f32);
    let letter = look.size * w.min(h);
    let (mut bw, mut bh) = (0.0f32, 0.0f32);
    for (i, line) in text.split('\n').enumerate() {
        let size = if i == 0 { letter } else { letter * look.sub_size };
        // Bold title fonts average about 0.7 letter heights a character.
        bw = bw.max(line.trim().chars().count() as f32 * size * 0.7);
        bh += size * 1.3;
    }
    let pad = letter * look.outline_size * if look.boxed { 1.0 } else { 0.5 };
    let (bw, bh) = (bw + pad * 2.0, bh + pad * 2.0);
    let anchor = look.anchor.clamp(1, 9);
    let col = ((anchor - 1) % 3) as f32; // 0 left, 1 centre, 2 right
    let row = match anchor {
        7..=9 => 0.0,
        4..=6 => 1.0,
        _ => 2.0,
    };
    let x0 = look.pos[0] * w - bw * col / 2.0;
    let y0 = look.pos[1] * h - bh * row / 2.0;
    [x0 / w, y0 / h, (x0 + bw) / w, (y0 + bh) / h]
}

/// The `edit_title` place name for a numpad anchor.
fn place_of(anchor: u8) -> &'static str {
    match anchor {
        7 => "top-left",
        8 => "top",
        9 => "top-right",
        4 => "left",
        6 => "right",
        1 => "bottom-left",
        2 => "bottom",
        3 => "bottom-right",
        _ => "center",
    }
}

/// Text inside the safe area: this share of the frame in from each edge.
const SAFE: f32 = 0.05;
/// On a vertical video Shorts and TikTok cover the bottom 20% (name,
/// description) and the right 15% (like, comment, share buttons).
const APP_BOTTOM: f32 = 0.80;
const APP_RIGHT: f32 = 0.85;

fn is_vertical(project: &Project) -> bool {
    let f = project.format();
    f.height > f.width && (f.width as f32 / f.height.max(1) as f32) < 0.75
}

/// Titles: empty, outside the video's time, or placed where they will be
/// cut off or covered.
fn text_checks(project: &Project, out: &mut Vec<Problem>) {
    let tl = &project.timeline;
    let total = tl.storyline_duration().secs();
    let f = project.format();
    let vertical = is_vertical(project);
    // Titles under the app's buttons, collected so a run of titles placed
    // alike (word-by-word captions made as titles) is one problem, not forty.
    let mut covered: Vec<(f64, f64, u64, String, &'static str, [u32; 2], u8)> = Vec::new();
    for t in &tl.titles {
        let Some(begin) = tl.title_start(t) else { continue };
        let (start, end) = (begin.secs(), (begin + t.duration).secs());
        if t.text.trim().is_empty() {
            out.push(Problem::new(start.max(0.0), "empty_title", Severity::Warning, format!("Title {} at {} has no text.", t.id, clock(start))).until(end).fix("Delete it, or type its text.", Some(("remove_title", json!({ "title_id": t.id })))));
            continue;
        }
        let name = quoted(title_name(&t.text));
        if start < -1e-6 {
            out.push(Problem::new(0.0, "title_before_start", Severity::Warning, format!("The title {name} starts before the video does, so its start is never seen.")).fix("Move it to start at 0:00.", Some(("edit_title", json!({ "title_id": t.id, "at": 0.0 })))));
        }
        if end > total + 1e-6 {
            let fix = if start < total - 0.1 {
                ("Shorten it to end with the video.".to_string(), json!({ "title_id": t.id, "duration": round3(total - start) }))
            } else {
                ("Move it so it ends with the video.".to_string(), json!({ "title_id": t.id, "at": round3((total - t.duration.secs()).max(0.0)) }))
            };
            out.push(Problem::new(start, "title_past_end", Severity::Warning, format!("The title {name} runs past the end of the video and will be cut short.")).until(end).fix(fix.0, Some(("edit_title", fix.1))));
        }
        let b = title_box(&t.look, &t.text, (f.width, f.height));
        let size = (t.look.size as f64 * 1000.0).round() / 10.0;
        let width = width_f64(b);
        let move_in = || {
            if width > 1.0 - 2.0 * SAFE as f64 {
                ("Make it smaller so it fits.".to_string(), json!({ "title_id": t.id, "size": ((size * (1.0 - 2.5 * SAFE as f64) / width) * 10.0).floor() / 10.0 }))
            } else {
                (format!("Move it to the {} place, inside the safe area.", place_of(t.look.anchor)), json!({ "title_id": t.id, "place": place_of(t.look.anchor) }))
            }
        };
        let slack = 0.005;
        if b[0] < -slack || b[1] < -slack || b[2] > 1.0 + slack || b[3] > 1.0 + slack {
            let (how, args) = move_in();
            out.push(Problem::new(start.max(0.0), "title_off_screen", Severity::Warning, format!("The title {name} runs off the edge of the picture.")).until(end).fix(how, Some(("edit_title", args))));
        } else if b[0] < SAFE - slack || b[1] < SAFE - slack || b[2] > 1.0 - SAFE + slack || b[3] > 1.0 - SAFE + slack {
            let (how, args) = move_in();
            out.push(Problem::new(start.max(0.0), "title_outside_safe_area", Severity::Info, format!("The title {name} is very close to the edge, outside the safe area; some screens crop it.")).until(end).fix(how, Some(("edit_title", args))));
        }
        if vertical && (b[3] > APP_BOTTOM + slack || b[2] > APP_RIGHT + slack) {
            let place = if b[1] < 0.3 { "top" } else { "center" };
            let spot = [(t.look.pos[0] * 1000.0).round() as u32, (t.look.pos[1] * 1000.0).round() as u32];
            covered.push((start.max(0.0), end, t.id, name, place, spot, t.look.anchor));
        }
    }
    let mut groups: Vec<Vec<&(f64, f64, u64, String, &'static str, [u32; 2], u8)>> = Vec::new();
    for c in &covered {
        match groups.iter_mut().find(|g| g[0].5 == c.5 && g[0].6 == c.6) {
            Some(g) => g.push(c),
            None => groups.push(vec![c]),
        }
    }
    const WHERE: &str = "where Shorts and TikTok put their buttons and description (the bottom 20% and right 15%)";
    for g in groups {
        let first = g[0];
        if g.len() < 3 {
            for (start, end, id, name, place, ..) in g {
                out.push(
                    Problem::new(*start, "title_under_app_buttons", Severity::Warning, format!("The title {name} sits {WHERE}."))
                        .until(*end)
                        .fix(format!("Move it to the {place}."), Some(("edit_title", json!({ "title_id": id, "place": place })))),
                );
            }
            continue;
        }
        let ids: Vec<String> = g.iter().map(|c| c.2.to_string()).collect();
        let end = g.iter().map(|c| c.1).fold(first.1, f64::max);
        out.push(
            Problem::new(first.0, "title_under_app_buttons", Severity::Warning, format!("{} titles placed alike (the first is {}) sit {WHERE}.", g.len(), first.3))
                .until(end)
                .fix(
                    format!("Move them to the {}: the same edit_title call for each of titles {}.", first.4, ids.join(", ")),
                    Some(("edit_title", json!({ "title_id": first.2, "place": first.4 }))),
                ),
        );
    }
}

/// A title box's width, as f64 for the size maths.
fn width_f64(b: [f32; 4]) -> f64 {
    (b[2] - b[0]) as f64
}

/// Captions: past the end, speech with none showing, and on a vertical
/// video, under the app's own text.
fn caption_checks(project: &Project, out: &mut Vec<Problem>) {
    if !project.captions.show {
        return;
    }
    let lines = captions::lines(project);
    if lines.is_empty() {
        return;
    }
    let total = project.timeline.duration().secs();
    if let Some(l) = lines.iter().find(|l| l.end.secs() > total + 0.02) {
        out.push(Problem::new(l.start.secs(), "caption_past_end", Severity::Warning, format!("The caption {} runs past the end of the video.", quoted(&l.text()))));
    }
    // Every word heard should have a caption on screen as it is said.
    let covered = |w: &Spoken| lines.iter().any(|l| l.start.secs() <= w.start + 0.05 && l.end.secs() > w.start);
    let mut stretch: Vec<Spoken> = Vec::new();
    let mut stretches = Vec::new();
    for w in heard_words(project) {
        if covered(&w) {
            if !stretch.is_empty() {
                stretches.push(std::mem::take(&mut stretch));
            }
            continue;
        }
        if stretch.last().is_some_and(|p| w.start - p.end > PAUSE) {
            stretches.push(std::mem::take(&mut stretch));
        }
        stretch.push(w);
    }
    if !stretch.is_empty() {
        stretches.push(stretch);
    }
    for s in stretches {
        let (a, b) = (s[0].start, s[s.len() - 1].end);
        let said: Vec<&str> = s.iter().map(|w| w.text.as_str()).collect();
        out.push(Problem::new(a, "uncaptioned_speech", Severity::Warning, format!("Speech at {} has no caption showing ({}).", clock(a), quoted(&said.join(" ")))).until(b));
    }
    if is_vertical(project) {
        out.push(Problem::new(lines[0].start.secs(), "captions_under_app_buttons", Severity::Info, "Captions sit 15% up from the bottom, where Shorts and TikTok show the channel name and description, so they may be partly covered."));
    }
}

/// The overall level, and clips turned up a lot.
fn sound_checks(project: &Project, out: &mut Vec<Problem>) {
    let tl = &project.timeline;
    let any_voice = tl.clips.iter().any(|c| c.sound.voice) || tl.connected.iter().any(|c| c.sound.voice);
    if tl.mix.loudness == crate::sound::Loudness::Off && !any_voice {
        out.push(
            Problem::new(0.0, "no_loudness_target", Severity::Info, "Loudness is off and no clip has voice clean-up, so the level may differ from other videos.")
                .fix("Set the loudness to YouTube (-14 LUFS).", Some(("set_mix", json!({ "loudness": "web" })))),
        );
    }
    let mut loud: Vec<(f64, f64, ClipId, &str, f32)> = Vec::new();
    for s in tl.spans() {
        let c = &tl.clips[s.index];
        loud.push((s.start.secs(), s.end.secs(), c.id, &c.name, if c.sound.mute { 0.0 } else { c.sound.gain_db }));
    }
    for c in &tl.connected {
        if let Some(start) = tl.connected_start(c) {
            loud.push((start.secs(), (start + c.duration).secs(), c.id, &c.name, if c.sound.mute { 0.0 } else { c.sound.gain_db }));
        }
    }
    for (a, b, id, name, db) in loud.into_iter().filter(|x| x.4 > 6.0) {
        out.push(
            Problem::new(a, "too_loud_clip", Severity::Warning, format!("{} is turned up {db:+.1} dB, which can distort.", quoted(name)))
                .until(b)
                .fix("Turn it down to +6 dB or less.", Some(("set_sound", json!({ "clip_id": id, "volume_db": 6.0 })))),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::MediaItem;
    use crate::time::Time;
    use crate::titles::TitleLook;

    fn s(secs: f64) -> Time {
        Time::from_secs(secs)
    }

    fn item(path: &str) -> MediaItem {
        MediaItem {
            id: 0,
            path: path.into(),
            name: path.into(),
            duration: s(60.0),
            width: 1920,
            height: 1080,
            fps: 60.0,
            has_video: true,
            has_audio: true,
            vfr: false,
            still: false,
            codec: "h264".into(),
        }
    }

    /// Three clips of 4, 2 and 6 seconds, each from its own file. Captions
    /// are off so they don't add problems the test isn't about.
    fn three() -> (Project, [ClipId; 3]) {
        let mut p = Project::default();
        p.captions.show = false;
        let mut ids = [0; 3];
        for (i, (name, len)) in [("a.mp4", 4.0), ("b.mp4", 2.0), ("c.mp4", 6.0)].into_iter().enumerate() {
            let m = p.add_media(item(name));
            ids[i] = p.timeline.append(m, name, s(5.0), s(len), s(60.0)).unwrap();
        }
        (p, ids)
    }

    fn close(a: &[(f64, f64)], b: &[(f64, f64)]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x.0 - y.0).abs() < 1e-6 && (x.1 - y.1).abs() < 1e-6)
    }

    #[test]
    fn watching_across_two_clips_is_kept_in_each_clips_own_time() {
        let (mut p, [a, b, _]) = three();
        mark(&mut p, 3.0, 5.0);
        assert!(close(&p.review.watched[&a].ranges, &[(3.0, 4.0)]));
        assert!(close(&p.review.watched[&b].ranges, &[(0.0, 1.0)]));
        assert!(close(&watched_ranges(&p), &[(3.0, 5.0)]));
        assert!((fraction(&p) - 2.0 / 12.0).abs() < 1e-9);
    }

    #[test]
    fn tiny_and_backwards_stretches_are_ignored() {
        let (mut p, _) = three();
        mark(&mut p, 5.0, 3.0);
        mark(&mut p, 2.0, 2.0);
        assert!(p.review.is_empty());
    }

    #[test]
    fn overlapping_stretches_merge() {
        let (mut p, [_, _, c]) = three();
        mark(&mut p, 7.0, 9.0);
        mark(&mut p, 8.0, 10.0);
        mark(&mut p, 10.0, 11.0);
        mark(&mut p, 6.5, 6.8);
        assert!(close(&p.review.watched[&c].ranges, &[(0.5, 0.8), (1.0, 5.0)]));
        assert!(close(&watched_ranges(&p), &[(6.5, 6.8), (7.0, 11.0)]));
    }

    #[test]
    fn trimming_an_earlier_clip_keeps_a_later_clips_green_where_it_moved() {
        let (mut p, [a, _, c]) = three();
        mark(&mut p, 6.0, 12.0);
        p.timeline.trim_end(a, s(-1.0)).unwrap();
        tidy(&mut p);
        assert!(p.review.watched.contains_key(&c));
        // c now starts at 5 s, and all of it is still watched.
        assert!(close(&watched_ranges(&p), &[(5.0, 11.0)]));
    }

    #[test]
    fn changing_a_clips_grade_clears_only_that_clip() {
        let (mut p, [a, b, c]) = three();
        mark_all(&mut p);
        p.timeline.grade_mut(b).unwrap().saturation = 0.2;
        tidy(&mut p);
        assert!(p.review.watched.contains_key(&a) && p.review.watched.contains_key(&c));
        assert!(!p.review.watched.contains_key(&b));
        assert!(close(&watched_ranges(&p), &[(0.0, 4.0), (6.0, 12.0)]));
        assert_eq!(next_unwatched(&p, 0.0), Some(4.0));
        assert_eq!(next_unwatched(&p, 7.0), None);
    }

    #[test]
    fn adding_a_title_transition_or_connected_clip_clears_just_that_clip() {
        let (mut p, [_, b, c]) = three();
        mark_all(&mut p);
        p.timeline.add_title(s(1.0), s(1.0), "Hi", TitleLook::default()).unwrap();
        tidy(&mut p);
        assert_eq!(p.review.watched.keys().copied().collect::<Vec<_>>(), [b, c]);

        let (mut p, [a2, b2, c2]) = three();
        mark_all(&mut p);
        p.timeline.connect(c2, s(1.0), 1, "b-roll", s(0.0), s(1.0), 1).unwrap();
        tidy(&mut p);
        assert_eq!(p.review.watched.keys().copied().collect::<Vec<_>>(), [a2, b2]);

        // A transition on the cut between a and b is seen on both of them.
        let (mut p, [a3, _, c3]) = three();
        mark_all(&mut p);
        p.timeline.set_transition(a3, "fade", s(0.5)).unwrap();
        tidy(&mut p);
        assert_eq!(p.review.watched.keys().copied().collect::<Vec<_>>(), [c3]);
    }

    #[test]
    fn a_deleted_clip_is_dropped() {
        let (mut p, [a, b, c]) = three();
        mark_all(&mut p);
        p.timeline.remove(b).unwrap();
        tidy(&mut p);
        assert_eq!(p.review.watched.keys().copied().collect::<Vec<_>>(), [a, c]);
        assert!((fraction(&p) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn next_unwatched_skips_what_was_seen() {
        let (mut p, _) = three();
        assert_eq!(next_unwatched(&p, 0.0), Some(0.0));
        mark(&mut p, 0.0, 5.0);
        mark(&mut p, 5.02, 8.0); // a two-frame gap still counts as watched
        assert_eq!(next_unwatched(&p, 0.0), Some(8.0));
        assert_eq!(next_unwatched(&p, 9.0), Some(9.0));
        mark(&mut p, 8.0, 12.0);
        assert_eq!(next_unwatched(&p, 0.0), None);
        assert!((fraction(&p) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_project_file_without_a_review_still_opens() {
        let (mut p, _) = three();
        mark(&mut p, 0.0, 3.0);
        let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.review, p.review);
        let mut old = serde_json::to_value(&p).unwrap();
        old.as_object_mut().unwrap().remove("review");
        assert!(serde_json::from_value::<Project>(old).unwrap().review.is_empty());
    }

    /// The problems of one kind.
    fn only<'a>(found: &'a [Problem], kind: &str) -> Vec<&'a Problem> {
        found.iter().filter(|x| x.kind == kind).collect()
    }

    /// Problems other than the two notes every bare test project gets
    /// (nothing transcribed, no loudness target).
    fn real(found: &[Problem]) -> Vec<&Problem> {
        found.iter().filter(|x| x.kind != "voice_not_checked" && x.kind != "no_loudness_target").collect()
    }

    fn tool(p: &Problem) -> (&'static str, serde_json::Value) {
        p.fix.as_ref().and_then(|f| f.tool.clone()).expect("a tool call to fix it")
    }

    #[test]
    fn missing_files_are_reported_as_media_offline() {
        let (mut p, [_, _, c]) = three();
        p.timeline.connect(c, s(0.0), p.media[0].id, "overlay", s(0.0), s(1.0), 1).unwrap();
        let found = problems(&p, &|path| path != Path::new("a.mp4"));
        let offline: Vec<_> = only(&found, "media_offline").iter().map(|x| x.at).collect();
        assert_eq!(offline, [0.0, 6.0]);
        assert!(only(&found, "media_offline").iter().all(|x| x.serious() && x.text.starts_with("Media offline") && tool(x).0 == "relink_missing"));
        assert!(real(&problems(&p, &|_| true)).is_empty());
    }

    #[test]
    fn things_running_past_the_end_are_reported() {
        let (mut p, [_, _, c]) = three();
        p.timeline.connect(c, s(5.0), p.media[0].id, "music", s(0.0), s(3.0), -1).unwrap();
        let t = p.timeline.add_title(s(11.0), s(4.0), "The end", TitleLook::default()).unwrap();
        let found = problems(&p, &|_| true);
        let found = real(&found);
        assert_eq!(found.iter().map(|x| x.kind).collect::<Vec<_>>(), ["clip_past_end", "title_past_end"]);
        assert!(found.iter().all(|x| x.severity == Severity::Warning && x.text.contains("past the end")));
        // The title's fix shortens it to end with the video.
        assert_eq!(tool(found[1]), ("edit_title", json!({ "title_id": t, "duration": 1.0 })));
    }

    #[test]
    fn captions_with_nothing_to_show_are_reported() {
        let (mut p, [a, ..]) = three();
        p.captions.show = true;
        let found = problems(&p, &|_| true);
        let found = real(&found);
        assert_eq!(found.len(), 1);
        assert!(found[0].text.contains("nothing has been transcribed"));
        assert_eq!(tool(found[0]).0, "transcribe");
        // Words for one file, but another clip is speech with none.
        let words = vec![crate::captions::Word { text: "hi".into(), start: s(5.0), end: s(5.5) }];
        p.transcripts.insert(p.media[2].id, words);
        p.timeline.sound_mut(a).unwrap().voice = true;
        let found = problems(&p, &|_| true);
        let speech = only(&found, "speech_without_transcript");
        assert_eq!(speech.len(), 1);
        assert!(speech[0].text.contains("no transcript") && speech[0].at == 0.0);
    }

    #[test]
    fn an_empty_timeline_is_a_problem() {
        let found = problems(&Project::default(), &|_| true);
        assert_eq!(found.len(), 1);
        assert!(found[0].serious() && found[0].kind == "empty_timeline");
    }

    fn word(text: &str, start: f64, end: f64) -> crate::captions::Word {
        crate::captions::Word { text: text.into(), start: s(start), end: s(end) }
    }

    /// One 20 s voice clip with words at 0-2 s and 8-9 s.
    fn talking() -> Project {
        let mut p = Project::default();
        p.captions.show = false;
        let m = p.add_media(item("vo.wav"));
        p.timeline.append(m, "vo", s(0.0), s(20.0), s(60.0)).unwrap();
        p.transcripts.insert(m, vec![word("hello", 0.0, 1.0), word("there", 1.0, 2.0), word("again", 8.0, 9.0)]);
        p
    }

    #[test]
    fn stretches_with_no_voice_are_found_from_the_word_times() {
        let p = talking();
        let found = problems(&p, &|_| true);
        let gaps: Vec<_> = only(&found, "no_voice").iter().map(|x| (x.at, x.end)).collect();
        assert_eq!(gaps, [(2.0, Some(8.0)), (9.0, Some(20.0))]);
        assert_eq!(only(&found, "no_voice")[0].text, "6.0 s with no voice at 0:02.");
        // A longer threshold lets the 6 s pause through.
        let found = problems_with(&p, &|_| true, &CheckOptions { voice_gap: 7.0, ..Default::default() });
        assert_eq!(only(&found, "no_voice").len(), 1);
        // A muted clip says nothing at all.
        let mut muted = p.clone();
        let id = muted.timeline.clips[0].id;
        muted.timeline.sound_mut(id).unwrap().mute = true;
        let found = problems(&muted, &|_| true);
        assert_eq!(only(&found, "no_voice").iter().map(|x| (x.at, x.end)).collect::<Vec<_>>(), [(0.0, Some(20.0))]);
    }

    #[test]
    fn long_talking_without_a_pause_is_found() {
        let mut p = talking();
        let m = p.media[0].id;
        // 50 s of words, half a second each, back to back.
        let words = (0..100).map(|i| word("la", i as f64 * 0.5, i as f64 * 0.5 + 0.45)).collect();
        p.transcripts.insert(m, words);
        p.timeline.trim_end(p.timeline.clips[0].id, s(40.0)).unwrap();
        let found = problems(&p, &|_| true);
        let long = only(&found, "long_talk");
        assert_eq!(long.len(), 1);
        assert!(long[0].text.starts_with("50.0 s of talking with no pause at 0:00"), "{}", long[0].text);
        assert!(problems_with(&p, &|_| true, &CheckOptions { long_talk: 60.0, ..Default::default() }).iter().all(|x| x.kind != "long_talk"));
    }

    /// One clip per section, of these names and lengths.
    fn sections(list: &[(&str, f64)]) -> (Project, Vec<ClipId>) {
        let mut p = Project::default();
        p.captions.show = false;
        let m = p.add_media(MediaItem { duration: s(3600.0), ..item("long.mp4") });
        let mut ids = Vec::new();
        for (name, len) in list {
            let id = p.timeline.append(m, name, s(0.0), s(*len), s(3600.0)).unwrap();
            p.timeline.make_group(name, &[id]).unwrap();
            ids.push(id);
        }
        (p, ids)
    }

    #[test]
    fn sections_far_from_the_usual_length_are_noted_but_not_a_short_intro() {
        let (p, _) = sections(&[("Intro", 3.0), ("#3", 10.0), ("#2", 10.0), ("#1", 30.0), ("Quick one", 3.0)]);
        let found = problems(&p, &|_| true);
        let odd: Vec<_> = only(&found, "section_length").iter().map(|x| x.text.clone()).collect();
        assert_eq!(odd, ["\"#1\" is 30.0 s long; most sections are about 10.0 s.", "\"Quick one\" is 3.0 s long; most sections are about 10.0 s."]);
    }

    #[test]
    fn a_section_change_without_the_transition_the_others_have_is_flagged() {
        let (mut p, ids) = sections(&[("Intro", 5.0), ("#3", 5.0), ("#2", 5.0), ("#1", 5.0), ("Outro", 5.0)]);
        for id in [ids[0], ids[1], ids[3]] {
            p.timeline.set_transition(id, "slideleft", s(0.5)).unwrap();
        }
        let found = problems(&p, &|_| true);
        let missing = only(&found, "missing_transition");
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].at, 15.0);
        assert!(missing[0].text.starts_with("No transition at the end of \"#2\" (0:15); 3 of the other 3"), "{}", missing[0].text);
        assert_eq!(tool(missing[0]), ("add_transition", json!({ "after_clip_id": ids[2], "kind": "slideleft", "duration": 0.5 })));
        // Only one change in three has one: that's a choice, not a slip.
        let (mut p, ids) = sections(&[("Intro", 5.0), ("#2", 5.0), ("#1", 5.0), ("Outro", 5.0)]);
        p.timeline.set_transition(ids[0], "fade", s(0.5)).unwrap();
        assert!(only(&problems(&p, &|_| true), "missing_transition").is_empty());
    }

    #[test]
    fn a_section_without_the_title_card_the_others_have_is_flagged() {
        let (mut p, _) = sections(&[("#4", 10.0), ("#3", 10.0), ("#2", 10.0), ("#1", 10.0)]);
        let (_, look) = crate::titles::preset("number").unwrap();
        for at in [0.5, 10.0, 21.0] {
            p.timeline.add_title(s(at), s(3.0), "#n", look.clone()).unwrap();
        }
        let found = problems(&p, &|_| true);
        let missing = only(&found, "missing_title");
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].text, "\"#1\" has no title card; 3 of the 3 other sections do.");
        assert_eq!(tool(missing[0]), ("add_title", json!({ "text": "#1", "at": 30.0, "duration": 3.0, "preset": "number" })));
        // A title 2 s or more in is not a title card.
        p.timeline.add_title(s(32.5), s(3.0), "late", look).unwrap();
        assert_eq!(only(&problems(&p, &|_| true), "missing_title").len(), 1);
    }

    #[test]
    fn no_intro_only_when_the_first_section_is_not_named_like_one() {
        let (p, _) = sections(&[("#2", 5.0), ("#1", 5.0)]);
        assert_eq!(only(&problems(&p, &|_| true), "no_intro").len(), 1);
        let (p, _) = sections(&[("Cold open", 5.0), ("#1", 5.0)]);
        assert!(only(&problems(&p, &|_| true), "no_intro").is_empty());
        // No sections: nothing to go on.
        let (p, _) = three();
        assert!(only(&problems(&p, &|_| true), "no_intro").is_empty());
    }

    #[test]
    fn a_long_wide_video_with_no_end_screen_is_noted() {
        let (mut p, _) = sections(&[("Intro", 10.0), ("Main", 60.0)]);
        let found = problems(&p, &|_| true);
        let end = only(&found, "no_end_screen");
        assert_eq!(end.len(), 1);
        assert_eq!(end[0].severity, Severity::Info);
        assert_eq!(tool(end[0]).0, "add_title");
        // A subscribe title near the end counts.
        let mut with = p.clone();
        with.timeline.add_title(s(64.0), s(4.0), "Subscribe!", TitleLook::default()).unwrap();
        assert!(only(&problems(&with, &|_| true), "no_end_screen").is_empty());
        // Shorts have no end screens.
        p.active_format = 1;
        assert!(only(&problems(&p, &|_| true), "no_end_screen").is_empty());
    }

    #[test]
    fn empty_and_early_titles_are_flagged() {
        let (mut p, _) = three();
        let empty = p.timeline.add_title(s(1.0), s(1.0), "  ", TitleLook::default()).unwrap();
        let early = p.timeline.add_title(s(0.0), s(2.0), "Hi", TitleLook::default()).unwrap();
        p.timeline.update_title(early, |t| t.offset = s(-0.5)).unwrap();
        let found = problems(&p, &|_| true);
        assert_eq!(tool(only(&found, "empty_title")[0]), ("remove_title", json!({ "title_id": empty })));
        assert_eq!(tool(only(&found, "title_before_start")[0]), ("edit_title", json!({ "title_id": early, "at": 0.0 })));
    }

    #[test]
    fn titles_off_the_edge_or_outside_the_safe_area_are_flagged() {
        let (mut p, _) = three();
        let off = TitleLook { pos: [0.9, 0.5], anchor: 4, ..TitleLook::default() };
        let near = TitleLook { pos: [0.02, 0.5], anchor: 4, size: 0.05, ..TitleLook::default() };
        let fine = TitleLook::default();
        let a = p.timeline.add_title(s(0.0), s(1.0), "Way over here", off).unwrap();
        p.timeline.add_title(s(1.0), s(1.0), "Close", near).unwrap();
        p.timeline.add_title(s(2.0), s(1.0), "Fine", fine).unwrap();
        let found = problems(&p, &|_| true);
        assert_eq!(only(&found, "title_off_screen").len(), 1);
        assert_eq!(tool(only(&found, "title_off_screen")[0]), ("edit_title", json!({ "title_id": a, "place": "left" })));
        assert_eq!(only(&found, "title_outside_safe_area").len(), 1);
        assert!(only(&found, "title_outside_safe_area")[0].text.contains("\"Close\""));
    }

    #[test]
    fn on_a_short_text_under_the_app_buttons_is_flagged() {
        let (mut p, _) = three();
        p.active_format = 1; // Shorts 9:16
        let (_, subscribe) = crate::titles::preset("subscribe").unwrap();
        let low = p.timeline.add_title(s(0.0), s(1.0), "SUBSCRIBE", subscribe.clone()).unwrap();
        p.timeline.add_title(s(1.0), s(1.0), "Middle", TitleLook::default()).unwrap();
        let found = problems(&p, &|_| true);
        let covered = only(&found, "title_under_app_buttons");
        assert_eq!(covered.len(), 1);
        assert_eq!(tool(covered[0]), ("edit_title", json!({ "title_id": low, "place": "center" })));
        // The same title on a 16:9 video is fine.
        p.active_format = 0;
        assert!(only(&problems(&p, &|_| true), "title_under_app_buttons").is_empty());
    }

    #[test]
    fn word_by_word_titles_placed_alike_are_one_problem() {
        let (mut p, _) = three();
        p.active_format = 1;
        let low = TitleLook { pos: [0.5, 0.83], ..TitleLook::default() };
        let ids: Vec<_> = (0..5).map(|i| p.timeline.add_title(s(i as f64), s(1.0), "word", low.clone()).unwrap()).collect();
        let found = problems(&p, &|_| true);
        let covered = only(&found, "title_under_app_buttons");
        assert_eq!(covered.len(), 1);
        assert!(covered[0].text.starts_with("5 titles placed alike"), "{}", covered[0].text);
        assert_eq!((covered[0].at, covered[0].end), (0.0, Some(5.0)));
        assert_eq!(tool(covered[0]), ("edit_title", json!({ "title_id": ids[0], "place": "center" })));
    }

    #[test]
    fn spoken_words_all_get_captions_and_a_short_notes_where_they_sit() {
        let mut p = talking();
        p.captions.show = true;
        let found = problems(&p, &|_| true);
        assert!(only(&found, "uncaptioned_speech").is_empty());
        assert!(only(&found, "captions_under_app_buttons").is_empty());
        p.active_format = 1;
        assert_eq!(only(&problems(&p, &|_| true), "captions_under_app_buttons").len(), 1);
    }

    #[test]
    fn loud_clips_and_a_missing_loudness_target_are_noted() {
        let (mut p, [a, ..]) = three();
        p.timeline.sound_mut(a).unwrap().gain_db = 9.0;
        let found = problems(&p, &|_| true);
        assert_eq!(tool(only(&found, "too_loud_clip")[0]), ("set_sound", json!({ "clip_id": a, "volume_db": 6.0 })));
        assert_eq!(only(&found, "no_loudness_target")[0].severity, Severity::Info);
        // Voice clean-up on a clip, or a target, and it is not mentioned.
        p.timeline.sound_mut(a).unwrap().voice = true;
        assert!(only(&problems(&p, &|_| true), "no_loudness_target").is_empty());
    }

    #[test]
    fn times_read_as_minutes_and_seconds() {
        assert_eq!(clock(72.9), "1:12");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(length_text(4.24), "4.2 s");
        assert_eq!(length_text(125.0), "2 min 05 s");
    }
}
