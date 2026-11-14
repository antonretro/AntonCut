//! Moved clips (picture-in-picture and keyframed motion) must be drawn over
//! the storyline, in the right place, the same in the viewer and the
//! export. Skipped without ffmpeg.

use retrocut_core::{MediaItem, Motion, Project, Time};
use retrocut_playback::decode::{decode_video, VideoJob};
use retrocut_playback::export::{export, Encoder, ExportJob};
use retrocut_playback::plan;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;

fn have_ffmpeg() -> bool {
    retrocut_media::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn clip(path: &Path, colour: &str) -> MediaItem {
    let ok = retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={colour}:s=320x180:r=30:d=3"), "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv444p"])
        .arg(path)
        .status()
        .unwrap();
    assert!(ok.success());
    MediaItem {
        id: 0,
        path: path.into(),
        name: colour.into(),
        duration: Time::from_secs(3.0),
        width: 320,
        height: 180,
        fps: 30.0,
        has_video: true,
        has_audio: false,
        vfr: false,
        still: false,
        codec: "h264".into(),
    }
}

/// The viewer's frame at `t`, drawn at 320x180.
fn viewer(p: &Project, t: f64) -> Vec<u8> {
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
            out: (320, 180),
            fps: plan.fps,
            blend: None,
            grade: None, effects: &[],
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

fn exported(p: &Project, t: f64, dir: &Path) -> Vec<u8> {
    let png = dir.join("f.png");
    let plan = plan(p).frame_at(Time::from_secs(t)).unwrap();
    let job = ExportJob { plan, size: (320, 180), backdrop: None, captions: None, overlay_from: Time::ZERO, out: png.clone(), encoder: Encoder::X264 };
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

fn px(f: &[u8], x: usize, y: usize) -> [u8; 3] {
    let i = (y * 320 + x) * 4;
    [f[i], f[i + 1], f[i + 2]]
}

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
fn picture_in_picture_and_keyframes_match_in_viewer_and_export() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let dir = std::env::temp_dir().join(format!("retrocut-motion-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::default();
    p.set_fps(30, 1);
    p.formats[p.active_format].width = 320;
    p.formats[p.active_format].height = 180;
    let red = p.add_media(clip(&dir.join("red.mp4"), "red"));
    let blue = p.add_media(clip(&dir.join("blue.mp4"), "blue"));
    let main = p.timeline.append(red, "red", Time::ZERO, Time::from_secs(3.0), Time::from_secs(3.0)).unwrap();
    let pip = p.timeline.connect(main, Time::ZERO, blue, "blue", Time::ZERO, Time::from_secs(3.0), 1).unwrap();

    // A still picture-in-picture in the bottom right.
    *p.timeline.motion_mut(pip).unwrap() = Motion::preset("Bottom right", Time::from_secs(3.0)).unwrap();
    let v = viewer(&p, 1.0);
    assert_eq!(px(&v, 20, 20)[0] > 200, true, "red shows top left: {:?}", px(&v, 20, 20));
    assert!(px(&v, 256, 130)[2] > 200 && px(&v, 256, 130)[0] < 60, "blue bottom right: {:?}", px(&v, 256, 130));
    let e = exported(&p, 1.0, &dir);
    assert!(diff(&v, &e) < 2.0, "viewer vs export: {}", diff(&v, &e));

    // A keyframed slide in from the left: halfway through it is on its way.
    *p.timeline.motion_mut(pip).unwrap() = Motion::preset("Slide in from left", Time::from_secs(3.0)).unwrap();
    let v = viewer(&p, 0.25);
    let e = exported(&p, 0.25, &dir);
    assert!(diff(&v, &e) < 2.0, "viewer vs export mid-slide: {}", diff(&v, &e));
    // Part blue (arrived on the left), part red (not yet on the right).
    assert!(px(&v, 10, 90)[2] > 200, "{:?}", px(&v, 10, 90));
    assert!(px(&v, 310, 90)[0] > 200, "{:?}", px(&v, 310, 90));
    // Done sliding: blue fills the frame.
    let v = viewer(&p, 1.5);
    assert!(px(&v, 310, 90)[2] > 200, "{:?}", px(&v, 310, 90));
    std::fs::remove_dir_all(&dir).ok();
}
