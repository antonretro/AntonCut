//! Menu spotting: how likely a moment of a video is a menu, results, title,
//! loading or system screen rather than gameplay, so footage pickers skip
//! it and Check the shots can point it out.
//!
//! It needs two things on the PC, and quietly does nothing without them:
//! - the CLIP image model in `<cache root>\models\clip-b32\vision_model_quantized.onnx`
//!   (openai clip-vit-base-patch32 as ONNX, 89 MB);
//! - a Python with `onnxruntime` (`RETROCUT_MENU_PYTHON`, else `python`).
//!
//! The helper script and the small trained layer on top of CLIP are built
//! into AntonCut (`assets/`) and written next to the model when first used.
//! Trained on 264 frames from 44 videos of Anthony's library, labelled by
//! eye; on videos it hadn't seen it caught 65 of 80 menus and wrongly
//! flagged 5 of 184 gameplay frames.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;

const SCRIPT: &str = include_str!("../assets/menu_spot.py");
const PROBE: &str = include_str!("../assets/menu_probe.json");

/// Odds above this count as a menu.
pub const THRESHOLD: f32 = 0.85;

fn dir() -> PathBuf {
    crate::cache::root_dir().join("models").join("clip-b32")
}

pub fn model_path() -> PathBuf {
    dir().join("vision_model_quantized.onnx")
}

fn python() -> String {
    std::env::var("RETROCUT_MENU_PYTHON").unwrap_or_else(|_| "python".into())
}

/// Whether menu spotting can run here (checked once).
pub fn available() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        model_path().is_file()
            && crate::command(&python())
                .args(["-c", "import onnxruntime, numpy"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
    })
}

/// The helper and the trained layer, written next to the model if they
/// aren't there or have changed.
fn files() -> Option<(PathBuf, PathBuf)> {
    let (script, probe) = (dir().join("menu_spot.py"), dir().join("menu_probe.json"));
    for (path, text) in [(&script, SCRIPT), (&probe, PROBE)] {
        if std::fs::read_to_string(path).ok().as_deref() != Some(text) {
            std::fs::write(path, text).ok()?;
        }
    }
    Some((script, probe))
}

/// The odds (0..1) that each moment is a menu or similar screen, in order;
/// -1 where the frame couldn't be read. None when menu spotting can't run.
pub fn menu_odds(items: &[(&Path, f64)]) -> Option<Vec<f32>> {
    if items.is_empty() || !available() {
        return None;
    }
    let (script, probe) = files()?;
    let job = serde_json::json!({
        "model": model_path(),
        "probe": probe,
        "ffmpeg": crate::tool_path("ffmpeg"),
        "items": items.iter().map(|(p, t)| serde_json::json!([p, t])).collect::<Vec<_>>(),
    });
    let mut child = crate::command(&python()).arg(&script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    child.stdin.take()?.write_all(job.to_string().as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let odds: Vec<f32> = v["odds"].as_array()?.iter().map(|x| x.as_f64().unwrap_or(-1.0) as f32).collect();
    (odds.len() == items.len()).then_some(odds)
}

/// Whether each moment is a menu (false where unknown). None when menu
/// spotting can't run.
pub fn are_menus(items: &[(&Path, f64)]) -> Option<Vec<bool>> {
    menu_odds(items).map(|o| o.into_iter().map(|x| x > THRESHOLD).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_trained_layer_is_whole() {
        let v: serde_json::Value = serde_json::from_str(super::PROBE).unwrap();
        assert_eq!(v["w"].as_array().unwrap().len(), 512);
        assert!(v["b"].is_number());
    }
}
