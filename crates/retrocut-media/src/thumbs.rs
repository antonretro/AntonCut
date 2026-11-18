//! Small pictures and waveforms for the media pool and timeline clips.
//! Both are made by ffmpeg and are meant to be called from a background
//! thread.

use crate::command;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;

/// Waveform resolution: peak values per second of audio.
pub const WAVE_RATE: u32 = 50;

/// Thumbnail size for a source of `w`×`h` at the given height.
pub fn thumb_size(w: u32, h: u32, height: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (height * 16 / 9, height);
    }
    let width = (height as f64 * w as f64 / h as f64).round() as u32;
    (width.clamp(16, height * 4) & !1, height)
}

/// One RGBA frame from `at_secs` into the file, scaled to `size`.
pub fn thumbnail(path: &Path, still: bool, at_secs: f64, size: (u32, u32)) -> Option<Vec<u8>> {
    if let Some(crate::background::Background::Scene(scene, colours)) = crate::background::parse(path) {
        // The app draws these itself, so there is no need to run ffmpeg.
        return Some(crate::scenes::render_rgba_with(scene, colours, size, at_secs.max(0.0)));
    }
    let mut cmd = command("ffmpeg");
    cmd.args(["-v", "error", "-nostdin"]);
    if let Some(bg) = crate::background::parse(path) {
        // A built-in background has no file: draw it at the thumbnail's size.
        cmd.args(crate::background::input_args(bg, size, (30, 1), 0.2, at_secs));
    } else {
        if !still {
            cmd.args(["-ss", &format!("{:.3}", at_secs.max(0.0))]);
        }
        cmd.arg("-i").arg(path);
    }
    cmd.args(["-frames:v", "1", "-an", "-sn", "-vf", &format!("scale={}:{}", size.0, size.1)]);
    cmd.args(["-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
    let out = cmd.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    (out.stdout.len() == size.0 as usize * size.1 as usize * 4).then_some(out.stdout)
}

/// The loudest level (0 to 1) in each 1/[`WAVE_RATE`] second of the file.
pub fn waveform(path: &Path) -> Option<Vec<f32>> {
    const RATE: usize = 8000;
    let bucket = RATE / WAVE_RATE as usize;
    let mut cmd = command("ffmpeg");
    cmd.args(["-v", "error", "-nostdin"]).arg("-i").arg(path);
    cmd.args(["-vn", "-sn", "-ac", "1", "-ar", &RATE.to_string(), "-f", "s16le", "-"]);
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let mut peaks = Vec::new();
    let (mut peak, mut count) = (0i32, 0usize);
    let mut buf = [0u8; 16384];
    let mut carry: Option<u8> = None;
    loop {
        let n = match out.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let mut bytes = buf[..n].iter().copied();
        loop {
            // Samples are 2 bytes and a read can end between them.
            let lo = match carry.take().or_else(|| bytes.next()) {
                Some(b) => b,
                None => break,
            };
            let Some(hi) = bytes.next() else {
                carry = Some(lo);
                break;
            };
            peak = peak.max((i16::from_le_bytes([lo, hi]) as i32).abs());
            count += 1;
            if count == bucket {
                peaks.push(peak as f32 / 32768.0);
                (peak, count) = (0, 0);
            }
        }
    }
    let _ = child.wait();
    if count > 0 {
        peaks.push(peak as f32 / 32768.0);
    }
    (!peaks.is_empty()).then_some(peaks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn have_ffmpeg() -> bool {
        command("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    }

    #[test]
    fn thumb_size_keeps_the_shape() {
        assert_eq!(thumb_size(1920, 1080, 54), (96, 54));
        assert_eq!(thumb_size(400, 240, 54), (90, 54));
        assert_eq!(thumb_size(1080, 1920, 54), (30, 54));
        assert_eq!(thumb_size(0, 0, 54), (96, 54));
    }

    #[test]
    fn thumbnail_and_waveform_from_a_real_file() {
        if !have_ffmpeg() {
            eprintln!("skipped: ffmpeg not found");
            return;
        }
        let path = std::env::temp_dir().join(format!("retrocut-thumb-{}.mkv", std::process::id()));
        // 2 s of blue picture; sound is silent for 1 s, then a half-volume tone.
        let made = command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=blue:s=160x90:r=30:d=2"])
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=2"])
            .args(["-af", "volume='if(lt(t,1),0,0.5)':eval=frame", "-c:v", "mpeg4", "-c:a", "pcm_s16le"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success(), "could not make the test clip");

        let size = thumb_size(160, 90, 54);
        let rgba = thumbnail(&path, false, 1.0, size).expect("a thumbnail");
        let mid = (size.1 as usize / 2 * size.0 as usize + size.0 as usize / 2) * 4;
        assert!(rgba[mid + 2] > 150 && rgba[mid] < 80, "the frame should be blue");

        let peaks = waveform(&path).expect("a waveform");
        std::fs::remove_file(&path).ok();
        let per_sec = WAVE_RATE as usize;
        assert!((peaks.len() as i64 - 2 * per_sec as i64).abs() <= 2, "about 2 s of peaks, got {}", peaks.len());
        let quiet = peaks[5..per_sec - 5].iter().cloned().fold(0.0, f32::max);
        let loud = peaks[per_sec + 5..2 * per_sec - 5].iter().cloned().fold(1.0, f32::min);
        assert!(quiet < 0.01, "first second should be silent, peak {quiet}");
        // sine at lavfi's default 1/8 amplitude, times 0.5 volume
        assert!(loud > 0.04 && loud < 0.09, "second second should be a steady tone, min peak {loud}");
    }
}
