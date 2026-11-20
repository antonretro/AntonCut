//! Render checks: problems only a finished video shows. One ffmpeg pass
//! over the file looks for black picture, frozen picture and silence, and
//! measures loudness and true peak; a quick probe compares its length,
//! size and frame count with the plan it was made from. What is found is
//! turned into the same `Problem`s as the edit checks in
//! `retrocut_core::review`, in timeline time, so both lists go together.
//!
//! Black or still picture the edit asked for (a black background, a gap, a
//! fade through black, a still picture) is not reported.

use crate::decode::is_offline;
use crate::plan::Plan;
use retrocut_core::review::{clock, length_text, Problem, Severity};
use retrocut_media::background::{self, Background};
use serde_json::json;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Stdio;
use std::time::Instant;

/// Black shorter than this is a blink, not a problem (seconds).
pub const BLACK_SECS: f64 = 0.5;
/// A picture still for longer than this is reported (seconds).
pub const FROZEN_SECS: f64 = 2.0;
/// Quiet for longer than this is reported (seconds)...
pub const SILENT_SECS: f64 = 2.0;
/// ...when it is below this level (dB).
pub const SILENT_DB: f64 = -50.0;
/// Peaks over this (dBTP) can distort once a site re-encodes the video.
pub const MAX_PEAK: f32 = -1.0;
/// Loudness this far (LU) from the target is reported.
pub const LOUDNESS_SLACK: f32 = 3.0;

/// What ffmpeg found in one pass over a file, in file seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub black: Vec<(f64, f64)>,
    pub frozen: Vec<(f64, f64)>,
    pub silence: Vec<(f64, f64)>,
    /// Integrated loudness (LUFS) and true peak (dBTP).
    pub loudness: Option<f32>,
    pub peak: Option<f32>,
    /// The first decoding error, if any.
    pub damaged: Option<String>,
}

/// The result of checking a finished file.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderCheck {
    pub problems: Vec<Problem>,
    pub found: Found,
    /// The file's length and frame count.
    pub seconds: f64,
    pub frames: u64,
    /// How long the check took (seconds).
    pub took: f64,
}

/// A number after `key` in a log line ("black_start:2.5", "I: -14.2 LUFS").
fn after(line: &str, key: &str) -> Option<f64> {
    let rest = &line[line.find(key)? + key.len()..];
    let word = rest.trim_start().split(|c: char| c.is_whitespace() || c == '|').next()?;
    match word {
        "-inf" => Some(f64::NEG_INFINITY),
        w => w.parse().ok(),
    }
}

/// Read ffmpeg's log from the detect filters. `length` closes a stretch
/// still open when the file ends.
pub fn parse_log(log: &str, length: f64) -> Found {
    let mut f = Found::default();
    let (mut freeze, mut quiet): (Option<f64>, Option<f64>) = (None, None);
    let mut in_peak = false;
    for line in log.lines() {
        if line.contains("blackdetect") {
            if let (Some(a), Some(b)) = (after(line, "black_start:"), after(line, "black_end:")) {
                f.black.push((a, b));
            }
        } else if line.contains("freezedetect") {
            if let Some(a) = after(line, "freeze_start:") {
                freeze = Some(a);
            } else if let Some(b) = after(line, "freeze_end:") {
                f.frozen.extend(freeze.take().map(|a| (a, b)));
            }
        } else if line.contains("silencedetect") {
            if let Some(a) = after(line, "silence_start:") {
                quiet = Some(a);
            } else if let Some(b) = after(line, "silence_end:") {
                f.silence.extend(quiet.take().map(|a| (a.max(0.0), b)));
            }
        } else if line.contains("True peak:") {
            in_peak = true;
        } else if line.trim_start().starts_with("I:") && line.contains("LUFS") {
            f.loudness = after(line, "I:").map(|x| x as f32);
        } else if in_peak && line.trim_start().starts_with("Peak:") {
            f.peak = after(line, "Peak:").map(|x| x as f32);
            in_peak = false;
        } else if f.damaged.is_none() && (line.contains("Error while decoding") || line.contains("Invalid data found") || line.contains("corrupt")) {
            f.damaged = Some(line.trim().to_string());
        }
    }
    f.frozen.extend(freeze.map(|a| (a, length)));
    f.silence.extend(quiet.map(|a| (a.max(0.0), length)));
    f
}

/// Stretches of the plan where black or a still picture is on purpose: a
/// gap, a plain colour background, a still picture, or (for black) a
/// transition through black.
fn intended(plan: &Plan, black: bool) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for seg in &plan.video {
        let span = (seg.start.secs(), seg.end.secs());
        let colour = seg.source.as_ref().and_then(|s| background::parse(&s.path)).and_then(|b| match b {
            Background::Color(c) => Some(c),
            _ => None,
        });
        let ok = match (&seg.source, black) {
            (None, _) => true,
            (Some(_), true) => colour.is_some_and(|c| c.iter().map(|x| *x as u32).sum::<u32>() < 90) || seg.blend.as_ref().is_some_and(|b| b.kind.contains("black")),
            (Some(s), false) => seg.overlays.is_empty() && seg.blend.is_none() && (s.still || colour.is_some()),
        };
        if ok {
            out.push(span);
        }
    }
    out
}

/// How much of `a..b` the stretches cover, 0 to 1.
fn covered(a: f64, b: f64, by: &[(f64, f64)]) -> f64 {
    if b <= a {
        return 1.0;
    }
    let inside: f64 = by.iter().map(|r| (b.min(r.1) - a.max(r.0)).max(0.0)).sum();
    (inside / (b - a)).clamp(0.0, 1.0)
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

/// Picture and sound in the plan whose files are missing: each would be a
/// red "Media offline" card (or silence) in the render. Found before
/// rendering anything.
pub fn offline(plan: &Plan) -> Vec<Problem> {
    let mut out: Vec<Problem> = Vec::new();
    let mut add = |path: &Path, a: f64, b: f64, picture: bool| {
        // Neighbouring segments of the same file are one stretch.
        let name = file_name(path);
        if let Some(last) = out.iter_mut().rev().find(|p| p.text.contains(&format!("\"{name}\"")) && p.end.is_some_and(|e| (e - a).abs() < 1e-3)) {
            last.end = Some(b);
            return;
        }
        let text = if picture {
            format!("Media offline: \"{name}\" shows as a red card from {} to {}.", clock(a), clock(b))
        } else {
            format!("Media offline: the sound from \"{name}\" is missing from {} to {}.", clock(a), clock(b))
        };
        out.push(Problem::new(a, "media_offline", Severity::Serious, text).until(b).fix("Find the moved file and link it back.", Some(("relink_missing", json!({})))));
    };
    for seg in &plan.video {
        let (a, b) = (seg.start.secs(), seg.end.secs());
        let sources = seg.source.iter().chain(seg.blend.as_ref().and_then(|x| x.to.as_ref())).chain(seg.overlays.iter().map(|o| &o.src));
        for s in sources {
            if is_offline(&s.path) && !retrocut_core::effects::is_layer(&s.path) && !background::is_blurred_clip(&s.path) {
                add(&s.path, a, b, true);
            }
        }
    }
    for seg in &plan.audio {
        if is_offline(&seg.path) {
            add(&seg.path, seg.start.secs(), seg.end.secs(), false);
        }
    }
    // The text is updated when stretches join, now that their ends are known.
    for p in &mut out {
        if let (Some(end), Some(cut)) = (p.end, p.text.rfind(" to ")) {
            p.text = format!("{} to {}.", &p.text[..cut], clock(end));
        }
    }
    out
}

/// Turn what ffmpeg found into problems, leaving out what the plan asked for.
/// `target` is the loudness aimed for (LUFS).
pub fn problems(found: &Found, plan: Option<&Plan>, target: f32) -> Vec<Problem> {
    let mut out = Vec::new();
    let (black_ok, still_ok) = plan.map_or((Vec::new(), Vec::new()), |p| (intended(p, true), intended(p, false)));
    for &(a, b) in found.black.iter().filter(|r| r.1 - r.0 >= BLACK_SECS) {
        if covered(a, b, &black_ok) < 0.5 {
            out.push(Problem::new(a, "black", Severity::Warning, format!("{} of black picture at {}.", length_text(b - a), clock(a))).until(b).fix("Check the clip there: a missing picture, a dark fade, or a gap.", None));
        }
    }
    for &(a, b) in found.frozen.iter().filter(|r| r.1 - r.0 >= FROZEN_SECS) {
        if covered(a, b, &still_ok) < 0.5 {
            out.push(Problem::new(a, "frozen", Severity::Warning, format!("The picture is frozen for {} at {}.", length_text(b - a), clock(a))).until(b).fix("Check the clip there: a held frame, a stuck recording, or a clip too short for its slot.", None));
        }
    }
    let sounded: Vec<(f64, f64)> = plan.map_or(Vec::new(), |p| p.audio.iter().map(|s| (s.start.secs(), s.end.secs())).collect());
    for &(a, b) in found.silence.iter().filter(|r| r.1 - r.0 >= SILENT_SECS) {
        // Silence where no clip has sound was the edit's choice; where one does, it is likely a mistake.
        let expected_sound = plan.is_none() || covered(a, b, &sounded) > 0.5;
        let severity = if expected_sound { Severity::Warning } else { Severity::Info };
        out.push(Problem::new(a, "silence", severity, format!("{} of silence at {}.", length_text(b - a), clock(a))).until(b).fix("Add music or voice there, or check the clip's volume.", None));
    }
    let fix = || Some(("set_mix", json!({ "loudness": "web" })));
    if let Some(i) = found.loudness.filter(|i| *i > -69.0) {
        if (i - target).abs() > LOUDNESS_SLACK {
            let how = if i < target { "quieter" } else { "louder" };
            out.push(Problem::new(0.0, "loudness", Severity::Warning, format!("The video is {i:.1} LUFS; it will sound {how} than others (the aim is {target:.0} LUFS).")).fix("Set the loudness target so the export is brought to it.", fix()));
        }
    }
    if let Some(peak) = found.peak.filter(|p| *p > MAX_PEAK) {
        out.push(Problem::new(0.0, "true_peak", Severity::Warning, format!("The sound peaks at {peak:.1} dBTP, above {MAX_PEAK:.0}; it may crackle after upload.")).fix("Set a loudness target: the export then limits peaks to -1 dBTP.", fix()));
    }
    if let Some(why) = &found.damaged {
        out.push(Problem::new(0.0, "render_damaged", Severity::Serious, format!("The file has damaged frames ({why}).")).fix("Export it again.", None));
    }
    out
}

/// Length, picture size, frame count and which streams a file has.
struct Probe {
    seconds: f64,
    frames: u64,
    size: (u32, u32),
    audio: bool,
}

fn probe(path: &Path) -> Result<Probe, String> {
    let out = retrocut_media::command("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_type,width,height,nb_frames:format=duration", "-of", "json"])
        .arg(path)
        .output()
        .map_err(|_| "ffprobe was not found".to_string())?;
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|_| format!("{} could not be read", path.display()))?;
    let streams = info["streams"].as_array().cloned().unwrap_or_default();
    let video = streams.iter().find(|s| s["codec_type"] == "video").ok_or("the file has no picture")?;
    let num = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64());
    Ok(Probe {
        seconds: num(&info["format"]["duration"]).unwrap_or(0.0),
        frames: num(&video["nb_frames"]).unwrap_or(0.0) as u64,
        size: (video["width"].as_u64().unwrap_or(0) as u32, video["height"].as_u64().unwrap_or(0) as u32),
        audio: streams.iter().any(|s| s["codec_type"] == "audio"),
    })
}

/// The detect filters, in one graph. The picture is made small first: black
/// and stillness don't need full size, and it makes the pass much quicker.
fn graph(audio: bool) -> String {
    let mut g = format!("[0:v:0]scale=320:-2:flags=fast_bilinear,format=yuv420p,blackdetect=d={BLACK_SECS}:pix_th=0.10,freezedetect=n=-60dB:d={FROZEN_SECS}[v]");
    if audio {
        g += &format!(";[0:a:0]silencedetect=n={SILENT_DB}dB:d={SILENT_SECS},ebur128=peak=true:framelog=verbose[a]");
    }
    g
}

/// Check a finished file. With the `plan` it was made from, its length,
/// size and frame count are compared too, and black or still picture the
/// edit asked for is left out. `target` is the loudness aimed for (LUFS).
/// `on_progress` gets 0..1 and returns false to stop.
pub fn check_file(path: &Path, plan: Option<&Plan>, target: f32, mut on_progress: impl FnMut(f64) -> bool) -> Result<RenderCheck, String> {
    let began = Instant::now();
    if !path.is_file() {
        return Err(format!("{} doesn't exist", path.display()));
    }
    let info = probe(path)?;
    let mut cmd = retrocut_media::command("ffmpeg");
    cmd.args(["-hide_banner", "-nostdin", "-v", "info", "-progress", "pipe:1", "-nostats", "-i"]).arg(path);
    cmd.args(["-filter_complex", &graph(info.audio), "-map", "[v]"]);
    if info.audio {
        cmd.args(["-map", "[a]"]);
    }
    cmd.args(["-f", "null", "-"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| "ffmpeg was not found".to_string())?;
    let mut stderr = child.stderr.take().ok_or("ffmpeg gave no log")?;
    let log = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
                if !on_progress((us / 1e6 / info.seconds.max(0.001)).clamp(0.0, 1.0)) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("cancelled".into());
                }
            }
        }
    }
    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
    let log = log.join().unwrap_or_default();
    if !ok {
        let last = log.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it stopped");
        return Err(format!("ffmpeg could not read the file ({last})"));
    }
    let found = parse_log(&log, info.seconds);
    let mut out = problems(&found, plan, target);

    // Against the plan: the same checks an export makes, quickly.
    if let Some(p) = plan {
        let want = p.duration.secs();
        let frame = p.fps.1 as f64 / p.fps.0.max(1) as f64;
        if (info.seconds - want).abs() > frame + 0.05 {
            out.push(
                Problem::new(info.seconds.min(want), "render_length", Severity::Serious, format!("The file is {} long but the timeline is {}; it is out of date or cut short.", length_text(info.seconds), length_text(want)))
                    .fix("Export it again.", None),
            );
        }
        let expected = (want / frame).round() as u64;
        if info.frames > 0 && info.frames + 1 < expected {
            out.push(Problem::new(0.0, "render_length", Severity::Serious, format!("The file has {} frames; the timeline needs {expected}.", info.frames)).fix("Export it again.", None));
        }
        if info.size != p.size {
            out.push(
                Problem::new(0.0, "render_size", Severity::Warning, format!("The file is {}×{}, but the format is {}×{}.", info.size.0, info.size.1, p.size.0, p.size.1))
                    .fix("Export it again in the active format.", None),
            );
        }
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at).then(b.severity.cmp(&a.severity)));
    Ok(RenderCheck { problems: out, found, seconds: info.seconds, frames: info.frames, took: began.elapsed().as_secs_f64() })
}

/// Add render problems to edit problems, leaving out ones the edit checks
/// already have (the same kind at the same moment).
pub fn merge(into: &mut Vec<Problem>, more: Vec<Problem>) {
    for p in more {
        if !into.iter().any(|q| q.kind == p.kind && (q.at - p.at).abs() < 0.05) {
            into.push(p);
        }
    }
    into.sort_by(|a, b| a.at.total_cmp(&b.at).then(b.severity.cmp(&a.severity)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{VideoSeg, VideoSource};
    use retrocut_core::Time;

    const LOG: &str = "\
[blackdetect @ 000001] black_start:2.0 black_end:3.5 black_duration:1.5
[freezedetect @ 000002] lavfi.freezedetect.freeze_start: 3.5
[freezedetect @ 000002] lavfi.freezedetect.freeze_duration: 3
[freezedetect @ 000002] lavfi.freezedetect.freeze_end: 6.5
[silencedetect @ 000003] silence_start: 4.00002
[silencedetect @ 000003] silence_end: 7 | silence_duration: 3
[silencedetect @ 000003] silence_start: 9.5
[Parsed_ebur128_1 @ 000004] Summary:

  Integrated loudness:
    I:         -21.3 LUFS
    Threshold: -31.4 LUFS

  True peak:
    Peak:        -0.4 dBFS
";

    #[test]
    fn the_detect_filters_log_is_read() {
        let f = parse_log(LOG, 10.0);
        assert_eq!(f.black, [(2.0, 3.5)]);
        assert_eq!(f.frozen, [(3.5, 6.5)]);
        // A silence still going when the file ends runs to the end.
        assert_eq!(f.silence, [(4.00002, 7.0), (9.5, 10.0)]);
        assert_eq!((f.loudness, f.peak), (Some(-21.3), Some(-0.4)));
    }

    #[test]
    fn found_stretches_become_problems_with_plain_words() {
        let found = parse_log(LOG, 10.0);
        let p = problems(&found, None, -14.0);
        let kinds: Vec<_> = p.iter().map(|x| x.kind).collect();
        assert_eq!(kinds, ["black", "frozen", "silence", "loudness", "true_peak"]);
        assert_eq!(p[0].text, "1.5 s of black picture at 0:02.");
        assert_eq!(p[2].text, "3.0 s of silence at 0:04.");
        assert!(p[3].text.contains("-21.3 LUFS") && p[3].text.contains("quieter"));
    }

    #[test]
    fn black_or_still_picture_the_edit_asked_for_is_left_out() {
        let src = |path: &str, still| VideoSource { path: path.into(), source_in: Time::ZERO, still, width: 320, height: 240, grade: None, effects: Vec::new() };
        let seg = |a: f64, b: f64, source| VideoSeg { start: Time::from_secs(a), end: Time::from_secs(b), source, blend: None, overlays: Vec::new(), blur_behind: false };
        let plan = Plan {
            avatars: Default::default(),
            video: vec![seg(0.0, 2.0, Some(src("a.mp4", false))), seg(2.0, 3.5, Some(src("antoncut-bg:color/000000", false))), seg(3.5, 6.5, Some(src("photo.png", true))), seg(6.5, 10.0, Some(src("a.mp4", false)))],
            audio: Vec::new(),
            duration: Time::from_secs(10.0),
            fps: (30, 1),
            size: (320, 240),
            mix: Default::default(),
        };
        let p = problems(&parse_log(LOG, 10.0), Some(&plan), -14.0);
        assert!(p.iter().all(|x| x.kind != "black" && x.kind != "frozen"), "{p:?}");
        // No clip has sound there, so silence is only worth a note.
        assert!(p.iter().filter(|x| x.kind == "silence").all(|x| x.severity == Severity::Info));
    }

    #[test]
    fn missing_files_in_the_plan_are_found_before_rendering() {
        let src = |path: &str| VideoSource { path: path.into(), source_in: Time::ZERO, still: false, width: 320, height: 240, grade: None, effects: Vec::new() };
        let seg = |a: f64, b: f64, path| VideoSeg { start: Time::from_secs(a), end: Time::from_secs(b), source: Some(src(path)), blend: None, overlays: Vec::new(), blur_behind: false };
        let plan = Plan {
            avatars: Default::default(),
            video: vec![seg(0.0, 2.0, "Z:/gone/a.mp4"), seg(2.0, 3.0, "Z:/gone/a.mp4"), seg(3.0, 4.0, "antoncut-bg:color/000000")],
            audio: Vec::new(),
            duration: Time::from_secs(4.0),
            fps: (30, 1),
            size: (320, 240),
            mix: Default::default(),
        };
        let p = offline(&plan);
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].at, p[0].end), (0.0, Some(3.0)));
        assert_eq!(p[0].text, "Media offline: \"a.mp4\" shows as a red card from 0:00 to 0:03.");
    }

    #[test]
    fn merging_leaves_out_what_the_edit_checks_already_found() {
        let mut list = vec![Problem::new(1.0, "media_offline", Severity::Serious, "x")];
        merge(&mut list, vec![Problem::new(1.0, "media_offline", Severity::Serious, "y"), Problem::new(0.5, "black", Severity::Warning, "z")]);
        assert_eq!(list.iter().map(|p| p.kind).collect::<Vec<_>>(), ["black", "media_offline"]);
    }
}
