//! Shorts from any video: the liveliest stretch of a recording, by its
//! sound. Every place the sound jumps (a hit, a shout, a laugh, the music
//! kicking in) counts, and so does being loud at all; the window of the
//! wanted length with the most of both wins. It then starts in the quiet
//! just before, so it doesn't open in the middle of a word. When the sound
//! events model is here, the moments it hears as laughing, cheering,
//! shouting or an explosion count extra (`best_window_with_events`).

use crate::multicam::onsets;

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

    #[test]
    fn too_short_has_no_window() {
        assert_eq!(best_window(&[0.1; 100], 50.0, 45.0), None);
    }
}
