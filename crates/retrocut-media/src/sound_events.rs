//! Sound events: how much each moment of a recording sounds like a big
//! moment (laughing, cheering, shouting, applause, an explosion, a crash),
//! for Make a Short. Google's YAMNet (Apache 2.0, 15 MB) in
//! `<cache root>\models\yamnet\yamnet-onnx-float\` with its `labels.txt`,
//! run by a Python with `onnxruntime` and `numpy`; quietly does nothing
//! without them. About 2 s for 10 minutes of sound once the file is read.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;

const SCRIPT: &str = include_str!("../assets/sound_events.py");

fn dir() -> PathBuf {
    crate::cache::root_dir().join("models").join("yamnet").join("yamnet-onnx-float")
}

fn model() -> PathBuf {
    dir().join("yamnet_onnx").join("yamnet.onnx")
}

fn python() -> String {
    std::env::var("RETROCUT_MENU_PYTHON").unwrap_or_else(|_| "python".into())
}

/// Whether the sound events model can run here (checked once).
pub fn available() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        model().is_file()
            && dir().join("labels.txt").is_file()
            && crate::command(&python()).args(["-c", "import onnxruntime, numpy"]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    })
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

/// Listen to `path` from `from` to `to` seconds (to the end when `to` is 0).
pub fn listen(path: &Path, from: f64, to: f64) -> Option<Heard> {
    if !available() {
        return None;
    }
    let script = dir().join("sound_events.py");
    if std::fs::read_to_string(&script).ok().as_deref() != Some(SCRIPT) {
        std::fs::write(&script, SCRIPT).ok()?;
    }
    let job = serde_json::json!({
        "model": model(), "labels": dir().join("labels.txt"), "ffmpeg": crate::tool_path("ffmpeg"),
        "path": path, "from": from, "to": to, "min": 0.08,
    });
    let mut child = crate::command(&python()).arg(&script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    child.stdin.take()?.write_all(job.to_string().as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let list = |k: &str| v[k].as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default();
    Some(Heard {
        hop: v["hop"].as_f64()? as f32,
        events: list("events"),
        speech: list("speech"),
        top: v["top"].as_array().map(|a| a.iter().filter_map(|t| Some((t[0].as_f64()?, t[1].as_str()?.to_string(), t[2].as_f64()? as f32))).collect()).unwrap_or_default(),
    })
}
