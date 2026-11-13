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

use crate::project::Project;
use crate::timeline::ClipId;
use serde::{Deserialize, Serialize};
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

/// Something the export would get wrong, found without rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// Timeline seconds, to jump to it.
    pub at: f64,
    pub text: String,
    /// Red rather than amber: the video would come out visibly broken.
    pub serious: bool,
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

/// Things that would go wrong in the export, found without rendering.
/// `exists` says whether a file is on disk, so tests need no real files.
pub fn problems(project: &Project, exists: &dyn Fn(&Path) -> bool) -> Vec<Problem> {
    let tl = &project.timeline;
    if tl.clips.is_empty() {
        return vec![Problem { at: 0.0, text: "The timeline is empty.".into(), serious: true }];
    }
    let total = tl.storyline_duration();
    let offline = |media| project.media(media).is_none_or(|m| !exists(&m.path));
    let mut out = Vec::new();
    for s in tl.spans() {
        let c = &tl.clips[s.index];
        if offline(c.media) {
            out.push(Problem { at: s.start.secs(), text: format!("Media offline: {} would show as a red card.", quoted(&c.name)), serious: true });
        }
    }
    for c in &tl.connected {
        let Some(start) = tl.connected_start(c) else { continue };
        if offline(c.media) {
            out.push(Problem { at: start.secs(), text: format!("Media offline: {} would show as a red card.", quoted(&c.name)), serious: true });
        }
        if start + c.duration > total {
            out.push(Problem { at: start.secs(), text: format!("{} runs past the end of the video and will be cut short.", quoted(&c.name)), serious: false });
        }
    }
    for t in &tl.titles {
        let Some(start) = tl.title_start(t) else { continue };
        if start + t.duration > total {
            let text = t.text.lines().next().unwrap_or_default();
            out.push(Problem { at: start.secs(), text: format!("The title {} runs past the end of the video and will be cut short.", quoted(text)), serious: false });
        }
    }
    if project.captions.show {
        let has_words = |media| project.transcripts.get(&media).is_some_and(|w| !w.is_empty());
        if !project.transcripts.values().any(|w| !w.is_empty()) {
            out.push(Problem { at: 0.0, text: "Captions are on, but nothing has been transcribed yet.".into(), serious: false });
        } else {
            // Voice clean-up marks a clip as speech; one with no words gets no captions.
            for s in tl.spans() {
                let c = &tl.clips[s.index];
                if c.sound.voice && !c.sound.mute && !has_words(c.media) {
                    out.push(Problem { at: s.start.secs(), text: format!("{} is speech with no transcript, so it has no captions.", quoted(&c.name)), serious: false });
                }
            }
            for c in tl.connected.iter().filter(|c| c.sound.voice && !c.sound.mute && !has_words(c.media)) {
                if let Some(start) = tl.connected_start(c) {
                    out.push(Problem { at: start.secs(), text: format!("{} is speech with no transcript, so it has no captions.", quoted(&c.name)), serious: false });
                }
            }
        }
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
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

    #[test]
    fn missing_files_are_reported_as_media_offline() {
        let (mut p, [_, _, c]) = three();
        p.timeline.connect(c, s(0.0), p.media[0].id, "overlay", s(0.0), s(1.0), 1).unwrap();
        let found = problems(&p, &|path| path != Path::new("a.mp4"));
        let offline: Vec<_> = found.iter().filter(|x| x.text.starts_with("Media offline")).map(|x| x.at).collect();
        assert_eq!(offline, [0.0, 6.0]);
        assert!(found.iter().all(|x| x.serious));
        assert!(problems(&p, &|_| true).is_empty());
    }

    #[test]
    fn things_running_past_the_end_are_reported() {
        let (mut p, [_, _, c]) = three();
        p.timeline.connect(c, s(5.0), p.media[0].id, "music", s(0.0), s(3.0), -1).unwrap();
        p.timeline.add_title(s(11.0), s(4.0), "The end", TitleLook::default()).unwrap();
        let found = problems(&p, &|_| true);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|x| !x.serious && x.text.contains("past the end")));
    }

    #[test]
    fn captions_with_nothing_to_show_are_reported() {
        let (mut p, [a, ..]) = three();
        p.captions.show = true;
        let found = problems(&p, &|_| true);
        assert_eq!(found.len(), 1);
        assert!(found[0].text.contains("nothing has been transcribed"));
        // Words for one file, but another clip is speech with none.
        let words = vec![crate::captions::Word { text: "hi".into(), start: s(5.0), end: s(5.5) }];
        p.transcripts.insert(p.media[2].id, words);
        p.timeline.sound_mut(a).unwrap().voice = true;
        let found = problems(&p, &|_| true);
        assert_eq!(found.len(), 1);
        assert!(found[0].text.contains("no transcript") && found[0].at == 0.0);
    }

    #[test]
    fn an_empty_timeline_is_a_problem() {
        let found = problems(&Project::default(), &|_| true);
        assert_eq!(found.len(), 1);
        assert!(found[0].serious);
    }
}
