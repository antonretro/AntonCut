//! Speech finding: how sure Silero VAD (MIT, 2 MB) is that someone is
//! talking, every 32 ms of a recording. Voice cuts use it as a second
//! opinion next to the words and the waveform, so a cut never lands on
//! speech that the transcript missed (a mumble, a quiet word).
//!
//! Needs `<cache root>\models\silero-vad\silero_vad.onnx`, run by
//! `crate::onnx`; quietly does nothing without it. Each file is listened to
//! once per run.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Seconds between values.
pub const HOP: f64 = 512.0 / 16000.0;
/// Above this counts as talking.
pub const SPEECH: f32 = 0.5;

fn dir() -> PathBuf {
    crate::cache::root_dir().join("models").join("silero-vad")
}

/// Whether speech finding can run here (checked once).
pub fn available() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        dir().join("silero_vad.onnx").is_file() && crate::onnx::available()
    })
}

type Found = HashMap<PathBuf, Arc<Vec<f32>>>;

fn found() -> &'static Mutex<Found> {
    static F: OnceLock<Mutex<Found>> = OnceLock::new();
    F.get_or_init(Default::default)
}

fn working() -> &'static Mutex<HashSet<PathBuf>> {
    static W: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    W.get_or_init(Default::default)
}

fn listen(path: &Path) -> Option<Vec<f32>> {
    static MODEL: OnceLock<Option<crate::onnx::Model>> = OnceLock::new();
    let model = MODEL.get_or_init(|| crate::onnx::Model::load(&dir().join("silero_vad.onnx"), 2)).as_ref()?;
    let x = crate::onnx::read_sound(path, 16000, 0.0, None)?;
    Some(speech_of(model, &x))
}

/// Silero over 16 kHz sound: the sound is cut into 30 s pieces run side by
/// side (each keeps its own memory), so an hour takes seconds.
fn speech_of(model: &crate::onnx::Model, x: &[f32]) -> Vec<f32> {
    use crate::onnx::Input;
    const FRAME: usize = 512;
    const CTX: usize = 64;
    const PIECE: usize = 30 * 16000 / FRAME;
    let n = x.len() / FRAME;
    if n == 0 {
        return Vec::new();
    }
    let pieces = n.div_ceil(PIECE);
    let mut state = vec![0.0f32; 2 * pieces * 128];
    let mut ctx = vec![0.0f32; pieces * CTX];
    let mut out = vec![0.0f32; pieces * PIECE];
    for k in 0..PIECE {
        let mut input = vec![0.0f32; pieces * (CTX + FRAME)];
        for p in 0..pieces {
            let row = &mut input[p * (CTX + FRAME)..(p + 1) * (CTX + FRAME)];
            row[..CTX].copy_from_slice(&ctx[p * CTX..(p + 1) * CTX]);
            let f = p * PIECE + k;
            if f < n {
                row[CTX..].copy_from_slice(&x[f * FRAME..(f + 1) * FRAME]);
            }
            ctx[p * CTX..(p + 1) * CTX].copy_from_slice(&row[CTX + FRAME - CTX..]);
        }
        let Some(r) = model.run(vec![
            ("input", Input::F32(vec![pieces as i64, (CTX + FRAME) as i64], input)),
            ("state", Input::F32(vec![2, pieces as i64, 128], state.clone())),
            ("sr", Input::I64(vec![], vec![16000])),
        ]) else {
            return Vec::new();
        };
        for p in 0..pieces {
            out[p * PIECE + k] = r[0].1.get(p).copied().unwrap_or(0.0);
        }
        if let Some((_, st)) = r.get(1).filter(|(_, st)| st.len() == state.len()) {
            state.copy_from_slice(st);
        }
    }
    out.truncate(n);
    out
}

/// The speech odds for a file, listening now if needed (waits).
pub fn speech(path: &Path) -> Option<Arc<Vec<f32>>> {
    if let Some(s) = found().lock().ok()?.get(path) {
        return Some(s.clone());
    }
    let s = Arc::new(listen(path)?);
    found().lock().ok()?.insert(path.to_path_buf(), s.clone());
    Some(s)
}

/// The speech odds for a file if already known; otherwise starts listening
/// in the background (once) and returns None for now.
pub fn speech_soon(path: &Path) -> Option<Arc<Vec<f32>>> {
    if let Some(s) = found().lock().ok()?.get(path) {
        return Some(s.clone());
    }
    if available() && working().lock().ok()?.insert(path.to_path_buf()) {
        let path = path.to_path_buf();
        std::thread::spawn(move || {
            speech(&path);
            if let Ok(mut w) = working().lock() {
                w.remove(&path);
            }
        });
    }
    None
}

/// The odds of talking at `secs` into the file.
pub fn at(speech: &[f32], secs: f64) -> Option<f32> {
    (secs >= 0.0).then(|| speech.get((secs / HOP) as usize).copied()).flatten()
}

/// Peaks (`rate` a second) with every moment of talking raised to at least
/// `loud`, so code that looks for silence in the peaks never finds it inside
/// speech. The 32 ms either side of talking count too.
pub fn guard_peaks(peaks: &[f32], rate: f64, speech: &[f32], loud: f32) -> Vec<f32> {
    peaks
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let t = i as f64 / rate;
            let talking = [t - HOP, t, t + HOP].iter().any(|s| at(speech, *s).is_some_and(|v| v > SPEECH));
            if talking { p.max(loud) } else { *p }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn talking_is_never_silence() {
        // One second of near-silent peaks (50 a second), talking from 0.4 to 0.6 s.
        let peaks = vec![0.001f32; 50];
        let speech: Vec<f32> = (0..32).map(|i| if (0.4..0.6).contains(&(i as f64 * HOP)) { 0.9 } else { 0.05 }).collect();
        let g = guard_peaks(&peaks, 50.0, &speech, 0.2);
        assert_eq!(g[25], 0.2, "inside the talking");
        assert_eq!(g[5], 0.001, "well before it");
        assert_eq!(g[45], 0.001, "well after it");
    }
}
