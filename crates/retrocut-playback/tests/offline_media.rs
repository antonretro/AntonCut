//! A clip whose file has gone (moved, renamed, drive unplugged) must not
//! stop the viewer or an export: it is drawn as a dark red "Media offline"
//! card, and the clips around it still play. Skipped without ffmpeg.

use retrocut_core::{MediaItem, Project, Time};
use retrocut_playback::decode::{decode_video, VideoJob};
use retrocut_playback::export::{export, Encoder, ExportJob};
use retrocut_playback::plan;
use std::path::Path;
use std::process::Stdio;

const W: usize = 320;
const H: usize = 180;

fn have_ffmpeg() -> bool {
    retrocut_media::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn item(path: &Path) -> MediaItem {
    MediaItem {
        id: 0,
        path: path.into(),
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

fn px(f: &[u8], x: usize, y: usize) -> [u8; 3] {
    let i = (y * W + x) * 4;
    [f[i], f[i + 1], f[i + 2]]
}

/// The card's dark red (0x5c1215), allowing for the encoder.
fn is_card(c: [u8; 3]) -> bool {
    (70..=115).contains(&c[0]) && c[1] < 45 && c[2] < 50
}

#[test]
fn a_missing_file_is_a_media_offline_card_in_the_viewer_and_the_export() {
    if !have_ffmpeg() {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let dir = std::env::temp_dir().join(format!("retrocut-offline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let blue = dir.join("blue.mp4");
    let ok = retrocut_media::command("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=blue:s=320x180:r=30:d=2", "-c:v", "libx264", "-qp", "0", "-pix_fmt", "yuv444p"]).arg(&blue).status().unwrap();
    assert!(ok.success());

    let mut p = Project::default();
    p.set_fps(30, 1);
    p.formats[p.active_format].width = W as u32;
    p.formats[p.active_format].height = H as u32;
    let here = p.add_media(item(&blue));
    let gone = p.add_media(item(&dir.join("moved-away.mp4")));
    let first = p.timeline.append(here, "blue", Time::ZERO, Time::from_secs(2.0), Time::from_secs(2.0)).unwrap();
    p.timeline.append(gone, "gone", Time::ZERO, Time::from_secs(2.0), Time::from_secs(2.0)).unwrap();

    // The clip that is there still plays; the missing one is the card.
    let v = viewer(&p, 0.5);
    assert!(px(&v, 20, 20)[2] > 200, "blue plays: {:?}", px(&v, 20, 20));
    let v = viewer(&p, 3.0);
    assert!(is_card(px(&v, 20, 20)), "card in the viewer: {:?}", px(&v, 20, 20));

    // A transition into the missing clip works too: half-way it is a mix.
    p.timeline.set_transition(first, "fade", Time::from_secs(1.0)).unwrap();
    let v = viewer(&p, 2.0);
    let mid = px(&v, 20, 20);
    assert!(mid[0] > 20 && mid[2] > 60, "blue mixing into the card: {mid:?}");

    // And the export finishes, with the card in it.
    let out = dir.join("out.mp4");
    let job = ExportJob { plan: plan(&p), size: (W as u32, H as u32), backdrop: None, captions: None, overlay_from: Time::ZERO, out: out.clone(), encoder: Encoder::X264 };
    export(&job, |_, _| true).unwrap();
    assert!(out.is_file());
    let mut frame = Vec::new();
    decode_video(
        &VideoJob { path: &out, still: false, source_time: Time::from_secs(3.5), length: Time::from_secs(0.2), source_size: (W as u32, H as u32), out: (W as u32, H as u32), fps: (30, 1), blend: None, grade: None, effects: &[], layered: None },
        |_, rgba| {
            frame = rgba;
            false
        },
    )
    .unwrap();
    assert!(is_card(px(&frame, 20, 20)), "card in the export: {:?}", px(&frame, 20, 20));
    std::fs::remove_dir_all(&dir).ok();
}
