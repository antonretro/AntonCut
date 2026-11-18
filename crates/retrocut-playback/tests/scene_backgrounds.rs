//! The abstract backgrounds (Aurora, Orbs, Prism and the rest) are drawn by
//! the app and streamed to ffmpeg. The viewer and the export must show the
//! same picture, the one the app drew for that moment of the clip, in every
//! output format. Skipped without ffmpeg.

use retrocut_core::{MediaItem, Project, Time};
use retrocut_media::background::{Background, Scene};
use retrocut_playback::decode::{decode_video, VideoJob};
use retrocut_playback::export::{export, Encoder, ExportJob};
use retrocut_playback::plan;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;

fn have_ffmpeg() -> bool {
    retrocut_media::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn viewer(p: &Project, t: f64, size: (u32, u32)) -> Vec<u8> {
    let plan = plan(p);
    let at = Time::from_secs(t);
    let seg = plan.video_at(at).unwrap();
    let one = seg.from_offset(at - seg.start);
    let mut got = Vec::new();
    decode_video(
        &VideoJob {
            path: Path::new(""),
            still: false,
            source_time: Time::ZERO,
            length: Time::from_secs(0.5),
            source_size: (0, 0),
            out: size,
            fps: plan.fps,
            blend: None,
            grade: None,
            effects: &[],
            layered: Some(&one),
        },
        |_, rgba| {
            got = rgba;
            false
        },
    )
    .unwrap();
    got
}

fn exported(p: &Project, t: f64, size: (u32, u32), dir: &Path) -> Vec<u8> {
    let png = dir.join("f.png");
    let plan = plan(p).frame_at(Time::from_secs(t)).unwrap();
    let job = ExportJob { plan, size, backdrop: None, captions: None, overlay_from: Time::ZERO, out: png.clone(), encoder: Encoder::X264 };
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

/// Mean difference per colour value between two RGBA pictures.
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
fn abstract_backgrounds_match_in_viewer_and_export_in_every_format() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let dir = std::env::temp_dir().join(format!("retrocut-scenes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // 16:9, 9:16 and 4:5, with a different look in each, and the rest at 16:9.
    let cases = [
        (Scene::Orbs, (320, 180)),
        (Scene::Ribbons, (180, 320)),
        (Scene::Dotwave, (192, 240)),
        (Scene::Aurora, (320, 180)),
        (Scene::Glass, (180, 320)),
        (Scene::Prism, (192, 240)),
    ];
    for (scene, size) in cases {
        let bg = Background::Scene(scene, None);
        let mut p = Project::default();
        p.set_fps(30, 1);
        p.formats[p.active_format].width = size.0;
        p.formats[p.active_format].height = size.1;
        let media = p.add_media(MediaItem {
            id: 0,
            path: bg.path(),
            name: bg.name(),
            duration: Time::from_secs(10.0),
            width: size.0,
            height: size.1,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            vfr: false,
            still: false,
            codec: "built-in".into(),
        });
        // The clip starts 2 s into the look and is 40 s long: longer than one loop.
        let forever = Time::from_secs(24.0 * 3600.0);
        p.timeline.append(media, &bg.name(), Time::from_secs(2.0), Time::from_secs(40.0), forever).unwrap();
        for t in [1.0, 30.0] {
            let (seen, saved) = (viewer(&p, t, size), exported(&p, t, size, &dir));
            let drawn = retrocut_media::scenes::render_rgba(scene, size, 2.0 + t);
            assert!(diff(&seen, &drawn) < 1.0, "{scene:?} {size:?} at {t}: the viewer is {:.2} away from the drawing", diff(&seen, &drawn));
            assert!(diff(&seen, &saved) < 3.0, "{scene:?} {size:?} at {t}: viewer and export differ by {:.2}", diff(&seen, &saved));
            // And it is the right moment, not just any frame of the look.
            let earlier = retrocut_media::scenes::render_rgba(scene, size, 2.0 + t - 3.0);
            assert!(diff(&saved, &earlier) > diff(&saved, &drawn) + 0.5, "{scene:?} at {t}: the export is not at the clip's own time");
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}
