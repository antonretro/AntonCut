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
fn plain(word: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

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
