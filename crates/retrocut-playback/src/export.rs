//! Export: renders a playback plan to a video file (or one PNG frame) with
//! a single ffmpeg run.
//!
//! An export never leaves a broken file behind. It renders to a partial
//! file next to the target, checks the result (every frame there, the right
//! size, sound the full length, and a full decode with no damaged frames),
//! and only then moves it into place, replacing any older file. A cancelled,
//! failed or short render is deleted. Partial files left by a crash are
//! listed in a small journal and removed the next time AntonCut starts.
//!
//! Every picture segment is scaled to fit the output frame and centred. The
//! space around it is black, or the project's backdrop picture when one is
//! set. Sound from every clip is mixed, the same as in the preview.

use crate::plan::Plan;
use retrocut_core::Time;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoder {
    /// libx264: works everywhere, best quality per megabyte.
    X264,
    /// libx265: high-efficiency HEVC software encoder.
    X265,
    /// NVIDIA H.264 hardware encoder (NVENC).
    Nvenc,
    /// NVIDIA HEVC hardware encoder (NVENC) — fast + high quality.
    HevcNvenc,
    /// NVIDIA AV1 hardware encoder (RTX 40-series+).
    Av1Nvenc,
    /// Intel QuickSync H.264 hardware encoder.
    Qsv,
    /// Intel QuickSync HEVC hardware encoder.
    HevcQsv,
    /// AMD AMF H.264 hardware encoder.
    Amf,
    /// AMD AMF HEVC hardware encoder.
    HevcAmf,
    /// Apple ProRes 422 HQ (.mov) — lossless-grade editing master.
    ProRes,
    /// Avid DNxHR HQ (.mov) — broadcast mezzanine master.
    DnxHr,
}

impl Encoder {
    pub const ALL: &'static [Encoder] = &[
        Encoder::X264,
        Encoder::X265,
        Encoder::Nvenc,
        Encoder::HevcNvenc,
        Encoder::Av1Nvenc,
        Encoder::Qsv,
        Encoder::HevcQsv,
        Encoder::Amf,
        Encoder::HevcAmf,
        Encoder::ProRes,
        Encoder::DnxHr,
    ];

    pub fn ffmpeg_name(self) -> &'static str {
        match self {
            Encoder::X264 => "libx264",
            Encoder::X265 => "libx265",
            Encoder::Nvenc => "h264_nvenc",
            Encoder::HevcNvenc => "hevc_nvenc",
            Encoder::Av1Nvenc => "av1_nvenc",
            Encoder::Qsv => "h264_qsv",
            Encoder::HevcQsv => "hevc_qsv",
            Encoder::Amf => "h264_amf",
            Encoder::HevcAmf => "hevc_amf",
            Encoder::ProRes => "prores_ks",
            Encoder::DnxHr => "dnxhd",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Encoder::X264 => "H.264 CPU (libx264 CRF 18)",
            Encoder::X265 => "H.265 (HEVC) CPU (libx265 CRF 20)",
            Encoder::Nvenc => "H.264 NVIDIA NVENC (P7 HQ)",
            Encoder::HevcNvenc => "H.265 (HEVC) NVIDIA NVENC (P7 HQ)",
            Encoder::Av1Nvenc => "AV1 NVIDIA NVENC (P7 HQ)",
            Encoder::Qsv => "H.264 Intel QuickSync",
            Encoder::HevcQsv => "H.265 (HEVC) Intel QuickSync",
            Encoder::Amf => "H.264 AMD AMF",
            Encoder::HevcAmf => "H.265 (HEVC) AMD AMF",
            Encoder::ProRes => "Apple ProRes 422 HQ (.mov)",
            Encoder::DnxHr => "Avid DNxHR HQ (.mov)",
        }
    }

    pub fn is_mov(self) -> bool {
        matches!(self, Encoder::ProRes | Encoder::DnxHr)
    }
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

/// Sample rate of the mixed sound track.
pub const AUDIO_RATE: u32 = 48000;

/// The peak limiter after the loudness gain. It caps samples at -2 dBFS
/// (0.794): the true peak between samples and the AAC encoder's overshoot
/// add up to about 1 dB, so a -1 dBFS cap (0.891) ended at -0.7 dBTP and
/// -1.5 dBFS at -0.9, both over the -1 dBTP that uploads need.
const LIMITER: &str = "alimiter=limit=0.794:level=false:latency=1";

/// Measures the loudness of the plan's mixed sound: (integrated LUFS, true
/// peak dBTP). `None` for silence.
pub fn measure_loudness(plan: &Plan, mut on_progress: impl FnMut(f64) -> bool) -> Result<Option<(f32, f32)>, String> {
    let mut cmd = retrocut_media::command("ffmpeg");
    cmd.args(["-v", "info", "-nostdin", "-hide_banner", "-f", "f32le", "-ar", &AUDIO_RATE.to_string(), "-ac", "2", "-i", "pipe:0"]);
    cmd.args(["-af", "loudnorm=print_format=json", "-f", "null", "-"]);
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| "ffmpeg was not found".to_string())?;
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let mut cancelled = false;
    crate::audio::mix_all(plan, AUDIO_RATE, |buf, done| {
        let bytes: Vec<u8> = buf.iter().flat_map(|v| v.to_le_bytes()).collect();
        if std::io::Write::write_all(&mut stdin, &bytes).is_err() {
            return false;
        }
        if !on_progress(done) {
            cancelled = true;
            return false;
        }
        true
    });
    drop(stdin);
    let _ = child.wait();
    let text = errors.join().unwrap_or_default();
    if cancelled {
        return Err("cancelled".into());
    }
    let json = text.rfind('{').and_then(|a| text[a..].find('}').map(|b| &text[a..a + b + 1])).ok_or("ffmpeg did not report the loudness")?;
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let num = |k: &str| v[k].as_str().and_then(|x| x.trim().parse::<f32>().ok());
    match (num("input_i"), num("input_tp")) {
        (Some(i), Some(tp)) if i.is_finite() && i > -70.0 => Ok(Some((i, tp))),
        _ => Ok(None),
    }
}

/// The gain that brings a measured loudness to `target` LUFS, kept within
/// +20 dB so near-silence isn't blown up.
pub fn loudness_gain(measured: f32, target: f32) -> f32 {
    (target - measured).clamp(-30.0, 20.0)
}

/// The ffmpeg inputs and the filter graph for a job. Separate from
/// [`export`] so it can be tested without running ffmpeg. `loudness_db` is
/// the gain that brings the mix to the loudness target, if one is set.
/// A busy edit opens many files at once, and ffmpeg gives each one a
/// decoder with a thread per CPU core and its own frame buffers. Dozens of
/// them run the PC out of memory, so past a handful each gets two threads.
fn fewer_decoder_threads(inputs: Vec<OsString>) -> Vec<OsString> {
    let count = inputs.iter().filter(|a| *a == "-i").count();
    if count <= 8 {
        return inputs;
    }
    let mut out = Vec::with_capacity(inputs.len() + count * 2);
    for a in inputs {
        if a == "-i" {
            out.push("-threads".into());
            out.push("2".into());
        }
        out.push(a);
    }
    out
}

/// Fonts installed "for this user only" (the usual double-click install)
/// live in %LOCALAPPDATA%\Microsoft\Windows\Fonts, where libass does not
/// look; without this, titles in fonts like LEMON MILK came out in a
/// fallback font. Empty when there is no such folder.
pub fn user_fonts() -> String {
    std::env::var_os("LOCALAPPDATA")
        .map(|d| std::path::PathBuf::from(d).join("Microsoft").join("Windows").join("Fonts"))
        .filter(|p| p.is_dir())
        .map(|p| format!(":fontsdir='{}'", p.to_string_lossy().replace('\\', "/").replace(':', "\\:")))
        .unwrap_or_default()
}

pub fn build_with(job: &ExportJob, captions_file: Option<&str>, loudness_db: Option<f32>) -> (Vec<OsString>, String) {
    build_composite(job, captions_file, loudness_db, &[])
}

fn build_composite(
    job: &ExportJob,
    captions_file: Option<&str>,
    loudness_db: Option<f32>,
    avatars: &[crate::avatars::Input],
) -> (Vec<OsString>, String) {
    let burn = match (captions_file, job.overlay_from > Time::ZERO) {
        // The video time base can be 1/fps. A fractional seek rounded down in
        // that time base can make libass draw the previous frame's title.
        (Some(f), true) => format!(",settb=AVTB,setpts=PTS+{}/TB,ass={f}{},setpts=PTS-STARTPTS", secs(job.overlay_from), user_fonts()),
        (Some(f), false) => format!(",ass={f}{}", user_fonts()),
        (None, _) => String::new(),
    };
    let (w, h) = job.size;
    let (fps_n, fps_d) = job.plan.fps;
    let frame_only = job.single_frame();
    // HD video uses the BT.709 colour formula; without saying so ffmpeg
    // would use the old SD one and colours would shift slightly.
    let finish = if frame_only { "format=rgb24" } else { "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv" };
    let mut args: Vec<OsString> = Vec::new();
    fn add(args: &mut Vec<OsString>, items: &[&str]) {
        args.extend(items.iter().map(OsString::from));
    }
    let mut filter = String::new();
    let mut n_in = 0;

    // Picture: one input per segment, each brought to the output size.
    let mut labels = String::new();
    for seg in &job.plan.video {
        let (inputs, graph, used) = crate::decode::segment_graph(seg, (w, h), (fps_n, fps_d), n_in, &format!("v{n_in}"));
        args.extend(inputs);
        filter += &graph;
        filter += ";";
        labels += &format!("[v{n_in}]");
        n_in += used;
    }
    // One concat part per segment (a segment with moved clips on top uses
    // several inputs but is still one part).
    let n_video = job.plan.video.len();
    filter += &format!("{labels}concat=n={n_video}:v=1:a=0[cat];");
    let backdrop_finish = if avatars.is_empty() { format!("{burn},{finish}[vout]") } else { "[backdrop]".into() };
    let generated = job.backdrop.as_deref().and_then(retrocut_media::background::parse);
    match &job.backdrop {
        // The moving Anton Retro pattern or a colour, made by ffmpeg.
        Some(_) if generated.is_some() => {
            if let Some(bg) = generated {
                args.extend(retrocut_media::background::input_args(bg, (w, h), (fps_n, fps_d), job.plan.duration.secs() + 1.0, job.overlay_from.secs()));
            }
            filter += &format!("[{n_in}:v]setsar=1[bg];[bg][cat]overlay=shortest=1{backdrop_finish}");
        }
        // The blurred clip is drawn with each clip (see `decode::segment_graph`);
        // black shows under transitions and gaps.
        Some(path) if retrocut_media::background::is_blurred_clip(path) => {
            add(&mut args, &["-f", "lavfi", "-i", &format!("color=c=black:s={w}x{h}:r={fps_n}/{fps_d}")]);
            filter += &format!("[{n_in}:v][cat]overlay=shortest=1{backdrop_finish}");
        }
        Some(path) => {
            add(&mut args, &["-loop", "1", "-i"]);
            args.push(path.clone().into());
            filter += &format!(
                "[{n_in}:v]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1,fps={fps_n}/{fps_d}[bg];\
                 [bg][cat]overlay=shortest=1{backdrop_finish}"
            );
        }
        None => {
            add(&mut args, &["-f", "lavfi", "-i", &format!("color=c=black:s={w}x{h}:r={fps_n}/{fps_d}")]);
            filter += &format!("[{n_in}:v][cat]overlay=shortest=1{backdrop_finish}");
        }
    }
    n_in += 1;

    let mut picture = String::from("backdrop");
    for input in avatars {
        let placed = &input.placed;
        let size = ((h as f32 * placed.scale()).round() as u32).max(2);
        let [x, y] = placed.position();
        let flip = if placed.clip.flip { ",hflip" } else { "" };
        let bob = placed.bob_filter(job.plan.avatars.origin);
        add(&mut args, &["-f", "concat", "-safe", "0", "-i"]);
        args.push(input.path.clone().into());
        // Offset in frames before overlay's frame sync. The last PNG is
        // repeated only inside the clip's half-open display window.
        let first = (input.start.secs() * f64::from(fps_n) / f64::from(fps_d)).round();
        let begin = input.start.secs() - 0.000_001;
        let end = input.end.secs() - 0.000_001;
        filter += &format!(";[{n_in}:v]settb={fps_d}/{fps_n},setpts=PTS-STARTPTS+{first:.0},format=rgba,scale={size}:{size}:flags=lanczos{flip}[av{n_in}];");
        filter += &format!("[{picture}][av{n_in}]overlay=x='W*{x}-w/2':y='H*({y}+{bob})-h/2':format=rgb:enable='gte(t,{begin:.9})*lt(t,{end:.9})'[out{n_in}]");
        picture = format!("out{n_in}");
        n_in += 1;
    }
    if !avatars.is_empty() {
        filter += &format!(";[{picture}]null{burn},{finish}[vout]");
    }

    // Sound: mixed by AntonCut's own mixer (the same one the preview
    // uses) and sent to ffmpeg through its standard input.
    if !frame_only {
        let total = secs(job.plan.duration);
        add(&mut args, &["-f", "f32le", "-ar", &AUDIO_RATE.to_string(), "-ac", "2", "-i", "pipe:0"]);
        let loud = match loudness_db {
            // Bring it to the target, with a limiter so peaks stay under -1 dBTP.
            Some(g) => format!("volume={g:.2}dB,{LIMITER},"),
            None => String::new(),
        };
        filter += &format!(";[{n_in}:a]{loud}aresample=48000,atrim=duration={total}[aout]");
    }
    (args, filter)
}

/// [`build_with`] with no loudness change.
pub fn build(job: &ExportJob, captions_file: Option<&str>) -> (Vec<OsString>, String) {
    build_with(job, captions_file, None)
}

/// What a finished, checked export contains.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub path: PathBuf,
    pub seconds: f64,
    pub frames: u64,
    pub size: (u32, u32),
    pub audio: bool,
    pub bytes: u64,
    /// Set when the file had to be saved under another name.
    pub note: Option<String>,
}

impl Report {
    pub fn summary(&self) -> String {
        let mb = self.bytes as f64 / 1_048_576.0;
        let mut s = format!(
            "{}×{}, {:.2} s, {} frames{}, {:.1} MB, every frame checked",
            self.size.0,
            self.size.1,
            self.seconds,
            self.frames,
            if self.audio { ", sound" } else { "" },
            mb
        );
        if let Some(n) = &self.note {
            s += &format!(". {n}");
        }
        s
    }
}

/// Free space on the drive holding `dir`, in bytes.
#[cfg(windows)]
pub fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    // SAFETY: a valid null-terminated path and three valid out-pointers.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) };
    (ok != 0).then_some(avail)
}

#[cfg(not(windows))]
pub fn free_space(_dir: &Path) -> Option<u64> {
    None
}

/// A generous guess at an export's size, so it can be refused up front
/// rather than run out of space halfway.
pub fn estimate_bytes(seconds: f64, size: (u32, u32), fps: (u32, u32)) -> u64 {
    let rate = fps.0 as f64 / fps.1.max(1) as f64;
    let video_bits = size.0 as f64 * size.1 as f64 * rate * 0.18; // about 22 Mbps at 1080p60: busy gameplay at CRF 18
    let audio_bits = 192_000.0;
    ((video_bits + audio_bits) * seconds / 8.0 * 1.3) as u64 + 50 * 1_048_576
}

/// Whether `path` is a file that another program is holding open, so it
/// can't be replaced: a video still playing in a player, for example.
pub fn in_use(path: &Path) -> bool {
    // Replacing a file needs to write it and to rename it; a program that
    // has it open usually refuses one or the other.
    path.is_file() && (std::fs::OpenOptions::new().write(true).open(path).is_err() || std::fs::rename(path, path).is_err())
}

fn journal() -> PathBuf {
    std::env::temp_dir().join("retrocut-exports-in-progress.txt")
}

fn journal_edit(f: impl FnOnce(&mut Vec<String>)) {
    let path = journal();
    let mut lines: Vec<String> = std::fs::read_to_string(&path).unwrap_or_default().lines().map(str::to_string).filter(|l| !l.is_empty()).collect();
    f(&mut lines);
    if lines.is_empty() {
        std::fs::remove_file(&path).ok();
    } else {
        std::fs::write(&path, lines.join("\n")).ok();
    }
}

/// Delete partial files left by an export that never finished (the app or
/// PC stopped mid-render). Returns the files removed. Files still in use
/// (an export running in another AntonCut) are left for next time.
pub fn clean_leftovers() -> Vec<PathBuf> {
    let mut removed = Vec::new();
    journal_edit(|lines| {
        lines.retain(|l| {
            let p = PathBuf::from(l);
            if !p.exists() {
                return false;
            }
            if std::fs::remove_file(&p).is_ok() {
                removed.push(p);
                return false;
            }
            true
        });
    });
    removed
}

/// The partial file an export renders into, next to its target.
pub fn partial_path(out: &Path) -> PathBuf {
    let name = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "export".into());
    out.with_file_name(format!("{name}.retrocut-partial.mp4"))
}

/// Check a rendered file: every frame there, the right size, sound the
/// full length, and a full decode with no errors. `on_progress` gets 0..1
/// for the decode and returns false to stop.
pub fn verify(path: &Path, expect_secs: f64, size: (u32, u32), fps: (u32, u32), mut on_progress: impl FnMut(f64) -> bool) -> Result<(u64, bool), String> {
    let out = retrocut_media::command("ffprobe")
        .args(["-v", "error", "-count_packets", "-show_entries", "stream=codec_type,width,height,nb_read_packets,duration:format=duration", "-of", "json"])
        .arg(path)
        .output()
        .map_err(|_| "ffprobe was not found, so the file could not be checked".to_string())?;
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|_| "the finished file could not be read back".to_string())?;
    let streams = info["streams"].as_array().cloned().unwrap_or_default();
    let video = streams.iter().find(|s| s["codec_type"] == "video").ok_or("the finished file has no picture")?;
    let num = |v: &serde_json::Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64());
    let frames = num(&video["nb_read_packets"]).unwrap_or(0.0) as u64;
    let expected = (expect_secs * fps.0 as f64 / fps.1.max(1) as f64).round() as u64;
    if frames + 1 < expected {
        return Err(format!("the render stopped early: {frames} of {expected} frames ({:.1} of {:.1} s)", frames as f64 * fps.1 as f64 / fps.0.max(1) as f64, expect_secs));
    }
    let got = (video["width"].as_u64().unwrap_or(0) as u32, video["height"].as_u64().unwrap_or(0) as u32);
    if got != size {
        return Err(format!("the file is {}×{}, not {}×{}", got.0, got.1, size.0, size.1));
    }
    let audio = streams.iter().find(|s| s["codec_type"] == "audio");
    if let Some(a) = audio {
        let secs = num(&a["duration"]).unwrap_or(0.0);
        if secs + 0.1 < expect_secs {
            return Err(format!("the sound stops early: {secs:.1} of {expect_secs:.1} s"));
        }
    }
    // Decode every frame: catches damage that the counts can't.
    let mut cmd = retrocut_media::command("ffmpeg");
    cmd.args(["-v", "error", "-nostdin", "-progress", "pipe:1", "-nostats", "-i"]).arg(path).args(["-map", "0", "-f", "null", "-"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|_| "ffmpeg was not found, so the file could not be checked".to_string())?;
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    for line in BufReader::new(child.stdout.take().expect("stdout is piped")).lines().map_while(Result::ok) {
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
            if !on_progress((us / 1e6 / expect_secs.max(0.001)).clamp(0.0, 1.0)) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("cancelled".into());
            }
        }
    }
    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
    let errors = errors.join().unwrap_or_default();
    if !ok || !errors.trim().is_empty() {
        let first = errors.lines().next().unwrap_or("it could not be decoded");
        return Err(format!("the file has damaged frames ({first})"));
    }
    Ok((frames, audio.is_some()))
}

fn friendly(errors: &str) -> String {
    let lower = errors.to_lowercase();
    if lower.contains("no space left") || lower.contains("not enough space") {
        return "the drive ran out of space".into();
    }
    if lower.contains("permission denied") {
        return "Windows would not let AntonCut write there (is the folder protected, or the file open?)".into();
    }
    if lower.contains("no nvenc capable devices") || lower.contains("cannot load nvcuda") || lower.contains("nvenc") && lower.contains("error") {
        return "the NVIDIA encoder isn't available on this PC; choose Best quality (x264)".into();
    }
    let last: Vec<&str> = errors.lines().rev().take(3).collect();
    format!("ffmpeg failed: {}", last.into_iter().rev().collect::<Vec<_>>().join(" | "))
}

/// Run the export. `on_progress(fraction, stage)` gets 0.0 to 1.0 and what
/// is happening ("Rendering", "Checking"); it returns false to cancel.
/// Exports up to this long render in one ffmpeg run; longer ones in parts.
const ONE_RUN_SECS: f64 = 150.0;
/// About how long each part of a long export is.
const PART_SECS: f64 = 60.0;

/// Render the timeline. A long video (over 2.5 minutes) is rendered in
/// parts of about a minute: one ffmpeg run with hundreds of inputs used a lot
/// of memory and could fail near the end. The parts are cut on frames near
/// a change of shot, rendered picture-only, joined by copying (no second
/// encode), and given the sound mixed once for the whole video, so the
/// loudness is measured and set over all of it. A short video, a single
/// frame or one with avatars is rendered in one run as before.
pub fn export(job: &ExportJob, mut on_progress: impl FnMut(f64, &str) -> bool) -> Result<Report, String> {
    let seconds = job.plan.duration.secs();
    if job.single_frame() || seconds <= ONE_RUN_SECS || !job.plan.avatars.clips.is_empty() {
        return export_one(job, true, true, on_progress);
    }
    export_in_parts(job, &mut on_progress)
}

/// Where to cut a plan into parts: about every `PART_SECS`, moved to a
/// nearby change of shot when there is one, always on a frame.
pub fn part_cuts(plan: &Plan) -> Vec<Time> {
    let total = plan.duration.secs();
    let frame = plan.frame().secs().max(1e-6);
    let on_frame = |t: f64| Time::from_frames((t / frame).round() as i64, plan.fps.0 as i64, plan.fps.1 as i64);
    let changes: Vec<f64> = plan.video.iter().map(|s| s.start.secs()).filter(|&t| t > 0.0).collect();
    let mut cuts = Vec::new();
    let mut at = PART_SECS;
    while at < total - PART_SECS / 3.0 {
        let near = changes.iter().copied().filter(|t| (t - at).abs() <= 15.0).min_by(|x, y| (x - at).abs().total_cmp(&(y - at).abs()));
        let t = on_frame(near.unwrap_or(at));
        if cuts.last().is_none_or(|l: &Time| t.secs() - l.secs() > 5.0) && t.secs() < total {
            cuts.push(t);
        }
        at = t.secs() + PART_SECS;
    }
    cuts
}

fn export_in_parts(job: &ExportJob, on_progress: &mut impl FnMut(f64, &str) -> bool) -> Result<Report, String> {
    let out = std::path::absolute(&job.out).unwrap_or_else(|_| job.out.clone());
    let dir = out.parent().map(Path::to_path_buf).unwrap_or_default();
    if !dir.is_dir() {
        return Err(format!("the folder {} doesn't exist", dir.display()));
    }
    let seconds = job.plan.duration.secs();
    let need = estimate_bytes(seconds, job.size, job.plan.fps) * 2;
    if let Some(free) = free_space(&dir) {
        if free < need {
            let gb = |b: u64| b as f64 / 1_073_741_824.0;
            return Err(format!("not enough space: this export needs about {:.1} GB while it works and the drive has {:.1} GB free", gb(need), gb(free)));
        }
    }
    // The parts go next to the finished file (same drive), in a folder that
    // is removed whatever happens.
    let work = tempfile::Builder::new().prefix(".antoncut-parts-").tempdir_in(&dir).map_err(|e| format!("could not make a work folder: {e}"))?;

    // 1. Loudness, over the whole mix.
    let mut loudness_db = None;
    if let Some(target) = job.plan.mix.loudness.lufs() {
        match measure_loudness(&job.plan, |p| on_progress(p * 0.05, "Measuring loudness")) {
            Ok(Some((i, _))) => loudness_db = Some(loudness_gain(i, target)),
            Ok(None) => {}
            Err(e) => return Err(if e == "cancelled" { e } else { format!("could not measure the loudness: {e}") }),
        }
    }

    // 2. The picture, part by part.
    let mut bounds = vec![Time::ZERO];
    bounds.extend(part_cuts(&job.plan));
    bounds.push(job.plan.duration);
    let n = bounds.len() - 1;
    let mut list = String::new();
    // Smart re-export: each part is kept, named by a fingerprint of all
    // that goes into it (its shots, effects, titles, size, encoder), so a
    // part that hasn't changed is reused next time instead of rendered
    // again. Kept only when the drive has room to spare (three times the
    // video's size); the folder holds just the last export's parts.
    let ext = if job.encoder.is_mov() { "mov" } else { "mp4" };
    let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let cache = dir.join(".antoncut-parts-cache").join(&stem);
    let keep = free_space(&dir).is_some_and(|free| free > estimate_bytes(seconds, job.size, job.plan.fps) * 3) && std::fs::create_dir_all(&cache).is_ok();
    let mut used = Vec::new();
    let mut reused = 0;
    for (i, w) in bounds.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let mut sub = ExportJob {
            plan: job.plan.range(a, b),
            size: job.size,
            backdrop: job.backdrop.clone(),
            captions: job.captions.clone(),
            overlay_from: a,
            out: PathBuf::new(),
            encoder: job.encoder,
        };
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            format!("{:?}|{:?}|{:?}|{:?}|{:?}|{:?}", sub.plan, sub.size, sub.encoder, sub.backdrop, sub.captions, sub.overlay_from).hash(&mut h);
            h.finish()
        };
        let part = if keep { cache.join(format!("{key:016x}.{ext}")) } else { work.path().join(format!("part{i:03}.{ext}")) };
        sub.out = part.clone();
        let (from, span) = (0.05 + 0.80 * a.secs() / seconds, 0.80 * (b - a).secs() / seconds);
        if keep && part.is_file() {
            reused += 1;
            if !on_progress(from + span, &format!("Part {} of {n} hasn't changed: reused", i + 1)) {
                return Err("cancelled".into());
            }
        } else {
            let label = format!("Rendering part {} of {n}", i + 1);
            export_one(&sub, false, false, |p, _| on_progress(from + p * span, &label))?;
        }
        used.push(part.clone());
        list += &format!("file '{}'\n", part.display().to_string().replace('\\', "/").replace('\'', "'\\''"));
    }
    let list_file = work.path().join("parts.txt");
    std::fs::write(&list_file, list).map_err(|e| e.to_string())?;
    // Parts of older versions of this video are no use now.
    if keep {
        if let Ok(entries) = std::fs::read_dir(&cache) {
            for e in entries.flatten() {
                if !used.contains(&e.path()) {
                    std::fs::remove_file(e.path()).ok();
                }
            }
        }
    }

    // 3. The sound, mixed once for the whole video.
    if !on_progress(0.86, "Mixing the sound") {
        return Err("cancelled".into());
    }
    let sound = work.path().join(if job.encoder.is_mov() { "sound.wav" } else { "sound.m4a" });
    {
        let mut cmd = retrocut_media::command("ffmpeg");
        cmd.args(["-v", "error", "-y", "-f", "f32le", "-ar", &AUDIO_RATE.to_string(), "-ac", "2", "-i", "pipe:0"]);
        let loud = match loudness_db {
            Some(g) => format!("volume={g:.2}dB,{LIMITER},"),
            None => String::new(),
        };
        cmd.args(["-af", &format!("{loud}aresample=48000,atrim=duration={}", secs(job.plan.duration))]);
        if job.encoder.is_mov() {
            cmd.args(["-c:a", "pcm_s16le"]);
        } else {
            cmd.args(["-c:a", "aac", "-b:a", "192k"]);
        }
        cmd.arg(&sound).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|_| "ffmpeg was not found".to_string())?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        let plan = job.plan.clone();
        let feeder = std::thread::spawn(move || {
            crate::audio::mix_all(&plan, AUDIO_RATE, |buf, _| {
                let bytes: Vec<u8> = buf.iter().flat_map(|v| v.to_le_bytes()).collect();
                std::io::Write::write_all(&mut stdin, &bytes).is_ok()
            });
        });
        let _ = feeder.join();
        let done = child.wait_with_output().map_err(|e| e.to_string())?;
        if !done.status.success() {
            return Err(format!("could not mix the sound: {}", friendly(&String::from_utf8_lossy(&done.stderr))));
        }
    }

    // 4. Join the parts by copying and add the sound.
    if !on_progress(0.88, "Joining the parts") {
        return Err("cancelled".into());
    }
    let target = partial_path(&out);
    let target_line = target.display().to_string();
    journal_edit(|l| l.push(target_line.clone()));
    let mut cmd = retrocut_media::command("ffmpeg");
    cmd.args(["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i"]).arg(&list_file).arg("-i").arg(&sound);
    cmd.args(["-map", "0:v", "-map", "1:a", "-c", "copy", "-t", &secs(job.plan.duration)]);
    if job.encoder.is_mov() {
        cmd.args(["-f", "mov"]);
    } else {
        cmd.args(["-movflags", "+faststart", "-f", "mp4"]);
    }
    cmd.arg(&target).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let joined = cmd.output().map_err(|e| e.to_string());
    let fail = |why: String| {
        std::fs::remove_file(&target).ok();
        journal_edit(|l| l.retain(|x| *x != target_line));
        Err(why)
    };
    match joined {
        Ok(o) if o.status.success() => {}
        Ok(o) => return fail(format!("could not join the parts: {}", friendly(&String::from_utf8_lossy(&o.stderr)))),
        Err(e) => return fail(e),
    }

    // 5. Check the finished file as a whole, then put it in place.
    let (frames, audio) = match verify(&target, seconds, job.size, job.plan.fps, |p| on_progress(0.9 + p * 0.1, "Checking")) {
        Ok(r) => r,
        Err(why) => return fail(why),
    };
    let mut path = out.clone();
    let mut note = None;
    if std::fs::rename(&target, &out).is_err() {
        let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = out.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "mp4".into());
        let free = (2..1000).map(|n| out.with_file_name(format!("{stem} ({n}).{ext}"))).find(|p| !p.exists());
        match free.filter(|p| std::fs::rename(&target, p).is_ok()) {
            Some(p) => {
                note = Some(format!("{} couldn't be replaced (is it open somewhere?), so this one is saved as {}", out.display(), p.display()));
                path = p;
            }
            None => return fail(format!("the finished file couldn't be moved to {}", out.display())),
        }
    }
    journal_edit(|l| l.retain(|x| *x != target_line));
    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    on_progress(1.0, "Done");
    if reused > 0 {
        let same = format!("{reused} of {n} parts hadn't changed and were reused");
        note = Some(match note {
            Some(n) => format!("{n}. {same}"),
            None => same,
        });
    }
    Ok(Report { path, seconds, frames, size: job.size, audio, bytes, note })
}

/// One ffmpeg run. `check`: read the result back to be sure of it.
/// `measure`: set the loudness (a part of an export in parts has no sound
/// of its own: that is mixed once for the whole video).
fn export_one(job: &ExportJob, check: bool, measure: bool, mut on_progress: impl FnMut(f64, &str) -> bool) -> Result<Report, String> {
    if job.plan.duration <= Time::ZERO || job.plan.video.is_empty() {
        return Err("the timeline is empty".into());
    }
    let out = std::path::absolute(&job.out).unwrap_or_else(|_| job.out.clone());
    let dir = out.parent().map(Path::to_path_buf).unwrap_or_default();
    if !dir.is_dir() {
        return Err(format!("the folder {} doesn't exist", dir.display()));
    }
    let frame_only = job.single_frame();
    let seconds = job.plan.duration.secs();
    if !frame_only {
        let need = estimate_bytes(seconds, job.size, job.plan.fps);
        if let Some(free) = free_space(&dir) {
            if free < need {
                let gb = |b: u64| b as f64 / 1_073_741_824.0;
                return Err(format!(
                    "not enough space: this export needs about {:.1} GB and the drive has {:.1} GB free. Free some space or choose another drive",
                    gb(need),
                    gb(free)
                ));
            }
        }
    }

    // The captions file is named without a folder (ffmpeg's filter syntax
    // trips over `C:\`), so ffmpeg runs in the temp folder to find it.
    let temp = std::env::temp_dir();
    let caps_name = format!("retrocut-captions-{}.ass", std::process::id());
    let caps = job.captions.as_ref().filter(|c| c.contains("Dialogue:")).map(|script| (temp.join(&caps_name), script));
    if let Some((file, script)) = &caps {
        std::fs::write(file, script).map_err(|e| format!("could not write {}: {e}", file.display()))?;
    }
    // Loudness: measure the mix first, then the export brings it to the target.
    let mut loudness_db = None;
    if let (false, true, Some(target)) = (frame_only, measure, job.plan.mix.loudness.lufs()) {
        match measure_loudness(&job.plan, |p| on_progress(p * 0.05, "Measuring loudness")) {
            Ok(Some((i, _))) => loudness_db = Some(loudness_gain(i, target)),
            Ok(None) => {}
            Err(e) if e == "cancelled" => return Err(e),
            Err(e) => return Err(format!("could not measure the loudness: {e}")),
        }
    }
    let avatar_folder = if job.plan.avatars.clips.is_empty() {
        None
    } else {
        Some(tempfile::tempdir().map_err(|error| format!("could not create avatar render folder: {error}"))?)
    };
    let avatars = match &avatar_folder {
        Some(folder) => crate::avatars::prepare(&job.plan, folder.path(), || on_progress(0.0, "Preparing avatars"))?,
        None => Vec::new(),
    };
    let (inputs, filter) = build_composite(job, caps.as_ref().map(|_| caps_name.as_str()), loudness_db, &avatars);
    let inputs = fewer_decoder_threads(inputs);
    // For tracking down a failing export: keep the exact ffmpeg inputs and graph.
    if let Some(dump) = std::env::var_os("RETROCUT_DUMP_GRAPH") {
        std::fs::write(&dump, format!("{}\n\n{filter}", inputs.iter().map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" "))).ok();
    }
    let mut cmd = retrocut_media::command("ffmpeg");
    cmd.current_dir(&temp);
    cmd.args(["-v", "error", "-y", "-progress", "pipe:1", "-nostats"]);
    cmd.args(inputs);
    // A long edit makes a filter graph too long for a Windows command line,
    // so it goes in a file (needs ffmpeg 7 or newer).
    let script = temp.join(format!("retrocut-export-{}.txt", std::process::id()));
    if filter.len() > 6000 {
        std::fs::write(&script, &filter).map_err(|e| format!("could not write {}: {e}", script.display()))?;
        cmd.arg("-/filter_complex").arg(&script);
    } else {
        cmd.args(["-filter_complex", &filter]);
    }
    cmd.args(["-map", "[vout]"]);
    // A video renders into a partial file first; a single frame is quick
    // and written straight away.
    let target = if frame_only { out.with_extension("retrocut-partial.png") } else { partial_path(&out) };
    if frame_only {
        cmd.args(["-frames:v", "1", "-update", "1", "-f", "image2"]);
    } else {
        cmd.args(["-map", "[aout]", "-t", &secs(job.plan.duration)]);
        match job.encoder {
            Encoder::X264 => cmd.args(["-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p"]),
            Encoder::X265 => cmd.args(["-c:v", "libx265", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p"]),
            Encoder::Nvenc => cmd.args(["-c:v", "h264_nvenc", "-preset", "p7", "-tune", "hq", "-rc", "vbr", "-cq", "18", "-b:v", "0", "-pix_fmt", "yuv420p"]),
            Encoder::HevcNvenc => cmd.args(["-c:v", "hevc_nvenc", "-preset", "p7", "-tune", "hq", "-rc", "vbr", "-cq", "19", "-b:v", "0", "-pix_fmt", "yuv420p"]),
            Encoder::Av1Nvenc => cmd.args(["-c:v", "av1_nvenc", "-preset", "p7", "-tune", "hq", "-rc", "vbr", "-cq", "22", "-b:v", "0", "-pix_fmt", "yuv420p"]),
            Encoder::Qsv => cmd.args(["-c:v", "h264_qsv", "-preset", "veryslow", "-global_quality", "18", "-pix_fmt", "nv12"]),
            Encoder::HevcQsv => cmd.args(["-c:v", "hevc_qsv", "-preset", "veryslow", "-global_quality", "20", "-pix_fmt", "nv12"]),
            Encoder::Amf => cmd.args(["-c:v", "h264_amf", "-quality", "quality", "-rc", "cqp", "-qp_i", "18", "-qp_p", "18", "-pix_fmt", "yuv420p"]),
            Encoder::HevcAmf => cmd.args(["-c:v", "hevc_amf", "-quality", "quality", "-rc", "cqp", "-qp_i", "20", "-qp_p", "20", "-pix_fmt", "yuv420p"]),
            Encoder::ProRes => cmd.args(["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le"]),
            Encoder::DnxHr => cmd.args(["-c:v", "dnxhd", "-profile:v", "dnxhr_hq", "-pix_fmt", "yuv422p"]),
        };
        cmd.args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"]);
        if job.encoder.is_mov() {
            cmd.args(["-c:a", "pcm_s16le", "-f", "mov"]);
        } else {
            cmd.args(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", "-f", "mp4"]);
        }
    }
    cmd.arg(&target);
    cmd.stdin(if frame_only { Stdio::null() } else { Stdio::piped() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let target_line = target.display().to_string();
    journal_edit(|l| l.push(target_line.clone()));
    let finish = |result: Result<Report, String>| {
        // Whatever happened, no partial file is left behind.
        if result.is_err() {
            std::fs::remove_file(&target).ok();
        }
        std::fs::remove_file(&script).ok();
        if let Some((file, _)) = &caps {
            std::fs::remove_file(file).ok();
        }
        journal_edit(|l| l.retain(|x| *x != target_line));
        result
    };
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return finish(Err("ffmpeg was not found. Install ffmpeg or put ffmpeg.exe next to AntonCut".into())),
    };
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    // The sound track, mixed while ffmpeg renders. Stops when ffmpeg goes.
    let sound = child.stdin.take().map(|mut stdin| {
        let plan = job.plan.clone();
        std::thread::spawn(move || {
            crate::audio::mix_all(&plan, AUDIO_RATE, |buf, _| {
                let bytes: Vec<u8> = buf.iter().flat_map(|v| v.to_le_bytes()).collect();
                std::io::Write::write_all(&mut stdin, &bytes).is_ok()
            });
        })
    });
    // Rendering is most of the work; the check after it is the rest.
    let render_share = if frame_only { 1.0 } else { 0.85 };
    let mut cancelled = false;
    for line in BufReader::new(child.stdout.take().expect("stdout is piped")).lines().map_while(Result::ok) {
        // "out_time_us=1234567" about twice a second.
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
            if !on_progress((us / 1e6 / seconds.max(0.001)).clamp(0.0, 1.0) * render_share, "Rendering") {
                cancelled = true;
                let _ = child.kill();
                break;
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string());
    if let Some(t) = sound {
        let _ = t.join();
    }
    let errors = errors.join().unwrap_or_default();
    if cancelled {
        return finish(Err("cancelled".into()));
    }
    match status {
        Ok(s) if s.success() => {}
        _ => return finish(Err(friendly(&errors))),
    }
    if !target.is_file() {
        return finish(Err("ffmpeg finished but wrote no file".into()));
    }

    let (frames, audio) = if frame_only {
        (1, false)
    } else if !check {
        (0, false)
    } else {
        match verify(&target, seconds, job.size, job.plan.fps, |p| on_progress(render_share + p * (1.0 - render_share), "Checking")) {
            Ok(r) => r,
            Err(why) => return finish(Err(why)),
        }
    };

    // Swap it into place. If the old file can't be replaced (it's open in
    // a player), keep the new one under a free name instead of losing it.
    let mut path = out.clone();
    let mut note = None;
    if std::fs::rename(&target, &out).is_err() {
        let stem = out.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = out.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "mp4".into());
        let free = (2..1000).map(|n| out.with_file_name(format!("{stem} ({n}).{ext}"))).find(|p| !p.exists());
        match free.filter(|p| std::fs::rename(&target, p).is_ok()) {
            Some(p) => {
                note = Some(format!("{} couldn't be replaced (is it open somewhere?), so this one is saved as {}", out.display(), p.display()));
                path = p;
            }
            None => return finish(Err(format!("the finished file couldn't be moved to {}", out.display()))),
        }
    }
    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    on_progress(1.0, "Done");
    finish(Ok(Report { path, seconds, frames, size: job.size, audio, bytes, note }))
}

#[cfg(test)]
mod decoder_thread_tests {
    use super::*;

    #[test]
    fn many_inputs_get_two_decoder_threads_each_and_few_are_left_alone() {
        let few: Vec<OsString> = ["-i", "a.mp4", "-i", "b.mp4"].map(OsString::from).to_vec();
        assert_eq!(fewer_decoder_threads(few.clone()), few);
        let many: Vec<OsString> = (0..10).flat_map(|n| ["-ss".into(), "1".into(), "-i".into(), OsString::from(format!("{n}.mp4"))]).collect();
        let out = fewer_decoder_threads(many);
        assert_eq!(out.iter().filter(|a| *a == "-threads").count(), 10);
        assert_eq!(&out[2..5], &["-threads", "2", "-i"].map(OsString::from));
    }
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
        let src = |name: &str, w| VideoSource { path: name.into(), source_in: s(1.0), still: false, width: w, height: 240, grade: None, effects: Vec::new() };
        let job = ExportJob {
            plan: Plan {
                avatars: Default::default(),
                video: vec![
                    VideoSeg { start: s(0.0), end: s(2.0), source: Some(src("a.mp4", 400)), blend: None, overlays: Vec::new(), blur_behind: false },
                    VideoSeg { start: s(2.0), end: s(3.0), source: None, blend: None, overlays: Vec::new(), blur_behind: false },
                ],
                audio: vec![AudioSeg { start: s(0.5), end: s(2.0), path: "a.mp4".into(), source_in: s(1.5), fade_in: None, fade_out: Some((s(1.0), s(2.0))), gain: 1.0, fades: Vec::new(), duck: false, effects: None, lane: 0 }],
                duration: s(3.0),
                fps: (60, 1),
                size: (1920, 1080),
                mix: Default::default(),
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
        // a.mp4 (picture), the gap, the backdrop, and the mixed sound.
        assert_eq!(args.iter().filter(|a| *a == "-i").count(), 4);
        assert!(args.iter().any(|a| a == "pipe:0"));
        assert!(filter.contains("concat=n=2:v=1:a=0[cat]"));
        // A segment with a moved clip on top: two inputs, still one part.
        let mut pip = job.clone();
        pip.plan.video[0].overlays.push(crate::plan::Overlay { clip_id: 2, src: src("b.mp4", 400), motion: retrocut_core::motion::Motion { base: retrocut_core::motion::Transform { scale: 0.5, ..Default::default() }, keys: Vec::new() }, offset: 0.0, blend: None });
        let (_, pip_filter) = build(&pip, None);
        assert!(pip_filter.contains("concat=n=2:v=1:a=0[cat]"), "{pip_filter}");
        // Uneven zoom and mirroring (from Resolve's Inspector) are drawn.
        pip.plan.video[0].overlays[0].motion.base.stretch = 1.5;
        pip.plan.video[0].overlays[0].motion.base.flip = [true, false];
        let (_, f) = build(&pip, None);
        assert!(f.contains(",hflip") && !f.contains("vflip"), "{f}");
        assert!(f.contains("scale=900:810:"), "{f}");
        // The small retro source keeps sharp pixels and the backdrop fills the frame.
        assert!(filter.contains("flags=neighbor"));
        assert!(filter.contains("force_original_aspect_ratio=increase,crop=1920:1080"));
        // The sound comes ready mixed, cut to the timeline's length.
        assert!(filter.contains("[3:a]aresample=48000,atrim=duration=3.000000[aout]"), "{filter}");
        let (_, loud) = build_with(&job, None, Some(4.5));
        assert!(loud.contains("[3:a]volume=4.50dB,alimiter="), "{loud}");
        // Captions go on last, over the picture and the backdrop.
        assert!(filter.replace(&user_fonts(), "").contains("overlay=shortest=1,ass=caps.ass,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv[vout]"));

        // The blurred-clip backdrop: the clip is split, one copy blurred
        // to fill the frame behind the other; black underneath the rest.
        let mut blur = job.clone();
        blur.backdrop = Some(retrocut_media::background::BLURRED_CLIP.into());
        blur.plan.video[0].blur_behind = true;
        let (args, f) = build(&blur, None);
        assert!(f.contains("split[v0bgback][v0bgfront]") && f.contains("boxblur=") && f.contains("[v0bgblur][v0bgsharp]overlay"), "{f}");
        assert!(args.iter().any(|a| a.to_string_lossy().starts_with("color=c=black")));
        assert!(!args.iter().any(|a| a.to_string_lossy().contains("blurred-clip")));
    }

    #[test]
    fn avatar_export_keeps_frame_boundaries_and_still_seek() {
        if !retrocut_media::command("ffmpeg").arg("-version").output().is_ok_and(|out| out.status.success()) {
            return;
        }
        use retrocut_core::avatars::{Look, Eyes, Expression};
        use retrocut_core::{Format, Project};

        let mut project = Project::default();
        project.formats[0] = Format { fps_num: 30000, fps_den: 1001, ..Format::new("Test", 320, 180) };
        project.timeline.append(1, "Gap", Time::ZERO, s(2.0), s(2.0)).unwrap();
        let at = |frame| Time::from_frames(frame, 30000, 1001);
        project.timeline.add_avatar(at(7), Look::Arlo).unwrap();
        let avatar = &mut project.timeline.avatars[0];
        avatar.duration = at(28);
        avatar.position = [0.5, 0.5];
        avatar.eyes = Eyes::Relaxed;
        avatar.expression = Expression::Neutral;
        project.transcripts.insert(1, vec![retrocut_core::Word { text: "wow".into(), start: at(13), end: at(22) }]);
        let job = ExportJob {
            plan: crate::plan(&project), size: (320, 180), backdrop: None,
            captions: None, overlay_from: Time::ZERO, out: "unused.mp4".into(), encoder: Encoder::X264,
        };
        let dir = tempfile::tempdir().unwrap();
        let render = |job: &ExportJob| {
            let avatars = crate::avatars::prepare(&job.plan, dir.path(), || true).unwrap();
            let (inputs, graph) = build_composite(job, None, None, &avatars);
            let mut command = retrocut_media::command("ffmpeg");
            command.args(["-v", "error", "-filter_complex_threads", "1"]).args(inputs);
            command.args(["-filter_complex", &graph, "-map", "[vout]"]);
            command.args(["-an", "-t", &secs(job.plan.duration), "-c:v", "rawvideo", "-threads", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]);
            let output = command.stdin(Stdio::null()).output().unwrap();
            assert!(output.status.success(), "{}\n{graph}", String::from_utf8_lossy(&output.stderr));
            output.stdout
        };
        // Render actual graph with only one frame per requested time. That
        // exercises the same pose and clip origin as a normal still export.
        let present = |frame| {
            let mut still = job.clone();
            still.plan = job.plan.frame_at(at(frame)).unwrap();
            still.out = "unused.png".into();
            render(&still)
        };
        let before = present(6);
        let start = present(7);
        let idle = present(12);
        let round = present(13);
        let after = present(35);
        assert!(!before.is_empty());
        assert!(before.iter().all(|byte| *byte < 3));
        assert!(start.iter().any(|byte| *byte > 150));
        assert!(after.iter().all(|byte| *byte < 3));
        assert_ne!(idle, round);

        let mut video = job;
        video.out = dir.path().join("animated.mp4");
        let report = export(&video, |_, _| true).unwrap();
        assert!(report.frames > 35);
        let decoded = retrocut_media::command("ffmpeg").args(["-v", "error", "-i"])
            .arg(&video.out).args(["-an", "-c:v", "rawvideo", "-threads", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
            .output().unwrap();
        assert!(decoded.status.success());
        let frames: Vec<_> = decoded.stdout.chunks_exact(320 * 180 * 3).collect();
        let visible = |frame: usize| frames[frame].iter().any(|byte| *byte > 100);
        assert!(!visible(6));
        assert!(visible(7));
        assert!(visible(34));
        assert!(!visible(35));
    }


    #[test]
    fn a_background_clip_is_made_not_opened() {
        let bg = VideoSource { path: "antoncut-bg:color/000000".into(), source_in: s(0.0), still: false, width: 1080, height: 1920, grade: None, effects: Vec::new() };
        let seg = VideoSeg { start: s(0.0), end: s(4.0), source: Some(bg), blend: None, overlays: Vec::new(), blur_behind: false };
        let (args, graph, used) = crate::decode::segment_graph(&seg, (1080, 1920), (30, 1), 0, "out");
        let args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(used, 1);
        assert!(args.windows(2).any(|w| w[0] == "-i" && w[1] == "color=c=0x000000:s=1080x1920:r=30/1"), "{args:?}");
        assert!(!graph.contains("Media offline"));
        assert!(!crate::decode::is_offline(std::path::Path::new("antoncut-bg:anton-retro")));
    }
}

#[cfg(test)]
mod parts_tests {
    use super::*;
    use crate::{AudioSeg, Plan, VideoSeg, VideoSource};
    use retrocut_core::{Mix, Time};

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    #[test]
    fn cuts_land_on_frames_near_a_change_of_shot() {
        let colour = |c: &str| VideoSource { path: format!("antoncut-bg:color/{c}").into(), source_in: s(0.0), still: false, width: 320, height: 180, grade: None, effects: Vec::new() };
        // Shots change every 7 s for 200 s.
        let video: Vec<VideoSeg> = (0..29)
            .map(|i| VideoSeg { start: s(i as f64 * 7.0), end: s(((i + 1) as f64 * 7.0).min(200.0)), source: Some(colour("202020")), blend: None, overlays: Vec::new(), blur_behind: false })
            .collect();
        let plan = Plan { video, avatars: Default::default(), audio: Vec::new(), duration: s(200.0), fps: (30, 1), size: (320, 180), mix: Mix::default() };
        let cuts = part_cuts(&plan);
        assert_eq!(cuts.len(), 2, "{cuts:?}");
        for c in &cuts {
            assert_eq!(c.secs() % 7.0, 0.0, "a cut at {} is not on a change of shot", c.secs());
            let frames = c.secs() * 30.0;
            assert!((frames - frames.round()).abs() < 1e-6);
        }
    }

    /// A real 3-minute export through the parts path: right length, every
    /// frame there, sound all the way. Takes about half a minute.
    #[test]
    fn a_long_export_in_parts_is_whole_and_in_time() {
        let dir = tempfile::tempdir().unwrap();
        let tone = dir.path().join("tone.wav");
        let made = retrocut_media::command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=200", "-ac", "2"])
            .arg(&tone)
            .status()
            .unwrap();
        assert!(made.success());
        let colours = ["202060", "602020", "206020"];
        let video: Vec<VideoSeg> = (0..36)
            .map(|i| VideoSeg {
                start: s(i as f64 * 5.0),
                end: s((i + 1) as f64 * 5.0),
                source: Some(VideoSource { path: format!("antoncut-bg:color/{}", colours[i % 3]).into(), source_in: s(0.0), still: false, width: 320, height: 180, grade: None, effects: Vec::new() }),
                blend: None,
                overlays: Vec::new(),
                blur_behind: false,
            })
            .collect();
        let audio = vec![AudioSeg {
            start: s(0.0),
            end: s(180.0),
            path: tone.clone(),
            source_in: s(0.0),
            fade_in: None,
            fade_out: None,
            gain: 0.5,
            fades: Vec::new(),
            duck: false,
            effects: None,
            lane: -1,
        }];
        let plan = Plan { video, avatars: Default::default(), audio, duration: s(180.0), fps: (30, 1), size: (320, 180), mix: Mix::default() };
        let out = dir.path().join("long.mp4");
        let job = ExportJob { plan, size: (320, 180), backdrop: None, captions: None, overlay_from: Time::ZERO, out: out.clone(), encoder: Encoder::X264 };
        let mut stages = Vec::new();
        let report = export(&job, |_, stage| {
            if stages.last().is_none_or(|l: &String| l != stage) {
                stages.push(stage.to_string());
            }
            true
        })
        .unwrap();
        assert!(stages.iter().any(|s| s.starts_with("Rendering part 3 of 3")), "{stages:?}");
        assert_eq!(report.frames, 180 * 30, "every frame should be there");
        assert!(report.audio);
        assert!((report.seconds - 180.0).abs() < 0.05);
        // Again, unchanged: every part is reused, and the result is the same.
        let again = export(&job, |_, _| true).unwrap();
        assert_eq!(again.frames, 180 * 30);
        assert!(again.note.as_deref().is_some_and(|n| n.contains("3 of 3 parts")), "{:?}", again.note);
        // No work folder is left behind.
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with(".antoncut-parts") && name != ".antoncut-parts-cache"
        }).collect();
        assert!(left.is_empty());
    }
}
