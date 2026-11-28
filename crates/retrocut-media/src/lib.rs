//! Reads what a media file is (length, size, frame rate, codecs) by running
//! `ffprobe`. ffprobe is found next to the app first, then on PATH.

pub mod background;
pub mod cache;
pub mod clip;
pub mod clip_search;
pub mod listen;
pub mod menu_spot;
pub mod onnx;
pub mod quiet;
pub mod debug_log;
pub mod scenes;
pub mod setup;
pub mod sound_events;
pub mod thumbs;
pub mod vad;
pub mod voice_clean;
pub mod transcribe;

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    /// Seconds. `None` for still images.
    pub duration: Option<f64>,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_video: bool,
    pub has_audio: bool,
    /// Variable frame rate: the average and base frame rates disagree.
    pub vfr: bool,
    pub still: bool,
    pub video_codec: String,
    pub audio_codec: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ProbeError {
    #[error("ffprobe was not found. Install ffmpeg or put ffprobe.exe next to AntonCut")]
    NoFfprobe,
    #[error("ffprobe could not read this file: {0}")]
    Unreadable(String),
    #[error("not a video, audio or image file")]
    NoStreams,
    #[error("ffprobe gave output AntonCut could not understand: {0}")]
    BadOutput(#[from] serde_json::Error),
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    streams: Vec<RawStream>,
    format: Option<RawFormat>,
}

#[derive(Deserialize)]
struct RawStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    r_frame_rate: Option<String>,
    avg_frame_rate: Option<String>,
    duration: Option<String>,
    nb_frames: Option<String>,
    #[serde(default)]
    disposition: Disposition,
    /// Phones film upright by storing the picture on its side with a note
    /// to turn it: a display matrix here, or a `rotate` tag in older files.
    #[serde(default)]
    side_data_list: Vec<SideData>,
    #[serde(default)]
    tags: Tags,
}

#[derive(Deserialize, Default)]
struct SideData {
    rotation: Option<f64>,
}

#[derive(Deserialize, Default)]
struct Tags {
    rotate: Option<String>,
}

impl RawStream {
    /// True when the picture is shown turned a quarter turn (90 or 270
    /// degrees), so its width and height swap on screen. ffmpeg turns it
    /// when decoding, so the size AntonCut plans with must be the turned one.
    fn quarter_turned(&self) -> bool {
        let degrees = self.side_data_list.iter().find_map(|d| d.rotation).or_else(|| self.tags.rotate.as_deref().and_then(|r| r.trim().parse().ok()));
        degrees.is_some_and(|d: f64| (d.rem_euclid(180.0) - 90.0).abs() < 1.0)
    }
}

#[derive(Deserialize, Default)]
struct Disposition {
    #[serde(default)]
    attached_pic: u8,
}

#[derive(Deserialize)]
struct RawFormat {
    duration: Option<String>,
    format_name: Option<String>,
}

/// Where a tool (`"ffmpeg"`, `"ffprobe"`, `"python"`) lives: next to the app
/// first, then where winget and Python's installer put it, then on PATH.
/// The installed places are looked at directly because a tool installed
/// while AntonCut is open isn't on its PATH until it restarts.
pub fn tool_path(name: &str) -> PathBuf {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            for p in [dir.join(&exe), dir.join("ffmpeg").join(&exe)] {
                if p.is_file() {
                    return p;
                }
            }
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let linked = local.join("Microsoft").join("WinGet").join("Links").join(&exe);
        if linked.is_file() {
            return linked;
        }
        // Python installed for this user: the newest Python3xx folder.
        if name == "python" {
            let mut found: Vec<PathBuf> = std::fs::read_dir(local.join("Programs").join("Python"))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path().join(&exe))
                .filter(|p| p.is_file())
                .collect();
            found.sort();
            if let Some(p) = found.pop() {
                return p;
            }
        }
    }
    PathBuf::from(exe)
}

/// How loud a stretch of a file's sound is, in LUFS (integrated loudness):
/// `secs` seconds from `start`. `None` when it can't be read or is silent.
pub fn loudness_of(path: &Path, start: f64, secs: f64) -> Option<f32> {
    let out = command("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-ss", &format!("{:.3}", start.max(0.0)), "-t", &format!("{:.3}", secs.max(0.5)), "-i"])
        .arg(path)
        .args(["-vn", "-af", "loudnorm=print_format=json", "-f", "null", "-"])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let at = text.find("\"input_i\"")?;
    let value = text[at..].split('"').nth(3)?.trim().parse::<f32>().ok()?;
    value.is_finite().then_some(value).filter(|v| *v > -70.0)
}

/// A command for an ffmpeg tool that never flashes a console window.
pub fn command(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(tool_path(name));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW, and IDLE_PRIORITY_CLASS while recording (quiet mode).
        cmd.creation_flags(0x0800_0000 | if quiet::on() { 0x40 } else { 0 });
    }
    cmd
}

/// Finds the black border round a clip's picture. Looks at `secs` seconds from
/// `start` (a few pictures a second) and returns how much of each side to cut
/// off, as shares of the picture: left, top, right, bottom. The box is the
/// biggest area of picture seen, so it never cuts into the picture and stays
/// the same all the way through. `None` when nothing could be read.
pub fn detect_borders(path: &Path, start: f64, secs: f64, size: (u32, u32)) -> Option<[f32; 4]> {
    if size.0 == 0 || size.1 == 0 {
        return None;
    }
    let out = command("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-ss", &format!("{:.3}", start.max(0.0)), "-t", &format!("{:.3}", secs.max(1.0)), "-i"])
        .arg(path)
        .args(["-an", "-vf", "fps=3,cropdetect=limit=24:round=2:reset=0", "-f", "null", "-"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let last = text.lines().filter_map(|l| l.rsplit_once("crop=").map(|(_, r)| r.trim().to_string())).last()?;
    let v: Vec<f32> = last.split(':').filter_map(|s| s.split_whitespace().next()?.parse().ok()).collect();
    if v.len() < 4 {
        return None;
    }
    let (w, h, x, y) = (v[0], v[1], v[2], v[3]);
    let (sw, sh) = (size.0 as f32, size.1 as f32);
    Some([(x / sw).clamp(0.0, 0.45), (y / sh).clamp(0.0, 0.45), ((sw - (x + w)) / sw).clamp(0.0, 0.45), ((sh - (y + h)) / sh).clamp(0.0, 0.45)])
}

/// "60000/1001" -> 59.94
fn rate(s: &Option<String>) -> f64 {
    let Some(s) = s else { return 0.0 };
    match s.split_once('/') {
        Some((n, d)) => {
            let (n, d): (f64, f64) = (n.parse().unwrap_or(0.0), d.parse().unwrap_or(0.0));
            if d > 0.0 { n / d } else { 0.0 }
        }
        None => s.parse().unwrap_or(0.0),
    }
}

pub fn probe(path: &Path) -> Result<MediaInfo, ProbeError> {
    let mut cmd = command("ffprobe");
    cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).arg(path);
    let out = cmd.output().map_err(|_| ProbeError::NoFfprobe)?;
    if !out.status.success() {
        return Err(ProbeError::Unreadable(String::from_utf8_lossy(&out.stderr).trim().to_string()));
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

/// Turns ffprobe's JSON into a [`MediaInfo`]. Separate from [`probe`] so it
/// can be tested without ffprobe installed.
pub fn parse(json: &str) -> Result<MediaInfo, ProbeError> {
    let raw: Raw = serde_json::from_str(json)?;
    let is = |s: &RawStream, kind: &str| s.codec_type.as_deref() == Some(kind);
    // Cover art inside an audio file is not a video track.
    let video = raw.streams.iter().find(|s| is(s, "video") && s.disposition.attached_pic == 0);
    let audio = raw.streams.iter().find(|s| is(s, "audio"));
    if video.is_none() && audio.is_none() {
        return Err(ProbeError::NoStreams);
    }
    let secs = |s: &Option<String>| s.as_ref().and_then(|d| d.parse::<f64>().ok()).filter(|d| *d > 0.0);
    let format_name = raw.format.as_ref().and_then(|f| f.format_name.clone()).unwrap_or_default();
    let image_format = ["image2", "png_pipe", "jpeg_pipe", "webp_pipe", "bmp_pipe", "gif"]
        .iter()
        .any(|f| format_name.split(',').any(|n| n == *f));
    let one_frame = video.is_some_and(|v| v.nb_frames.as_deref().is_none_or(|n| n == "1"));
    let still = video.is_some() && audio.is_none() && image_format && one_frame;
    let duration = if still {
        None
    } else {
        raw.format
            .as_ref()
            .and_then(|f| secs(&f.duration))
            .or_else(|| video.and_then(|v| secs(&v.duration)))
            .or_else(|| audio.and_then(|a| secs(&a.duration)))
    };
    let (base, avg) = video.map(|v| (rate(&v.r_frame_rate), rate(&v.avg_frame_rate))).unwrap_or((0.0, 0.0));
    let fps = if avg > 0.0 { avg } else { base };
    let (w, h) = (video.and_then(|v| v.width).unwrap_or(0), video.and_then(|v| v.height).unwrap_or(0));
    let (width, height) = if video.is_some_and(RawStream::quarter_turned) { (h, w) } else { (w, h) };
    Ok(MediaInfo {
        duration,
        width,
        height,
        fps,
        has_video: video.is_some(),
        has_audio: audio.is_some(),
        vfr: !still && base > 0.0 && avg > 0.0 && (base - avg).abs() / base > 0.005,
        still,
        video_codec: video.and_then(|v| v.codec_name.clone()).unwrap_or_default(),
        audio_codec: audio.and_then(|a| a.codec_name.clone()).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_video_filmed_upright_is_tall_not_wide() {
        let json = |extra: &str| {
            format!(
                r#"{{"streams":[{{"codec_type":"video","codec_name":"h264","width":1920,"height":1080,
                 "r_frame_rate":"60000/1001","avg_frame_rate":"60000/1001","nb_frames":"600"{extra}}}],
                 "format":{{"duration":"10.0","format_name":"mov,mp4,m4a,3gp,3g2,mj2"}}}}"#
            )
        };
        // An iPhone's display matrix.
        let upright = parse(&json(r#","side_data_list":[{"side_data_type":"Display Matrix","rotation":-90}]"#)).unwrap();
        assert_eq!((upright.width, upright.height), (1080, 1920));
        // An older rotate tag, and a half turn (which keeps the shape).
        let tagged = parse(&json(r#","tags":{"rotate":"270"}"#)).unwrap();
        assert_eq!((tagged.width, tagged.height), (1080, 1920));
        let flipped = parse(&json(r#","side_data_list":[{"rotation":180}]"#)).unwrap();
        assert_eq!((flipped.width, flipped.height), (1920, 1080));
        let plain = parse(&json("")).unwrap();
        assert_eq!((plain.width, plain.height), (1920, 1080));
    }

    #[test]
    fn parses_a_normal_video() {
        let info = parse(
            r#"{"streams":[
                {"codec_type":"video","codec_name":"h264","width":1920,"height":1080,
                 "r_frame_rate":"60000/1001","avg_frame_rate":"60000/1001","nb_frames":"600","disposition":{"attached_pic":0}},
                {"codec_type":"audio","codec_name":"aac"}],
               "format":{"duration":"10.010000","format_name":"mov,mp4,m4a,3gp,3g2,mj2"}}"#,
        )
        .unwrap();
        assert_eq!((info.width, info.height), (1920, 1080));
        assert!((info.fps - 59.94).abs() < 0.01);
        assert_eq!(info.duration, Some(10.01));
        assert!(info.has_video && info.has_audio && !info.vfr && !info.still);
    }

    #[test]
    fn spots_variable_frame_rate() {
        let info = parse(
            r#"{"streams":[{"codec_type":"video","codec_name":"h264","width":400,"height":240,
                "r_frame_rate":"60/1","avg_frame_rate":"5321/93","nb_frames":"900"}],
               "format":{"duration":"15.7","format_name":"matroska,webm"}}"#,
        )
        .unwrap();
        assert!(info.vfr);
    }

    #[test]
    fn still_image_has_no_duration() {
        let info = parse(
            r#"{"streams":[{"codec_type":"video","codec_name":"png","width":1280,"height":720,
                "r_frame_rate":"25/1","avg_frame_rate":"25/1"}],
               "format":{"duration":"0.040000","format_name":"png_pipe"}}"#,
        )
        .unwrap();
        assert!(info.still);
        assert_eq!(info.duration, None);
    }

    #[test]
    fn cover_art_does_not_count_as_video() {
        let info = parse(
            r#"{"streams":[
                {"codec_type":"audio","codec_name":"mp3","duration":"200.0"},
                {"codec_type":"video","codec_name":"mjpeg","width":500,"height":500,"disposition":{"attached_pic":1}}],
               "format":{"duration":"200.0","format_name":"mp3"}}"#,
        )
        .unwrap();
        assert!(!info.has_video && info.has_audio);
    }

    #[test]
    fn text_file_is_rejected() {
        assert!(matches!(parse(r#"{"streams":[],"format":{}}"#), Err(ProbeError::NoStreams)));
    }
}
