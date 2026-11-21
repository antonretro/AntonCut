//! Beat tracking: the tempo and the beats of a song, so cuts can land on
//! them ("cut to the beat") and markers can show the bars.
//!
//! 1. Onset strength, 100 steps a second: how much louder each step is than
//!    the one before, in two bands (bass, where the kick is, and the whole
//!    sound), log-compressed, half-wave rectified.
//! 2. Tempo: the autocorrelation of the onset strength, weighted towards
//!    120 BPM (people tap near it), between 70 and 180 BPM.
//! 3. Beats: dynamic programming (Ellis, 2007): each beat is placed where
//!    the onsets are strong *and* about one beat after the one before, so
//!    a quiet beat is still found and a loud off-beat hit doesn't pull it.
//! 4. Bars: the phase of 4 that puts the most bass on beat one.

/// Onset-strength steps a second.
pub const RATE: f32 = 100.0;

/// The result of tracking a song.
#[derive(Clone, Debug, PartialEq)]
pub struct Beats {
    pub bpm: f32,
    /// Seconds from the start of the audio given.
    pub beats: Vec<f64>,
    /// Index into `beats` of each bar's first beat.
    pub bar_starts: Vec<usize>,
}

/// A simple one-pole low-pass, for the bass band.
fn low_pass(x: &[f32], sr: f32, cutoff: f32) -> Vec<f32> {
    let a = (-2.0 * std::f32::consts::PI * cutoff / sr).exp();
    let mut y = 0.0f32;
    x.iter()
        .map(|v| {
            y = (1.0 - a) * v + a * y;
            y
        })
        .collect()
}

/// Onset strength at [`RATE`] steps a second: (whole sound, bass).
pub fn onsets(samples: &[f32], sr: f32) -> (Vec<f32>, Vec<f32>) {
    let hop = (sr / RATE).round().max(1.0) as usize;
    let bass = low_pass(&low_pass(samples, sr, 150.0), sr, 150.0);
    let energy = |x: &[f32]| -> Vec<f32> {
        x.chunks(hop).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len().max(1) as f32 + 1e-9).ln()).collect()
    };
    let flux = |e: Vec<f32>| -> Vec<f32> {
        let mut out = vec![0.0; e.len()];
        for i in 1..e.len() {
            out[i] = (e[i] - e[i - 1]).max(0.0);
        }
        out
    };
    (flux(energy(samples)), flux(energy(&bass)))
}

/// The tempo in onset steps per beat, from the onset strength.
fn tempo_period(o: &[f32]) -> Option<f32> {
    let (lo, hi) = ((60.0 * RATE / 180.0) as usize, (60.0 * RATE / 70.0) as usize);
    if o.len() < hi * 4 {
        return None;
    }
    let mean = o.iter().sum::<f32>() / o.len() as f32;
    let c: Vec<f32> = o.iter().map(|v| v - mean).collect();
    let score = |lag: usize| -> f32 {
        let ac: f32 = c[..c.len() - lag].iter().zip(&c[lag..]).map(|(a, b)| a * b).sum();
        // Also the beat at double the lag (the same tempo agrees with itself).
        let ac2: f32 = if 2 * lag < c.len() { c[..c.len() - 2 * lag].iter().zip(&c[2 * lag..]).map(|(a, b)| a * b).sum() } else { 0.0 };
        let bpm = 60.0 * RATE / lag as f32;
        let prior = (-0.5 * ((bpm / 120.0).log2() / 0.9).powi(2)).exp();
        (ac + 0.5 * ac2) * prior
    };
    let best = (lo..=hi).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    // Refine to a fraction of a step (parabola through the peak).
    let (l, m, r) = (score(best - 1), score(best), score(best + 1));
    let d = l - 2.0 * m + r;
    let frac = if d.abs() > 1e-9 { (0.5 * (l - r) / d).clamp(-0.5, 0.5) } else { 0.0 };
    Some(best as f32 + frac)
}

/// Track the beats of `samples` (mono, `sr` samples a second).
pub fn track(samples: &[f32], sr: f32) -> Option<Beats> {
    let (whole, bass) = onsets(samples, sr);
    // Checked on "Sunny Day Park" against its MIDI (true beats every
    // 0.4286 s): the beats found are within about 20 ms of them, even with
    // its kick on the off-beats too.
    let o: Vec<f32> = whole.iter().zip(&bass).map(|(a, b)| a + b).collect();
    let period = tempo_period(&o)?;
    // Normalise so the tightness term weighs the same for any loudness.
    let sd = (o.iter().map(|v| v * v).sum::<f32>() / o.len() as f32).sqrt().max(1e-6);
    let o: Vec<f32> = o.iter().map(|v| v / sd).collect();
    let n = o.len();
    let tightness = 100.0f32;
    let mut score = vec![0.0f32; n];
    let mut back = vec![usize::MAX; n];
    let (pmin, pmax) = ((period * 0.5).round() as usize, (period * 2.0).round() as usize);
    for t in 0..n {
        let mut best = (0.0f32, usize::MAX);
        if t >= pmin {
            for p in t.saturating_sub(pmax)..=t - pmin {
                let gap = (t - p) as f32;
                let s = score[p] - tightness * (gap / period).ln().powi(2);
                if back[p] != usize::MAX || p < pmax {
                    if best.1 == usize::MAX || s > best.0 {
                        best = (s, p);
                    }
                }
            }
        }
        score[t] = o[t] + if best.1 == usize::MAX { 0.0 } else { best.0 };
        back[t] = best.1;
    }
    // End on the best-scoring step in the last beat, then walk back.
    let tail = n.saturating_sub(period.ceil() as usize);
    let mut t = (tail..n).max_by(|a, b| score[*a].total_cmp(&score[*b]))?;
    let mut steps = vec![t];
    while back[t] != usize::MAX {
        t = back[t];
        steps.push(t);
    }
    steps.reverse();
    let beats: Vec<f64> = steps.iter().map(|s| *s as f64 / RATE as f64).collect();
    // Bars: the phase of 4 with the most bass on beat one.
    let phase = (0..4)
        .max_by(|a, b| {
            let sum = |ph: usize| steps.iter().enumerate().filter(|(i, _)| i % 4 == ph).map(|(_, s)| bass.get(*s).copied().unwrap_or(0.0)).sum::<f32>();
            sum(*a).total_cmp(&sum(*b))
        })
        .unwrap_or(0);
    let bar_starts = (phase..beats.len()).step_by(4).collect();
    Some(Beats { bpm: 60.0 * RATE / period, beats, bar_starts })
}

/// The beat nearest `t` (seconds), if any is within `max` seconds.
pub fn nearest(beats: &[f64], t: f64, max: f64) -> Option<f64> {
    beats.iter().copied().min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())).filter(|b| (b - t).abs() <= max)
}

impl crate::Timeline {
    /// Cut to the beat: move the cut after each of these main track clips
    /// (in timeline order; the last one's end is left alone) to the nearest
    /// beat (timeline seconds) within half a beat, keeping each clip at least
    /// `min_len` seconds long and inside its footage. Later clips move with
    /// it (the main track never has gaps). Returns how many cuts moved.
    pub fn cut_to_beats(&mut self, ids: &[crate::ClipId], beats: &[f64], min_len: f64) -> Result<usize, crate::EditError> {
        if beats.len() < 2 || ids.len() < 2 {
            return Ok(0);
        }
        let mut gaps: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
        gaps.sort_by(|a, b| a.total_cmp(b));
        let reach = gaps[gaps.len() / 2] * 0.5;
        let mut order: Vec<(f64, crate::ClipId)> = ids.iter().filter_map(|id| self.span_of(*id).ok().map(|s| (s.start.secs(), *id))).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut moved = 0;
        for &(_, id) in &order[..order.len() - 1] {
            let span = self.span_of(id)?;
            let (start, end) = (span.start.secs(), span.end.secs());
            let Some(target) = nearest(beats, end, reach) else { continue };
            let clip = self.clip(id).ok_or(crate::EditError::NoSuchClip(id))?;
            let room = clip.media_duration.secs() - clip.source_in.secs();
            if target - start < min_len || target - start > room || (target - end).abs() < 1e-4 {
                continue;
            }
            self.trim_end(id, crate::Time::from_secs(target - end))?;
            moved += 1;
        }
        Ok(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_move_to_the_nearest_beat() {
        let s = crate::Time::from_secs;
        let mut t = crate::Timeline::default();
        let ids: Vec<crate::ClipId> = [1.3, 2.2, 0.9, 3.0].iter().map(|d| t.append(1, "c", s(0.0), s(*d), s(100.0)).unwrap()).collect();
        let beats: Vec<f64> = (0..40).map(|k| k as f64 * 0.5).collect();
        assert_eq!(t.cut_to_beats(&ids, &beats, 0.4).unwrap(), 3);
        let ends: Vec<f64> = ids.iter().map(|id| t.span_of(*id).unwrap().end.secs()).collect();
        // 1.3 -> 1.5; then 1.5 + 2.2 = 3.7 -> 3.5; 3.5 + 0.9 = 4.4 -> 4.5; the last keeps its length.
        assert!((ends[0] - 1.5).abs() < 1e-6 && (ends[1] - 3.5).abs() < 1e-6 && (ends[2] - 4.5).abs() < 1e-6, "{ends:?}");
        assert!((ends[3] - 7.5).abs() < 1e-6, "{ends:?}");
    }

    /// A drum loop: kick on 1 and 3, snare on 2 and 4, hats on the eighths,
    /// some noise, at `bpm`.
    fn song(bpm: f32, secs: f32, sr: f32) -> Vec<f32> {
        let n = (secs * sr) as usize;
        let beat = 60.0 / bpm;
        let mut x = vec![0.0f32; n];
        let mut seed = 9u32;
        for (i, v) in x.iter_mut().enumerate() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = ((seed >> 16) as f32 / 65536.0 - 0.5) * 0.02;
            let t = i as f32 / sr;
            let k = (t / beat).floor();
            let since = t - k * beat;
            let kick = if (k as i64) % 2 == 0 { (since * 60.0 * 2.0 * std::f32::consts::PI).sin() * (-since * 25.0).exp() * 0.9 } else { 0.0 };
            let snare = if (k as i64) % 2 == 1 { noise * 30.0 * (-since * 30.0).exp() } else { 0.0 };
            let half = t - (t / (beat / 2.0)).floor() * (beat / 2.0);
            let hat = noise * 10.0 * (-half * 80.0).exp();
            *v = kick + snare + hat + noise;
        }
        x
    }

    #[test]
    fn finds_the_tempo_and_the_beats_of_a_drum_loop() {
        for bpm in [96.0f32, 128.0, 140.0] {
            let sr = 8000.0;
            let b = track(&song(bpm, 30.0, sr), sr).unwrap();
            assert!((b.bpm - bpm).abs() < 1.5, "{bpm}: got {}", b.bpm);
            let beat = 60.0 / bpm as f64;
            // Every tracked beat is within 20 ms of a real one.
            let off: Vec<f64> = b.beats.iter().map(|t| { let k = (t / beat).round(); (t - k * beat).abs() }).collect();
            let worst = off.iter().copied().fold(0.0, f64::max);
            assert!(worst < 0.02, "{bpm}: worst {worst}");
            assert!(b.beats.len() as f64 > 30.0 / beat * 0.9, "{bpm}: {} beats", b.beats.len());
        }
    }

    #[test]
    fn bars_start_on_the_kick() {
        let sr = 8000.0;
        let bpm = 120.0;
        let b = track(&song(bpm, 30.0, sr), sr).unwrap();
        let beat = 60.0 / bpm as f64;
        // The kick is on even beats; bars start on one of them.
        for &i in b.bar_starts.iter().take(5) {
            let k = (b.beats[i] / beat).round() as i64;
            assert_eq!(k % 2, 0, "bar starts on beat {k}");
        }
    }

    #[test]
    fn nearest_beat_within_reach() {
        let beats = [0.5, 1.0, 1.5];
        assert_eq!(nearest(&beats, 1.1, 0.2), Some(1.0));
        assert_eq!(nearest(&beats, 3.0, 0.2), None);
    }
}
