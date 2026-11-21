//! Footage search: find moments in videos by describing them ("racing karts",
//! "a dark cave", "a menu screen").
//!
//! Uses the CLIP model already used by menu spotting (image half) plus its
//! text half, in `<cache root>\models\clip-b32\`:
//! `vision_model_quantized.onnx`, `text_model_quantized.onnx`, `tokenizer.json`
//! (Xenova/clip-vit-base-patch32, MIT). Needs a Python with `onnxruntime`,
//! `numpy` and `tokenizers`; quietly does nothing without them.
//!
//! Each video is looked at once (a frame about every 3 s, keyframes only)
//! and its 512 numbers per frame are kept in `<cache root>\clip_index`, so a
//! search afterwards takes about a second for a whole library.
//! Everything runs on this PC.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;

const SCRIPT: &str = include_str!("../assets/clip_search.py");

fn dir() -> PathBuf {
    crate::cache::root_dir().join("models").join("clip-b32")
}

fn cache_dir() -> PathBuf {
    crate::cache::root_dir().join("clip_index")
}

fn python() -> String {
    std::env::var("RETROCUT_MENU_PYTHON").unwrap_or_else(|_| "python".into())
}

/// Whether footage search can run here (checked once).
pub fn available() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        let d = dir();
        ["vision_model_quantized.onnx", "text_model_quantized.onnx", "tokenizer.json"].iter().all(|f| d.join(f).is_file())
            && crate::command(&python())
                .args(["-c", "import onnxruntime, numpy, tokenizers"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
    })
}

fn script() -> Option<PathBuf> {
    let path = dir().join("clip_search.py");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(SCRIPT) {
        std::fs::write(&path, SCRIPT).ok()?;
    }
    Some(path)
}

/// Runs one job, handing each JSON line to `each`; returns the last line.
fn run(job: serde_json::Value, mut each: impl FnMut(&serde_json::Value)) -> Option<serde_json::Value> {
    if !available() {
        return None;
    }
    let script = script()?;
    let mut child = crate::command(&python()).arg(&script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    child.stdin.take()?.write_all(job.to_string().as_bytes()).ok()?;
    let mut last = None;
    for line in BufReader::new(child.stdout.take()?).lines() {
        let Ok(line) = line else { break };
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) {
            each(&v);
            last = Some(v);
        }
    }
    child.wait().ok()?.success().then_some(())?;
    last.filter(|v| v["done"].as_bool() == Some(true))
}

fn video_files(files: &[PathBuf]) -> Vec<&PathBuf> {
    const VIDEO: [&str; 13] = ["mp4", "mkv", "mov", "avi", "webm", "m4v", "flv", "wmv", "ts", "mts", "m2ts", "mpg", "mpeg"];
    files
        .iter()
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| VIDEO.contains(&e.to_ascii_lowercase().as_str())))
        .collect()
}

/// Looks at every video not looked at yet. `progress(fraction, file)` is
/// called after each one. Returns how many videos are ready to search.
pub fn index(files: &[PathBuf], mut progress: impl FnMut(f32, &Path)) -> Option<usize> {
    let files = video_files(files);
    if files.is_empty() {
        return Some(0);
    }
    let mut ready = 0;
    run(
        serde_json::json!({"job": "index", "model_dir": dir(), "ffmpeg": crate::tool_path("ffmpeg"), "cache": cache_dir(), "files": files, "step": 3}),
        |v| {
            if let (Some(p), Some(f)) = (v["progress"].as_f64(), v["file"].as_str()) {
                ready += 1;
                progress(p as f32, Path::new(f));
            }
        },
    )?;
    Some(ready)
}

/// One moment that matches a search.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub secs: f64,
    /// How well it matches; about 0.2 is weak, 0.3 is strong.
    pub score: f32,
}

/// The moments of `files` (only those already looked at) closest to `query`,
/// best first, at most one per 6 s of each video.
pub fn search(files: &[PathBuf], query: &str, limit: usize) -> Option<Vec<Hit>> {
    let files = video_files(files);
    if files.is_empty() || query.trim().is_empty() {
        return Some(Vec::new());
    }
    let done = run(serde_json::json!({"job": "search", "model_dir": dir(), "cache": cache_dir(), "files": files, "query": query, "limit": limit}), |_| {})?;
    Some(
        done["results"]
            .as_array()?
            .iter()
            .filter_map(|r| Some(Hit { path: PathBuf::from(r[0].as_str()?), secs: r[1].as_f64()?, score: r[2].as_f64()? as f32 }))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_to_search_is_quick_and_empty() {
        assert_eq!(super::search(&[], "karts", 5), Some(Vec::new()));
        assert_eq!(super::index(&[], |_, _| {}), Some(0));
    }
}
