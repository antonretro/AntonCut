//! Multicam: the same moment filmed or captured more than once (the game
//! capture and a face cam, two cameras) lined up by their sound, then cut
//! between while it plays.
//!
//! **Sync by sound.** Each recording's loudness over time (the waveform
//! AntonCut already keeps, 50 levels a second) is turned into "where sounds
//! start" (log loudness with its slow average taken off), and the two are
//! slid past each other to where they match best. The match is refined to
//! a fraction of a step, so recordings line up to a few milliseconds.
//!
//! **Angles.** The recordings sit stacked: angle 1 on the main track, the
//! others on overlay rows above it. Switching to an angle at a moment puts
//! a *hold* opacity keyframe on each overlay angle there (1 for the chosen
//! one, 0 for the rest), so the cut is instant, nothing is deleted, and each
//! cut can be moved or removed like any keyframe.

use crate::{ClipId, Ease, EditError, Keyframe, Time, Timeline};

/// Onsets: log loudness less its 1-second running average, kept above 0.
pub(crate) fn onsets(env: &[f32], rate: f32) -> Vec<f32> {
    let log: Vec<f32> = env.iter().map(|v| (1.0 + 60.0 * v.max(0.0)).ln()).collect();
    let half = (rate * 0.5) as usize;
    let mut sum = vec![0.0f64; log.len() + 1];
    for (i, v) in log.iter().enumerate() {
        sum[i + 1] = sum[i] + *v as f64;
    }
    (0..log.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(log.len()));
            let mean = ((sum[b] - sum[a]) / (b - a) as f64) as f32;
            (log[i] - mean).max(0.0)
        })
        .collect()
}

/// How well `a` and `b` match with `b` moved `lag` steps later (b[i] against
/// a[i + lag]): normalised correlation over where they overlap, or None when
/// they overlap by less than `min_overlap` steps.
fn ncc_at(a: &[f32], b: &[f32], lag: i64, min_overlap: usize) -> Option<f32> {
    let start = (-lag).max(0) as usize;
    let end = (b.len() as i64).min(a.len() as i64 - lag).max(0) as usize;
    if end <= start || end - start < min_overlap {
        return None;
    }
    let n = (end - start) as f32;
    let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for i in start..end {
        let (x, y) = (a[(i as i64 + lag) as usize], b[i]);
        sa += x;
        sb += y;
        saa += x * x;
        sbb += y * y;
        sab += x * y;
    }
    let va = saa - sa * sa / n;
    let vb = sbb - sb * sb / n;
    if va <= 1e-6 || vb <= 1e-6 {
        return Some(0.0);
    }
    Some((sab - sa * sb / n) / (va * vb).sqrt())
}

/// Where recording `b` sits against recording `a`, from their loudness
/// envelopes (`rate` levels a second): `b`'s time t is `a`'s time
/// t + offset. Looks up to `max_secs` either way. Returns (offset in
/// seconds, how sure, 0..1), or None if they never overlap by 5 s or no
/// match stands out.
pub fn sound_offset(a: &[f32], b: &[f32], rate: f32, max_secs: f32) -> Option<(f64, f32)> {
    sound_offset_near(a, b, rate, 0.0, max_secs)
}

/// [`sound_offset`], looking only within `max_secs` of `near` seconds (for
/// long recordings: around where the clip already sits).
pub fn sound_offset_near(a: &[f32], b: &[f32], rate: f32, near: f64, max_secs: f32) -> Option<(f64, f32)> {
    let (oa, ob) = (onsets(a, rate), onsets(b, rate));
    let (centre, max) = ((near * rate as f64).round() as i64, (max_secs * rate) as i64);
    let min_overlap = (5.0 * rate) as usize;
    let lo = (centre - max).max(-(ob.len() as i64) + min_overlap as i64);
    let hi = (centre + max).min(oa.len() as i64 - min_overlap as i64);
    if lo > hi {
        return None;
    }
    // A match over a short overlap is a weak sign (a few sounds can line up
    // by chance), so each score counts by the square root of how much of
    // the shorter recording overlaps.
    let shorter = oa.len().min(ob.len()) as f32;
    let overlap = |lag: i64| ((ob.len() as i64).min(oa.len() as i64 - lag) - (-lag).max(0)).max(0) as f32;
    let scores: Vec<(i64, f32)> = (lo..=hi).filter_map(|lag| ncc_at(&oa, &ob, lag, min_overlap).map(|s| (lag, s * (overlap(lag) / shorter).min(1.0).sqrt()))).collect();
    let &(best, score) = scores.iter().max_by(|x, y| x.1.total_cmp(&y.1))?;
    // The best match away from this one (more than half a second off): a
    // real match stands out well above it.
    let runner = scores.iter().filter(|(l, _)| (l - best).abs() as f32 > rate * 0.5).map(|x| x.1).fold(0.0f32, f32::max);
    if score < 0.2 || score - runner < 0.05 {
        return None;
    }
    let at = |l: i64| scores.iter().find(|x| x.0 == l).map_or(score, |x| x.1);
    let (l, c, r) = (at(best - 1), score, at(best + 1));
    let d = l - 2.0 * c + r;
    let frac = if d.abs() < 1e-6 { 0.0 } else { (0.5 * (l - r) / d).clamp(-0.5, 0.5) };
    let sure = ((score - runner) / 0.4).clamp(0.0, 1.0) * score.clamp(0.0, 1.0);
    Some(((best as f64 + frac as f64) / rate as f64, sure.sqrt()))
}

impl Timeline {
    /// Switch to an angle at timeline time `at`: `angles` are the overlay
    /// angles (angle 2, 3 ...) with their timeline starts and lengths, and
    /// `show` is 1 for the main track (all overlays hidden) or 2.. for an
    /// overlay. Each overlay covering `at` gets a hold opacity keyframe
    /// there. Returns how many angles were keyed.
    pub fn switch_angle(&mut self, angles: &[(ClipId, Time, Time)], at: Time, show: usize) -> Result<usize, EditError> {
        if show == 0 || show > angles.len() + 1 {
            return Err(EditError::NothingThere);
        }
        let mut keyed = 0;
        for (j, &(id, start, len)) in angles.iter().enumerate() {
            if at < start || at > start + len {
                continue;
            }
            let local = at - start;
            let m = self.motion_mut(id).ok_or(EditError::NoSuchClip(id))?;
            let mut value = m.at(local.secs());
            value.opacity = if j + 2 == show { 1.0 } else { 0.0 };
            // The cut is instant: the keyframe before holds until this one.
            if let Some(prev) = m.keys.iter_mut().filter(|k| k.at < local).last() {
                prev.ease = Ease::Hold;
            }
            m.keys.retain(|k| k.at != local);
            m.keys.push(Keyframe { at: local, value, ease: Ease::Hold });
            m.keys.sort_by_key(|k| k.at);
            keyed += 1;
        }
        Ok(keyed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up recording: claps and words at known times, plus hum.
    fn recording(len_secs: f32, rate: f32, events: &[f32], seed: u32) -> Vec<f32> {
        let n = (len_secs * rate) as usize;
        let mut x = seed;
        (0..n)
            .map(|i| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = (x >> 16) as f32 / 65536.0 * 0.02;
                let t = i as f32 / rate;
                let hit: f32 = events.iter().map(|e| if t >= *e { 0.6 * (-(t - e) * 6.0).exp() } else { 0.0 }).sum();
                (0.05 + noise + hit).min(1.0)
            })
            .collect()
    }

    #[test]
    fn finds_how_far_apart_two_recordings_of_the_same_sounds_are() {
        let rate = 50.0;
        // Words and hits at uneven times, like real speech and play.
        let mut t = 2.0f32;
        let mut x = 7u32;
        let events: Vec<f32> = (0..45)
            .map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                t += 0.35 + (x >> 16) as f32 / 65536.0 * 2.0;
                t
            })
            .collect();
        let a = recording(70.0, rate, &events, 1);
        // The face cam started 7.34 s later, so its sounds come 7.34 s earlier.
        let late: Vec<f32> = events.iter().map(|e| e - 7.34).filter(|e| *e > 0.0).collect();
        let b = recording(50.0, rate, &late, 2);
        let (off, sure) = sound_offset(&a, &b, rate, 30.0).unwrap();
        assert!((off - 7.34).abs() < 0.015, "{off}");
        assert!(sure > 0.5, "{sure}");
    }

    #[test]
    fn a_piece_of_a_long_recording_is_found_near_where_it_was_put() {
        let rate = 50.0;
        let mut t = 1.0f32;
        let mut x = 11u32;
        let events: Vec<f32> = (0..300)
            .map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                t += 0.3 + (x >> 16) as f32 / 65536.0 * 2.5;
                t
            })
            .collect();
        let a = recording(t + 5.0, rate, &events, 5);
        // 40 s of the face cam that starts 212.6 s into the game capture.
        let piece: Vec<f32> = events.iter().map(|e| e - 212.6).filter(|e| *e > 0.0 && *e < 40.0).collect();
        let b = recording(40.0, rate, &piece, 6);
        let (off, _) = sound_offset_near(&a, &b, rate, 200.0, 60.0).unwrap();
        assert!((off - 212.6).abs() < 0.015, "{off}");
    }

    #[test]
    fn unrelated_recordings_dont_sync() {
        let rate = 50.0;
        let a = recording(60.0, rate, &(0..30).map(|i| 2.0 + i as f32 * 1.9).collect::<Vec<_>>(), 3);
        let b = recording(60.0, rate, &(0..30).map(|i| 1.0 + (i as f32 * 2.7) % 55.0).collect::<Vec<_>>(), 4);
        if let Some((_, sure)) = sound_offset(&a, &b, rate, 20.0) {
            assert!(sure < 0.5, "{sure}");
        }
    }

    #[test]
    fn switching_angles_holds_each_overlay_on_or_off() {
        let mut t = Timeline::default();
        let s = Time::from_secs;
        let main = t.append(1, "game", Time::ZERO, s(20.0), s(20.0)).unwrap();
        let cam = t.connect(main, Time::ZERO, 2, "cam", Time::ZERO, s(20.0), 1).unwrap();
        let angles = [(cam, Time::ZERO, s(20.0))];
        assert_eq!(t.switch_angle(&angles, s(5.0), 2).unwrap(), 1);
        assert_eq!(t.switch_angle(&angles, s(9.0), 1).unwrap(), 1);
        let m = t.motion(cam).unwrap();
        assert_eq!(m.at(6.0).opacity, 1.0);
        assert_eq!(m.at(8.99).opacity, 1.0, "holds until the next cut");
        assert_eq!(m.at(9.0).opacity, 0.0);
        assert!(m.keys.iter().all(|k| k.ease == Ease::Hold));
        assert!(t.switch_angle(&angles, s(3.0), 3).is_err());
    }
}
