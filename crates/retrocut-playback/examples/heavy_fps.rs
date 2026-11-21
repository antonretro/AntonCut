//! How fast the preview draws a project's heaviest shots (layers, blur,
//! 4:3 on blur), frames a second against the 60 needed. Read-only.
//!
//!   cargo run -p retrocut-playback --example heavy_fps --profile quick -- <project> [shots]

use retrocut_core::{Project, Time};
use retrocut_playback::decode::{decode_video, VideoJob};
use retrocut_playback::{plan, PREVIEW_MAX};
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("a project file");
    let shots: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(6);
    let project = Project::load(std::path::Path::new(&path)).expect("project opens");
    let p = plan(&project);
    let heavy = |s: &retrocut_playback::VideoSeg| {
        let fx = s.source.as_ref().map_or(0, |v| v.effects.iter().filter(|e| e.on && e.kind != "speed").count());
        s.overlays.len() * 2 + fx + usize::from(s.blur_behind) * 2
    };
    let mut segs: Vec<&retrocut_playback::VideoSeg> = p.video.iter().filter(|s| s.layered() && (s.end - s.start).secs() >= 1.5).collect();
    segs.sort_by_key(|s| std::cmp::Reverse(heavy(s)));
    let out = PREVIEW_MAX;
    println!("| shot at | what | frames | seconds | fps |");
    println!("|---|---|---|---|---|");
    for seg in segs.into_iter().take(shots) {
        let len = Time::from_secs((seg.end - seg.start).secs().min(3.0));
        let job = VideoJob {
            path: std::path::Path::new(""),
            still: false,
            source_time: Time::ZERO,
            length: len,
            source_size: out,
            out,
            fps: p.fps,
            blend: None,
            grade: None,
            effects: &[],
            layered: Some(seg),
        };
        let t = Instant::now();
        let n = decode_video(&job, |_, _| true).unwrap_or(0);
        let secs = t.elapsed().as_secs_f64();
        let what = format!(
            "{} layer(s){}{}",
            seg.overlays.len() + 1,
            if seg.blur_behind { ", blur behind" } else { "" },
            seg.source.as_ref().map_or(String::new(), |s| s.effects.iter().filter(|e| e.on && e.kind != "speed").map(|e| format!(", {}", e.kind)).collect())
        );
        println!("| {:.1} s | {what} | {n} | {secs:.2} | {:.0} |", seg.start.secs(), n as f64 / secs.max(1e-6));
    }
}
