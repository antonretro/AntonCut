//! Footage search: find moments in videos by describing them ("racing karts",
//! "a dark cave", "a menu screen").
//!
//! Uses the CLIP model already used by menu spotting (image half) plus its
//! text half, in `<cache root>\models\clip-b32\`:
//! `vision_model_quantized.onnx`, `text_model_quantized.onnx`, `tokenizer.json`
//! (Xenova/clip-vit-base-patch32, MIT), run by `crate::clip`; quietly does
//! nothing without them.
//!
//! Each video is looked at once (a frame about every 3 s, keyframes only)
//! and its 512 numbers per frame are kept in `<cache root>\clip_index`, so a
//! search afterwards takes about a second for a whole library.
//! Everything runs on this PC.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::clip::{self, DIM, SIDE};

/// About one frame every this many seconds is looked at.
const STEP: f64 = 3.0;

fn cache_dir() -> PathBuf {
    crate::cache::root_dir().join("clip_index")
}

/// Whether footage search can run here.
pub fn available() -> bool {
    clip::can_read()
}

/// What was seen in one video: frame times and their 512 numbers each.
struct Seen {
    times: Vec<f32>,
    embeds: Vec<f32>,
}

fn index_path(file: &Path) -> Option<PathBuf> {
    Some(cache_dir().join(format!("{}.clip", crate::cache::asset_key(file)?)))
}

fn save(path: &Path, seen: &Seen) -> Option<()> {
    let mut b = Vec::with_capacity(8 + seen.times.len() * 4 + seen.embeds.len() * 4);
    b.extend_from_slice(b"ACL1");
    b.extend_from_slice(&(seen.times.len() as u32).to_le_bytes());
    for v in seen.times.iter().chain(&seen.embeds) {
        b.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::create_dir_all(path.parent()?).ok()?;
    let part = path.with_extension("part");
    std::fs::write(&part, b).ok()?;
    std::fs::rename(&part, path).ok()
}

fn load(path: &Path) -> Option<Seen> {
    let b = std::fs::read(path).ok()?;
    if b.get(..4)? != b"ACL1" {
        return None;
    }
    let n = u32::from_le_bytes(b.get(4..8)?.try_into().ok()?) as usize;
    let floats: Vec<f32> = b.get(8..)?.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    (floats.len() == n * (1 + DIM)).then(|| Seen { times: floats[..n].to_vec(), embeds: floats[n..].to_vec() })
}

/// Loaded indexes, kept for the next search.
fn loaded(file: &Path) -> Option<Arc<Seen>> {
    static L: OnceLock<Mutex<HashMap<PathBuf, Arc<Seen>>>> = OnceLock::new();
    let path = index_path(file)?;
    let map = L.get_or_init(Default::default);
    if let Some(s) = map.lock().ok()?.get(&path) {
        return Some(s.clone());
    }
    let s = Arc::new(load(&path)?);
    map.lock().ok()?.insert(path, s.clone());
    Some(s)
}

/// Keyframes about `STEP` s apart, as (seconds, 224x224 RGB).
fn frames(file: &Path) -> Option<(Vec<f32>, Vec<Vec<u8>>)> {
    // showinfo reports each frame's time at the info level.
    let out = crate::command("ffmpeg")
        .args(["-v", "info", "-nostats", "-hide_banner", "-nostdin", "-skip_frame", "nokey", "-i"])
        .arg(file)
        .args([
            "-vf",
            &format!(r"select='isnan(prev_selected_t)+gte(t-prev_selected_t\,{STEP})',scale={SIDE}:{SIDE}:flags=bilinear,showinfo"),
            "-fps_mode",
            "vfr",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .output()
        .ok()?;
    let times: Vec<f32> = String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter_map(|l| l.split("pts_time:").nth(1)?.split_whitespace().next()?.parse().ok())
        .collect();
    let pics: Vec<Vec<u8>> = out.stdout.chunks_exact(SIDE * SIDE * 3).map(|c| c.to_vec()).collect();
    let n = times.len().min(pics.len());
    Some((times[..n].to_vec(), pics[..n].to_vec()))
}

/// Look at one video now (if not looked at yet).
fn look_at(file: &Path) -> Option<()> {
    let path = index_path(file)?;
    if path.is_file() {
        return Some(());
    }
    let (times, pics) = frames(file)?;
    let embeds = clip::embed_images(&pics)?.concat();
    save(&path, &Seen { times, embeds })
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
    if !available() {
        return None;
    }
    let mut ready = 0;
    for (i, f) in files.iter().enumerate() {
        if look_at(f).is_some() {
            ready += 1;
        }
        progress((i + 1) as f32 / files.len() as f32, f);
    }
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
    let q = clip::embed_text(query)?;
    let mut found: Vec<(f32, &PathBuf, f32)> = Vec::new();
    for f in &files {
        let Some(seen) = loaded(f) else { continue };
        for (k, t) in seen.times.iter().enumerate() {
            let e = &seen.embeds[k * DIM..(k + 1) * DIM];
            found.push((e.iter().zip(&q).map(|(a, b)| a * b).sum(), f, *t));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<Hit> = Vec::new();
    for (score, f, t) in found {
        if out.iter().any(|h| &h.path == f && (h.secs - t as f64).abs() < 6.0) {
            continue;
        }
        out.push(Hit { path: (*f).clone(), secs: t as f64, score });
        if out.len() >= limit {
            break;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn nothing_to_search_is_quick_and_empty() {
        assert_eq!(super::search(&[], "karts", 5), Some(Vec::new()));
        assert_eq!(super::index(&[], |_, _| {}), Some(0));
    }
}
