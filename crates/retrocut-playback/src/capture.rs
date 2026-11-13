//! Low-overhead built-in game & desktop video + mic audio recorder.
//!
//! Uses FFmpeg's `ddagrab` (Windows Desktop Duplication API) or `gdigrab`
//! paired with the PC's hardware encoder (`NVENC`, `QSV`, `AMF`, or fast `x264`),
//! plus optional `cpal` microphone capture muxed cleanly on stop.

use crate::export::Encoder;
use crate::record::RecordingSession;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug)]
pub struct GameCaptureConfig {
    pub fps: u32,
    pub encoder: Encoder,
    pub use_dda: bool,
    pub record_mic: bool,
}

impl Default for GameCaptureConfig {
    fn default() -> Self {
        let rec = crate::hw::system_profile().recommend();
        Self {
            fps: 60,
            encoder: rec.encoder,
            use_dda: cfg!(windows),
            record_mic: true,
        }
    }
}

pub struct GameCaptureSession {
    child: Child,
    video_tmp: PathBuf,
    mic: Option<RecordingSession>,
    mic_wav: Option<PathBuf>,
    final_mp4: PathBuf,
}

/// Builds the FFmpeg arguments for low-latency desktop/game capture.
pub fn build_capture_args(cfg: &GameCaptureConfig, out_mp4: &Path) -> Vec<String> {
    let mut args = vec!["-y".to_string()];
    let fps = cfg.fps.clamp(15, 240).to_string();

    if cfg.use_dda && cfg!(windows) {
        args.extend([
            "-filter_complex".into(),
            format!("ddagrab=framerate={fps}:draw_mouse=1,hwdownload,format=bgra"),
        ]);
    } else if cfg!(windows) {
        args.extend([
            "-f".into(),
            "gdigrab".into(),
            "-framerate".into(),
            fps.clone(),
            "-draw_mouse".into(),
            "1".into(),
            "-i".into(),
            "desktop".into(),
        ]);
    } else {
        args.extend([
            "-f".into(),
            "x11grab".into(),
            "-framerate".into(),
            fps.clone(),
            "-i".into(),
            ":0.0".into(),
        ]);
    }

    match cfg.encoder {
        Encoder::Nvenc | Encoder::HevcNvenc | Encoder::Av1Nvenc => {
            args.extend([
                "-c:v".into(),
                "h264_nvenc".into(),
                "-preset".into(),
                "p1".into(),
                "-tune".into(),
                "ll".into(),
                "-rc".into(),
                "vbr".into(),
                "-cq".into(),
                "20".into(),
            ]);
        }
        Encoder::Qsv | Encoder::HevcQsv => {
            args.extend([
                "-c:v".into(),
                "h264_qsv".into(),
                "-preset".into(),
                "veryfast".into(),
                "-global_quality".into(),
                "22".into(),
            ]);
        }
        Encoder::Amf | Encoder::HevcAmf => {
            args.extend([
                "-c:v".into(),
                "h264_amf".into(),
                "-quality".into(),
                "speed".into(),
                "-rc".into(),
                "cqp".into(),
                "-qp_i".into(),
                "20".into(),
                "-qp_p".into(),
                "20".into(),
            ]);
        }
        _ => {
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "ultrafast".into(),
                "-tune".into(),
                "zerolatency".into(),
                "-crf".into(),
                "20".into(),
            ]);
        }
    }

    args.extend([
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-movflags".into(),
        "+faststart".into(),
        out_mp4.display().to_string(),
    ]);
    args
}

impl GameCaptureSession {
    pub fn start(cfg: &GameCaptureConfig) -> Result<Self, String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join("antoncut-capture");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let video_tmp = dir.join(format!("cap_{stamp}_vid.mp4"));
        let final_mp4 = dir.join(format!("cap_{stamp}.mp4"));

        let args = build_capture_args(cfg, &video_tmp);
        let mut cmd = retrocut_media::command("ffmpeg");
        cmd.args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child = cmd
            .spawn()
            .map_err(|e| format!("Could not start FFmpeg capture: {e}"))?;

        let (mic, mic_wav) = if cfg.record_mic {
            let wav = dir.join(format!("cap_{stamp}_mic.wav"));
            match RecordingSession::start(wav.clone()) {
                Ok(s) => (Some(s), Some(wav)),
                Err(_) => (None, None),
            }
        } else {
            (None, None)
        };

        Ok(Self {
            child,
            video_tmp,
            mic,
            mic_wav,
            final_mp4,
        })
    }

    /// Current microphone peak level (0.0 ..= 1.0) while recording.
    pub fn mic_peak(&self) -> f32 {
        self.mic.as_ref().map_or(0.0, RecordingSession::peak_level)
    }

    /// Stops capture cleanly and returns the finished `.mp4` path.
    pub fn stop(mut self) -> Result<PathBuf, String> {
        if let Some(mut stdin) = self.child.stdin.take() {
            let _ = stdin.write_all(b"q\n");
            let _ = stdin.flush();
        }
        let status = self
            .child
            .wait()
            .map_err(|e| format!("FFmpeg capture wait error: {e}"))?;

        let recorded_wav = if let Some(mic) = self.mic.take() {
            let _ = mic.finish();
            self.mic_wav.filter(|p| p.is_file())
        } else {
            None
        };

        if !self.video_tmp.is_file() {
            return Err(format!(
                "Capture failed (FFmpeg exited with {status}). Try switching capture mode to GDI Desktop or encoder to x264."
            ));
        }

        if let Some(wav) = recorded_wav {
            let mut mux = retrocut_media::command("ffmpeg");
            mux.args([
                "-y",
                "-i",
                &self.video_tmp.display().to_string(),
                "-i",
                &wav.display().to_string(),
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-shortest",
                "-movflags",
                "+faststart",
                &self.final_mp4.display().to_string(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
            if mux.status().is_ok_and(|s| s.success()) && self.final_mp4.is_file() {
                let _ = std::fs::remove_file(&self.video_tmp);
                let _ = std::fs::remove_file(&wav);
                return Ok(self.final_mp4);
            }
        }

        std::fs::rename(&self.video_tmp, &self.final_mp4).map_err(|e| e.to_string())?;
        Ok(self.final_mp4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_args_include_low_latency_gpu_flags() {
        let cfg = GameCaptureConfig {
            fps: 60,
            encoder: Encoder::Nvenc,
            use_dda: true,
            record_mic: true,
        };
        let args = build_capture_args(&cfg, Path::new("out.mp4"));
        assert!(args.iter().any(|a| a == "h264_nvenc"));
        assert!(args.iter().any(|a| a == "ll"));
        if cfg!(windows) {
            assert!(args.iter().any(|a| a.contains("ddagrab=framerate=60")));
        }
    }
}
