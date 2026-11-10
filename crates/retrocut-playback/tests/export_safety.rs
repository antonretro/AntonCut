//! Exports must never leave a broken or partial file behind. These run real
//! ffmpeg renders and are skipped when ffmpeg isn't installed.

use retrocut_core::{MediaItem, Project, Time};
use retrocut_playback::export::{estimate_bytes, export, partial_path, verify, Encoder, ExportJob};
use retrocut_playback::plan;
use std::path::{Path, PathBuf};
use std::process::Stdio;

fn have_ffmpeg() -> bool {
    retrocut_media::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("retrocut-safety-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A 3 s test clip with picture and a tone, and an export job for it.
fn job(d: &Path, out: &str) -> ExportJob {
    let clip = d.join("clip.mp4");
    let made = retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=160x90:r=30:d=3", "-f", "lavfi", "-i", "sine=f=440:d=3"])
        .args(["-c:v", "mpeg4", "-q:v", "3", "-c:a", "aac", "-shortest"])
        .arg(&clip)
        .status()
        .unwrap();
    assert!(made.success());
    let mut p = Project::default();
    p.set_fps(30, 1);
    let id = p.add_media(MediaItem {
        id: 0,
        path: clip,
        name: "clip".into(),
        duration: Time::from_secs(3.0),
        width: 160,
        height: 90,
        fps: 30.0,
        has_video: true,
        has_audio: true,
        vfr: false,
        still: false,
        codec: "mpeg4".into(),
    });
    p.timeline.append(id, "clip", Time::ZERO, Time::from_secs(3.0), Time::from_secs(3.0)).unwrap();
    ExportJob { plan: plan(&p), size: (320, 180), backdrop: None, captions: None, overlay_from: Time::ZERO, out: d.join(out), encoder: Encoder::X264 }
}

#[test]
fn a_finished_export_is_checked_then_moved_into_place() {
    if !have_ffmpeg() {
        return;
    }
    let d = dir("ok");
    let job = job(&d, "out.mp4");
    let mut stages = Vec::new();
    let report = export(&job, |_, stage| {
        if stages.last().map(String::as_str) != Some(stage) {
            stages.push(stage.to_string());
        }
        true
    })
    .unwrap();
    assert_eq!(report.frames, 90, "3 s at 30 fps");
    assert!(report.audio);
    assert_eq!(report.size, (320, 180));
    assert!(job.out.is_file());
    assert!(!partial_path(&job.out).exists(), "no partial file left");
    assert!(stages.contains(&"Checking".to_string()), "{stages:?}");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_cancelled_export_leaves_nothing_and_keeps_the_old_file() {
    if !have_ffmpeg() {
        return;
    }
    let d = dir("cancel");
    let job = job(&d, "out.mp4");
    std::fs::write(&job.out, b"the old export").unwrap();
    let err = export(&job, |_, _| false).unwrap_err();
    assert_eq!(err, "cancelled");
    assert_eq!(std::fs::read(&job.out).unwrap(), b"the old export", "the old file is untouched");
    assert!(!partial_path(&job.out).exists(), "no partial file left");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn a_file_cut_short_fails_the_check() {
    if !have_ffmpeg() {
        return;
    }
    let d = dir("short");
    let job = job(&d, "out.mp4");
    let report = export(&job, |_, _| true).unwrap();
    // Cut the finished file in half, as a crash mid-write would.
    let bytes = std::fs::read(&report.path).unwrap();
    let short = d.join("short.mp4");
    std::fs::write(&short, &bytes[..bytes.len() / 2]).unwrap();
    let err = verify(&short, 3.0, (320, 180), (30, 1), |_| true).unwrap_err();
    assert!(!err.is_empty());
    // And a complete file of the wrong length is caught by its frame count.
    let err = verify(&report.path, 5.0, (320, 180), (30, 1), |_| true).unwrap_err();
    assert!(err.contains("stopped early"), "{err}");
    std::fs::remove_dir_all(&d).ok();
}

#[test]
fn space_estimate_is_generous() {
    // 10 minutes of 1080p60 comfortably above what x264 at CRF 18 writes (~1 GB).
    let gb = estimate_bytes(600.0, (1920, 1080), (60, 1)) as f64 / 1_073_741_824.0;
    assert!(gb > 1.5 && gb < 3.5, "{gb}");
}
