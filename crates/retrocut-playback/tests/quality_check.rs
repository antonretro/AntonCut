//! The render checks find black, frozen and silent stretches in a finished
//! file at the right times. The test files are made by ffmpeg from its
//! built-in test sources. Skipped without ffmpeg.

use retrocut_playback::quality::check_file;
use std::path::PathBuf;
use std::process::Stdio;

fn have_ffmpeg() -> bool {
    retrocut_media::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Where test files go: the build cache's scratch folder on this PC (C: is
/// nearly full), or the temp folder anywhere else.
fn scratch() -> PathBuf {
    let here = PathBuf::from("D:/retrocut-build-cache/scratch/qc");
    if here.parent().is_some_and(|p| p.is_dir()) && std::fs::create_dir_all(&here).is_ok() {
        here
    } else {
        std::env::temp_dir()
    }
}

fn ffmpeg(args: &[&str]) {
    let ok = retrocut_media::command("ffmpeg").args(["-hide_banner", "-v", "error", "-y"]).args(args).stdin(Stdio::null()).status().is_ok_and(|s| s.success());
    assert!(ok, "ffmpeg could not make the test file");
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.2
}

#[test]
fn black_frozen_and_silent_stretches_are_found_at_the_right_time() {
    if !have_ffmpeg() {
        return;
    }
    let out = scratch().join(format!("qc-test-{}.mp4", std::process::id()));
    let out_s = out.display().to_string();
    // Moving 0-2 s, black 2-3.5 s, a still red frame 3.5-6.5 s, moving 6.5-8.5 s.
    // A tone throughout, silenced from 4 s to 7 s.
    ffmpeg(&[
        "-f", "lavfi", "-i", "testsrc2=s=320x240:r=30:d=2",
        "-f", "lavfi", "-i", "color=c=black:s=320x240:r=30:d=1.5",
        "-f", "lavfi", "-i", "color=c=red:s=320x240:r=30:d=3",
        "-f", "lavfi", "-i", "testsrc2=s=320x240:r=30:d=2",
        "-f", "lavfi", "-i", "sine=f=440:d=8.5:sample_rate=48000",
        "-filter_complex", "[0:v][1:v][2:v][3:v]concat=n=4:v=1:a=0[v];[4:a]volume=enable='between(t,4,7)':volume=0[a]",
        "-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", &out_s,
    ]);
    let check = check_file(&out, None, -14.0, |_| true);
    std::fs::remove_file(&out).ok();
    let check = check.expect("the check runs");
    let at = |kind: &str| check.problems.iter().filter(|p| p.kind == kind).map(|p| (p.at, p.end.unwrap_or(p.at))).collect::<Vec<_>>();

    let black = at("black");
    assert_eq!(black.len(), 1, "{:?}", check.problems);
    assert!(near(black[0].0, 2.0) && near(black[0].1, 3.5), "{black:?}");

    let frozen = at("frozen");
    assert_eq!(frozen.len(), 1, "{:?}", check.problems);
    assert!(near(frozen[0].0, 3.5) && near(frozen[0].1, 6.5), "{frozen:?}");

    let silence = at("silence");
    assert_eq!(silence.len(), 1, "{:?}", check.problems);
    assert!(near(silence[0].0, 4.0) && near(silence[0].1, 7.0), "{silence:?}");

    // A full-scale tone is loud and peaks high.
    assert!(check.found.loudness.is_some() && check.found.peak.is_some());
    assert!((check.seconds - 8.5).abs() < 0.1);
}

/// How long the check takes on a minute of 1080p60. Run by hand:
/// `cargo test -p retrocut-playback --test quality_check -- --ignored --nocapture`
#[test]
#[ignore]
fn timing_on_a_minute_of_1080p() {
    if !have_ffmpeg() {
        return;
    }
    // QC_FILE checks a real export instead of the made-up minute.
    let out = std::env::var("QC_FILE").map(PathBuf::from).unwrap_or_else(|_| scratch().join("qc-timing-1080p.mp4"));
    let out_s = out.display().to_string();
    if !out.is_file() {
        ffmpeg(&[
            "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=60:d=60",
            "-f", "lavfi", "-i", "sine=f=440:d=60:sample_rate=48000",
            "-c:v", "libx264", "-preset", "ultrafast", "-crf", "23", "-pix_fmt", "yuv420p", "-c:a", "aac", &out_s,
        ]);
    }
    let check = check_file(&out, None, -14.0, |_| true).expect("the check runs");
    println!("{} ({:.1} s long) checked in {:.1} s", out.display(), check.seconds, check.took);
    for p in &check.problems {
        println!("  {} {} {}: {}", review_clock(p.at), p.severity.name(), p.kind, p.text);
    }
    println!("  loudness {:?} LUFS, true peak {:?} dBTP", check.found.loudness, check.found.peak);
}

fn review_clock(secs: f64) -> String {
    retrocut_core::review::clock(secs)
}
