//! Speech finding: how sure Silero VAD (MIT, 2 MB) is that someone is
//! talking, every 32 ms of a recording. Voice cuts use it as a second
//! opinion next to the words and the waveform, so a cut never lands on
//! speech that the transcript missed (a mumble, a quiet word).
//!
//! Needs `<cache root>\models\silero-vad\silero_vad.onnx` and a Python with
//! `onnxruntime` and `numpy`; quietly does nothing without them. About a
//! second for a minute of sound; each file is listened to once per run.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};

const SCRIPT: &str = include_str!("../assets/speech_vad.py");

/// Seconds between values.
pub const HOP: f64 = 512.0 / 16000.0;
/// Above this counts as talking.
pub const SPEECH: f32 = 0.5;

fn dir() -> PathBuf {
    crate::cache::root_dir().join("models").join("silero-vad")
}

fn python() -> String {
    std::env::var("RETROCUT_MENU_PYTHON").unwrap_or_else(|_| "python".into())
}

/// Whether speech finding can run here (checked once).
pub fn available() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        dir().join("silero_vad.onnx").is_file()
            && crate::command(&python()).args(["-c", "import onnxruntime, numpy"]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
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
    if !available() {
        return None;
    }
    let script = dir().join("speech_vad.py");
    if std::fs::read_to_string(&script).ok().as_deref() != Some(SCRIPT) {
        std::fs::write(&script, SCRIPT).ok()?;
    }
    let job = serde_json::json!({ "model": dir().join("silero_vad.onnx"), "ffmpeg": crate::tool_path("ffmpeg"), "path": path });
    let mut child = crate::command(&python()).arg(&script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    child.stdin.take()?.write_all(job.to_string().as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    Some(v["speech"].as_array()?.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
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
