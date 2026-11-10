//! Export: renders a playback plan to a video file (or one PNG frame) with
//! a single ffmpeg run.
//!
//! Every picture segment is scaled to fit the output frame and centred. The
//! space around it is black, or the project's backdrop picture when one is
//! set. Sound from every clip is mixed, the same as in the preview.

use crate::plan::Plan;
use retrocut_core::Time;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::Stdio;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoder {
    /// libx264: works everywhere, best quality per megabyte.
    X264,
    /// NVIDIA hardware encoder: much faster, needs an NVIDIA card.
    Nvenc,
}

#[derive(Clone, Debug)]
pub struct ExportJob {
    pub plan: Plan,
    /// Output frame size.
    pub size: (u32, u32),
    pub backdrop: Option<PathBuf>,
    /// Captions and titles to burn in, as an ASS subtitle script in
    /// timeline time.
    pub captions: Option<String>,
    /// Timeline time of the render's first frame (for a single frame from
    /// the middle), so the overlay lines up.
    pub overlay_from: Time,
    /// `.mp4` for a video. `.png` writes the first frame only.
    pub out: PathBuf,
    pub encoder: Encoder,
}

impl ExportJob {
    fn single_frame(&self) -> bool {
        self.out.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"))
    }
}

fn secs(t: Time) -> String {
    format!("{:.6}", t.secs().max(0.0))
}

/// The ffmpeg inputs and the filter graph for a job. Separate from
/// [`export`] so it can be tested without running ffmpeg.
pub fn build(job: &ExportJob, captions_file: Option<&str>) -> (Vec<OsString>, String) {
    let burn = match (captions_file, job.overlay_from > Time::ZERO) {
        (Some(f), true) => format!(",setpts=PTS+{}/TB,ass={f},setpts=PTS-STARTPTS", secs(job.overlay_from)),
        (Some(f), false) => format!(",ass={f}"),
        (None, _) => String::new(),
    };
    let (w, h) = job.size;
    let (fps_n, fps_d) = job.plan.fps;
    let frame_only = job.single_frame();
    let mut args: Vec<OsString> = Vec::new();
    fn add(args: &mut Vec<OsString>, items: &[&str]) {
        args.extend(items.iter().map(OsString::from));
    }
    let mut filter = String::new();
    let mut n_in = 0;

    // Picture: one input per segment, each brought to the output size.
    let mut labels = String::new();
    for seg in &job.plan.video {
        let len = secs(seg.end - seg.start);
        if let (Some(src), Some(blend)) = (&seg.source, &seg.blend) {
            let (inputs, graph) = crate::decode::blend_graph(src, blend, (w, h), (fps_n, fps_d), seg.end - seg.start, n_in, &format!("v{n_in}"));
            args.extend(inputs);
            filter += &graph;
            filter += ";";
            labels += &format!("[v{n_in}]");
            n_in += 2;
            continue;
        }
        match &seg.source {
            Some(src) => {
                if src.still {
                    add(&mut args, &["-loop", "1", "-t", &len]);
                } else {
                    add(&mut args, &["-ss", &secs(src.source_in), "-t", &len]);
                }
                add(&mut args, &["-i"]);
                args.push(src.path.clone().into());
                // Small (retro) sources are scaled up with sharp pixels.
                let flags = if src.width > 0 && src.width < 640 { "neighbor" } else { "lanczos" };
                filter += &format!(
                    "[{n_in}:v]fps={fps_n}/{fps_d},scale={w}:{h}:force_original_aspect_ratio=decrease:flags={flags},\
                     setsar=1,format=rgba,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0,\
                     trim=duration={len},setpts=PTS-STARTPTS[v{n_in}];"
                );
            }
            None => {
                add(&mut args, &["-f", "lavfi", "-t", &len, "-i", &format!("color=c=black@0:s={w}x{h}:r={fps_n}/{fps_d},format=rgba")]);
                filter += &format!("[{n_in}:v]setsar=1,setpts=PTS-STARTPTS[v{n_in}];");
            }
        }
        labels += &format!("[v{n_in}]");
        n_in += 1;
    }
    let n_video = n_in;
    filter += &format!("{labels}concat=n={n_video}:v=1:a=0[cat];");
    match &job.backdrop {
        Some(path) => {
            add(&mut args, &["-loop", "1", "-i"]);
            args.push(path.clone().into());
            filter += &format!(
                "[{n_in}:v]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1,fps={fps_n}/{fps_d}[bg];\
                 [bg][cat]overlay=shortest=1{burn},format=yuv420p[vout]"
            );
        }
        None => {
            add(&mut args, &["-f", "lavfi", "-i", &format!("color=c=black:s={w}x{h}:r={fps_n}/{fps_d}")]);
            filter += &format!("[{n_in}:v][cat]overlay=shortest=1{burn},format=yuv420p[vout]");
        }
    }
    n_in += 1;

    // Sound: every clip delayed to its place, then mixed.
    if !frame_only {
        let total = secs(job.plan.duration);
        let mut labels = String::new();
        for seg in &job.plan.audio {
            add(&mut args, &["-ss", &secs(seg.source_in), "-t", &secs(seg.end - seg.start), "-i"]);
            args.push(seg.path.clone().into());
            let ms = (seg.start.secs() * 1000.0).round().max(0.0) as i64;
            // Crossfade ramps, in seconds from the clip's own start (`t`).
            let mut ramp = Vec::new();
            if let Some((a, b)) = seg.fade_in {
                ramp.push(format!("clip((t-{})/{},0,1)", (a - seg.start).secs(), (b - a).secs().max(0.001)));
            }
            if let Some((a, b)) = seg.fade_out {
                ramp.push(format!("clip(({}-t)/{},0,1)", (b - seg.start).secs(), (b - a).secs().max(0.001)));
            }
            let volume = if ramp.is_empty() { String::new() } else { format!(",volume='{}':eval=frame", ramp.join("*")) };
            filter += &format!(
                ";[{n_in}:a]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo{volume},adelay={ms}:all=1[a{n_in}]"
            );
            labels += &format!("[a{n_in}]");
            n_in += 1;
        }
        // A silent bed, so there is always a sound track of the full length.
        add(&mut args, &["-f", "lavfi", "-t", &total, "-i", "anullsrc=r=48000:cl=stereo"]);
        let n = job.plan.audio.len() + 1;
        filter += &format!(";{labels}[{n_in}:a]amix=inputs={n}:normalize=0:duration=longest,atrim=duration={total}[aout]");
    }
    (args, filter)
}

/// Run the export. `on_progress` gets 0.0 to 1.0 and returns false to cancel.
pub fn export(job: &ExportJob, mut on_progress: impl FnMut(f64) -> bool) -> Result<(), String> {
    if job.plan.duration <= Time::ZERO || job.plan.video.is_empty() {
        return Err("the timeline is empty".into());
    }
    // The captions file is named without a folder (ffmpeg's filter syntax
    // trips over `C:\`), so ffmpeg runs in the temp folder to find it.
    let temp = std::env::temp_dir();
    let caps_name = format!("retrocut-captions-{}.ass", std::process::id());
    let caps = job.captions.as_ref().filter(|c| c.contains("Dialogue:")).map(|script| (temp.join(&caps_name), script));
    if let Some((file, script)) = &caps {
        std::fs::write(file, script).map_err(|e| format!("could not write {}: {e}", file.display()))?;
    }
    let (inputs, filter) = build(job, caps.as_ref().map(|_| caps_name.as_str()));
    let mut cmd = retrocut_media::command("ffmpeg");
    cmd.current_dir(&temp);
    cmd.args(["-v", "error", "-nostdin", "-y", "-progress", "pipe:1", "-nostats"]);
    cmd.args(inputs);
    // A long edit makes a filter graph too long for a Windows command line,
    // so it goes in a file (needs ffmpeg 7 or newer).
    let script = std::env::temp_dir().join(format!("retrocut-export-{}.txt", std::process::id()));
    if filter.len() > 6000 {
        std::fs::write(&script, &filter).map_err(|e| format!("could not write {}: {e}", script.display()))?;
        cmd.arg("-/filter_complex").arg(&script);
    } else {
        cmd.args(["-filter_complex", &filter]);
    }
    cmd.args(["-map", "[vout]"]);
    if job.single_frame() {
        cmd.args(["-frames:v", "1", "-update", "1"]);
    } else {
        cmd.args(["-map", "[aout]", "-t", &secs(job.plan.duration)]);
        match job.encoder {
            Encoder::X264 => cmd.args(["-c:v", "libx264", "-preset", "medium", "-crf", "18"]),
            Encoder::Nvenc => cmd.args(["-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "20", "-b:v", "0"]),
        };
        cmd.args(["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]);
    }
    cmd.arg(std::path::absolute(&job.out).unwrap_or_else(|_| job.out.clone()));
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| "ffmpeg was not found. Install ffmpeg or put ffmpeg.exe next to RetroCut".to_string())?;
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let total = job.plan.duration.secs().max(0.001);
    let mut cancelled = false;
    for line in BufReader::new(child.stdout.take().expect("stdout is piped")).lines().map_while(Result::ok) {
        // "out_time_us=1234567" about twice a second.
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
            if !on_progress((us / 1e6 / total).clamp(0.0, 1.0)) {
                cancelled = true;
                let _ = child.kill();
                break;
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errors = errors.join().unwrap_or_default();
    std::fs::remove_file(&script).ok();
    if let Some((file, _)) = &caps {
        std::fs::remove_file(file).ok();
    }
    if cancelled {
        std::fs::remove_file(&job.out).ok();
        return Err("cancelled".into());
    }
    if !status.success() {
        let last: Vec<&str> = errors.lines().rev().take(3).collect();
        return Err(format!("ffmpeg failed: {}", last.into_iter().rev().collect::<Vec<_>>().join(" | ")));
    }
    on_progress(1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{AudioSeg, VideoSeg, VideoSource};

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    #[test]
    fn graph_has_one_branch_per_segment_and_mixes_sound() {
        let src = |name: &str, w| VideoSource { path: name.into(), source_in: s(1.0), still: false, width: w, height: 240 };
        let job = ExportJob {
            plan: Plan {
                video: vec![
                    VideoSeg { start: s(0.0), end: s(2.0), source: Some(src("a.mp4", 400)), blend: None },
                    VideoSeg { start: s(2.0), end: s(3.0), source: None, blend: None },
                ],
                audio: vec![AudioSeg { start: s(0.5), end: s(2.0), path: "a.mp4".into(), source_in: s(1.5), fade_in: None, fade_out: Some((s(1.0), s(2.0))) }],
                duration: s(3.0),
                fps: (60, 1),
                size: (1920, 1080),
            },
            size: (1920, 1080),
            backdrop: Some("bg.png".into()),
            captions: None,
            overlay_from: Time::ZERO,
            out: "out.mp4".into(),
            encoder: Encoder::X264,
        };
        let (args, filter) = build(&job, Some("caps.ass"));
        let args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        // a.mp4 (picture), the gap, the backdrop, a.mp4 (sound), silence.
        assert_eq!(args.iter().filter(|a| *a == "-i").count(), 5);
        assert!(filter.contains("concat=n=2:v=1:a=0[cat]"));
        // The small retro source keeps sharp pixels and the backdrop fills the frame.
        assert!(filter.contains("flags=neighbor"));
        assert!(filter.contains("force_original_aspect_ratio=increase,crop=1920:1080"));
        // Sound starts half a second in, fading out over its last second.
        assert!(filter.contains("volume='clip((1.5-t)/1,0,1)':eval=frame,adelay=500:all=1"));
        assert!(filter.contains("amix=inputs=2"));
        // Captions go on last, over the picture and the backdrop.
        assert!(filter.contains("overlay=shortest=1,ass=caps.ass,format=yuv420p[vout]"));
    }
}
