//! A graded clip must look the same in the viewer and in the export, and
//! the grade must really change the picture. Skipped without ffmpeg.

use retrocut_core::{Grade, MediaItem, Palette, Project, Time};
use retrocut_playback::decode::{decode_video, fit, VideoJob};
use retrocut_playback::export::{export, Encoder, ExportJob};
use retrocut_playback::{plan, PREVIEW_MAX};
use std::io::Read;
use std::process::Stdio;

fn have_ffmpeg() -> bool {
    retrocut_media::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn viewer_frame(p: &Project) -> (u32, u32, Vec<u8>) {
    let plan = plan(p);
    let seg = &plan.video[0];
    let src = seg.source.as_ref().unwrap();
    let out = src.preview_size(fit(320, 180, PREVIEW_MAX));
    let mut got = Vec::new();
    decode_video(
        &VideoJob {
            path: &src.path,
            still: false,
            source_time: src.source_in,
            length: Time::from_secs(1.0),
            source_size: (src.width, src.height),
            out,
            fps: plan.fps,
            blend: None,
            grade: src.grade.as_ref(), effects: &src.effects,
            layered: None,
        },
        |_, rgba| {
            got = rgba;
            false
        },
    )
    .unwrap();
    (out.0, out.1, got)
}

fn export_frame(p: &Project, dir: &std::path::Path) -> Vec<u8> {
    let png = dir.join("frame.png");
    let job = ExportJob { plan: plan(p), size: (320, 180), backdrop: None, captions: None, overlay_from: Time::ZERO, out: png.clone(), encoder: Encoder::X264 };
    export(&job, |_, _| true).unwrap();
    let mut raw = Vec::new();
    retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&png)
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
        .stdout
        .unwrap()
        .read_to_end(&mut raw)
        .unwrap();
    raw
}

/// Mean difference per colour value, ignoring alpha.
fn diff(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mut sum = 0u64;
    for (x, y) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        for k in 0..3 {
            sum += (x[k] as i32 - y[k] as i32).unsigned_abs() as u64;
        }
    }
    sum as f64 / (a.len() / 4 * 3) as f64
}

#[test]
fn a_grade_looks_the_same_in_the_viewer_and_the_export() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let dir = std::env::temp_dir().join(format!("retrocut-grade-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let clip = dir.join("clip.mp4");
    let made = retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=2", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv444p"])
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
        duration: Time::from_secs(2.0),
        width: 320,
        height: 180,
        fps: 30.0,
        has_video: true,
        has_audio: false,
        vfr: false,
        still: false,
        codec: "h264".into(),
    });
    let c = p.timeline.append(id, "clip", Time::ZERO, Time::from_secs(2.0), Time::from_secs(2.0)).unwrap();

    let (_, _, plain) = viewer_frame(&p);
    *p.timeline.grade_mut(c).unwrap() = Grade {
        exposure: 0.3,
        contrast: 0.4,
        temperature: 0.5,
        midtones: [0.0, 0.6],
        palette: Palette::Mono,
        scanlines: 0.5,
        vignette: 0.4,
        curves: retrocut_core::grade::Curves { master: vec![[0.0, 0.0], [0.4, 0.3], [1.0, 1.0]], ..Default::default() },
        ranges: [[0.3, 0.5, 0.0], [0.0; 3], [0.0; 3], [0.0; 3], [-0.2, 0.0, 0.3], [0.0; 3]],
        mask: Some(retrocut_core::grade::Mask::default()),
        ..Grade::default()
    };
    let (w, h, viewer) = viewer_frame(&p);
    assert_eq!((w, h), (320, 180));
    let exported = export_frame(&p, &dir);

    // The grade changed the picture a lot...
    assert!(diff(&plain, &viewer) > 20.0, "grade did nothing: {}", diff(&plain, &viewer));
    // ...made it black and white...
    for px in viewer.chunks_exact(4).step_by(97) {
        assert!((px[0] as i32 - px[1] as i32).abs() <= 1 && (px[1] as i32 - px[2] as i32).abs() <= 1, "{px:?}");
    }
    // ...and the export shows the same picture.
    let d = diff(&viewer, &exported);
    assert!(d < 2.0, "viewer and export differ by {d}");
    std::fs::remove_dir_all(&dir).ok();
}
