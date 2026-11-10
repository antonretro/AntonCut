//! Reads frames and audio by running ffmpeg and reading raw data from it.
//!
//! ffmpeg's `fps` filter turns any source, including variable frame rate
//! recordings, into evenly spaced frames using the real timestamps, so the
//! preview stays in sync.

use crate::plan::{Blend, VideoSource};
use retrocut_core::Time;
use std::ffi::OsString;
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

/// Size of a `w`x`h` picture scaled (up or down) to fit inside `frame`,
/// like ffmpeg's `force_original_aspect_ratio=decrease`, in even numbers.
pub fn fit_inside(w: u32, h: u32, frame: (u32, u32)) -> (u32, u32) {
    if w == 0 || h == 0 {
        return frame;
    }
    let s = (frame.0 as f64 / w as f64).min(frame.1 as f64 / h as f64);
    let even = |v: f64, max: u32| (((v.round() as u32).max(2)) & !1).min(max & !1);
    (even(w as f64 * s, frame.0), even(h as f64 * s, frame.1))
}

/// ffmpeg inputs and filter graph for a transition: the outgoing clip
/// `from` and `blend.to`, both brought to `size`, mixed with ffmpeg's xfade,
/// cut to `length` starting `blend.skip` in. Inputs are numbered from
/// `first`; the result is labelled `[out]` in RGBA with a clear border, so
/// a backdrop shows around footage that doesn't fill the frame.
///
/// Used by both the preview and the export, so they always match.
pub fn blend_graph(from: &VideoSource, blend: &Blend, size: (u32, u32), fps: (u32, u32), length: Time, first: usize, out: &str) -> (Vec<OsString>, String) {
    let s = |t: Time| format!("{:.6}", t.secs().max(0.0));
    let win = s(blend.window);
    let mut args: Vec<OsString> = Vec::new();
    let mut graph = String::new();
    let (w, h) = size;
    for (k, src) in [from, &blend.to].into_iter().enumerate() {
        if src.still {
            args.extend(["-loop", "1", "-t"].map(OsString::from));
            args.push(s(blend.window + Time::from_secs(0.2)).into());
        } else {
            args.extend(["-ss".into(), s(src.source_in).into(), "-t".into(), OsString::from(&win)]);
        }
        args.push("-i".into());
        args.push(src.path.clone().into());
        // With no footage before the cut, hold the first frame until it starts.
        let lead = if src.still { Time::ZERO } else { -src.source_in.min(Time::ZERO) };
        let flags = if src.width > 0 && src.width < 640 { "neighbor" } else { "lanczos" };
        let grade = src.grade_filter((w, h), &format!("x{}", first + k));
        graph += &format!(
            "[{i}:v]fps={}/{},scale={w}:{h}:force_original_aspect_ratio=decrease:flags={flags},setsar=1,{grade}format=gbrap,\
             pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0,\
             tpad=start_mode=clone:start_duration={}:stop_mode=clone:stop_duration={win},\
             trim=duration={win},setpts=PTS-STARTPTS[x{i}];",
            fps.0,
            fps.1,
            s(lead),
            i = first + k,
        );
    }
    graph += &format!(
        "[x{a}][x{b}]xfade=transition={}:duration={win}:offset=0,trim=start={}:duration={},setpts=PTS-STARTPTS,format=rgba[{out}]",
        blend.kind,
        s(blend.skip),
        s(length),
        a = first,
        b = first + 1,
    );
    (args, graph)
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
    /// A transition: `path`/`source_time` are the outgoing clip at the start
    /// of the transition, and `out` must be the frame shape.
    pub blend: Option<(&'a VideoSource, &'a Blend)>,
    /// The clip's grade filters (ignored for transitions, which carry their own).
    pub grade: Option<&'a retrocut_core::Grade>,
}

/// Decodes RGBA frames and hands each to `on_frame(index, pixels)`. Stops at
/// the end of `length`, the end of the file, or when `on_frame` returns false.
/// Returns how many frames were handed over.
pub fn decode_video(job: &VideoJob, on_frame: impl FnMut(u64, Vec<u8>) -> bool) -> std::io::Result<u64> {
    let mut cmd = retrocut_media::command("ffmpeg");
    cmd.args(["-v", "error", "-nostdin"]);
    if let Some((from, blend)) = job.blend {
        let (inputs, graph) = blend_graph(from, blend, job.out, job.fps, job.length, 0, "out");
        cmd.args(inputs).args(["-filter_complex", &graph, "-map", "[out]"]);
        cmd.args(["-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
        return run_frames(cmd, job.out, on_frame);
    }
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
    // A graded source is scaled the way the export scales it, so it matches.
    let (flags, grade) = match job.grade.and_then(|g| g.filter(job.out, "g")) {
        Some(f) => (if job.source_size.0 > 0 && job.source_size.0 < 640 { ":flags=neighbor" } else { ":flags=lanczos" }, format!(",{f}")),
        None => ("", String::new()),
    };
    cmd.args(["-an", "-sn", "-vf", &format!("fps={}/{},scale={}:{}{flags}{grade}", job.fps.0, job.fps.1, job.out.0, job.out.1)]);
    cmd.args(["-pix_fmt", "rgba", "-f", "rawvideo", "-"]);
    run_frames(cmd, job.out, on_frame)
}

fn run_frames(mut cmd: std::process::Command, out_size: (u32, u32), mut on_frame: impl FnMut(u64, Vec<u8>) -> bool) -> std::io::Result<u64> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut proc = Proc(cmd.spawn()?);
    let mut out = proc.0.stdout.take().expect("stdout is piped");
    let size = out_size.0 as usize * out_size.1 as usize * 4;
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
    /// `effects` is an ffmpeg audio filter chain for the clip (noise
    /// removal, EQ ...), run before the sound is handed over.
    pub fn open(path: &Path, source_time: Time, rate: u32, effects: Option<&str>) -> std::io::Result<AudioReader> {
        let mut cmd = retrocut_media::command("ffmpeg");
        cmd.args(["-v", "error", "-nostdin", "-ss", &format!("{:.6}", source_time.secs().max(0.0))]);
        cmd.arg("-i").arg(path);
        cmd.args(["-vn", "-sn"]);
        if let Some(f) = effects {
            cmd.args(["-af", f]);
        }
        cmd.args(["-ac", "2", "-ar", &rate.to_string(), "-f", "f32le", "-"]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut proc = Proc(cmd.spawn()?);
        let out = proc.0.stdout.take().expect("stdout is piped");
        Ok(AudioReader { _proc: proc, out, done: false, bytes: Vec::new() })
    }

    /// Adds the next samples into `dst` (interleaved stereo), each stereo
    /// frame scaled by `gain(frame index)`. Past the end of the file it adds
    /// nothing, which leaves silence.
    pub fn add_into(&mut self, dst: &mut [f32], gain: impl Fn(usize) -> f32) {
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
        for (i, (d, b)) in dst.iter_mut().zip(self.bytes[..got - got % 4].chunks_exact(4)).enumerate() {
            *d += f32::from_le_bytes([b[0], b[1], b[2], b[3]]) * gain(i / 2);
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
