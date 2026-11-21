//! Menu spotting: how likely a moment of a video is a menu, results, title,
//! loading or system screen rather than gameplay, so footage pickers skip
//! it and Check the shots can point it out.
//!
//! It needs the CLIP image model (`crate::clip`) and quietly does nothing
//! without it. The small trained layer on top of CLIP is built into
//! AntonCut (`assets/menu_probe.json`).
//! Trained on 264 frames from 44 videos of Anthony's library, labelled by
//! eye; on videos it hadn't seen it caught 65 of 80 menus and wrongly
//! flagged 5 of 184 gameplay frames.

use std::path::Path;
use std::sync::OnceLock;

const PROBE: &str = include_str!("../assets/menu_probe.json");

/// Odds above this count as a menu.
pub const THRESHOLD: f32 = 0.85;

pub fn model_path() -> std::path::PathBuf {
    crate::clip::vision_path()
}

/// Whether menu spotting can run here.
pub fn available() -> bool {
    crate::clip::can_see()
}

/// The trained layer: 512 weights and a bias.
fn probe() -> Option<&'static (Vec<f32>, f32)> {
    static P: OnceLock<Option<(Vec<f32>, f32)>> = OnceLock::new();
    P.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(PROBE).ok()?;
        let w: Vec<f32> = v["w"].as_array()?.iter().filter_map(|x| x.as_f64().map(|x| x as f32)).collect();
        Some((w, v["b"].as_f64()? as f32))
    })
    .as_ref()
}

/// The frame at `t`, the whole picture squashed to 224x224 (as trained).
fn frame(path: &Path, t: f64) -> Option<Vec<u8>> {
    let side = crate::clip::SIDE;
    let out = crate::command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-ss", &format!("{:.3}", t.max(0.0)), "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", &format!("scale={side}:{side}:flags=bicubic"), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .ok()?;
    (out.stdout.len() >= side * side * 3).then(|| out.stdout[..side * side * 3].to_vec())
}

/// The odds (0..1) that each moment is a menu or similar screen, in order;
/// -1 where the frame couldn't be read. None when menu spotting can't run.
pub fn menu_odds(items: &[(&Path, f64)]) -> Option<Vec<f32>> {
    if items.is_empty() || !available() {
        return None;
    }
    let (w, b) = probe()?;
    let pics: Vec<Option<Vec<u8>>> = items.iter().map(|(p, t)| frame(p, *t)).collect();
    // One at a time, as it was trained: the model scales its numbers over
    // the whole batch, so pictures run together nudge each other.
    let mut embeds = pics.iter().flatten().map(|p| crate::clip::embed_images(std::slice::from_ref(p)).and_then(|mut e| e.pop())).collect::<Option<Vec<_>>>()?.into_iter();
    Some(
        pics.iter()
            .map(|p| match p {
                None => -1.0,
                Some(_) => embeds.next().map_or(-1.0, |e| {
                    let z: f32 = e.iter().zip(w).map(|(a, b)| a * b).sum::<f32>() + b;
                    1.0 / (1.0 + (-z).exp())
                }),
            })
            .collect(),
    )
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
