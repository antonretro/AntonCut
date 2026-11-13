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
