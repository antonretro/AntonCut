//! Sound events: how much each moment of a recording sounds like a big
//! moment (laughing, cheering, shouting, applause, an explosion, a crash),
//! for Make a Short. Google's YAMNet (Apache 2.0, 15 MB) in
//! `<cache root>\models\yamnet\yamnet-onnx-float\` with its `labels.txt`,
//! run by `crate::onnx`; quietly does nothing without them. About 2 s for
//! 10 minutes of sound once the file is read.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const SR: u32 = 16000;
/// 25 ms window, 10 ms hop, 512-point FFT.
const WIN: usize = 400;
const HOP: usize = 160;
const NFFT: usize = 512;
const MELS: usize = 64;
const FMIN: f64 = 125.0;
const FMAX: f64 = 7500.0;
/// 0.96 s patches every 0.48 s.
const PATCH: usize = 96;
const PATCH_HOP: usize = 48;

/// The moments worth a Short, and how much each counts.
const BIG: &[(&str, f32)] = &[
    ("Laughter", 1.0),
    ("Belly laugh", 1.0),
    ("Giggle", 0.8),
    ("Chuckle, chortle", 0.7),
    ("Snicker", 0.6),
    ("Baby laughter", 0.8),
    ("Cheering", 1.0),
    ("Applause", 0.9),
    ("Crowd", 0.6),
    ("Whoop", 0.9),
    ("Shout", 0.8),
    ("Yell", 0.8),
    ("Screaming", 0.9),
    ("Children shouting", 0.7),
    ("Explosion", 1.0),
    ("Boom", 0.8),
    ("Bang", 0.6),
    ("Smash, crash", 0.8),
    ("Gunshot, gunfire", 0.6),
    ("Fireworks", 0.7),
    ("Burst, pop", 0.5),
];

fn dir() -> PathBuf {
    crate::cache::root_dir().join("models").join("yamnet").join("yamnet-onnx-float")
}

fn model_path() -> PathBuf {
    dir().join("yamnet_onnx").join("yamnet.onnx")
}

fn labels() -> Option<&'static Vec<String>> {
    static L: OnceLock<Option<Vec<String>>> = OnceLock::new();
    L.get_or_init(|| Some(std::fs::read_to_string(dir().join("labels.txt")).ok()?.lines().map(|l| l.trim().to_string()).collect())).as_ref()
}

/// Whether the sound events model can run here (checked once).
pub fn available() -> bool {
    // Not cached: a pack installed while AntonCut runs works straight away.
    model_path().is_file() && dir().join("labels.txt").is_file() && crate::onnx::available()
}

/// What was heard in a stretch of a recording.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    /// Seconds between values.
    pub hop: f32,
    /// 0..1: how much each moment sounds like a big one.
    pub events: Vec<f32>,
    /// 0..1: how much each moment is someone talking.
    pub speech: Vec<f32>,
    /// The clearest big moments: (seconds from `from`, what, how sure).
    pub top: Vec<(f64, String, f32)>,
}

fn hz_to_mel(f: f64) -> f64 {
    1127.0 * (f / 700.0).ln_1p()
}

/// Triangular mel filters over the FFT bins (HTK scale, as YAMNet).
fn mel_matrix() -> &'static Vec<[f32; MELS]> {
    static M: OnceLock<Vec<[f32; MELS]>> = OnceLock::new();
    M.get_or_init(|| {
        let bins = NFFT / 2 + 1;
        let (lo, hi) = (hz_to_mel(FMIN), hz_to_mel(FMAX));
        let edges: Vec<f64> = (0..MELS + 2).map(|k| lo + (hi - lo) * k as f64 / (MELS + 1) as f64).collect();
        (0..bins)
            .map(|b| {
                let mut row = [0.0f32; MELS];
                if b > 0 {
                    let m = hz_to_mel(b as f64 * SR as f64 / 2.0 / (bins - 1) as f64);
                    for (k, w) in row.iter_mut().enumerate() {
                        let (a, mid, c) = (edges[k], edges[k + 1], edges[k + 2]);
                        *w = ((m - a) / (mid - a)).min((c - m) / (c - mid)).max(0.0) as f32;
                    }
                }
                row
            })
            .collect()
    })
}

/// In-place radix-2 FFT of `re`/`im` (length a power of two).
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    // Twiddles for the full length; a stage of length `len` uses every
    // (n / len)-th one.
    let tw: Vec<(f64, f64)> = (0..n / 2).map(|k| {
        let a = -2.0 * std::f64::consts::PI * k as f64 / n as f64;
        (a.cos(), a.sin())
    }).collect();
    let mut len = 2;
    while len <= n {
        let step = n / len;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = tw[k * step];
                let (a, b) = (start + k, start + k + len / 2);
                let (xr, xi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - xr;
                im[b] = im[a] - xi;
                re[a] += xr;
                im[a] += xi;
            }
        }
        len <<= 1;
    }
}

/// Log-mel frames (every 10 ms) of 16 kHz sound.
fn log_mel(x: &[f32]) -> Vec<[f32; MELS]> {
    if x.len() < WIN {
        return Vec::new();
    }
    let n = 1 + (x.len() - WIN) / HOP;
    let win: Vec<f64> = (0..WIN).map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / WIN as f64).cos()).collect();
    let mel = mel_matrix();
    (0..n)
        .map(|f| {
            let (mut re, mut im) = (vec![0.0f64; NFFT], vec![0.0f64; NFFT]);
            for i in 0..WIN {
                re[i] = x[f * HOP + i] as f64 * win[i];
            }
            fft(&mut re, &mut im);
            let mut out = [0.0f32; MELS];
            for (b, row) in mel.iter().enumerate() {
                let mag = (re[b] * re[b] + im[b] * im[b]).sqrt() as f32;
                for k in 0..MELS {
                    out[k] += mag * row[k];
                }
            }
            out.map(|v| (v + 0.001).ln())
        })
        .collect()
}

/// Listen to `path` from `from` to `to` seconds (to the end when `to` is 0).
pub fn listen(path: &Path, from: f64, to: f64) -> Option<Heard> {
    if !available() {
        return None;
    }
    static MODEL: OnceLock<Option<crate::onnx::Model>> = OnceLock::new();
    let model = MODEL.get_or_init(|| crate::onnx::Model::load(&model_path(), 2)).as_ref()?;
    let labels = labels()?;
    let big: Vec<f32> = labels.iter().map(|l| BIG.iter().find(|(n, _)| n == l).map_or(0.0, |b| b.1)).collect();
    let speech_at = labels.iter().position(|l| l == "Speech")?;
    let x = crate::onnx::read_sound(path, SR, from, (to > from).then_some(to - from))?;
    let mel = log_mel(&x);
    let mut heard = Heard { hop: (PATCH_HOP * HOP) as f32 / SR as f32, ..Default::default() };
    let mut k = 0;
    while k + PATCH <= mel.len() {
        let patch: Vec<f32> = mel[k..k + PATCH].iter().flatten().copied().collect();
        let out = model.run(vec![("audio", crate::onnx::Input::F32(vec![1, 1, PATCH as i64, MELS as i64], patch))])?;
        let mut p = out.into_iter().next()?.1;
        // Some exports give raw scores rather than odds.
        if p.iter().any(|v| *v < 0.0 || *v > 1.0) {
            p.iter_mut().for_each(|v| *v = 1.0 / (1.0 + (-*v).exp()));
        }
        let (best, e) = p.iter().zip(&big).map(|(a, b)| a * b).enumerate().fold((0, 0.0f32), |m, (i, v)| if v > m.1 { (i, v) } else { m });
        heard.events.push(e);
        heard.speech.push(p.get(speech_at).copied().unwrap_or(0.0));
        if e > 0.08 {
            heard.top.push(((k * HOP) as f64 / SR as f64, labels[best].clone(), p[best]));
        }
        k += PATCH_HOP;
    }
    Some(heard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_finds_a_pure_tone() {
        // 1 kHz at 16 kHz lands in bin 32 of 512.
        let mut re: Vec<f64> = (0..NFFT).map(|i| (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / SR as f64).sin()).collect();
        let mut im = vec![0.0; NFFT];
        fft(&mut re, &mut im);
        let mags: Vec<f64> = (0..NFFT / 2).map(|b| (re[b] * re[b] + im[b] * im[b]).sqrt()).collect();
        let peak = (0..mags.len()).max_by(|a, b| mags[*a].total_cmp(&mags[*b])).unwrap();
        assert_eq!(peak, 32);
    }
}
