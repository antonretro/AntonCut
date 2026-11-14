//! AntonCut's speed benchmark: builds a busy one-minute edit from real
//! footage and times what an editor feels: jumping to a frame, playing,
//! and exporting. Run it before and after a speed change to see the gain.
//!
//! ```text
//! cargo run --release -p retrocut-playback --example bench -- <out.json> <video files...>
//! ```
//!
//! The edit: 30 two-second cuts taken from across the files, a transition
//! on every third cut, and the first file again as picture-in-picture for
//! ten seconds, at 1920x1080, 59.94 fps. A second, plain edit (cuts only)
//! shows the cost of the extra layers.

use retrocut_core::{MediaItem, Motion, Project, Time};
use retrocut_playback::decode::{decode_video, VideoJob};
use retrocut_playback::export::{export, Encoder, ExportJob};
use retrocut_playback::plan;
use std::path::{Path, PathBuf};
use std::time::Instant;

const CUTS: usize = 30;
const CUT_SECS: f64 = 2.0;
/// The viewer's usual decode size.
const PREVIEW: (u32, u32) = (960, 540);

fn item(path: &Path) -> MediaItem {
    let info = retrocut_media::probe(path).unwrap_or_else(|e| panic!("can't read {}: {e}", path.display()));
    MediaItem {
        id: 0,
        path: path.into(),
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        duration: Time::from_secs(info.duration.unwrap_or(0.0)),
        width: info.width,
        height: info.height,
        fps: info.fps,
        has_video: info.has_video,
        has_audio: info.has_audio,
        vfr: info.vfr,
        still: info.still,
        codec: info.video_codec,
    }
}

/// The benchmark edit. `busy` adds transitions and picture-in-picture.
fn edit(files: &[PathBuf], busy: bool) -> Project {
    let mut p = Project::default();
    p.set_fps(60000, 1001);
    let ids: Vec<_> = files.iter().map(|f| p.add_media(item(f))).collect();
    let mut clips = Vec::new();
    for i in 0..CUTS {
        let id = ids[i % ids.len()];
        let len = p.media(id).map_or(0.0, |m| m.duration.secs());
        // Spread the cuts across each file, so every jump is a real seek.
        let from = (len - CUT_SECS - 1.0).max(0.0) * ((i / ids.len()) as f64 + 0.5) / (CUTS / ids.len() + 1) as f64;
        let name = format!("cut {i}");
        let c = p.timeline.append(id, &name, Time::from_secs(from), Time::from_secs(CUT_SECS), Time::from_secs(len)).expect("append");
        clips.push(c);
    }
    if busy {
        for (n, c) in clips.iter().enumerate().filter(|(n, _)| n % 3 == 2 && *n + 1 < CUTS) {
            let kind = if n % 2 == 0 { "fade" } else { "fu-slide-right" };
            p.timeline.set_transition(*c, kind, Time::from_secs(0.5)).expect("transition");
        }
        let pip = p.timeline.connect(clips[2], Time::ZERO, ids[0], "pip", Time::from_secs(30.0), Time::from_secs(10.0), 1).expect("pip");
        if let Some(m) = p.timeline.connected.iter_mut().find(|c| c.id == pip) {
            m.motion = Motion::preset("Bottom right", Time::from_secs(10.0)).unwrap_or_default();
        }
    }
    p
}

/// Times to jump to: the same pseudo-random spread every run.
fn jumps(total: f64, n: usize) -> Vec<f64> {
    let mut x: u32 = 12345;
    (0..n)
        .map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (x >> 8) as f64 / (1u32 << 24) as f64 * (total - 1.0)
        })
        .collect()
}

/// Decode `frames` frames from timeline time `at` at the preview size, as the
/// viewer does. Returns (seconds to the first frame, seconds for all).
fn decode(p: &Project, at: f64, frames: u64) -> (f64, f64) {
    let plan = plan(p);
    let t = Time::from_secs(at);
    let Some(seg) = plan.video_at(t) else { return (0.0, 0.0) };
    let one = seg.from_offset(t - seg.start);
    let start = Instant::now();
    let mut first = None;
    let len = Time::from_secs((frames as f64 / 59.94).min((one.end - one.start).secs()));
    decode_video(
        &VideoJob { path: Path::new(""), still: false, source_time: Time::ZERO, length: len, source_size: (0, 0), out: PREVIEW, fps: plan.fps, blend: None, grade: None, effects: Default::default(), layered: Some(&one) },
        |n, _| {
            if first.is_none() {
                first = Some(start.elapsed().as_secs_f64());
            }
            n + 1 < frames
        },
    )
    .ok();
    (first.unwrap_or(0.0), start.elapsed().as_secs_f64())
}

fn median_p90(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2], v[(v.len() * 9 / 10).min(v.len() - 1)])
}

fn time_export(p: &Project, encoder: Encoder, out: &Path) -> Option<f64> {
    let start = Instant::now();
    let job = ExportJob { plan: plan(p), size: (1920, 1080), backdrop: None, captions: None, overlay_from: Time::ZERO, out: out.into(), encoder };
    match export(&job, |_, _| true) {
        Ok(_) => Some(start.elapsed().as_secs_f64()),
        Err(e) => {
            eprintln!("export with {encoder:?} failed: {e}");
            None
        }
    }
}

fn main() {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let (report, files) = args.split_first().expect("usage: bench <out.json> <video files...>");
    assert!(!files.is_empty(), "give at least one video file");
    let dir = report.parent().map(Path::to_path_buf).unwrap_or_default();
    let busy = edit(files, true);
    let plain = edit(files, false);
    let total = busy.timeline.duration().secs();
    println!("Edit: {CUTS} cuts, {total:.1} s, from {} file(s)", files.len());

    // Warm up the disk cache, so the first number isn't the disk.
    decode(&plain, 1.0, 1);

    let mut first = Vec::new();
    for at in jumps(total, 20) {
        first.push(decode(&busy, at, 1).0 * 1000.0);
    }
    let (jump_med, jump_p90) = median_p90(first);
    println!("Jump to a frame (busy edit): median {jump_med:.0} ms, slowest 10% {jump_p90:.0} ms");

    // Playing: one plain stretch and one through a transition.
    let (_, plain_secs) = decode(&plain, 0.2, 90);
    let (_, busy_secs) = decode(&busy, 2.0 * 3.0 - 0.6, 30);
    let play_plain = 90.0 / plain_secs.max(1e-6);
    let play_busy = 30.0 / busy_secs.max(1e-6);
    println!("Play at {}x{}: plain {play_plain:.0} fps, through a transition {play_busy:.0} fps (need 60)", PREVIEW.0, PREVIEW.1);

    let mut exports = Vec::new();
    for (label, project) in [("plain", &plain), ("busy", &busy)] {
        for (enc_label, enc) in [("x264", Encoder::X264), ("nvenc", Encoder::Nvenc)] {
            let out = dir.join(format!("bench-{label}-{enc_label}.mp4"));
            if let Some(s) = time_export(project, enc, &out) {
                println!("Export {label} edit, 1080p59.94, {enc_label}: {s:.1} s ({:.2}x real time)", total / s);
                exports.push(serde_json::json!({ "edit": label, "encoder": enc_label, "seconds": s, "realtime": total / s }));
            }
            std::fs::remove_file(&out).ok();
        }
    }

    let json = serde_json::json!({
        "edit_seconds": total,
        "jump_ms_median": jump_med,
        "jump_ms_p90": jump_p90,
        "play_fps_plain": play_plain,
        "play_fps_transition": play_busy,
        "exports": exports,
    });
    std::fs::write(report, serde_json::to_string_pretty(&json).unwrap_or_default()).ok();
    println!("Saved {}", report.display());
}
