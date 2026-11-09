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
