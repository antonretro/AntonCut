//! Voice clean-up with DeepFilterNet 3 (MIT / Apache 2.0, 16 MB): removes
//! background noise (fans, hum, keyboard, game sound bleeding into the mic)
//! from a voice recording, far better than a plain noise filter. Runs on
//! this PC through `crate::onnx`; the models live in
//! `<cache root>\models\deepfilternet3\tmp\export\` (enc, erb_dec, df_dec).
//!
//! This is the DeepFilterNet signal path in Rust: 48 kHz, a 960-point
//! Vorbis-windowed STFT every 480 samples, 32 ERB bands and the lowest 96
//! bins as features (with running normalisation), the three models in
//! chunks, the ERB gains on every bin, a 5-tap deep filter on the lowest 96
//! bins, and overlap-add back to sound.

use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::onnx::{Input, Model};

pub const SR: u32 = 48000;
const N: usize = 960;
const HOP: usize = 480;
const BINS: usize = N / 2 + 1;
const NB_ERB: usize = 32;
const NB_DF: usize = 96;
const ORDER: usize = 5;
const DF_LOOK: usize = 2;
const CONV_LOOK: usize = 2;
const MIN_ERB_FREQS: usize = 2;
/// exp(-hop / sr / tau) with tau = 1 s, rounded as DeepFilterNet does.
const ALPHA: f32 = 0.99;

fn dir() -> PathBuf {
    crate::cache::root_dir().join("models").join("deepfilternet3").join("tmp").join("export")
}

/// Whether voice clean-up can run here.
pub fn available() -> bool {
    ["enc.onnx", "erb_dec.onnx", "df_dec.onnx"].iter().all(|f| dir().join(f).is_file()) && crate::onnx::available()
}

struct Models {
    enc: Model,
    erb: Model,
    df: Model,
}

fn models() -> Option<&'static Models> {
    static M: OnceLock<Option<Models>> = OnceLock::new();
    M.get_or_init(|| Some(Models { enc: Model::load(&dir().join("enc.onnx"), 4)?, erb: Model::load(&dir().join("erb_dec.onnx"), 4)?, df: Model::load(&dir().join("df_dec.onnx"), 4)? }))
        .as_ref()
}

// ---- FFT (any length made of 2s, 3s and 5s) ----

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct C(f64, f64);

impl C {
    fn mul(self, o: C) -> C {
        C(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn add(self, o: C) -> C {
        C(self.0 + o.0, self.1 + o.1)
    }
}

fn twiddles(n: usize) -> &'static Vec<C> {
    static T: OnceLock<Vec<C>> = OnceLock::new();
    let t = T.get_or_init(|| (0..N).map(|k| C((-2.0 * PI * k as f64 / N as f64).cos(), (-2.0 * PI * k as f64 / N as f64).sin())).collect());
    debug_assert_eq!(n, N);
    t
}

/// Forward DFT of `x` (length dividing N, made of 2s, 3s and 5s); `stride`
/// steps through N's twiddles.
fn fft_rec(x: &[C], stride: usize) -> Vec<C> {
    let n = x.len();
    if n == 1 {
        return vec![x[0]];
    }
    let p = [2, 3, 5].into_iter().find(|p| n % p == 0).unwrap_or(n);
    let m = n / p;
    let subs: Vec<Vec<C>> = (0..p).map(|r| fft_rec(&x.iter().skip(r).step_by(p).copied().collect::<Vec<_>>(), stride * p)).collect();
    let tw = twiddles(N);
    let mut out = vec![C::default(); n];
    for (k, o) in out.iter_mut().enumerate() {
        let mut s = C::default();
        for (r, sub) in subs.iter().enumerate() {
            s = s.add(sub[k % m].mul(tw[(r * k * stride) % N]));
        }
        *o = s;
    }
    out
}

fn rfft(frame: &[f64]) -> Vec<C> {
    let x: Vec<C> = frame.iter().map(|v| C(*v, 0.0)).collect();
    let mut y = fft_rec(&x, 1);
    y.truncate(BINS);
    y
}

/// Inverse of `rfft` without the 1/N (as DeepFilterNet's synthesis).
fn irfft(spec: &[C]) -> Vec<f64> {
    let mut full = vec![C::default(); N];
    for k in 0..N {
        let s = if k < BINS { spec[k] } else { let c = spec[N - k]; C(c.0, -c.1) };
        full[k] = C(s.0, -s.1); // conjugate, forward FFT, conjugate = inverse
    }
    fft_rec(&full, 1).into_iter().map(|c| c.0).collect()
}

fn window() -> &'static Vec<f64> {
    static W: OnceLock<Vec<f64>> = OnceLock::new();
    W.get_or_init(|| (0..N).map(|i| (0.5 * PI * (PI * (i as f64 + 0.5) / N as f64).sin().powi(2)).sin()).collect())
}

// ---- features ----

fn erb_widths() -> Vec<usize> {
    let freq2erb = |f: f64| 9.265 * (1.0 + f / (24.7 * 9.265)).ln();
    let erb2freq = |e: f64| 24.7 * 9.265 * ((e / 9.265).exp() - 1.0);
    let width = SR as f64 / N as f64;
    let (lo, hi) = (freq2erb(0.0), freq2erb(SR as f64 / 2.0));
    let step = (hi - lo) / NB_ERB as f64;
    let (mut prev, mut over) = (0usize, 0usize);
    let mut erb = vec![0usize; NB_ERB];
    for i in 1..=NB_ERB {
        let fb = (erb2freq(lo + i as f64 * step) / width).round() as usize;
        let mut nb = fb.saturating_sub(prev + over);
        if nb < MIN_ERB_FREQS {
            over = MIN_ERB_FREQS - nb;
            nb = MIN_ERB_FREQS;
        } else {
            over = 0;
        }
        erb[i - 1] = nb;
        prev = fb;
    }
    erb[NB_ERB - 1] += 1;
    let total: usize = erb.iter().sum();
    if total > BINS {
        erb[NB_ERB - 1] -= total - BINS;
    }
    erb
}

/// STFT frames of 48 kHz sound (scaled as DeepFilterNet's analysis).
fn analysis(x: &[f32]) -> Vec<Vec<C>> {
    let w = window();
    let norm = 1.0 / (N * N) as f64 * (2 * HOP) as f64;
    let frames = x.len() / HOP;
    let mut mem = vec![0.0f64; N - HOP];
    (0..frames)
        .map(|f| {
            let mut buf: Vec<f64> = mem.clone();
            buf.extend(x[f * HOP..(f + 1) * HOP].iter().map(|v| *v as f64));
            mem.copy_from_slice(&buf[HOP..]);
            let windowed: Vec<f64> = buf.iter().zip(w).map(|(a, b)| a * b).collect();
            rfft(&windowed).into_iter().map(|c| C(c.0 * norm, c.1 * norm)).collect()
        })
        .collect()
}

fn synthesis(spec: &[Vec<C>]) -> Vec<f32> {
    let w = window();
    let mut mem = vec![0.0f64; N - HOP];
    let mut out = Vec::with_capacity(spec.len() * HOP);
    for s in spec {
        let x: Vec<f64> = irfft(s).iter().zip(w).map(|(a, b)| a * b).collect();
        for i in 0..HOP {
            out.push((x[i] + mem[i]) as f32);
        }
        // Shift what is left to overlap the next frames.
        let mut next = vec![0.0f64; N - HOP];
        for i in 0..N - HOP {
            next[i] = x[HOP + i] + if i + HOP < N - HOP { mem[i + HOP] } else { 0.0 };
        }
        mem = next;
    }
    out
}

/// (ERB features [T][32], spectrum features [T][96] as re/im).
fn features(spec: &[Vec<C>], widths: &[usize]) -> (Vec<[f32; NB_ERB]>, Vec<[[f32; 2]; NB_DF]>) {
    let mut mean: Vec<f32> = (0..NB_ERB).map(|i| -60.0 - 30.0 * i as f32 / (NB_ERB - 1) as f32).collect();
    let mut unit: Vec<f32> = (0..NB_DF).map(|i| 0.001 - 0.0009 * i as f32 / (NB_DF - 1) as f32).collect();
    let mut erb_out = Vec::with_capacity(spec.len());
    let mut df_out = Vec::with_capacity(spec.len());
    for s in spec {
        let mut e = [0.0f32; NB_ERB];
        let mut bin = 0;
        for (b, w) in widths.iter().enumerate() {
            let energy: f64 = s[bin..bin + w].iter().map(|c| c.0 * c.0 + c.1 * c.1).sum::<f64>() / *w as f64;
            let db = (10.0 * (energy + 1e-10).log10()) as f32;
            mean[b] = db * (1.0 - ALPHA) + mean[b] * ALPHA;
            e[b] = (db - mean[b]) / 40.0;
            bin += w;
        }
        erb_out.push(e);
        let mut d = [[0.0f32; 2]; NB_DF];
        for k in 0..NB_DF {
            let (re, im) = (s[k].0 as f32, s[k].1 as f32);
            unit[k] = (re * re + im * im).sqrt() * (1.0 - ALPHA) + unit[k] * ALPHA;
            let n = unit[k].sqrt();
            d[k] = [re / n, im / n];
        }
        df_out.push(d);
    }
    (erb_out, df_out)
}

/// The models over frames `a..b` (with their context): ERB gains [T][32]
/// and deep-filter taps [T][96][5] (re, im), already lined up (lookahead).
fn run_models(m: &Models, erb: &[[f32; NB_ERB]], df: &[[[f32; 2]; NB_DF]]) -> Option<(Vec<[f32; NB_ERB]>, Vec<Vec<[f32; 2 * ORDER]>>)> {
    let s = erb.len();
    let feat_erb: Vec<f32> = erb.iter().flatten().copied().collect();
    let mut feat_spec = vec![0.0f32; 2 * s * NB_DF];
    for (t, row) in df.iter().enumerate() {
        for k in 0..NB_DF {
            feat_spec[t * NB_DF + k] = row[k][0];
            feat_spec[s * NB_DF + t * NB_DF + k] = row[k][1];
        }
    }
    let si = s as i64;
    let enc = m.enc.run(vec![
        ("feat_erb", Input::F32(vec![1, 1, si, NB_ERB as i64], feat_erb)),
        ("feat_spec", Input::F32(vec![1, 2, si, NB_DF as i64], feat_spec)),
    ])?;
    // e0, e1, e2, e3, emb, c0, lsnr
    let get = |i: usize| -> Option<(Vec<i64>, Vec<f32>)> { enc.get(i).cloned() };
    let (e0, e1, e2, e3, emb, c0) = (get(0)?, get(1)?, get(2)?, get(3)?, get(4)?, get(5)?);
    let gains = m.erb.run(vec![
        ("emb", Input::F32(emb.0.clone(), emb.1.clone())),
        ("e3", Input::F32(e3.0, e3.1)),
        ("e2", Input::F32(e2.0, e2.1)),
        ("e1", Input::F32(e1.0, e1.1)),
        ("e0", Input::F32(e0.0, e0.1)),
    ])?;
    let coefs = m.df.run(vec![("emb", Input::F32(emb.0, emb.1)), ("c0", Input::F32(c0.0, c0.1))])?;
    let g = &gains.first()?.1;
    let c = &coefs.first()?.1;
    if g.len() < s * NB_ERB || c.len() < s * NB_DF * 2 * ORDER {
        return None;
    }
    // Output t answers for frame t - lookahead: move it back.
    let gains = (0..s)
        .map(|t| {
            let mut row = [0.0f32; NB_ERB];
            if t + CONV_LOOK < s {
                row.copy_from_slice(&g[(t + CONV_LOOK) * NB_ERB..(t + CONV_LOOK + 1) * NB_ERB]);
            }
            row
        })
        .collect();
    let taps = (0..s)
        .map(|t| {
            (0..NB_DF)
                .map(|k| {
                    let mut row = [0.0f32; 2 * ORDER];
                    if t + CONV_LOOK < s {
                        let at = ((t + CONV_LOOK) * NB_DF + k) * 2 * ORDER;
                        row.copy_from_slice(&c[at..at + 2 * ORDER]);
                    }
                    row
                })
                .collect()
        })
        .collect();
    Some((gains, taps))
}

/// Frames per model run, and warm-up frames before each (discarded).
const CHUNK: usize = 1500;
const WARM: usize = 200;
const TAIL: usize = 10;

/// Clean 48 kHz mono sound. None when the models can't run.
pub fn clean(x: &[f32]) -> Option<Vec<f32>> {
    let m = models()?;
    let len = x.len();
    // Room for the last frames to come out (DeepFilterNet's "pad").
    let mut padded = x.to_vec();
    padded.extend(std::iter::repeat_n(0.0, N + HOP));
    let spec = analysis(&padded);
    let t_all = spec.len();
    let widths = erb_widths();
    let (erb, df) = features(&spec, &widths);
    let mut gains = vec![[0.0f32; NB_ERB]; t_all];
    let mut taps = vec![vec![[0.0f32; 2 * ORDER]; NB_DF]; t_all];
    let mut a = 0;
    while a < t_all {
        let b = (a + CHUNK).min(t_all);
        let (from, to) = (a.saturating_sub(WARM), (b + TAIL).min(t_all));
        let (g, c) = run_models(m, &erb[from..to], &df[from..to])?;
        for t in a..b {
            gains[t] = g[t - from];
            taps[t] = c[t - from].clone();
        }
        a = b;
    }
    // Apply: ERB gains on every bin; the deep filter on the lowest bins.
    let mut out = spec.clone();
    for t in 0..t_all {
        let mut bin = 0;
        for (band, w) in widths.iter().enumerate() {
            for k in bin..bin + w {
                let g = gains[t][band] as f64;
                out[t][k] = C(spec[t][k].0 * g, spec[t][k].1 * g);
            }
            bin += w;
        }
        for k in 0..NB_DF {
            let mut s = C::default();
            for i in 0..ORDER {
                // Taps reach from 2 frames back to 2 frames ahead.
                let src = t as i64 + i as i64 - (ORDER - 1 - DF_LOOK) as i64;
                if src < 0 || src as usize >= t_all {
                    continue;
                }
                let tap = C(taps[t][k][2 * i] as f64, taps[t][k][2 * i + 1] as f64);
                s = s.add(spec[src as usize][k].mul(tap));
            }
            out[t][k] = s;
        }
    }
    let y = synthesis(&out);
    // The STFT delays the sound by N - HOP samples.
    let d = N - HOP;
    Some(y.get(d..d + len)?.to_vec())
}

/// Recordings longer than this keep the plain noise filter (a cleaned copy
/// of an hour-long capture would be hundreds of MB).
pub const MAX_SECS: f64 = 20.0 * 60.0;

/// How much noise may be taken away, in dB, for a Noise removal amount
/// (0..1): 6 to 36 dB, in steps of 6 (as the plain filter's range).
pub fn limit_db(amount: f32) -> u32 {
    let db = 6.0 + amount.clamp(0.0, 1.0) * 30.0;
    ((db / 6.0).round() * 6.0) as u32
}

/// Where the cleaned copy of `src` at `limit` dB goes: beside the editing
/// copies (on the footage's own drive), in `clean`.
pub fn clean_path(src: &Path, limit: u32) -> Option<PathBuf> {
    let dir = crate::cache::proxies_dir_for(src).with_file_name("clean");
    Some(dir.join(format!("{}_{limit}db.wav", crate::cache::asset_key(src)?)))
}

/// The cleaned copy, if it has been made.
pub fn existing(src: &Path, amount: f32) -> Option<PathBuf> {
    // Asked for every voice piece each time the preview plan is built:
    // remembered, as each look reads the file's details from disk.
    let limit = limit_db(amount);
    crate::cache::remembered(src, crate::cache::CLEANED + limit, || clean_path(src, limit).filter(|p| p.is_file()))
}

/// Make the cleaned copy of `src` for this amount (waits; seconds per
/// minute of sound). DeepFilterNet's attenuation limit: what was removed is
/// let back in so no more than `limit` dB goes.
pub fn make(src: &Path, amount: f32) -> Option<PathBuf> {
    let to = clean_path(src, limit_db(amount))?;
    if to.is_file() {
        return Some(to);
    }
    let x = crate::onnx::read_sound(src, SR, 0.0, None)?;
    if x.is_empty() || x.len() as f64 / SR as f64 > MAX_SECS {
        return None;
    }
    let y = clean(&x)?;
    let keep = 10f32.powf(-(limit_db(amount) as f32) / 20.0);
    let out: Vec<f32> = y.iter().zip(&x).map(|(c, o)| c + keep * (o - c)).collect();
    write_wav(&to, &out, SR)?;
    crate::cache::note_lookup((src.to_path_buf(), crate::cache::CLEANED + limit_db(amount)), Some(to.clone()));
    Some(to)
}

pub fn write_wav(path: &Path, x: &[f32], rate: u32) -> Option<()> {
    let mut b = Vec::with_capacity(44 + x.len() * 2);
    let data = (x.len() * 2) as u32;
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for v in x {
        b.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).ok()?;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, b).ok()?;
    std::fs::rename(&part, path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_of_960_matches_a_plain_dft() {
        let x: Vec<f64> = (0..N).map(|i| ((i * 7 % 13) as f64 - 6.0) / 6.0).collect();
        let fast = rfft(&x);
        for k in [0, 1, 7, 100, 480] {
            let mut s = C::default();
            for (n, v) in x.iter().enumerate() {
                let a = -2.0 * PI * (k * n) as f64 / N as f64;
                s = s.add(C(v * a.cos(), v * a.sin()));
            }
            assert!((s.0 - fast[k].0).abs() < 1e-6 && (s.1 - fast[k].1).abs() < 1e-6, "bin {k}");
        }
    }

    #[test]
    fn analysis_then_synthesis_gives_the_sound_back() {
        let x: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.05).sin() * 0.5 + ((i * 31 % 17) as f32 - 8.0) * 0.01).collect();
        let mut padded = x.clone();
        padded.extend(std::iter::repeat_n(0.0, N + HOP));
        let y = synthesis(&analysis(&padded));
        let d = N - HOP;
        let worst = (0..x.len()).map(|i| (x[i] - y[i + d]).abs()).fold(0.0f32, f32::max);
        assert!(worst < 1e-4, "{worst}");
    }

    #[test]
    fn erb_bands_cover_every_bin() {
        let w = erb_widths();
        assert_eq!(w.len(), NB_ERB);
        assert_eq!(w.iter().sum::<usize>(), BINS);
        assert!(w.iter().all(|b| *b >= MIN_ERB_FREQS));
    }
}
