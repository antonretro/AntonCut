//! Reads what a media file is (length, size, frame rate, codecs) by running
//! `ffprobe`. ffprobe is found next to the app first, then on PATH.

pub mod thumbs;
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
    #[error("ffprobe was not found. Install ffmpeg or put ffprobe.exe next to RetroCut")]
    NoFfprobe,
    #[error("ffprobe could not read this file: {0}")]
    Unreadable(String),
    #[error("not a video, audio or image file")]
    NoStreams,
    #[error("ffprobe gave output RetroCut could not understand: {0}")]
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

/// Where an ffmpeg tool (`"ffmpeg"` or `"ffprobe"`) lives: next to the app
/// first, then on PATH.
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
    PathBuf::from(exe)
}

/// A command for an ffmpeg tool that never flashes a console window.
pub fn command(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(tool_path(name));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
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
    Ok(MediaInfo {
        duration,
        width: video.and_then(|v| v.width).unwrap_or(0),
        height: video.and_then(|v| v.height).unwrap_or(0),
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
