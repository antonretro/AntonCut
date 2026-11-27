//! Prompter: record a voiceover from the script one sentence at a time.
//!
//! The script is shown a sentence at a time. While you read, what you say is
//! turned into words in short pieces, and each piece is matched against the
//! sentence on screen. A sentence said well is checked off and the next one
//! comes up; a stumble or a skipped part is not, so you just say it again.
//!
//! "Said well" is the same rule the Script page's "lines to redo" uses
//! (`script::same` for each word: "10" is "ten", a long name may be spelt a
//! little differently), plus one more for live reading: no stumble inside
//! the take, so "is a, is a 2D game" is not checked off.
//!
//! The take kept for each sentence is its last good one, so a restart after
//! a slip is what lands on the timeline.
//!
//! Said differently but well (Anthony's rule): when a line is said in
//! other words that still make a whole, clean sentence with the same
//! meaning (no stumble, filler, restart or cut-off word, and most of the
//! line's meaning words), it counts too, and the line takes the words that
//! were said. See [`reworded_take`].
//!
//! Changing the script while reading: a line can be retyped, taken as it
//! was actually said, or removed. Each keeps the text it had in the script
//! (`original`), so [`rewrite`] can put the change into the script itself and
//! the "missing" and "redo" lists (`script::coverage`) stay right.

use crate::script;
use crate::takes::Said;

/// One sentence to read.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The `#` heading it is under ("" before the first one).
    pub heading: String,
    /// As it is to be read now (retyped, or as it was said).
    pub text: String,
    /// As it is in the script.
    pub original: String,
    /// Taken out of the script while reading.
    pub removed: bool,
    /// Its words as they are compared.
    words: Vec<String>,
    /// The good take, in seconds of the recording, once it has been said well.
    pub take: Option<(f64, f64)>,
    /// How many times it was tried without being checked off (counted by
    /// whoever decides an attempt is over, e.g. after a long pause).
    pub tries: u32,
}

/// Reading a script aloud, sentence by sentence.
#[derive(Clone, Debug, Default)]
pub struct Prompter {
    pub lines: Vec<Line>,
    /// The sentence on screen.
    pub at: usize,
    /// Words before this time (seconds) belong to sentences already done.
    pub from: f64,
}

/// Words that are a stumble when they appear inside a take.
const FILLERS: [&str; 9] = ["um", "umm", "uh", "uhh", "uhm", "erm", "er", "ah", "hmm"];

/// How many of `n` words may be added inside a take and it still count.
fn slack(n: usize) -> usize {
    n / 8
}

/// How many of `n` words may be missed: the take must have at least 90% of
/// them and, up to 4 words, all of them. This is `script::Line::redo`'s
/// rule, so a line checked off here never shows up as "to record again".
fn may_miss(n: usize) -> usize {
    n / 10
}

/// The last good take of `words` in `heard`: its (start, end) in seconds.
/// Good means the sentence's words were heard in order, at most a few
/// misheard or dropped, with no stumble, filler or ad-lib inside it.
pub fn good_take(words: &[String], heard: &[Said]) -> Option<(f64, f64)> {
    take_in(words, heard).map(|(i, last, _)| (heard[i].start, heard[last].end))
}

/// [`good_take`] as places in `heard`: (first word, last word, words added inside).
fn take_in(words: &[String], heard: &[Said]) -> Option<(usize, usize, usize)> {
    if words.is_empty() {
        return None;
    }
    let plain: Vec<String> = heard.iter().map(|w| script::plain(&w.text)).collect();
    let n = words.len();
    let reach = n + slack(n) + 3;
    // A take may start at the sentence's first or second word (the first
    // one can be swallowed or misheard). The last start that works wins.
    let starts = (0..plain.len()).rev().filter(|&i| words.iter().take(2).any(|w| script::same(w, &plain[i])));
    for i in starts {
        let mut j = 0;
        // `inside` counts only added words between the first and last match:
        // words after the last match are the next sentence, not a stumble.
        let (mut got, mut last, mut extra, mut inside) = (0, i, 0, 0);
        for (k, h) in plain.iter().enumerate().skip(i).take(reach) {
            if h.is_empty() {
                continue;
            }
            // The next word of the sentence, or one a word or two further
            // on when something was dropped or misheard.
            match words[j..].iter().take(3).position(|w| script::same(w, h)) {
                Some(skip) => {
                    j += skip + 1;
                    got += 1;
                    last = k;
                    inside = extra;
                }
                None if FILLERS.contains(&h.as_str()) => extra += slack(n) + 1,
                None => extra += 1,
            }
            if j >= n {
                break;
            }
        }
        let missed = n - got;
        // A partial transcript must never check off the sentence before its last word.
        if missed <= may_miss(n) && inside <= slack(n) && j == n {
            return Some((i, last, inside));
        }
    }
    None
}

fn plain_words(text: &str) -> Vec<String> {
    text.split_whitespace().map(script::plain).filter(|w| !w.is_empty()).collect()
}

impl Line {
    /// Read it as `text` from now on.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.trim().to_string();
        self.words = plain_words(&self.text);
    }

    pub fn changed(&self) -> bool {
        self.text != self.original
    }
}

/// What was said, tidied into a sentence: a capital first letter and a full
/// stop (or the ! or ? it ended with).
pub fn as_sentence(heard: &[Said]) -> String {
    // Speech-to-text puts a full stop wherever you breathe: keep only the last one.
    let n = heard.len();
    let mut s = heard
        .iter()
        .enumerate()
        .map(|(i, w)| if i + 1 < n { w.text.trim().trim_end_matches(['.', '!', '?']) } else { w.text.trim() })
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if let Some(c) = s.chars().next() {
        s = c.to_uppercase().collect::<String>() + &s[c.len_utf8()..];
    }
    let s = s.trim_end_matches([',', ';', ':', ' ']).to_string();
    if s.ends_with(['.', '!', '?']) || s.is_empty() {
        s
    } else {
        s + "."
    }
}

/// The script with one sentence of the section under `heading` replaced by
/// `new`, or taken out when `new` is `None`. The sentence is found by its
/// words, whatever line breaks or spaces are between them in the script.
/// `None` if it can't be found there as it is (say, a [note] sits inside it).
pub fn rewrite(script_text: &str, heading: &str, old: &str, new: Option<&str>) -> Option<String> {
    // Where the section's text starts and ends.
    let mut at = 0;
    let (mut from, mut to) = (if heading.is_empty() { Some(0) } else { None }, script_text.len());
    for line in script_text.split_inclusive('\n') {
        if line.trim_start().starts_with('#') {
            if from.is_some() {
                to = at;
                break;
            }
            if line.trim_start().trim_start_matches('#').trim() == heading {
                from = Some(at + line.len());
            }
        }
        at += line.len();
    }
    let from = from?;
    let body = &script_text[from..to];
    // The old sentence's words with any whitespace between them.
    let words: Vec<&str> = old.split_whitespace().collect();
    let first = *words.first()?;
    let mut search = 0;
    while let Some(k) = body[search..].find(first) {
        let start = search + k;
        let mut end = start;
        let ok = words.iter().enumerate().all(|(i, w)| {
            if i > 0 {
                let gap = body[end..].len() - body[end..].trim_start().len();
                if gap == 0 {
                    return false;
                }
                end += gap;
            }
            if body[end..].starts_with(w) {
                end += w.len();
                true
            } else {
                false
            }
        });
        if ok {
            let (a, b) = (from + start, from + end);
            return Some(match new {
                Some(text) => format!("{}{}{}", &script_text[..a], text, &script_text[b..]),
                None => {
                    // Take the space or line break after it too.
                    let rest = &script_text[b..];
                    let b = if rest.starts_with(' ') || rest.starts_with('\n') { b + 1 } else { b };
                    format!("{}{}", &script_text[..a], &script_text[b..])
                }
            });
        }
        search = start + first.len();
    }
    None
}

/// Small words that carry little of a sentence's meaning.
const SMALL: [&str; 40] = [
    "a", "an", "the", "and", "or", "but", "so", "to", "of", "in", "on", "at", "for", "with", "is", "are", "was", "were", "be", "it", "its",
    "this", "that", "we", "you", "i", "they", "he", "she", "our", "your", "my", "me", "us", "just", "really", "very", "ever", "all", "have",
];

/// After a line, words closer than this are still part of it.
const TAIL_GAP: f64 = 0.45;

/// A pause this long between words splits one attempt from the next.
const ATTEMPT_GAP: f64 = 0.7;

/// A clean attempt at the sentence `words` in other words: the last stretch
/// of `heard` (after a pause) that is a whole sentence, said cleanly, with
/// the same meaning. Clean means no filler, no word or pair of words said
/// twice in a row (a restart), no cut-off word ("Dre-"), and it ends like a
/// sentence. Same meaning means at least 70% of the line's meaning words
/// are in it and it is about as long. Returns the words of that stretch.
pub fn reworded_take(words: &[String], heard: &[Said]) -> Option<Vec<Said>> {
    let meaning: Vec<&String> = words.iter().filter(|w| !SMALL.contains(&w.as_str())).collect();
    if meaning.is_empty() || heard.is_empty() {
        return None;
    }
    // Where each attempt could start: the first word, and after each pause.
    let starts = (0..heard.len()).filter(|&i| i == 0 || heard[i].start - heard[i - 1].end >= ATTEMPT_GAP);
    let starts: Vec<usize> = starts.collect();
    starts.into_iter().rev().map(|i| &heard[i..]).find_map(|attempt| {
        let plain: Vec<String> = attempt.iter().map(|w| script::plain(&w.text)).filter(|w| !w.is_empty()).collect();
        let n = plain.len() as f32;
        let ends = attempt.last()?.text.trim_end().ends_with(['.', '!', '?']);
        let filler = plain.iter().any(|w| FILLERS.contains(&w.as_str()));
        let cut = attempt.iter().any(|w| w.text.trim_end_matches([',', '.']).ends_with('-'));
        let twice = plain.windows(2).any(|p| p[0] == p[1] && !matches!(p[0].as_str(), "very" | "so" | "really" | "no" | "yeah"))
            || plain.windows(4).any(|p| p[0] == p[2] && p[1] == p[3]);
        let kept = meaning.iter().filter(|m| plain.iter().any(|h| script::same(m, h))).count() as f32 / meaning.len() as f32;
        let size = n / words.len() as f32;
        // Said to the end: the line's last meaning word is in the attempt's
        // last few words. A sentence stopped halfway at a breath must not
        // replace the whole line.
        let to_end = meaning.last().is_some_and(|m| plain.iter().rev().take(3).any(|h| script::same(m, h)));
        (ends && to_end && !filler && !cut && !twice && kept >= 0.7 && (0.6..=1.7).contains(&size)).then(|| attempt.to_vec())
    })
}

/// Speech closer together than this is one attempt; a longer pause starts
/// a new attempt (a retake).
pub const RETAKE_GAP: f64 = 1.2;

/// The take to keep for each line, from when each line was on screen and
/// where there was speech (no speech-to-text involved, so it can't be
/// fooled by what Whisper thinks it heard). `shown` is each time a line came
/// on screen, as (line, seconds), in order; `voiced` says, per `frame`
/// seconds of the recording, whether there was speech.
///
/// A line's keeper is the last attempt said while it was last on screen:
/// speech runs closer than [`RETAKE_GAP`] are one attempt, so an earlier
/// try, a restart after a pause, or a slip are left out as retakes. A
/// keeper runs on past the moment the next line came up if the speech
/// carries on, so a word isn't clipped by pressing → a little early.
/// Returns (line, start, end) in line order, without room around them.
pub fn keepers(shown: &[(usize, f64)], voiced: &[bool], frame: f64) -> Vec<(usize, f64, f64)> {
    let end_of = voiced.len() as f64 * frame;
    let at = |t: f64| ((t / frame).max(0.0) as usize).min(voiced.len());
    // Speech runs (start, end), with gaps between words joined.
    let runs = |a: f64, b: f64| {
        let mut out: Vec<(f64, f64)> = Vec::new();
        let mut i = at(a);
        while i < at(b) {
            if voiced[i] {
                let s = i;
                while i < voiced.len() && voiced[i] {
                    i += 1;
                }
                let (rs, re) = (s as f64 * frame, i as f64 * frame);
                match out.last_mut() {
                    Some(last) if rs - last.1 < 0.3 => last.1 = re,
                    _ => out.push((rs, re)),
                }
            } else {
                i += 1;
            }
        }
        out
    };
    let mut lines: Vec<usize> = shown.iter().map(|s| s.0).collect();
    lines.sort_unstable();
    lines.dedup();
    let mut out = Vec::new();
    for line in lines {
        // The last time it was on screen.
        let Some(k) = shown.iter().rposition(|s| s.0 == line) else { continue };
        let (from, to) = (shown[k].1, shown.get(k + 1).map_or(end_of, |n| n.1));
        // Speech that started before this line came up belongs to the line before.
        // Speech already going when it came up (→ pressed mid-word) is the
        // end of the line before, not this one.
        let carried = (at(from).saturating_sub((0.3 / frame) as usize)..at(from)).any(|k| voiced[k]);
        let speech: Vec<(f64, f64)> = runs(from, to)
            .into_iter()
            .enumerate()
            .filter(|(n, r)| !(carried && *n == 0 && r.0 <= from + frame * 1.5))
            .map(|(_, r)| r)
            .filter(|r| r.1 - r.0 >= 0.15)
            .collect();
        let Some(&(mut a, mut b)) = speech.last() else { continue };
        for r in speech.iter().rev().skip(1) {
            if a - r.1 >= RETAKE_GAP {
                break;
            }
            a = r.0;
        }
        // Speech running on past `to` is still this line.
        // (word gaps under 0.3 s are bridged, as in `runs`).
        let bridge = (0.3 / frame) as usize;
        let mut j = at(b);
        loop {
            match (j..(j + bridge).min(voiced.len())).find(|&k| voiced[k]) {
                Some(k) => {
                    j = k;
                    while j < voiced.len() && voiced[j] {
                        j += 1;
                    }
                }
                None => break,
            }
        }
        b = b.max(j as f64 * frame);
        if b - a >= 0.3 {
            out.push((line, a, b));
        }
    }
    out
}

/// The script's sentences, as the Prompter shows them.
pub fn lines_of(script_text: &str) -> Vec<Line> {
    script::read_aloud(script_text)
        .into_iter()
        .flat_map(|(heading, sentences)| sentences.into_iter().map(move |text| (heading.clone(), text)))
        .map(|(heading, text)| {
            let words = plain_words(&text);
            Line { heading, original: text.clone(), text, words, removed: false, take: None, tries: 0 }
        })
        .collect()
}

impl Prompter {
    pub fn new(script_text: &str) -> Self {
        Self { lines: lines_of(script_text), at: 0, from: 0.0 }
    }

    pub fn current(&self) -> Option<&Line> {
        self.lines.get(self.at)
    }

    pub fn finished(&self) -> bool {
        self.at >= self.lines.len()
    }

    /// Sentences with a good take.
    pub fn done(&self) -> usize {
        self.lines.iter().filter(|l| l.take.is_some() && !l.removed).count()
    }

    /// Sentences still to be read (not removed).
    pub fn total(&self) -> usize {
        self.lines.iter().filter(|l| !l.removed).count()
    }

    /// After a pause, when nothing was checked off by its exact words: the
    /// sentence on screen said well in other words ([`reworded_take`]) is
    /// checked off and takes those words. Returns it if so.
    pub fn hear_reworded(&mut self, heard: &[Said]) -> Option<usize> {
        let line = self.lines.get(self.at)?;
        let after: Vec<Said> = heard.iter().filter(|w| w.start >= self.from - 0.05).cloned().collect();
        let attempt = reworded_take(&line.words, &after)?;
        let at = self.at;
        self.accept_as_said(&attempt).then_some(at)
    }

    /// Takes the sentence on screen as `heard` (what was actually said):
    /// its text becomes those words and it is checked off with them.
    pub fn accept_as_said(&mut self, heard: &[Said]) -> bool {
        let (Some(first), Some(last)) = (heard.first(), heard.last()) else { return false };
        let Some(line) = self.lines.get_mut(self.at) else { return false };
        line.set_text(&as_sentence(heard));
        line.take = Some((first.start, last.end));
        self.from = last.end;
        self.at = self.next_open(self.at + 1);
        true
    }

    /// Takes the sentence on screen out of the script and moves on.
    pub fn remove(&mut self, now: f64) {
        if let Some(line) = self.lines.get_mut(self.at) {
            line.removed = true;
            line.take = None;
            self.from = now;
            self.at = self.next_open(self.at + 1);
        }
    }

    /// Puts a removed sentence back (to be read later).
    pub fn put_back(&mut self, i: usize) {
        if let Some(line) = self.lines.get_mut(i) {
            line.removed = false;
        }
    }

    /// Words heard since [`Self::from`], with times in the recording. Checks
    /// off the sentence on screen if it was said well, and the ones after it
    /// if they were read straight on. Returns the sentences checked off.
    pub fn hear(&mut self, heard: &[Said]) -> Vec<usize> {
        let mut checked = Vec::new();
        while let Some(line) = self.lines.get(self.at) {
            let after: Vec<Said> = heard.iter().filter(|w| w.start >= self.from - 0.05).cloned().collect();
            let Some((i, mut last, inside)) = take_in(&line.words, &after) else { break };
            // Words said straight on, before a pause, belong to this line
            // ("…Switch games ever made"), unless they start the next one:
            // the take keeps them, so nothing said is clipped.
            let next_first = self.lines.get(self.next_open(self.at + 1)).and_then(|l| l.words.first().cloned());
            while let Some(w) = after.get(last + 1) {
                let starts_next = next_first.as_deref().is_some_and(|f| script::same(f, &script::plain(&w.text)));
                if w.start - after[last].end >= TAIL_GAP || starts_next {
                    break;
                }
                last += 1;
            }
            let span = &after[i..=last];
            // The take keeps added words so nothing is clipped, but the
            // line's text is never changed by what was heard: Whisper's
            // spelling garbled the script ("must -haves", "the Emmys").
            let _ = inside;
            let line = &mut self.lines[self.at];
            line.take = Some((span[0].start, span[span.len() - 1].end));
            checked.push(self.at);
            self.from = span[span.len() - 1].end;
            self.at = self.next_open(self.at + 1);
        }
        checked
    }

    /// The first sentence from `i` on that isn't done or removed.
    fn next_open(&self, i: usize) -> usize {
        (i..self.lines.len()).find(|k| self.lines[*k].take.is_none() && !self.lines[*k].removed).unwrap_or(self.lines.len())
    }

    /// Leave this sentence for now and show the next one still to read.
    pub fn skip(&mut self, now: f64) {
        if self.at < self.lines.len() {
            self.at = (self.at + 1..self.lines.len()).find(|k| !self.lines[*k].removed).unwrap_or(self.lines.len());
            self.from = now;
        }
    }

    /// Go back one sentence, to say it again: its take is dropped, and the
    /// new good take replaces it on the timeline.
    pub fn back(&mut self, now: f64) {
        if let Some(i) = (0..self.at.min(self.lines.len())).rev().find(|k| !self.lines[*k].removed) {
            self.at = i;
            self.lines[i].take = None;
            self.from = now;
        }
    }

    /// The good takes, in script order: what goes on the timeline.
    pub fn takes(&self) -> Vec<(f64, f64)> {
        self.lines.iter().filter(|l| !l.removed).filter_map(|l| l.take).collect()
    }

    /// The script with every change made while reading put in: removed
    /// lines taken out, retyped or reworded ones replaced. Also the lines
    /// that couldn't be found in the script to change.
    pub fn script_with_changes(&self, script_text: &str) -> (String, Vec<String>) {
        let mut out = script_text.to_string();
        let mut missed = Vec::new();
        for l in self.lines.iter().filter(|l| l.removed || l.changed()) {
            let new = (!l.removed).then_some(l.text.as_str());
            match rewrite(&out, &l.heading, &l.original, new) {
                Some(s) => out = s,
                None => missed.push(l.original.clone()),
            }
        }
        (out, missed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words said one after another, `gap` seconds apart (a pause where "|" is).
    #[test]
    fn a_sentence_stopped_at_a_breath_is_not_taken_as_the_whole_line() {
        let line = words("This game has huge worlds and tons of secrets to find");
        assert!(reworded_take(&line, &said("This game has huge worlds and tons of secrets.")).is_none());
        assert!(reworded_take(&line, &said("This game has massive worlds and loads of secrets to find.")).is_some());
    }

    #[test]
    fn heard_words_keep_only_the_last_full_stop() {
        assert_eq!(as_sentence(&said("this game is great. because it has worlds.")), "This game is great because it has worlds.");
    }

    fn said(text: &str) -> Vec<Said> {
        let mut t = 0.0;
        let mut out = Vec::new();
        for w in text.split_whitespace() {
            if w == "|" {
                t += 1.0;
                continue;
            }
            out.push(Said { text: w.to_string(), start: t, end: t + 0.3 });
            t += 0.4;
        }
        out
    }

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(script::plain).collect()
    }

    #[test]
    fn a_clean_read_is_checked_off_with_its_take() {
        let (start, end) = good_take(&words("Metroid Dread is a 2D action game."), &said("metroid dread is a 2d action game")).unwrap();
        assert!(start == 0.0 && (end - 2.7).abs() < 1e-9);
    }

    #[test]
    fn a_stumble_inside_the_sentence_is_not_checked_off() {
        assert_eq!(good_take(&words("Metroid Dread is a 2D action game."), &said("metroid dread is a is a 2d action game")), None);
        assert_eq!(good_take(&words("Metroid Dread is a 2D action game."), &said("metroid dread is um a 2d action game")), None);
    }

    #[test]
    fn a_missed_part_is_not_checked_off() {
        assert_eq!(good_take(&words("The bosses are hard but every one of them is fair."), &said("the bosses are hard")), None);
        assert_eq!(good_take(&words("Kirby is back."), &said("kirby back")), None);
        let line = words("This is the game that made me fall in love with the series again.");
        let partial = said("this is the game that made me fall in love with the series");
        assert_eq!(good_take(&line, &partial), None);
    }

    #[test]
    fn a_restart_after_a_slip_keeps_the_restart() {
        let heard = said("metroid dread is a two | metroid dread is a 2d action game");
        let (start, _) = good_take(&words("Metroid Dread is a 2D action game."), &heard).unwrap();
        assert_eq!(start, heard[5].start, "the take starts at the second try");
    }

    #[test]
    fn numbers_and_misspelt_names_still_count() {
        assert!(good_take(&words("At number 10 we have Xenoblade Chronicles."), &said("at number ten we have zenoblade chronicles")).is_some());
    }

    #[test]
    fn one_misheard_word_in_a_long_sentence_is_fine() {
        let line = words("This is the game that made me fall in love with the series again.");
        assert!(good_take(&line, &said("this is the game that made me fall in love with the serious again")).is_some());
    }

    #[test]
    fn sentences_read_straight_on_are_all_checked_off() {
        let mut p = Prompter::new("# Intro\nWelcome back everyone. Today is a big one!\n# 10. Dread\n[CLIP] Metroid Dread is great.");
        assert_eq!(p.lines.len(), 3);
        assert_eq!(p.lines[2].heading, "10. Dread");
        assert!(!p.lines[2].text.contains("CLIP"), "notes are not read");
        let checked = p.hear(&said("welcome back everyone today is a big one"));
        assert_eq!(checked, [0, 1]);
        assert_eq!(p.at, 2);
        assert!(p.hear(&said("welcome back everyone today is a big one | metroid dread is uh great")).is_empty());
        assert_eq!(p.at, 2, "a stumble is not checked off");
        assert_eq!(p.hear(&said("welcome back everyone today is a big one | metroid dread is uh great | metroid dread is great")), [2]);
        assert!(p.finished());
        assert_eq!(p.takes().len(), 3);
    }

    #[test]
    fn a_line_checked_off_here_is_never_a_redo_on_the_script_page() {
        // 9 words, 1 missed: 89%, which the Script page calls a redo.
        let line = words("We are counting down the ten best Switch games.");
        assert!(good_take(&line, &said("we are counting down the ten best switch")).is_none());
        let line = words("We are counting down the ten best Nintendo Switch games.");
        assert!(good_take(&line, &said("we are counting down the ten best switch games")).is_some(), "10 words, 1 missed: 90%");
    }

    #[test]
    fn a_reworded_line_can_be_taken_as_said_and_changes_the_script() {
        let script = "# Intro\nWelcome back everyone.\nToday is a big one!\n# Outro\nThanks for\nwatching.";
        let mut p = Prompter::new(script);
        p.hear(&said("welcome back everyone"));
        let heard = said("welcome back everyone | today is a huge one");
        p.hear(&heard);
        assert_eq!(p.at, 1, "a reworded line is not checked off by itself");
        let mine: Vec<Said> = heard[3..].to_vec();
        assert!(p.accept_as_said(&mine));
        assert_eq!(p.lines[1].text, "Today is a huge one.");
        assert_eq!(p.lines[1].take, Some((mine[0].start, mine[4].end)));
        p.remove(9.0);
        assert!(p.finished());
        assert_eq!((p.done(), p.total()), (2, 2));
        let (new, missed) = p.script_with_changes(script);
        assert!(missed.is_empty());
        assert_eq!(new, "# Intro\nWelcome back everyone.\nToday is a huge one.\n# Outro\n");
        // What the Script page then counts matches what was recorded.
        let heard: Vec<String> = "welcome back everyone today is a huge one".split(' ').map(str::to_string).collect();
        let cover = script::coverage(&new, &heard);
        assert!(cover.iter().all(|c| c.missing().count() == 0 && c.redo().count() == 0), "{cover:?}");
    }

    #[test]
    fn a_removed_line_can_be_put_back_and_redone_lines_replace_their_take() {
        let mut p = Prompter::new("One two three four five. Six seven eight nine ten.");
        p.remove(0.0);
        assert_eq!(p.at, 1);
        p.put_back(0);
        assert_eq!(p.total(), 2);
        p.hear(&said("six seven eight nine ten"));
        let first = p.lines[1].take.unwrap();
        p.back(3.0);
        assert_eq!((p.at, p.lines[1].take), (1, None), "back drops the take");
        p.hear(&said("six seven eight nine ten | | | | six seven eight nine ten"));
        assert!(p.lines[1].take.unwrap().0 > first.0, "the newer take replaces the old");
    }

    /// Words as Whisper writes them, punctuation kept.
    fn said_as(text: &str) -> Vec<Said> {
        said(text)
    }

    #[test]
    fn a_clean_rewording_with_the_same_meaning_counts() {
        let line = words("Today we are counting down the ten best Switch games.");
        let heard = said_as("Today we're counting down the best ten Switch games ever made.");
        let got = reworded_take(&line, &heard).expect("same meaning, said cleanly");
        assert_eq!(got.len(), heard.len());
        let mut p = Prompter::new("Today we are counting down the ten best Switch games.");
        assert!(p.hear(&heard).is_empty(), "not word for word");
        assert_eq!(p.hear_reworded(&heard), Some(0));
        assert_eq!(p.lines[0].text, "Today we're counting down the best ten Switch games ever made.");
        // And the Script page agrees once the script has the new words.
        let (new, _) = p.script_with_changes("Today we are counting down the ten best Switch games.");
        let heard: Vec<String> = heard.iter().map(|w| w.text.clone()).collect();
        assert_eq!(script::coverage(&new, &heard)[0].redo().count() + script::coverage(&new, &heard)[0].missing().count(), 0);
    }

    #[test]
    fn words_added_at_the_end_stay_in_the_take_and_the_line() {
        let mut p = Prompter::new("Today we count down the best games. Number ten is Dread.");
        let heard = said("today we count down the best games ever made | number ten is dread");
        assert_eq!(p.hear(&heard), [0, 1]);
        assert_eq!(p.lines[0].take.unwrap().1, heard[8].end, "ever made is not clipped");
        assert_eq!(p.lines[0].text, "Today we count down the best games.", "what was heard never rewrites the script");
        assert_eq!(p.lines[1].text, "Number ten is Dread.");
    }

    /// Speech per 0.02 s frame from (start, end) seconds.
    fn voiced(len: f64, speech: &[(f64, f64)]) -> Vec<bool> {
        (0..(len / 0.02) as usize).map(|i| i as f64 * 0.02).map(|t| speech.iter().any(|(a, b)| t >= *a && t < *b)).collect()
    }

    #[test]
    fn the_last_attempt_at_each_line_is_kept_and_retakes_left_out() {
        // Line 0 said once; line 1 tried, then (after a pause) said again;
        // line 2 has a slip 2 s in, then a restart.
        let v = voiced(30.0, &[(1.0, 3.0), (5.0, 6.5), (9.0, 11.0), (14.0, 15.0), (17.0, 20.0)]);
        let shown = [(0, 0.5), (1, 4.0), (2, 12.5)];
        assert_eq!(keepers(&shown, &v, 0.02), [(0, 1.0, 3.0), (1, 9.0, 11.0), (2, 17.0, 20.0)]);
    }

    #[test]
    fn a_keeper_is_never_clipped_by_pressing_next_early_and_words_join_up() {
        // Pressing → at 2.5 while the line is still being said (until 3.0),
        // with short gaps between words.
        let v = voiced(10.0, &[(1.0, 1.6), (1.8, 2.4), (2.5, 3.0), (5.0, 6.0)]);
        let shown = [(0, 0.5), (1, 2.5)];
        let k = keepers(&shown, &v, 0.02);
        assert_eq!(k[0], (0, 1.0, 3.0));
        assert_eq!(k[1], (1, 5.0, 6.0), "the tail of line 0 is not line 1's");
        // Reading straight on: line 1 starts 0.5 s after line 0's tail.
        let v = voiced(10.0, &[(1.0, 3.0), (3.5, 5.0)]);
        let k = keepers(&[(0, 0.5), (1, 2.5)], &v, 0.02);
        assert_eq!(k, [(0, 1.0, 3.0), (1, 3.5, 5.0)]);
    }

    #[test]
    fn going_back_keeps_the_newest_take_and_silent_lines_have_none() {
        let v = voiced(20.0, &[(1.0, 2.0), (4.0, 5.0), (12.0, 13.5)]);
        // Line 0, line 1, back to line 0 (said again at 12 s), then line 1 with nothing said.
        let shown = [(0, 0.0), (1, 3.0), (0, 11.0), (1, 15.0)];
        assert_eq!(keepers(&shown, &v, 0.02), [(0, 12.0, 13.5)]);
    }

    #[test]
    fn a_broken_or_different_line_is_still_flagged() {
        let line = words("Today we are counting down the ten best Switch games.");
        for (bad, why) in [
            ("Today we are, um, counting down the best ten Switch games.", "filler"),
            ("Today we are counting down the the best ten Switch games.", "a word twice"),
            ("Today we are counting down the best ten Swi- Switch games.", "cut-off word"),
            ("Today we are counting down the best ten", "not a whole sentence"),
            ("Today I want to talk about my favourite pizza.", "different meaning"),
        ] {
            assert!(reworded_take(&line, &said_as(bad)).is_none(), "{why}");
        }
    }

    #[test]
    fn after_a_broken_try_a_clean_reworded_retry_counts_alone() {
        let line = words("At number ten we have Metroid Dread.");
        let heard = said_as("At number ten we got, uh | | Coming in at number ten, it's Metroid Dread.");
        let got = reworded_take(&line, &heard).unwrap();
        assert_eq!(got[0].text, "Coming");
    }

    #[test]
    fn rewrite_finds_a_sentence_across_line_breaks_only_in_its_section() {
        let s = "# A\nSay it.\n# B\nSay\n  it. Then more.";
        assert_eq!(rewrite(s, "B", "Say it.", Some("Shout it!")).unwrap(), "# A\nSay it.\n# B\nShout it! Then more.");
        assert_eq!(rewrite(s, "B", "Say it.", None).unwrap(), "# A\nSay it.\n# B\nThen more.");
        assert_eq!(rewrite("Before.\n# H\nx.", "", "Before.", None).unwrap(), "# H\nx.");
        assert!(rewrite(s, "B", "Not there.", None).is_none());
    }

    #[test]
    fn words_from_a_done_sentence_never_check_off_the_next() {
        // "Here we go" twice: the second sentence needs its own reading.
        let mut p = Prompter::new("Here we go. Here we go.");
        assert_eq!(p.hear(&said("here we go")), [0]);
        assert_eq!(p.at, 1);
        assert_eq!(p.hear(&said("here we go | here we go")), [1]);
    }
}
