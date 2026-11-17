//! Frame accuracy of the preview decoder, checked on a real file.
//!
//! The test clip is red for 2 s and then blue, at 30 fps. A timeline clip
//! that starts 1.3 s into it (not on a keyframe) must show red for exactly
//! 21 frames and blue from frame 21 on. Skipped when ffmpeg isn't installed.

use retrocut_core::{MediaItem, Project, Time};
use retrocut_playback::decode::{decode_video, fit, VideoJob};
use retrocut_playback::{plan, PREVIEW_MAX};
use std::process::Stdio;

#[test]
fn a_cut_off_a_keyframe_lands_on_the_right_frame() {
    let have_ffmpeg = retrocut_media::command("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !have_ffmpeg {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let path = std::env::temp_dir().join(format!("retrocut-cut-{}.mp4", std::process::id()));
    let made = retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=red:s=64x48:r=30:d=2"])
        .args(["-f", "lavfi", "-i", "color=c=blue:s=64x48:r=30:d=2"])
        .args(["-filter_complex", "[0][1]concat=n=2:v=1:a=0", "-c:v", "mpeg4", "-q:v", "2", "-g", "50"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(made.success(), "could not make the test clip");

    let info = retrocut_media::probe(&path).unwrap();
    let mut project = Project::default();
    project.formats[0].fps_num = 30;
    let len = Time::from_secs(info.duration.unwrap());
    let id = project.add_media(MediaItem {
        id: 0,
        path: path.clone(),
        name: "cut.mp4".into(),
        duration: len,
        width: info.width,
        height: info.height,
        fps: info.fps,
        has_video: true,
        has_audio: false,
        vfr: info.vfr,
        still: false,
        codec: info.video_codec,
    });
    project.timeline.append(id, "cut", Time::from_secs(1.3), Time::from_secs(2.0), len).unwrap();

    let plan = plan(&project);
    let seg = &plan.video[0];
    let src = seg.source.as_ref().unwrap();
    let out = fit(src.width, src.height, PREVIEW_MAX);
    let mut colours = Vec::new();
    let n = decode_video(
        &VideoJob {
            path: &src.path,
            still: false,
            source_time: src.source_in,
            length: seg.end - seg.start,
            source_size: (src.width, src.height),
            out,
            fps: plan.fps,
            blend: None,
            grade: None, effects: &[],
            layered: None,
        },
        |_, rgba| {
            let mid = (out.1 as usize / 2 * out.0 as usize + out.0 as usize / 2) * 4;
            colours.push(if rgba[mid] > rgba[mid + 2] { 'R' } else { 'B' });
            true
        },
    )
    .unwrap();
    std::fs::remove_file(&path).ok();

    assert_eq!(n, 60, "2 s at 30 fps is 60 frames");
    let text: String = colours.into_iter().collect();
    // Source frame 39 is the first shown; blue starts at source frame 60.
    assert_eq!(text, format!("{}{}", "R".repeat(21), "B".repeat(39)));
}

/// A one-second cross dissolve between a red clip and a blue clip, played
/// through the real preview decoder: red before, a mix in the middle, blue
/// after, with the right number of frames. The red clip has no footage past
/// its cut, so its last frame must be held rather than going black.
#[test]
fn a_cross_dissolve_mixes_the_two_clips_on_the_right_frames() {
    let ok = retrocut_media::command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if !ok {
        eprintln!("skipped: ffmpeg not found");
        return;
    }
    let dir = std::env::temp_dir();
    let make = |name: &str, colour: &str| {
        let path = dir.join(format!("retrocut-tr-{name}-{}.mp4", std::process::id()));
        let made = retrocut_media::command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c={colour}:s=64x48:r=30:d=3")])
            .args(["-c:v", "mpeg4", "-q:v", "2"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success());
        path
    };
    let (red, blue) = (make("red", "red"), make("blue", "blue"));
    let mut project = Project::default();
    project.set_fps(30, 1);
    let mut add = |path: &std::path::Path| {
        project.add_media(MediaItem {
            id: 0,
            path: path.to_path_buf(),
            name: "x".into(),
            duration: Time::from_secs(3.0),
            width: 64,
            height: 48,
            fps: 30.0,
            has_video: true,
            has_audio: false,
            vfr: false,
            still: false,
            codec: "mpeg4".into(),
        })
    };
    let (r, b) = (add(&red), add(&blue));
    // Red uses its whole file (no footage after its cut); blue starts 1 s in.
    let first = project.timeline.append(r, "red", Time::ZERO, Time::from_secs(3.0), Time::from_secs(3.0)).unwrap();
    project.timeline.append(b, "blue", Time::from_secs(1.0), Time::from_secs(2.0), Time::from_secs(3.0)).unwrap();
    project.timeline.set_transition(first, "fade", Time::from_secs(1.0)).unwrap();

    let plan = plan(&project);
    let seg = plan.video.iter().find(|v| v.blend.is_some()).expect("a transition segment");
    assert_eq!((seg.start, seg.end), (Time::from_secs(2.5), Time::from_secs(3.5)));
    let (src, blend) = (seg.source.as_ref().unwrap(), seg.blend.as_ref().unwrap());
    let out = fit(plan.size.0, plan.size.1, (64, 36));
    let mut frames = Vec::new();
    let n = decode_video(
        &VideoJob {
            path: &src.path,
            still: false,
            source_time: src.source_in,
            length: seg.end - seg.start,
            source_size: (64, 48),
            out,
            fps: plan.fps,
            blend: Some((Some(src), blend)),
            grade: None, effects: &[],
            layered: None,
        },
        |_, rgba| {
            let mid = (out.1 as usize / 2 * out.0 as usize + out.0 as usize / 2) * 4;
            frames.push((rgba[mid], rgba[mid + 2]));
            true
        },
    )
    .unwrap();
    std::fs::remove_file(&red).ok();
    std::fs::remove_file(&blue).ok();

    assert_eq!(n, 30, "1 s at 30 fps");
    let (first, middle, last) = (frames[0], frames[15], frames[29]);
    assert!(first.0 > 200 && first.1 < 40, "starts red: {first:?}");
    assert!(middle.0 > 90 && middle.0 < 170 && middle.1 > 90 && middle.1 < 170, "halfway is a mix: {middle:?}");
    assert!(last.1 > 200 && last.0 < 40, "ends blue: {last:?}");
    // Red has no frames left after 3 s; its last frame is held, never black.
    assert!(frames.iter().all(|(r, b)| *r as u32 + *b as u32 > 180), "no black frames: {frames:?}");
}
