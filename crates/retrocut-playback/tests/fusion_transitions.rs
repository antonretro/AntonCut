//! Transitions rebuilt from Resolve's Fusion templates
//! (`retrocut_core::fusion_fx`) must move the picture the way the template's
//! nodes say, and be drawn the same in the viewer and the export. Skipped
//! without ffmpeg.

use retrocut_core::{MediaItem, Project, Time};
use retrocut_playback::decode::{decode_video, VideoJob};
use retrocut_playback::export::{export, Encoder, ExportJob};
use retrocut_playback::plan;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;

const W: usize = 320;
const H: usize = 180;

fn have_ffmpeg() -> bool {
    retrocut_media::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// A 3 second clip drawn by the lavfi `source`.
fn clip(path: &Path, source: &str) -> MediaItem {
    let ok = retrocut_media::command("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", source, "-t", "3", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv444p"]).arg(path).status().unwrap();
    assert!(ok.success());
    MediaItem {
        id: 0,
        path: path.into(),
        name: source.into(),
        duration: Time::from_secs(3.0),
        width: W as u32,
        height: H as u32,
        fps: 30.0,
        has_video: true,
        has_audio: false,
        vfr: false,
        still: false,
        codec: "h264".into(),
    }
}

fn viewer(p: &Project, t: f64) -> Vec<u8> {
    let plan = plan(p);
    let at = Time::from_secs(t);
    let seg = plan.video_at(at).unwrap();
    let one = seg.from_offset(at - seg.start);
    let mut got = Vec::new();
    decode_video(
        &VideoJob { path: Path::new(""), still: false, source_time: Time::ZERO, length: Time::from_secs(0.5), source_size: (0, 0), out: (W as u32, H as u32), fps: plan.fps, blend: None, grade: None, effects: &[], layered: Some(&one) },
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
    let job = ExportJob { plan, size: (W as u32, H as u32), backdrop: None, captions: None, overlay_from: Time::ZERO, out: png.clone(), encoder: Encoder::X264 };
    export(&job, |_, _| true).unwrap();
    let mut raw = Vec::new();
    retrocut_media::command("ffmpeg").args(["-v", "error", "-i"]).arg(&png).args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"]).stdout(Stdio::piped()).spawn().unwrap().stdout.unwrap().read_to_end(&mut raw).unwrap();
    raw
}

fn px(f: &[u8], x: usize, y: usize) -> [u8; 3] {
    let i = (y * W + x) * 4;
    [f[i], f[i + 1], f[i + 2]]
}

fn diff(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: u64 = a.chunks_exact(4).zip(b.chunks_exact(4)).map(|(x, y)| (0..3).map(|k| (x[k] as i32 - y[k] as i32).unsigned_abs() as u64).sum::<u64>()).sum();
    sum as f64 / (a.len() / 4 * 3) as f64
}

fn near(got: [u8; 3], want: [u8; 3]) -> bool {
    (0..3).all(|k| (got[k] as i32 - want[k] as i32).abs() <= 26)
}

#[test]
fn fusion_template_transitions_move_as_their_nodes_say() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let dir = std::env::temp_dir().join(format!("retrocut-fusion-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project::default();
    p.set_fps(30, 1);
    p.formats[p.active_format].width = W as u32;
    p.formats[p.active_format].height = H as u32;
    // Outgoing: red on the left half, lime on the right. Incoming: blue.
    let halves = p.add_media(clip(&dir.join("halves.mp4"), "color=c=red:s=160x180:r=30[l];color=c=lime:s=160x180:r=30[r];[l][r]hstack"));
    let blue = p.add_media(clip(&dir.join("blue.mp4"), "color=c=blue:s=320x180:r=30"));
    let a = p.timeline.append(halves, "halves", Time::ZERO, Time::from_secs(3.0), Time::from_secs(3.0)).unwrap();
    p.timeline.append(blue, "blue", Time::ZERO, Time::from_secs(3.0), Time::from_secs(3.0)).unwrap();
    // One second, centred on the cut at 3.0: it runs from 2.5 to 3.5.
    let look = |p: &mut Project, kind: &str| {
        p.timeline.set_transition(a, kind, Time::from_secs(1.0)).unwrap();
    };

    // Slide Right, 0.4 of the way through: the cubic curve has moved it
    // 25.6% of the frame, and both pictures are mixed by the same 25.6%.
    // The old picture's edge is at x = 160 + 82. Left of where it came
    // from is its mirror image (red), not the new picture.
    look(&mut p, "fu-slide-right");
    let v = viewer(&p, 2.9);
    assert!(near(px(&v, 200, 90), [190, 0, 65]), "red has moved right: {:?}", px(&v, 200, 90));
    assert!(near(px(&v, 290, 90), [0, 190, 65]), "lime still at the far right: {:?}", px(&v, 290, 90));
    assert!(near(px(&v, 30, 90), [190, 0, 65]), "mirror image at the left: {:?}", px(&v, 30, 90));
    let e = exported(&p, 2.9, &dir);
    assert!(diff(&v, &e) < 2.0, "viewer vs export, Slide Right: {}", diff(&v, &e));
    // On the cut it is half and half everywhere.
    let v = viewer(&p, 3.0);
    assert!((px(&v, 100, 90)[2] as i32 - 128).abs() < 26, "{:?}", px(&v, 100, 90));

    // Slide and Hold (Right): half-way, it is holding 31% across. The new
    // picture has pushed in from the left; nothing is mixed.
    look(&mut p, "fu-hold-right");
    let v = viewer(&p, 3.0);
    assert!(near(px(&v, 60, 90), [0, 0, 255]), "blue has pushed in: {:?}", px(&v, 60, 90));
    assert!(near(px(&v, 140, 90), [255, 0, 0]), "red pushed along: {:?}", px(&v, 140, 90));
    assert!(near(px(&v, 300, 90), [0, 255, 0]), "{:?}", px(&v, 300, 90));
    // Still holding a fifth of a second later.
    let later = viewer(&p, 3.2);
    assert!(near(px(&later, 60, 90), [0, 0, 255]) && near(px(&later, 140, 90), [255, 0, 0]), "holds");
    let e = exported(&p, 3.0, &dir);
    assert!(diff(&v, &e) < 2.0, "viewer vs export, Slide and Hold: {}", diff(&v, &e));

    // Fall and Bounce: 0.3 of the way the new picture has come down over
    // the top 43%; at its first landing (1 / 2.75) it covers the frame,
    // then it bounces back up off the bottom.
    look(&mut p, "fu-fall-bounce");
    let v = viewer(&p, 2.8);
    assert!(near(px(&v, 60, 30), [0, 0, 255]), "blue coming down: {:?}", px(&v, 60, 30));
    assert!(near(px(&v, 60, 150), [255, 0, 0]), "red still below: {:?}", px(&v, 60, 150));
    let bounced = viewer(&p, 3.0);
    assert!(near(px(&bounced, 60, 30), [0, 0, 255]) && near(px(&bounced, 60, 170), [255, 0, 0]), "in the air again: {:?}", px(&bounced, 60, 170));
    let e = exported(&p, 2.8, &dir);
    assert!(diff(&v, &e) < 2.0, "viewer vs export, Fall and Bounce: {}", diff(&v, &e));

    // Inverse Flash: just before the cut, the old picture as a negative.
    look(&mut p, "fu-inverse-flash");
    let v = viewer(&p, 2.9);
    assert!(near(px(&v, 60, 90), [255, 0, 0]), "not yet: {:?}", px(&v, 60, 90));
    let v = viewer(&p, 3.0);
    // Half blue, half red, turned fully negative.
    assert!(near(px(&v, 60, 90), [128, 255, 128]), "negative at the peak: {:?}", px(&v, 60, 90));

    // Every look renders, starts on the old picture and ends on the new one.
    for (kind, _) in retrocut_core::fusion_fx::kinds() {
        look(&mut p, kind);
        let first = viewer(&p, 2.5);
        assert!(near(px(&first, 60, 90), [255, 0, 0]) && near(px(&first, 260, 90), [0, 255, 0]), "{kind} starts on the old picture: {:?}", px(&first, 60, 90));
        let last = viewer(&p, 3.5);
        assert!(near(px(&last, 60, 90), [0, 0, 255]), "{kind} ends on the new picture: {:?}", px(&last, 60, 90));
    }
    std::fs::remove_dir_all(&dir).ok();
}
