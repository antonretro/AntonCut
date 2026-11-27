//! The AI take picker's engine. An AI (Claude, ChatGPT…) reads a recording's
//! words with [`phrases`], decides by meaning which takes to keep (the last
//! full version of each line, rewordings included), and hands back the kept
//! stretches; [`lay_out`] turns them into pieces on the timeline: every cut
//! in the quietest spot near the words' edges (never inside a word), short
//! natural gaps (shortened, never removed), one section's voice after
//! another without overlapping.

/// One word heard: start and end in seconds of the recording, and its text.
pub type Heard = (f64, f64, String);

/// A stretch of speech between pauses longer than `gap` seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Phrase {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// The recording's words grouped into phrases at pauses longer than `gap`.
pub fn phrases(words: &[Heard], gap: f64) -> Vec<Phrase> {
    let mut out: Vec<Phrase> = Vec::new();
    for (s, e, t) in words.iter().filter(|w| w.1 > w.0) {
        match out.last_mut() {
            Some(p) if s - p.end <= gap => {
                p.end = p.end.max(*e);
                p.text.push(' ');
                p.text.push_str(t.trim());
            }
            _ => out.push(Phrase { start: *s, end: *e, text: t.trim().to_string() }),
        }
    }
    out
}

/// A stretch to keep, in seconds of the recording. `join` means it carries
/// on the sentence before it (a short gap) rather than starting a new one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Take {
    pub from: f64,
    pub to: f64,
    pub join: bool,
}

/// A piece to put on the timeline: where it starts in the recording, how
/// long it is, and where it goes, in seconds after its section starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub source_in: f64,
    pub duration: f64,
    pub at: f64,
}

/// Gaps between kept takes, in seconds.
pub const LEAD_IN: f64 = 1.0;
pub const SENTENCE_GAP: f64 = 0.5;
pub const JOIN_GAP: f64 = 0.15;

/// Lays out one section's takes. `peaks` is the recording's loudness,
/// `rate` values a second (see `thumbs::WAVE_RATE`); `words` its words.
pub fn lay_out(takes: &[Take], words: &[Heard], peaks: &[f32], rate: f64, lead_in: f64) -> Vec<Piece> {
    let level = |t: f64| -> f32 {
        let i = (t * rate).round().max(0.0) as usize;
        let (a, b) = (i.saturating_sub(1), (i + 2).min(peaks.len()));
        peaks.get(a..b).map_or(0.0, |s| s.iter().copied().fold(0.0, f32::max))
    };
    // The quietest moment between lo and hi, in 10 ms steps. Of equally
    // quiet moments, the one nearest the word: the latest before a take,
    // the earliest after it, so a pause is shortened, not padded.
    let quietest = |lo: f64, hi: f64, near_end: bool| -> f64 {
        let (mut best, mut at, mut t) = (f32::MAX, lo, lo);
        while t <= hi + 1e-9 {
            let v = level(t);
            if v < best || (near_end && v <= best) {
                best = v;
                at = t;
            }
            t += 0.01;
        }
        at
    };
    let prev_end = |t: f64| words.iter().map(|w| w.1).filter(|e| *e <= t + 1e-3).fold(0.0, f64::max);
    let next_start = |t: f64| words.iter().map(|w| w.0).filter(|s| *s >= t - 1e-3).fold(f64::MAX, f64::min);
    let mut out = Vec::new();
    let (mut at, mut last_src) = (lead_in.max(0.0), -1.0_f64);
    for (i, take) in takes.iter().enumerate() {
        if take.to <= take.from {
            continue;
        }
        let lo = prev_end(take.from).max(take.from - 0.35).max(last_src + 0.01).max(0.0);
        let a = quietest(lo.min(take.from), take.from + 0.02, true);
        let hi = next_start(take.to + 0.01).min(take.to + 0.35);
        let b = quietest(take.to - 0.05, hi.max(take.to - 0.05), false);
        if b <= a {
            continue;
        }
        if i > 0 && !out.is_empty() {
            at += if take.join { JOIN_GAP } else { SENTENCE_GAP };
        }
        out.push(Piece { source_in: a, duration: b - a, at });
        at += b - a;
        last_src = b;
    }
    out
}

/// Where a section's voice ends, in seconds after the section starts.
pub fn end_of(pieces: &[Piece]) -> f64 {
    pieces.last().map_or(0.0, |p| p.at + p.duration)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(spec: &[(f64, f64, &str)]) -> Vec<Heard> {
        spec.iter().map(|(s, e, t)| (*s, *e, t.to_string())).collect()
    }

    #[test]
    fn words_group_into_phrases_at_pauses() {
        let w = heard(&[(0.0, 0.3, "Hello"), (0.35, 0.6, "there."), (2.0, 2.4, "Again.")]);
        let p = phrases(&w, 0.45);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].text, "Hello there.");
        assert_eq!((p[1].start, p[1].end), (2.0, 2.4));
    }

    #[test]
    fn takes_land_in_silence_with_natural_gaps() {
        // 50 values a second: loud while a word is said, silent between.
        let w = heard(&[(1.0, 1.5, "One"), (3.0, 3.6, "two"), (5.0, 5.4, "three")]);
        let mut peaks = vec![0.0_f32; 400];
        for (s, e, _) in &w {
            for i in ((s * 50.0) as usize)..((e * 50.0) as usize) {
                peaks[i] = 0.8;
            }
        }
        let takes = [Take { from: 1.0, to: 1.5, join: false }, Take { from: 5.0, to: 5.4, join: false }];
        let p = lay_out(&takes, &w, &peaks, 50.0, LEAD_IN);
        assert_eq!(p.len(), 2);
        // Never inside a word: the cut points are quiet.
        for piece in &p {
            assert!(piece.source_in <= 1.0 || (piece.source_in >= 4.6 && piece.source_in <= 5.0), "{piece:?}");
            let end = piece.source_in + piece.duration;
            assert!(end >= 1.5 && end <= 1.9 || end >= 5.4 && end <= 5.8, "{piece:?}");
        }
        // First starts after the lead-in; the second after a sentence gap, no overlap.
        assert!((p[0].at - LEAD_IN).abs() < 1e-9);
        assert!((p[1].at - (p[0].at + p[0].duration + SENTENCE_GAP)).abs() < 1e-9);
    }
}
