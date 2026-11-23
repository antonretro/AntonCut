//! Shorts from any video: the liveliest stretch of a recording, by its
//! sound. Every place the sound jumps (a hit, a shout, a laugh, the music
//! kicking in) counts, and so does being loud at all; the window of the
//! wanted length with the most of both wins. It then starts in the quiet
//! just before, so it doesn't open in the middle of a word. When the sound
//! events model is here, the moments it hears as laughing, cheering,
//! shouting or an explosion count extra (`best_window_with_events`).

use crate::multicam::onsets;
use crate::time::Time;
use crate::timeline::{ClipId, EditError};

/// Where (seconds into `levels`, which has `rate` levels a second) the
/// liveliest `want_secs` start. None when the recording is shorter.
pub fn best_window(levels: &[f32], rate: f32, want_secs: f32) -> Option<f64> {
    best_window_with_events(levels, rate, want_secs, &[], 1.0)
}

/// Like `best_window`, with how much each moment sounds like a big one
/// (0..1, one value every `hop` seconds, from the same start) counting extra.
pub fn best_window_with_events(levels: &[f32], rate: f32, want_secs: f32, events: &[f32], hop: f32) -> Option<f64> {
    let want = (want_secs * rate) as usize;
    if want == 0 || levels.len() < want {
        return None;
    }
    let on = onsets(levels, rate);
    let peak = levels.iter().copied().fold(0.0f32, f32::max).max(1e-6);
    // Per step: sound jumps, plus a little for loudness.
    // Big moments, against the clip's biggest; faint guesses don't count.
    const FLOOR: f32 = 0.03;
    let top = events.iter().copied().fold(0.0f32, f32::max);
    let event_at = |i: usize| -> f64 {
        if top <= FLOOR || hop <= 0.0 {
            return 0.0;
        }
        let e = events.get((i as f32 / rate / hop) as usize).copied().unwrap_or(0.0);
        (1.5 * ((e - FLOOR).max(0.0) / (top - FLOOR))) as f64
    };
    let score: Vec<f64> = on.iter().zip(levels).enumerate().map(|(i, (o, l))| *o as f64 + 0.3 * (*l / peak) as f64 + event_at(i)).collect();
    let mut sum: f64 = score[..want].iter().sum();
    let (mut best, mut best_sum) = (0usize, sum);
    for i in want..score.len() {
        sum += score[i] - score[i - want];
        if sum > best_sum {
            (best, best_sum) = (i + 1 - want, sum);
        }
    }
    // Start in the quietest moment from a second before to half a second in.
    let lo = best.saturating_sub(rate as usize);
    let hi = (best + (rate * 0.5) as usize).min(levels.len() - want);
    let start = (lo..=hi).min_by(|a, b| levels[*a].total_cmp(&levels[*b])).unwrap_or(best);
    Some(start as f64 / rate as f64)
}

// ---- Three Shorts from a finished video --------------------------------

/// A Short is at most this long (YouTube's limit is 60 s).
pub const MAX_SECS: f64 = 58.0;
/// The length aimed for when a section is longer than a Short.
pub const WANT_SECS: f64 = 45.0;
/// Shorter than this is no Short.
pub const MIN_SECS: f64 = 15.0;

/// One Short to make: a stretch of the finished video.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub start: f64,
    pub end: f64,
    /// What it is about: the section's name, or where it starts.
    pub name: String,
    /// Why it was picked, in words.
    pub why: String,
}

/// Sections that don't stand on their own as a Short.
fn skip_section(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    n.starts_with("sponsor")
        || n.starts_with("intro")
        || n.starts_with("outro")
        || n.starts_with("honorable")
        || n.starts_with("honourable")
        || ["end", "ending", "end card", "conclusion", "section", "subscribe"].contains(&n.as_str())
}

/// The rank in a list section's name: "#3 Odyssey", "3. Odyssey", "No. 3".
pub fn rank(name: &str) -> Option<u32> {
    let n = name.trim();
    let n = n.strip_prefix('#').or_else(|| n.strip_prefix("No.")).unwrap_or(n).trim_start();
    let digits: String = n.chars().take_while(|c| c.is_ascii_digit()).collect();
    let rest = &n[digits.len()..];
    if digits.is_empty() || !(rest.is_empty() || rest.starts_with([' ', '.', ':', ')', '-'])) {
        return None;
    }
    digits.parse().ok()
}

/// Where to end a stretch that starts at `start`: just after the last word
/// that ends before `limit` with a pause after it, so no word is cut. With
/// no words heard there, `limit` itself.
fn end_in_pause(words: &[(f64, f64)], start: f64, limit: f64) -> f64 {
    let inside: Vec<usize> = (0..words.len()).filter(|&i| words[i].0 >= start - 0.05 && words[i].1 <= limit).collect();
    let next_start = |i: usize| words.get(i + 1).map_or(f64::INFINITY, |w| w.0);
    // A real pause (a breath between sentences) first, then any gap at all.
    for gap in [0.35, 0.0] {
        if let Some(&i) = inside.iter().rev().find(|&&i| words[i].1 >= start + MIN_SECS && next_start(i) - words[i].1 > gap) {
            return (words[i].1 + 0.25).min(next_start(i) - 0.05).min(limit).max(words[i].1);
        }
    }
    // No pause found: stop at the limit, or before a word said across it.
    match words.iter().find(|w| w.0 < limit && w.1 > limit) {
        Some(w) => w.0.max(start + 1.0),
        None => limit,
    }
}

/// Up to `count` Shorts from a finished video. `sections` are the
/// timeline's sections in order (name, start, end), `words` the words heard
/// (start, end), all in seconds, `total` its length.
///
/// A list video gives its top-ranked entries (#1, #2, #3), each from its
/// start; other videos their sections with the most said. Intro, outro,
/// sponsor and honourable mentions are left out. Without sections: the
/// stretches with the most talk, each from the start of a sentence; with no
/// talk either, places spread through the video. Each ends in a pause.
pub fn pick(sections: &[(String, f64, f64)], words: &[(f64, f64)], total: f64, count: usize) -> Vec<Pick> {
    let talk = |a: f64, b: f64| words.iter().filter(|w| w.0 >= a && w.1 <= b).count();
    let mut out: Vec<Pick> = Vec::new();
    let usable: Vec<&(String, f64, f64)> = sections.iter().filter(|(n, a, b)| !skip_section(n) && b - a >= MIN_SECS).collect();
    if !usable.is_empty() {
        let mut scored: Vec<(f64, &(String, f64, f64), String)> = usable
            .iter()
            .map(|s| match rank(&s.0) {
                Some(r) => (1000.0 - r as f64, *s, format!("number {r} on the list")),
                None => {
                    let n = talk(s.1, s.1 + WANT_SECS);
                    (n as f64, *s, format!("{n} words said in its first {WANT_SECS:.0} s"))
                }
            })
            .collect();
        scored.sort_by(|x, y| y.0.total_cmp(&x.0));
        for (_, (name, a, b), why) in scored.into_iter().take(count) {
            let limit = if b - a <= MAX_SECS { *b } else { a + WANT_SECS };
            let end = end_in_pause(words, *a, limit).min(*b);
            out.push(Pick { start: *a, end, name: name.trim().to_string(), why: format!("{why}, from the start of its section") });
        }
        return out;
    }
    if total < MIN_SECS {
        return out;
    }
    // Sentence starts: the first word, and every word after a pause.
    let starts: Vec<f64> = (0..words.len())
        .filter(|&i| i == 0 || words[i].0 - words[i - 1].1 >= 0.6)
        .map(|i| if i == 0 { (words[i].0 - 0.3).max(0.0) } else { (words[i].0 - 0.3).max(words[i - 1].1) })
        .collect();
    let clock = |a: f64| format!("{}:{:02}", (a / 60.0) as u64, (a % 60.0) as u64);
    if starts.is_empty() {
        let len = WANT_SECS.min(total);
        for k in 0..count {
            let a = ((0.1 + 0.3 * k as f64) * total).min(total - len).max(0.0);
            if out.iter().all(|p| a >= p.end || a + len <= p.start) {
                out.push(Pick { start: a, end: a + len, name: format!("From {}", clock(a)), why: "nothing said to go by: spread through the video".into() });
            }
        }
        return out;
    }
    let mut cands: Vec<(usize, f64)> = starts.iter().map(|&a| (talk(a, a + WANT_SECS), a)).collect();
    cands.sort_by(|x, y| y.0.cmp(&x.0).then(x.1.total_cmp(&y.1)));
    for (n, a) in cands {
        if out.len() >= count {
            break;
        }
        let end = end_in_pause(words, a, (a + WANT_SECS).min(total));
        if end - a < MIN_SECS || out.iter().any(|p| a < p.end && end > p.start) {
            continue;
        }
        out.push(Pick { start: a, end, name: format!("From {}", clock(a)), why: format!("{n} words said: the busiest talk") });
    }
    out
}

impl crate::timeline::Timeline {
    /// Keep only what plays from `a` to `b`, moved to the start: clips are
    /// cut at both ends, titles shortened to fit, sections and markers kept
    /// where they fall inside. For making a Short from a finished video.
    pub fn keep_range(&mut self, a: Time, b: Time) -> Result<(), EditError> {
        let story = self.storyline_duration();
        let b = b.min(story);
        if b <= a {
            return Err(EditError::NothingThere);
        }
        // Cut everything at both ends (a cut on an edge is fine).
        for t in [a, b] {
            let ids: Vec<ClipId> = self.connected.iter().map(|c| c.id).collect();
            for id in ids {
                self.split_connected_at(id, t).ok();
            }
            if t > Time::ZERO && t < story {
                self.split_at(t).ok();
            }
        }
        let eps = Time::from_secs(0.001);
        let spans = self.spans();
        let inside: Vec<_> = spans.iter().filter(|s| s.start + eps >= a && s.end <= b + eps).copied().collect();
        if inside.is_empty() {
            return Err(EditError::NothingThere);
        }
        // The kept main-track clip under a time, and the time from its start.
        let place = |at: Time| -> (ClipId, Time) {
            let s = inside.iter().rev().find(|s| s.start <= at + eps).unwrap_or(&inside[0]);
            (s.id, (at - s.start).max(Time::ZERO))
        };
        let starts: Vec<Option<Time>> = self.connected.iter().map(|c| self.connected_start(c)).collect();
        let mut kept = Vec::new();
        for (mut c, start) in std::mem::take(&mut self.connected).into_iter().zip(starts) {
            let Some(s) = start else { continue };
            if s + eps >= a && s + c.duration <= b + eps && c.duration > Time::ZERO {
                (c.anchor, c.offset) = place(s);
                kept.push(c);
            }
        }
        self.connected = kept;
        // Titles and avatars: shortened to the stretch, gone when outside it.
        let title_starts: Vec<Option<Time>> = self.titles.iter().map(|t| self.title_start(t)).collect();
        let mut titles = Vec::new();
        for (mut t, start) in std::mem::take(&mut self.titles).into_iter().zip(title_starts) {
            let Some(s) = start else { continue };
            let (from, to) = (s.max(a), (s + t.duration).min(b));
            if to - from >= Time::from_secs(0.5) {
                (t.anchor, t.offset) = place(from);
                t.duration = to - from;
                titles.push(t);
            }
        }
        self.titles = titles;
        let avatar_starts: Vec<Option<Time>> = self.avatars.iter().map(|v| self.avatar_start(v)).collect();
        let mut avatars = Vec::new();
        for (mut v, start) in std::mem::take(&mut self.avatars).into_iter().zip(avatar_starts) {
            let Some(s) = start else { continue };
            let (from, to) = (s.max(a), (s + v.duration).min(b));
            if to - from >= Time::from_secs(0.5) {
                (v.anchor, v.offset) = place(from);
                v.duration = to - from;
                avatars.push(v);
            }
        }
        self.avatars = avatars;
        let keep: Vec<ClipId> = inside.iter().map(|s| s.id).collect();
        self.clips.retain(|c| keep.contains(&c.id));
        for g in &mut self.groups {
            g.clips.retain(|c| keep.contains(c));
        }
        self.groups.retain(|g| !g.clips.is_empty());
        let alive: Vec<u64> = keep.iter().copied().chain(self.connected.iter().map(|c| c.id)).chain(self.titles.iter().map(|t| t.id)).collect();
        self.transitions.retain(|t| alive.contains(&t.after));
        for l in &mut self.link_groups {
            l.retain(|id| alive.contains(id));
        }
        self.link_groups.retain(|l| l.len() > 1);
        self.preset_links.retain(|id, _| alive.contains(id));
        self.markers.retain(|m| m.at + eps >= a && m.at < b);
        for m in &mut self.markers {
            m.at = (m.at - a).max(Time::ZERO);
        }
        self.export_end = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_busy_stretch_and_starts_in_a_quiet_moment() {
        let rate = 50.0;
        // 5 minutes of quiet talk, with 40 s of action from 3:20.
        let levels: Vec<f32> = (0..15000)
            .map(|i| {
                let t = i as f32 / rate;
                let base = 0.05 + 0.02 * (t * 3.0).sin().abs();
                if (200.0..240.0).contains(&t) && (t * 2.0).fract() < 0.15 {
                    0.9
                } else {
                    base
                }
            })
            .collect();
        let start = best_window(&levels, rate, 40.0).unwrap();
        assert!((start - 200.0).abs() < 1.5, "{start}");
        let i = (start * rate as f64) as usize;
        assert!(levels[i] < 0.5, "starts in a quiet moment");
    }

    #[test]
    fn heard_laughs_and_cheers_win_over_plain_noise() {
        let rate = 50.0;
        // Steady noise all the way through: the sound alone can't choose.
        let levels: Vec<f32> = (0..15000).map(|i| 0.3 + 0.05 * ((i as f32 * 0.37).sin())).collect();
        // Laughing and cheering heard from 2:00 to 2:40.
        let hop = 0.48;
        let events: Vec<f32> = (0..(300.0 / hop) as usize).map(|k| if (120.0..160.0).contains(&(k as f32 * hop)) { 0.4 } else { 0.01 }).collect();
        let start = best_window_with_events(&levels, rate, 40.0, &events, hop).unwrap();
        assert!((start - 120.0).abs() < 1.5, "{start}");
    }

    fn sections() -> Vec<(String, f64, f64)> {
        let names = ["Intro", "#10 Metroid Dread", "#3 Tears of the Kingdom", "Sponsor: JPFans", "#2 Odyssey", "Honorable Mentions", "#1 Breath of the Wild", "Outro"];
        names.iter().enumerate().map(|(i, n)| (n.to_string(), i as f64 * 100.0, i as f64 * 100.0 + 100.0)).collect()
    }

    #[test]
    fn a_list_video_gives_its_top_three() {
        // Talk all the way: a word every 0.5 s, a breath every 10 s.
        let words: Vec<(f64, f64)> = (0..1600).filter(|i| i % 20 != 19).map(|i| (i as f64 * 0.5, i as f64 * 0.5 + 0.4)).collect();
        let p = pick(&sections(), &words, 800.0, 3);
        assert_eq!(p.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["#1 Breath of the Wild", "#2 Odyssey", "#3 Tears of the Kingdom"]);
        for x in &p {
            let len = x.end - x.start;
            assert!((MIN_SECS..=MAX_SECS).contains(&len), "{x:?}");
            // Ends in the breath after a word, never inside one.
            assert!(!words.iter().any(|w| w.0 < x.end && w.1 > x.end), "{x:?}");
        }
        assert_eq!(rank("#10 Metroid Dread"), Some(10));
        assert_eq!(rank("3. Odyssey"), Some(3));
        assert_eq!(rank("3DS buying guide"), None);
    }

    #[test]
    fn without_sections_the_busiest_talk_wins() {
        let mut words: Vec<(f64, f64)> = Vec::new();
        // Sparse talk, then a busy minute from 200 s.
        for i in 0..60 {
            words.push((i as f64 * 3.0, i as f64 * 3.0 + 0.4));
        }
        for i in 0..150 {
            let t = 200.0 + i as f64 * 0.4;
            words.push((t, t + 0.3));
        }
        let p = pick(&[], &words, 300.0, 3);
        assert!(!p.is_empty());
        assert!(p[0].start >= 199.0 && p[0].start <= 201.0, "{:?}", p[0]);
        assert_eq!(pick(&[], &[], 600.0, 3).len(), 3);
    }

    #[test]
    fn keep_range_keeps_only_that_stretch() {
        use crate::timeline::Timeline;
        let s = Time::from_secs;
        let mut t = Timeline::default();
        let a = t.append(1, "a", s(0.0), s(60.0), s(100.0)).unwrap();
        let b = t.append(2, "b", s(0.0), s(60.0), s(100.0)).unwrap();
        t.make_group("#2 Odyssey", &[b]).unwrap();
        // Voice from 50 s to 90 s, hanging off the first clip.
        t.connect(a, s(50.0), 3, "voice", s(0.0), s(40.0), -2).unwrap();
        t.keep_range(s(55.0), s(85.0)).unwrap();
        assert_eq!(t.storyline_duration(), s(30.0));
        assert_eq!(t.clips[0].source_in, s(55.0));
        assert_eq!(t.clips[1].source_in, s(0.0));
        let v = &t.connected[0];
        assert_eq!((t.connected_start(v), v.duration, v.source_in), (Some(s(0.0)), s(30.0), s(5.0)));
        assert_eq!(t.groups_in_order()[0].1.start, s(5.0));
    }

    #[test]
    fn too_short_has_no_window() {
        assert_eq!(best_window(&[0.1; 100], 50.0, 45.0), None);
    }
}
