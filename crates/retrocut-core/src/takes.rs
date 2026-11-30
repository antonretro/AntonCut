//! Take Picker: finds the bad takes in a voice recording from its words.
//!
//! When you record a line three times, the first two are retakes; when you
//! say "cut" or "again", the attempt before it is a throwaway. This module
//! splits what was said into phrases and gives each a verdict, so the bad
//! ones can be cut in one go.
//!
//! The rules are the ones from Anthony's own TakePicker tool
//! (`takepicker.py`), which worked from the same word-by-word transcript.

/// One word with its place in time (seconds).
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing wrong found.
    Keep,
    /// Worth a listen: fillers or a stumble, but it may be fine.
    Check,
    /// A retake, or thrown away with "cut" / "again".
    Cut,
}

/// A stretch of speech between pauses, sentence ends and restarts.
#[derive(Clone, Debug, PartialEq)]
pub struct Phrase {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub verdict: Verdict,
    /// Why, in plain words. Empty for `Keep`.
    pub reason: String,
}

/// A pause this long starts a new phrase.
const PAUSE: f64 = 0.8;
/// After a full stop, a shorter pause is enough.
const SENTENCE_PAUSE: f64 = 0.25;
/// A retake is looked for in the next few phrases, within this long.
const LOOK_AHEAD: usize = 9;
const LOOK_AHEAD_SECS: f64 = 120.0;

const FILLERS: [&str; 15] = ["um", "umm", "uh", "uhh", "uhm", "erm", "er", "ah", "ahh", "hmm", "hm", "mm", "mhm", "eh", "uh-huh"];
/// Said on their own, these throw away the attempt before them.
const CONTROL: [&str; 11] =
    ["again", "cut", "redo", "retake", "restart", "scratch that", "one more time", "let me try that again", "let me do that again", "take two", "start over"];
/// Words people do say twice on purpose.
const OK_DOUBLES: [&str; 11] = ["very", "so", "no", "really", "bye", "ha", "yeah", "go", "that", "had", "is"];

/// A word as it is compared: lower case, no punctuation.
fn norm(word: &str) -> String {
    let kept: String = word.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '\'' || *c == '-').collect();
    kept.trim_matches(['\'', '-']).to_string()
}

/// The words that carry meaning: no fillers, nothing empty.
fn content(words: &[Said]) -> Vec<String> {
    words.iter().map(|w| norm(&w.text)).filter(|t| !t.is_empty() && !FILLERS.contains(&t.as_str())).collect()
}

/// Splits the words at pauses, sentence ends and restarts ("and then, and
/// then the...").
fn groups(words: &[Said]) -> Vec<&[Said]> {
    let mut out = Vec::new();
    let mut from = 0;
    for i in 1..words.len() {
        let (prev, w) = (&words[i - 1], &words[i]);
        let gap = w.start - prev.end;
        let sentence_end = prev.text.trim_end().ends_with(['.', '?', '!']);
        let so_far = content(&words[from..i]);
        let ahead: Vec<String> = content(&words[i..]).into_iter().take(2).collect();
        // "very very good" is said on purpose; it is not a restart.
        let on_purpose = so_far.len() == 1 && OK_DOUBLES.contains(&so_far[0].as_str());
        let restart = !ahead.is_empty()
            && !on_purpose
            && ((so_far.len() >= 2 && ahead.len() == 2 && ahead[..] == so_far[..2]) || ((1..=2).contains(&so_far.len()) && ahead[0] == so_far[0] && norm(&w.text) == so_far[0]));
        if gap > PAUSE || (sentence_end && gap > SENTENCE_PAUSE) || restart {
            out.push(&words[from..i]);
            from = i;
        }
    }
    if from < words.len() {
        out.push(&words[from..]);
    }
    out
}

/// How alike two word lists are, 0 to 1: twice the words they share in
/// order, over their total length.
fn alike(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    // Longest common subsequence.
    let mut row = vec![0usize; b.len() + 1];
    for x in a {
        let mut diagonal = 0;
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if x == y { diagonal + 1 } else { above.max(row[j]) };
            diagonal = above;
        }
    }
    2.0 * row[b.len()] as f64 / (a.len() + b.len()) as f64
}

/// Whether `later` is another go at `earlier`: it starts the same way and
/// covers much the same words.
fn is_retake(earlier: &[String], later: &[String]) -> bool {
    let k = earlier.len().min(later.len()).min(3);
    if k == 0 {
        return false;
    }
    let same_start = earlier[..k].iter().zip(&later[..k]).filter(|(x, y)| x == y).count() as f64 / k as f64;
    if same_start < 0.67 {
        return false;
    }
    earlier.len() <= 3 || alike(earlier, &later[..later.len().min(earlier.len() + 2)]) >= 0.5
}

/// A word or a few words said twice in a row ("the the", "going to going to").
fn has_stumble(words: &[String]) -> bool {
    (1..=3).rev().any(|n| {
        (0..words.len().saturating_sub(2 * n - 1)).any(|i| words[i..i + n] == words[i + n..i + 2 * n] && (n > 1 || !OK_DOUBLES.contains(&words[i].as_str())))
    })
}

fn timecode(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Splits `words` (in time order) into phrases and judges each one.
/// The sound's loudness over time, for placing cuts in real silence.
/// `level(t)` is the loudest sample (0 to 1) in the 20 ms from `t` seconds,
/// or `None` where there is no sound to measure (cuts then trust the words).
pub struct Levels<'a> {
    pub level: &'a dyn Fn(f64) -> Option<f32>,
    /// Below this counts as silence (see [`quiet_level`]).
    pub quiet: f32,
}

/// Steps of the loudness the silence search moves in.
const STEP: f64 = 0.02;
/// Silence must last this many steps (60 ms) to cut in, so a cut never lands
/// in the short dip inside a word ("im-prove-ments").
const QUIET_STEPS: usize = 3;
/// How far a cut may move to find silence.
const SEARCH: f64 = 0.9;
/// The pause left between two lines after a cut: a natural breath.
pub const NATURAL_PAUSE: f64 = 0.5;
/// Pauses longer than this are shortened by "Tighten pauses".
pub const LONG_GAP: f64 = 0.9;

/// The level that counts as silence in a recording: well above its quietest
/// tenth (the room's hiss) and well below speech.
pub fn quiet_level(peaks: &[f32]) -> f32 {
    if peaks.is_empty() {
        return 0.02;
    }
    let mut sorted: Vec<f32> = peaks.to_vec();
    sorted.sort_by(f32::total_cmp);
    let floor = sorted[sorted.len() / 10];
    (floor * 6.0).clamp(0.004, 0.05)
}

impl Levels<'_> {
    fn quiet_at(&self, t: f64) -> Option<bool> {
        let mut known = false;
        for k in 0..QUIET_STEPS {
            match (self.level)(t + k as f64 * STEP) {
                Some(v) if v >= self.quiet => return Some(false),
                Some(_) => known = true,
                None => {}
            }
        }
        known.then_some(true)
    }

    /// The first silence at or after `t`: where a line's end should be cut.
    /// Rule: `t` is the end of the last word, so a silence inside a slowly
    /// said word ("my ... self") is never taken for the end of the line.
    pub fn end_after(&self, t: f64) -> Option<f64> {
        (0..(SEARCH / STEP) as usize).map(|k| t + k as f64 * STEP).find(|x| self.quiet_at(*x) == Some(true)).map(|x| x + STEP)
    }

    /// The last silence at or before `t`: where a line's start should be cut.
    pub fn start_before(&self, t: f64) -> Option<f64> {
        (0..(SEARCH / STEP) as usize)
            .map(|k| t - (k + QUIET_STEPS) as f64 * STEP)
            .find(|x| *x >= 0.0 && self.quiet_at(*x) == Some(true))
            .map(|x| x + (QUIET_STEPS - 1) as f64 * STEP)
    }
}

/// How long (seconds) the sound keeps going past a cut at `cut` (source
/// seconds) when the cut lands while it is still sounding: the tail of a word
/// is lost. `peaks` are the loudest sample per 1/`rate` s. The quiet hiss of
/// an S, F, SH or TH ending is soft but well above silence, and word times end
/// before it (the 3DS Phone short lost the S of "themes", "apps" and "3DS",
/// Nov 29). 0 when the cut is in silence. Short dips (one step) do not end it.
pub fn sound_past_cut(peaks: &[f32], rate: f64, cut: f64, quiet: f32) -> f64 {
    let i = (cut * rate).round() as isize;
    let loud = |k: isize| k >= 0 && peaks.get(k as usize).is_some_and(|&p| p >= quiet);
    // Sounding right at the cut, on one side or the other.
    if !(loud(i - 1) || loud(i)) {
        return 0.0;
    }
    let max = (0.6 * rate) as isize;
    let mut k = 0;
    while k < max && (loud(i + k) || loud(i + k + 1)) {
        k += 1;
    }
    k as f64 / rate
}

/// The stretch to remove for a bad take running `start`..`end` (word times),
/// between the line before it (ending at `prev_end`) and the line after it
/// (starting at `next_start`). Both edges land in real silence when the
/// sound can be measured, so no word is clipped, and a natural pause is left
/// between the lines either side, so the pacing doesn't feel rushed.
pub fn natural_cut(start: f64, end: f64, prev_end: f64, next_start: Option<f64>, levels: Option<&Levels>) -> (f64, f64) {
    let snap_start = |t: f64| levels.and_then(|l| l.start_before(t)).unwrap_or(t - 0.08).max(prev_end);
    let a = snap_start(start);
    let b = match next_start {
        // Keep a breath between the line before and the line after.
        Some(next) if next - end <= 5.0 => {
            let next = levels.and_then(|l| l.start_before(next)).unwrap_or(next - 0.08).max(end);
            let kept_before = (a - prev_end).max(0.0);
            (next - (NATURAL_PAUSE - kept_before).max(0.0)).max(a)
        }
        _ => levels.and_then(|l| l.end_after(end)).unwrap_or(end + 0.08),
    };
    (a, b.max(a))
}

/// Long pauses between lines, shortened to a natural breath: the stretches
/// (seconds) to remove from the middle of each pause longer than
/// [`LONG_GAP`]. Half the breath is kept either side.
pub fn long_pauses(words: &[Said]) -> Vec<(f64, f64)> {
    words
        .windows(2)
        .filter(|w| w[1].start - w[0].end > LONG_GAP)
        .map(|w| (w[0].end + NATURAL_PAUSE / 2.0 + 0.05, w[1].start - NATURAL_PAUSE / 2.0 + 0.05))
        .filter(|(a, b)| b > a)
        .collect()
}

/// Lines said more than once: (earlier take, later take), as numbers into
/// what [`pick`] returns. Lets the Voice Editor offer every take of a line.
pub fn retakes(words: &[Said]) -> Vec<(usize, usize)> {
    let groups = groups(words);
    let spoken: Vec<Vec<String>> = groups.iter().map(|g| content(g)).collect();
    let mut out = Vec::new();
    for i in 0..groups.len() {
        if spoken[i].is_empty() {
            continue;
        }
        let end = groups[i][groups[i].len() - 1].end;
        if let Some(j) = (i + 1..groups.len().min(i + 1 + LOOK_AHEAD)).take_while(|j| groups[*j][0].start - end <= LOOK_AHEAD_SECS).find(|j| is_retake(&spoken[i], &spoken[*j])) {
            out.push((i, j));
        }
    }
    out
}

/// Room left before a kept line's first word, as Whisper places it.
pub const PAD_IN: f64 = 0.15;
/// Room left after a kept line's last word. More than before, because
/// Whisper often ends a word early and the ends of words are soft.
pub const PAD_OUT: f64 = 0.3;

/// The sections of one recording to keep (source seconds), suggested from
/// its words: every line that isn't a retake, throwaway or filler, with
/// generous room either side, so a suggestion leans to keeping too much
/// and never clips a word. Lines that follow each other with a normal
/// pause stay one section, so they keep the pacing they were spoken with.
/// The edges are meant to be checked by ear and dragged in the Voice Editor.
pub fn suggest_sections(words: &[Said]) -> Vec<(f64, f64)> {
    let phrases = pick(words);
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (i, p) in phrases.iter().enumerate() {
        if p.verdict == Verdict::Cut {
            continue;
        }
        let mut a = p.start - PAD_IN;
        let mut b = p.end + PAD_OUT;
        // Never reach into a line that is cut: stop halfway to it.
        if let Some(prev) = i.checked_sub(1).map(|j| &phrases[j]) {
            if prev.verdict == Verdict::Cut {
                a = a.max((prev.end + p.start) / 2.0).min(p.start);
            }
        }
        if let Some(next) = phrases.get(i + 1) {
            if next.verdict == Verdict::Cut {
                b = b.min((p.end + next.start) / 2.0).max(p.end);
            }
        }
        a = a.max(0.0);
        match out.last_mut() {
            // Spoken one after another with a normal pause: one section.
            Some(last) if a - last.1 < LONG_GAP - PAD_IN - PAD_OUT && phrases[i - 1].verdict != Verdict::Cut => last.1 = b.max(last.1),
            Some(last) if a <= last.1 => last.1 = b.max(last.1),
            _ => out.push((a, b)),
        }
    }
    out
}

pub fn pick(words: &[Said]) -> Vec<Phrase> {
    let groups = groups(words);
    let spoken: Vec<Vec<String>> = groups.iter().map(|g| content(g)).collect();
    let mut phrases: Vec<Phrase> = groups
        .iter()
        .map(|g| Phrase {
            start: g[0].start,
            end: g[g.len() - 1].end,
            text: g.iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" "),
            verdict: Verdict::Keep,
            reason: String::new(),
        })
        .collect();

    for i in 0..phrases.len() {
        let said = spoken[i].join(" ");
        if CONTROL.contains(&said.as_str()) {
            // "cut" throws away itself and the attempt right before it.
            phrases[i].verdict = Verdict::Cut;
            phrases[i].reason = format!("you said \"{said}\"");
            if i > 0 && phrases[i - 1].verdict != Verdict::Cut {
                phrases[i - 1].verdict = Verdict::Cut;
                phrases[i - 1].reason = format!("you said \"{said}\" right after");
            }
            continue;
        }
        if spoken[i].is_empty() {
            // Only fillers.
            phrases[i].verdict = Verdict::Cut;
            phrases[i].reason = "only um / uh".into();
            continue;
        }
        // Said again soon after: this one is the retake.
        let again = (i + 1..phrases.len().min(i + 1 + LOOK_AHEAD)).take_while(|j| phrases[*j].start - phrases[i].end <= LOOK_AHEAD_SECS).find(|j| is_retake(&spoken[i], &spoken[*j]));
        if let Some(j) = again {
            phrases[i].verdict = Verdict::Cut;
            phrases[i].reason = format!("retake: said again at {}", timecode(phrases[j].start));
            continue;
        }
        let fillers = groups[i].iter().filter(|w| FILLERS.contains(&norm(&w.text).as_str())).count();
        let mut reasons = Vec::new();
        if fillers > 0 {
            reasons.push(format!("{fillers} filler{} (um / uh)", if fillers > 1 { "s" } else { "" }));
        }
        if has_stumble(&spoken[i]) {
            reasons.push("a repeated word".to_string());
        }
        if !reasons.is_empty() {
            phrases[i].verdict = Verdict::Check;
            phrases[i].reason = reasons.join(", ");
        }
    }
    phrases
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recording: speech (loud) between the given times, quiet elsewhere.
    fn levels_of(speech: &'static [(f64, f64)]) -> impl Fn(f64) -> Option<f32> {
        move |t| Some(if speech.iter().any(|(a, b)| t >= *a && t < *b) { 0.5 } else { 0.001 })
    }

    #[test]
    fn a_cut_never_lands_inside_a_word_even_when_word_times_are_early() {
        // The words say "improvements" ends at 24.85, but the voice really
        // carries on to 25.56, then "and" starts at 25.64.
        let f = levels_of(&[(24.6, 25.56), (25.64, 26.0)]);
        let l = Levels { level: &f, quiet: 0.02 };
        let end = l.end_after(24.85).unwrap();
        assert!(end >= 25.56 && end <= 25.64, "{end}");
        // A dip shorter than 60 ms inside a word is not silence.
        let g = levels_of(&[(1.0, 1.5), (1.54, 2.0)]);
        let l = Levels { level: &g, quiet: 0.02 };
        assert!(l.end_after(1.2).unwrap() >= 2.0);
    }

    #[test]
    fn a_cut_on_the_hiss_of_an_s_is_caught() {
        // 50 peaks a second. "themes": vowel to 1.5 s, quiet S hiss 1.66-1.86,
        // silence after. Room noise 0.001, quiet level 0.006.
        let mut p = vec![0.001f32; 150];
        for (k, v) in p.iter_mut().enumerate() {
            let t = k as f64 / 50.0;
            if t < 1.5 {
                *v = 0.3;
            } else if (1.66..1.86).contains(&t) {
                *v = 0.012;
            }
        }
        // Cut at 1.68 (in the S): about 0.18 s lost.
        let lost = sound_past_cut(&p, 50.0, 1.68, 0.006);
        assert!((0.14..=0.24).contains(&lost), "{lost}");
        // Cut at 1.9, after it: nothing lost. Cut at 1.6 (in the gap before the S): nothing.
        assert_eq!(sound_past_cut(&p, 50.0, 1.9, 0.006), 0.0);
        assert_eq!(sound_past_cut(&p, 50.0, 1.6, 0.006), 0.0);
    }

    #[test]
    fn a_cut_leaves_a_natural_pause_between_the_lines() {
        // Line before ends 1.0; bad take 2.0-3.0; next line 4.0.
        let f = levels_of(&[(0.0, 1.0), (2.0, 3.0), (4.0, 5.0)]);
        let l = Levels { level: &f, quiet: 0.02 };
        let (a, b) = natural_cut(2.0, 3.0, 1.0, Some(4.0), Some(&l));
        let left = (a - 1.0) + (4.0 - b);
        assert!(a <= 2.0 && a >= 1.0, "{a}");
        assert!((left - NATURAL_PAUSE).abs() < 0.06 || left > NATURAL_PAUSE, "pause left {left}");
        assert!(left < 1.2, "pause left {left}");
    }

    #[test]
    fn suggested_sections_drop_the_retake_and_keep_room_around_words() {
        // "this is the intro | this is the intro, welcome"
        let w = |t: &str, s: f64, e: f64| Said { text: t.into(), start: s, end: e };
        let words = [
            w("this", 0.5, 0.7), w("is", 0.7, 0.8), w("the", 0.8, 0.9), w("intro", 0.9, 1.3),
            w("this", 3.0, 3.2), w("is", 3.2, 3.3), w("the", 3.3, 3.4), w("intro", 3.4, 3.8), w("welcome", 3.9, 4.4),
        ];
        let s = suggest_sections(&words);
        assert_eq!(s.len(), 1, "{s:?}");
        let (a, b) = s[0];
        assert!(a < 3.0 && a > 1.3, "{a}");
        assert!(b >= 4.4 + 0.25, "{b}");
    }

    #[test]
    fn a_pause_inside_a_slow_word_is_never_a_cut() {
        // "my ... self": the word runs 8.53-9.23 but has a 120 ms silence
        // at 8.76. The cut goes after the whole word, never in that gap.
        let f = levels_of(&[(8.46, 8.76), (8.88, 9.26), (18.9, 19.5)]);
        let l = Levels { level: &f, quiet: 0.02 };
        let (_, b) = natural_cut(6.6, 9.23, 6.0, None, Some(&l));
        assert!(b >= 9.26, "{b}");
    }

    #[test]
    fn only_long_pauses_are_shortened() {
        let w = |s: f64, e: f64| Said { text: "x".into(), start: s, end: e };
        let words = [w(0.0, 1.0), w(1.4, 2.0), w(4.0, 5.0)];
        let cuts = long_pauses(&words);
        assert_eq!(cuts.len(), 1);
        let (a, b) = cuts[0];
        assert!(a > 2.0 && b < 4.0 && (4.0 - 2.0) - (b - a) > 0.3);
    }

    /// Words spoken one after another, 0.3 s each; `|` is a one second pause.
    fn say(text: &str) -> Vec<Said> {
        let mut t = 0.0;
        let mut out = Vec::new();
        for token in text.split_whitespace() {
            if token == "|" {
                t += 1.0;
                continue;
            }
            out.push(Said { text: token.into(), start: t, end: t + 0.25 });
            t += 0.3;
        }
        out
    }

    fn verdicts(text: &str) -> Vec<(String, Verdict)> {
        pick(&say(text)).into_iter().map(|p| (p.text, p.verdict)).collect()
    }

    #[test]
    fn the_last_go_at_a_line_is_kept_and_the_earlier_ones_are_cut() {
        let v = verdicts("Hello my name is | Hello my name is Anton and today | we're looking at the Switch.");
        assert_eq!(v[0], ("Hello my name is".into(), Verdict::Cut));
        assert_eq!(v[1], ("Hello my name is Anton and today".into(), Verdict::Keep));
        assert_eq!(v[2].1, Verdict::Keep);
        let p = pick(&say("Hello my name is | Hello my name is Anton"));
        assert!(p[0].reason.starts_with("retake: said again at 0:0"), "{}", p[0].reason);
    }

    #[test]
    fn a_restart_without_a_pause_is_still_found() {
        // "and then the" started twice with no gap between.
        let v = verdicts("And then the And then the game starts.");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], ("And then the".into(), Verdict::Cut));
        assert_eq!(v[1].1, Verdict::Keep);
    }

    #[test]
    fn saying_cut_throws_away_the_attempt_before_it() {
        let v = verdicts("This game is really | cut | This game is fantastic.");
        assert_eq!(v[0].1, Verdict::Cut);
        assert_eq!(v[1], ("cut".into(), Verdict::Cut));
        assert_eq!(v[2].1, Verdict::Keep);
    }

    #[test]
    fn fillers_and_stumbles_are_flagged_for_a_listen_not_cut() {
        let v = verdicts("So um this is the the best one. | Very very good though. | Um | Different line entirely.");
        assert_eq!(v[0].1, Verdict::Check);
        assert!(pick(&say("So um this is the the best one."))[0].reason.contains("1 filler"));
        // "very very" is said on purpose.
        assert_eq!(v[1].1, Verdict::Keep);
        // Nothing but a filler goes.
        assert_eq!(v[2], ("Um".into(), Verdict::Cut));
        assert_eq!(v[3].1, Verdict::Keep);
    }

    #[test]
    fn different_lines_that_share_a_first_word_are_both_kept() {
        let v = verdicts("The graphics are great. | The music is even better.");
        assert!(v.iter().all(|(_, verdict)| *verdict == Verdict::Keep), "{v:?}");
        assert!(pick(&[]).is_empty());
    }

    #[test]
    fn alike_counts_shared_words_in_order() {
        let w = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(alike(&w("a b c d"), &w("a b c d")), 1.0);
        assert_eq!(alike(&w("a b"), &w("c d")), 0.0);
        assert!((alike(&w("a b c d"), &w("a x c d")) - 0.75).abs() < 1e-9);
    }
}
