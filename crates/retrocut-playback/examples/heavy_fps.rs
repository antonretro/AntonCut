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
    let flags: Vec<String> = args.collect();
    let all = flags.iter().any(|f| f == "all");
    // `fast`: as the app plays in Fast quality: editing copies (made here if
    // missing, in AntonCut's own cache) and the smaller 768x432 frame.
    let fast = flags.iter().any(|f| f == "fast");
    let project = Project::load(std::path::Path::new(&path)).expect("project opens");
    let mut p = plan(&project);
    let out = if fast { retrocut_playback::decode::fit(p.size.0, p.size.1, (768, 432)) } else { PREVIEW_MAX };
    if fast {
        let swap = |s: &mut retrocut_playback::VideoSource, len: f64| {
            if s.still {
                return;
            }
            use retrocut_media::cache::*;
            if s.width.max(s.height) < 1280 {
                return;
            }
            let from = s.source_in.secs();
            if let Some(k) = chunk_for(from, from + len) {
                if let Ok(proxy) = make_chunk_proxy(&s.path, k) {
                    s.path = proxy;
                    s.source_in = s.source_in - Time::from_secs(k as f64 * CHUNK_STEP);
                }
            }
        };
        for seg in &mut p.video {
            let len = (seg.end - seg.start).secs();
            if let Some(s) = &mut seg.source {
                swap(s, len);
            }
            if let Some(to) = seg.blend.as_mut().and_then(|b| b.to.as_mut()) {
                swap(to, len);
            }
            for o in &mut seg.overlays {
                swap(&mut o.src, len);
            }
        }
    }
    let heavy = |s: &retrocut_playback::VideoSeg| {
        let fx = s.source.as_ref().map_or(0, |v| v.effects.iter().filter(|e| e.on && e.kind != "speed").count());
        s.overlays.len() * 2 + fx + usize::from(s.blur_behind) * 2
    };
    // `all` as a third argument: every shot with layers, effects or a transition.
    let busy = |s: &retrocut_playback::VideoSeg| s.layered() || s.blend.is_some() || s.source.as_ref().is_some_and(|v| v.effects.iter().any(|e| e.on && e.kind != "speed"));
    let mut segs: Vec<&retrocut_playback::VideoSeg> = p.video.iter().filter(|s| (if all { busy(s) } else { s.layered() }) && (s.end - s.start).secs() >= if all { 0.5 } else { 1.5 }).collect();
    segs.sort_by_key(|s| std::cmp::Reverse(heavy(s)));
    println!("| shot at | what | frames | seconds | fps | first frame s | steady fps |");
    println!("|---|---|---|---|---|---|---|");
    for seg in segs.into_iter().take(shots) {
        let len = Time::from_secs((seg.end - seg.start).secs().min(3.0));
        let job = if seg.layered() {
            VideoJob { path: std::path::Path::new(""), still: false, source_time: Time::ZERO, length: len, source_size: out, out, fps: p.fps, blend: None, grade: None, effects: &[], layered: Some(seg) }
        } else {
            let src = seg.source.as_ref();
            VideoJob {
                path: src.map_or(std::path::Path::new(""), |s| s.path.as_path()),
                still: src.is_some_and(|s| s.still),
                source_time: src.map_or(Time::ZERO, |s| s.source_in),
                length: len,
                source_size: src.map_or(out, |s| (s.width, s.height)),
                out: if seg.blend.is_some() { out } else { src.map_or(out, |s| s.preview_size(out)) },
                fps: p.fps,
                blend: seg.blend.as_ref().map(|b| (src, b)),
                grade: src.and_then(|s| s.grade.as_ref()),
                effects: src.map_or(&[][..], |s| s.effects.as_slice()),
                layered: None,
            }
        };
        let t = Instant::now();
        let mut first = None;
        let n = decode_video(&job, |_, _| {
            first.get_or_insert_with(Instant::now);
            true
        })
        .unwrap_or(0);
        let secs = t.elapsed().as_secs_f64();
        let start = first.map_or(secs, |f| (f - t).as_secs_f64());
        let steady = (n.saturating_sub(1)) as f64 / (secs - start).max(1e-6);
        let what = format!(
            "{}{} layer(s){}{}",
            if seg.blend.is_some() { "transition, " } else { "" },
            seg.overlays.len() + 1,
            if seg.blur_behind { ", blur behind" } else { "" },
            seg.source.as_ref().map_or(String::new(), |s| s.effects.iter().filter(|e| e.on && e.kind != "speed").map(|e| format!(", {}", e.kind)).collect())
        );
        println!("| {:.1} s | {what} | {n} | {secs:.2} | {:.0} | {start:.2} | {steady:.0} |", seg.start.secs(), n as f64 / secs.max(1e-6));
    }
}
