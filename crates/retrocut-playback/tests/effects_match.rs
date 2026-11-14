//! Effects (the FX tab) must look the same in the viewer and the export,
//! must really change the picture, and an FX layer must change only what is
//! below it, only while it lasts. Skipped without ffmpeg.

use retrocut_core::effects::{self, Effect};
use retrocut_core::{MediaItem, Project, Time};
use retrocut_playback::decode::{decode_video, fit, VideoJob};
use retrocut_playback::export::{export, Encoder, ExportJob};
use retrocut_playback::{plan, PREVIEW_MAX};
use std::io::Read;
use std::path::Path;
use std::process::Stdio;

const W: usize = 320;
const H: usize = 180;

fn have_ffmpeg() -> bool {
    retrocut_media::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// A 2 second, very colourful clip.
fn clip(dir: &Path) -> MediaItem {
    let path = dir.join("clip.mp4");
    let ok = retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=2", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv444p"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(ok.success());
    MediaItem {
        id: 0,
        path,
        name: "clip".into(),
        duration: Time::from_secs(2.0),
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

/// The viewer's frame at `t`, the way the player asks for it.
fn viewer(p: &Project, t: f64) -> Vec<u8> {
    let plan = plan(p);
    let at = Time::from_secs(t);
    let seg = plan.video_at(at).unwrap();
    let one = seg.from_offset(at - seg.start);
    let mut got = Vec::new();
    let mut take = |_, rgba| {
        got = rgba;
        false
    };
    if one.layered() {
        let job = VideoJob { path: Path::new(""), still: false, source_time: Time::ZERO, length: Time::from_secs(0.5), source_size: (0, 0), out: (W as u32, H as u32), fps: plan.fps, blend: None, grade: None, effects: &[], layered: Some(&one) };
        decode_video(&job, &mut take).unwrap();
    } else {
        let src = one.source.as_ref().unwrap();
        let out = src.preview_size(fit(W as u32, H as u32, PREVIEW_MAX));
        assert_eq!(out, (W as u32, H as u32));
        let job = VideoJob { path: &src.path, still: false, source_time: src.source_in, length: Time::from_secs(0.5), source_size: (src.width, src.height), out, fps: plan.fps, blend: None, grade: src.grade.as_ref(), effects: &src.effects, layered: None };
        decode_video(&job, &mut take).unwrap();
    }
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

/// Mean difference per colour value, ignoring alpha.
fn diff(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: u64 = a.chunks_exact(4).zip(b.chunks_exact(4)).map(|(x, y)| (0..3).map(|k| (x[k] as i32 - y[k] as i32).unsigned_abs() as u64).sum::<u64>()).sum();
    sum as f64 / (a.len() / 4 * 3) as f64
}

/// How far from grey the picture is, on average.
fn colourful(f: &[u8]) -> f64 {
    let sum: u64 = f.chunks_exact(4).map(|p| (p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2])) as u64).sum();
    sum as f64 / (f.len() / 4) as f64
}

/// Mean brightness of the colour values.
fn brightness(f: &[u8]) -> f64 {
    let sum: u64 = f.chunks_exact(4).map(|p| p[0] as u64 + p[1] as u64 + p[2] as u64).sum();
    sum as f64 / (f.len() / 4 * 3) as f64
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("retrocut-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn two_effects_look_the_same_in_the_viewer_and_the_export() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let dir = temp_dir("fx");
    let mut p = Project::default();
    p.set_fps(30, 1);
    let id = p.add_media(clip(&dir));
    let c = p.timeline.append(id, "clip", Time::ZERO, Time::from_secs(2.0), Time::from_secs(2.0)).unwrap();
    let plain = viewer(&p, 0.5);
    *p.timeline.effects_mut(c).unwrap() = vec![Effect { amount: 1.0, ..Effect::new("mono") }, Effect { amount: 1.0, ..Effect::new("crt") }];
    let shown = viewer(&p, 0.5);
    let made = exported(&p, 0.5, &dir);
    assert!(diff(&plain, &shown) > 20.0, "the effects did nothing: {}", diff(&plain, &shown));
    assert!(colourful(&shown) < 3.0, "not black and white: {}", colourful(&shown));
    // ...and not simply black (a lost see-through plane once did that).
    assert!(brightness(&shown) > 40.0 && brightness(&made) > 40.0, "too dark: {} / {}", brightness(&shown), brightness(&made));
    let d = diff(&shown, &made);
    assert!(d < 2.0, "viewer and export differ by {d}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_fx_layer_greys_what_is_below_it_only_while_it_lasts() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let dir = temp_dir("fxlayer");
    let mut p = Project::default();
    p.set_fps(30, 1);
    let id = p.add_media(clip(&dir));
    let c = p.timeline.append(id, "clip", Time::ZERO, Time::from_secs(2.0), Time::from_secs(2.0)).unwrap();
    let f = p.format();
    let layer = p.add_media(MediaItem {
        id: 0,
        path: effects::LAYER_PATH.into(),
        name: "FX layer".into(),
        duration: Time::from_secs(effects::LAYER_SECS),
        width: f.width,
        height: f.height,
        fps: 30.0,
        has_video: true,
        has_audio: false,
        vfr: false,
        still: false,
        codec: "built-in".into(),
    });
    let l = p.timeline.connect(c, Time::from_secs(0.5), layer, "FX layer", Time::ZERO, Time::from_secs(1.0), 1).unwrap();
    *p.timeline.effects_mut(l).unwrap() = vec![Effect { amount: 1.0, ..Effect::new("mono") }];

    for (t, grey) in [(0.25, false), (1.0, true), (1.75, false)] {
        let shown = viewer(&p, t);
        let made = exported(&p, t, &dir);
        let c = colourful(&shown);
        assert_eq!(c < 3.0, grey, "at {t} s the picture is {c} from grey");
        assert!(brightness(&made) > 40.0, "at {t} s the export is too dark");
        // Outside the layer the viewer shows the plain clip straight from the
        // file, not through the frame compositor, so it is a little further
        // from the export's colour conversion; that has nothing to do with FX.
        let d = diff(&shown, &made);
        let most = if grey { 2.0 } else { 4.0 };
        assert!(d < most, "at {t} s viewer and export differ by {d}");
    }
    std::fs::remove_dir_all(&dir).ok();
}
