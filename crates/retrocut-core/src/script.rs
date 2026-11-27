//! Finding where each part of a script was said in the recordings, so its
//! headings can become chapter markers on the timeline.
//!
//! A script is plain text: lines starting with `#` (any number of them) are
//! headings, and anything in [square brackets] is a note, not read aloud.

/// How many words from the start of a section are looked for.
const LOOK_FOR: usize = 5;
/// The share of those words that must match, in order, for a place to count:
/// enough to survive a slip or a misheard word.
const MUST_MATCH: f64 = 0.6;

/// Lower-case letters and digits only, so punctuation and case never matter.
pub fn plain(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The script as (heading, the words read aloud under it). Text before the
/// first heading has an empty heading.
pub fn sections(script: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = vec![(String::new(), Vec::new())];
    let mut note = 0_u32;
    for line in script.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            out.push((trimmed.trim_start_matches('#').trim().to_string(), Vec::new()));
            continue;
        }
        for word in line.split_whitespace() {
            let outside = note == 0 && !word.starts_with('[');
            note += word.matches('[').count() as u32;
            note = note.saturating_sub(word.matches(']').count() as u32);
            let w = plain(word);
            if outside && !w.is_empty() {
                if let Some(last) = out.last_mut() {
                    last.1.push(w);
                }
            }
        }
    }
    out
}

/// Where each heading's section starts in `said`: the words heard on the
/// timeline, in order, as (word, timeline seconds). Returns (heading,
/// seconds) for every heading found, in script order; a section that was
/// never said (or was cut) is left out. Each one is looked for after the
/// last one found, so a repeated phrase can't send a heading backwards.
pub fn heading_times(script: &str, said: &[(String, f64)]) -> Vec<(String, f64)> {
    let heard: Vec<String> = said.iter().map(|(w, _)| plain(w)).collect();
    let mut from = 0;
    let mut out = Vec::new();
    for (heading, words) in sections(script) {
        if heading.is_empty() || words.is_empty() {
            continue;
        }
        let want = &words[..words.len().min(LOOK_FOR)];
        let need = ((want.len() as f64) * MUST_MATCH).ceil() as usize;
        let found = (from..heard.len()).find(|&i| {
            // The first word must match, so the marker lands on the start.
            heard[i] == want[0] && want.iter().enumerate().filter(|(j, w)| heard.get(i + j) == Some(w)).count() >= need
        });
        if let Some(i) = found {
            out.push((heading, said[i].1));
            from = i + 1;
        }
    }
    out
}

/// One sentence of the script and how well it was recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    /// Found in the recording (most of its words, in order).
    pub said: bool,
    /// Share of its words heard in the best take, 0 to 1.
    pub matched: f32,
    /// Words dropped or changed in the best take, as written in the script.
    pub missed: Vec<String>,
}

impl Line {
    /// Said, but badly: words were dropped or changed in every take.
    pub fn redo(&self) -> bool {
        self.said && !self.missed.is_empty() && (self.text.split_whitespace().count() <= 4 || self.matched < GOOD_TAKE)
    }
}

/// A take this good (share of the words heard) never needs redoing.
const GOOD_TAKE: f32 = 0.9;

/// What of one section has been recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct Coverage {
    pub heading: String,
    pub lines: Vec<Line>,
}

impl Coverage {
    pub fn missing(&self) -> impl Iterator<Item = &Line> {
        self.lines.iter().filter(|l| !l.said)
    }

    /// Lines that were recorded, but badly enough to say again.
    pub fn redo(&self) -> impl Iterator<Item = &Line> {
        self.lines.iter().filter(|l| l.redo())
    }
}

/// The script's text with [notes] taken out.
fn without_notes(text: &str) -> String {
    let mut depth = 0_u32;
    text.chars()
        .filter(|c| {
            match c {
                '[' => depth += 1,
                ']' => {
                    depth = depth.saturating_sub(1);
                    return false;
                }
                _ => {}
            }
            depth == 0
        })
        .collect()
}

/// Split read-aloud text into sentences.
fn sentences(text: &str) -> Vec<String> {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = flat.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        cur.push(*c);
        let end = matches!(c, '.' | '!' | '?') && chars.get(i + 1).is_none_or(|n| *n == ' ') && !keeps_going(&chars[..=i], chars.get(i + 2));
        if end {
            out.push(cur.trim().to_string());
            cur.clear();
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out.retain(|s| s.split_whitespace().any(|w| !plain(w).is_empty()));
    out
}

/// A full stop that doesn't end the sentence: after a short word like "Mr."
/// or "vs.", after a single letter ("J. K."), or an ellipsis ("Wait... what")
/// when the next word starts small. `done` ends at the mark; `next` is the
/// character after the space.
fn keeps_going(done: &[char], next: Option<&char>) -> bool {
    const SHORT: [&str; 18] = ["mr", "mrs", "ms", "dr", "st", "vs", "no", "vol", "ep", "pt", "jr", "sr", "etc", "eg", "ie", "approx", "ft", "feat"];
    if *done.last().unwrap_or(&' ') != '.' {
        return false;
    }
    let word: String = done.iter().rev().skip(1).take_while(|c| !c.is_whitespace()).collect::<Vec<_>>().into_iter().rev().collect();
    let bare: String = word.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let small_next = next.is_some_and(|n| n.is_lowercase() || n.is_ascii_digit());
    if word.ends_with("..") {
        return small_next;
    }
    if bare == "no" {
        return next.is_some_and(|n| n.is_ascii_digit());
    }
    SHORT.contains(&bare.as_str()) || (bare.chars().count() == 1 && bare.chars().all(char::is_alphabetic) && next.is_some_and(|n| n.is_uppercase()))
}

/// A number written as digits, as speech-to-text may write it out.
fn number_word(w: &str) -> Option<&'static str> {
    const SMALL: [&str; 21] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen", "twenty"];
    match w.parse::<usize>().ok()? {
        n if n <= 20 => Some(SMALL[n]),
        30 => Some("thirty"),
        40 => Some("forty"),
        50 => Some("fifty"),
        100 => Some("hundred"),
        _ => None,
    }
}

/// Letters to change to turn `a` into `b`.
fn edits(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut prev = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let cur = row[j];
            row[j] = (prev + usize::from(a[i - 1] != b[j - 1])).min(row[j] + 1).min(row[j - 1] + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// The same word, allowing for how speech-to-text writes it: "10" is
/// "ten", and a long name may be spelt a little differently.
pub fn same(a: &str, b: &str) -> bool {
    a == b || number_word(a) == Some(b) || number_word(b) == Some(a) || (a.len().min(b.len()) >= 6 && edits(a, b) <= 2)
}

/// The best take of a sentence in `heard`: the share of its words heard
/// there in order, and which ones were not. A slip, a misheard word or an
/// ad-lib in between still counts as said.
pub fn best_take(words: &[String], heard: &[String]) -> (f32, Vec<usize>) {
    if words.is_empty() {
        return (1.0, Vec::new());
    }
    let reach = words.len() * 2 + 2;
    let mut best = (0.0_f32, (0..words.len()).collect::<Vec<_>>());
    for i in (0..heard.len()).filter(|&i| words.iter().take(3).any(|w| same(w, &heard[i]))) {
        let mut j = 0;
        let mut hit = vec![false; words.len()];
        for h in heard.iter().skip(i).take(reach) {
            if let Some(k) = words[j..].iter().position(|w| same(w, h)) {
                hit[j + k] = true;
                j += k + 1;
                if j >= words.len() {
                    break;
                }
            }
        }
        let got = hit.iter().filter(|h| **h).count() as f32 / words.len() as f32;
        if got > best.0 {
            best = (got, hit.iter().enumerate().filter(|(_, h)| !**h).map(|(k, _)| k).collect());
            if got >= 1.0 {
                break;
            }
        }
    }
    best
}

/// The script as it is read aloud: (heading, sentences) per section, with
/// [notes] left out. Text before the first heading has an empty heading
/// and is left out when there is none. These are the lines `coverage`
/// checks, so a teleprompter showing them asks for exactly the same.
pub fn read_aloud(script: &str) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut body = String::new();
    let mut flush = |heading: &str, body: &str| {
        let lines = sentences(&without_notes(body));
        if !lines.is_empty() || !heading.is_empty() {
            out.push((heading.to_string(), lines));
        }
    };
    for line in script.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            flush(&heading, &body);
            heading = trimmed.trim_start_matches('#').trim().to_string();
            body.clear();
        } else {
            body.push_str(line);
            body.push('\n');
        }
    }
    flush(&heading, &body);
    out
}

/// For every section of the script, which sentences were recorded and
/// which are still missing or need saying again. `heard` is every word
/// heard in the recordings, in order. Sections can be recorded in any order.
pub fn coverage(script: &str, heard: &[String]) -> Vec<Coverage> {
    let heard: Vec<String> = heard.iter().map(|w| plain(w)).filter(|w| !w.is_empty()).collect();
    read_aloud(script)
        .into_iter()
        .map(|(heading, lines)| Coverage {
            heading,
            lines: lines
                .into_iter()
                .map(|text| {
                    let shown: Vec<&str> = text.split_whitespace().filter(|w| !plain(w).is_empty()).collect();
                    let words: Vec<String> = shown.iter().map(|w| plain(w)).collect();
                    let (matched, missed) = best_take(&words, &heard);
                    let need = if words.len() <= 2 { 1.0 } else { MUST_MATCH as f32 };
                    let missed = missed.into_iter().map(|k| shown[k].trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect();
                    Line { said: matched >= need - 1e-6, matched, missed, text }
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn short_words_and_ellipses_do_not_end_a_sentence() {
        assert_eq!(super::sentences("Mr. Mario beats Dr. Wily vs. Sonic. Next one."), vec!["Mr. Mario beats Dr. Wily vs. Sonic.", "Next one."]);
        assert_eq!(super::sentences("Wait... what is this? It's No. 1 on the list."), vec!["Wait... what is this?", "It's No. 1 on the list."]);
        assert_eq!(super::sentences("I said no. Then I left."), vec!["I said no.", "Then I left."]);
        assert_eq!(super::sentences("And then... Silence."), vec!["And then...", "Silence."]);
    }

    use super::*;

    fn heard(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn coverage_finds_unrecorded_sections_and_lines() {
        let script = "# Intro\nWelcome back everyone. Today is a big one!\n# 10. Dread\n[CLIP] Metroid Dread is a 2D action game. The bosses are hard.\n# Outro\nThanks for watching.";
        // The intro was recorded, Dread only half (a slip in it), the outro not at all.
        let c = coverage(script, &heard("welcome back everyone today is a big one um metroid dread is a 2d action games"));
        assert_eq!(c.iter().map(|s| s.heading.as_str()).collect::<Vec<_>>(), ["Intro", "10. Dread", "Outro"]);
        assert!(c[0].lines.iter().all(|l| l.said));
        assert_eq!(c[1].missing().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["The bosses are hard."]);
        assert_eq!(c[2].missing().count(), 1);
        // Notes are never asked for.
        assert!(c[1].lines.iter().all(|l| !l.text.contains("CLIP")));
    }

    #[test]
    fn a_line_with_dropped_words_needs_redoing_until_a_good_retake() {
        let script = "# A
The bosses in the game are equally impressive and very hard.";
        let bad = "the bosses in the game are impressive and hard";
        let c = coverage(script, &heard(bad));
        assert!(c[0].lines[0].said);
        assert_eq!(c[0].redo().map(|l| l.missed.clone()).collect::<Vec<_>>(), [vec!["equally".to_string(), "very".to_string()]]);
        let retake = format!("{bad} sorry the bosses in the game are equally impressive and very hard");
        assert_eq!(coverage(script, &heard(&retake))[0].redo().count(), 0, "the good retake clears it");
    }

    #[test]
    fn numbers_and_misspelt_names_are_not_redos() {
        let script = "# A
At number ten is Xenoblade Chronicles.";
        let c = coverage(script, &heard("at number 10 is zenoblade chronicles"));
        assert!(c[0].lines[0].said && c[0].redo().count() == 0);
    }

    #[test]
    fn sections_recorded_out_of_order_still_count() {
        let script = "# A\nFirst part goes here.\n# B\nSecond part comes next.";
        let c = coverage(script, &heard("second part comes next first part goes here"));
        assert!(c.iter().all(|s| s.missing().count() == 0));
    }

    fn said(text: &str, gap: f64) -> Vec<(String, f64)> {
        text.split_whitespace().enumerate().map(|(i, w)| (w.to_string(), i as f64 * gap)).collect()
    }

    #[test]
    fn headings_land_where_their_first_words_were_said() {
        let script = "Hey everyone, welcome back.\n# Number 10\nAt number ten [SHOW CLIP] we have Kirby.\n## Number 9\nNumber nine is Zelda!";
        let words = said("hey everyone welcome back at number ten we have kirby number nine is zelda", 0.5);
        let found = heading_times(script, &words);
        assert_eq!(found, [("Number 10".to_string(), 2.0), ("Number 9".to_string(), 5.0)]);
    }

    #[test]
    fn a_misheard_word_still_matches_but_unsaid_sections_are_left_out() {
        // "ten" was heard as "then"; the "Outro" section was never recorded.
        let script = "# Ten\nAt number ten we have Kirby\n# Outro\nThanks for watching see you";
        let words = said("so at number then we have kirby", 1.0);
        assert_eq!(heading_times(script, &words), [("Ten".to_string(), 1.0)]);
    }

    #[test]
    fn a_repeated_phrase_never_sends_a_heading_backwards() {
        let script = "# One\nHere we go again\n# Two\nHere we go again";
        let words = said("here we go again and here we go again", 1.0);
        assert_eq!(heading_times(script, &words), [("One".to_string(), 0.0), ("Two".to_string(), 5.0)]);
    }

    #[test]
    fn notes_and_punctuation_are_ignored() {
        let s = sections("Intro text.\n# A\n[CUT TO: wide] Hello, world!");
        assert_eq!(s[1], ("A".to_string(), vec!["hello".to_string(), "world".to_string()]));
    }
}
