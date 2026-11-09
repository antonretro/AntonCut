//! Reads frames and audio by running ffmpeg and reading raw data from it.
//!
//! ffmpeg's `fps` filter turns any source, including variable frame rate
//! recordings, into evenly spaced frames using the real timestamps, so the
//! preview stays in sync.

use retrocut_core::Time;
use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdout, Stdio};

/// Kills the ffmpeg process when dropped, so nothing is left running.
pub(crate) struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Size to decode at: fits inside `max`, never scaled up, even numbers.
pub fn fit(w: u32, h: u32, max: (u32, u32)) -> (u32, u32) {
    if w == 0 || h == 0 {
        return max;
    }
    let s = (max.0 as f64 / w as f64).min(max.1 as f64 / h as f64);
    if s >= 1.0 {
        return (w, h);
    }
    let even = |v: f64| ((v.round() as u32).max(2)) & !1;
    (even(w as f64 * s), even(h as f64 * s))
}

pub struct VideoJob<'a> {
    pub path: &'a Path,
    pub still: bool,
    /// Source time of the first frame wanted.
    pub source_time: Time,
    pub length: Time,
    /// Size of the source, used to decide on hardware decoding.
    pub source_size: (u32, u32),
    /// Size of the frames handed back.
    pub out: (u32, u32),
    pub fps: (u32, u32),
}

/// Decodes RGBA frames and hands each to `on_frame(index, pixels)`. Stops at
/// the end of `length`, the end of the file, or when `on_frame` returns false.
/// Returns how many frames were handed over.
pub fn decode_video(job: &VideoJob, mut on_frame: impl FnMut(u64, Vec<u8>) -> bool) -> std::io::Result<u64> {
    let mut cmd = retrocut_media::command("ffmpeg");
    cmd.args(["-v", "error", "-nostdin"]);
    // Hardware decoding costs start-up time, so only use it on big sources.
    if job.source_size.0 * job.source_size.1 > 1280 * 720 && !job.still {
        cmd.args(["-hwaccel", "auto"]);
    }
    if job.still {
        cmd.args(["-loop", "1"]);
    } else {
        cmd.args(["-ss", &format!("{:.6}", job.source_time.secs().max(0.0))]);
    }
    cmd.arg("-i").arg(job.path);
    cmd.args(["-t", &format!("{:.6}", job.length.secs())]);
    cmd.args(["-an", "-sn", "-vf", &format!("fps={}/{},scale={}:{}", job.fps.0, job.fps.1, job.out.0, job.out.1)]);
    cmd.args(["-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut proc = Proc(cmd.spawn()?);
    let mut out = proc.0.stdout.take().expect("stdout is piped");
    let size = job.out.0 as usize * job.out.1 as usize * 4;
    let mut n = 0;
    loop {
        let mut frame = vec![0u8; size];
        if out.read_exact(&mut frame).is_err() {
            break; // end of the stream
        }
        n += 1;
        if !on_frame(n - 1, frame) {
            break;
        }
    }
    Ok(n)
}

/// A stream of stereo f32 samples from one file.
pub(crate) struct AudioReader {
    _proc: Proc,
    out: ChildStdout,
    done: bool,
    bytes: Vec<u8>,
}

impl AudioReader {
    pub fn open(path: &Path, source_time: Time, rate: u32) -> std::io::Result<AudioReader> {
        let mut cmd = retrocut_media::command("ffmpeg");
        cmd.args(["-v", "error", "-nostdin", "-ss", &format!("{:.6}", source_time.secs().max(0.0))]);
        cmd.arg("-i").arg(path);
        cmd.args(["-vn", "-sn", "-ac", "2", "-ar", &rate.to_string(), "-f", "f32le", "-"]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut proc = Proc(cmd.spawn()?);
        let out = proc.0.stdout.take().expect("stdout is piped");
        Ok(AudioReader { _proc: proc, out, done: false, bytes: Vec::new() })
    }

    /// Adds the next samples into `dst` (interleaved stereo). Past the end of
    /// the file it adds nothing, which leaves silence.
    pub fn add_into(&mut self, dst: &mut [f32]) {
        if self.done {
            return;
        }
        self.bytes.resize(dst.len() * 4, 0);
        let mut got = 0;
        while got < self.bytes.len() {
            match self.out.read(&mut self.bytes[got..]) {
                Ok(0) | Err(_) => {
                    self.done = true;
                    break;
                }
                Ok(n) => got += n,
            }
        }
        for (d, b) in dst.iter_mut().zip(self.bytes[..got - got % 4].chunks_exact(4)) {
            *d += f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn fit_shrinks_big_sources_and_leaves_small_ones() {
        assert_eq!(fit(3840, 2160, (960, 540)), (960, 540));
        assert_eq!(fit(1080, 1920, (960, 540)), (304, 540));
        // A 3DS top screen is never scaled up here; the viewer does that sharply.
        assert_eq!(fit(400, 240, (960, 540)), (400, 240));
        assert_eq!(fit(0, 0, (960, 540)), (960, 540));
    }
}
