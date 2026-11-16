//! AntonCut's speed test. It runs the editor's own decode, seek, export and
//! project code on a real video file and prints the numbers as a table, so
//! any speed claim can be checked and repeated.
//!
//!   antoncut-bench <video file> [--project file.rcproj] [--out report.md]
//!                  [--work folder] [--seeks 15] [--no-export]
//!
//! What it measures:
//! - seek: time from asking for a frame at a random place to having it
//! - playback: how fast preview frames arrive, against the speed needed
//! - export: seconds of video written per second, for the first 20 seconds
//! - big timeline: the cost of one undo step and one plan on 4,000 clips
//! - project (with --project): time to open it, and its undo step cost
//!
//! Numbers depend on the PC and on what else is running. Close other
//! programs first, and quote the machine with the numbers.

use retrocut_core::{MediaItem, Project, Time};
use retrocut_playback::decode::{fit, VideoReader};
use retrocut_playback::export::{export, Encoder, ExportJob};
use retrocut_playback::{plan, PREVIEW_MAX};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

struct Args {
    video: PathBuf,
    project: Option<PathBuf>,
    out: Option<PathBuf>,
    work: PathBuf,
    seeks: usize,
    export: bool,
}

fn args() -> Result<Args, String> {
    let mut a = Args { video: PathBuf::new(), project: None, out: None, work: std::env::temp_dir(), seeks: 15, export: true };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--project" => a.project = Some(value("--project")?.into()),
            "--out" => a.out = Some(value("--out")?.into()),
            "--work" => a.work = value("--work")?.into(),
            "--seeks" => a.seeks = value("--seeks")?.parse().map_err(|_| "--seeks needs a number")?,
            "--no-export" => a.export = false,
            _ if a.video.as_os_str().is_empty() => a.video = arg.into(),
            other => return Err(format!("unknown option {other}")),
        }
    }
    if a.video.as_os_str().is_empty() {
        return Err("usage: antoncut-bench <video file> [--project file.rcproj] [--out report.md] [--work folder] [--seeks 15] [--no-export]".into());
    }
    Ok(a)
}

fn ms(from: Instant) -> f64 {
    from.elapsed().as_secs_f64() * 1000.0
}

/// The value `share` of the way through the sorted list (0.5 is the median).
fn at_share(sorted: &[f64], share: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((sorted.len() - 1) as f64 * share).round() as usize]
}

/// A project holding `count` clips of `each` seconds cut from the one file.
fn project_of(path: &Path, info: &retrocut_media::MediaInfo, count: usize, each: f64) -> Result<Project, String> {
    let mut project = Project::default();
    let len = Time::from_secs(info.duration.unwrap_or(0.0));
    let id = project.add_media(MediaItem {
        id: 0,
        path: path.to_path_buf(),
        name: "bench".into(),
        duration: len,
        width: info.width,
        height: info.height,
        fps: info.fps,
        has_video: true,
        has_audio: false,
        vfr: info.vfr,
        still: false,
        codec: info.video_codec.clone(),
    });
    for _ in 0..count {
        project.timeline.append(id, "bench", Time::ZERO, Time::from_secs(each), len).map_err(|e| format!("could not build the test timeline: {e:?}"))?;
    }
    Ok(project)
}

fn main() {
    let a = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let info = match retrocut_media::probe(&a.video) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("could not read {}: {e:?}", a.video.display());
            std::process::exit(1);
        }
    };
    let seconds = info.duration.unwrap_or(0.0);
    if seconds < 2.0 {
        eprintln!("the video must be at least 2 seconds long");
        std::process::exit(1);
    }

    let one = match project_of(&a.video, &info, 1, seconds.min(20.0)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let the_plan = plan(&one);
    let fps = the_plan.fps;
    let need_fps = fps.0 as f64 / fps.1.max(1) as f64;
    let source = (info.width, info.height);
    let preview = fit(info.width, info.height, PREVIEW_MAX);

    let mut r = String::new();
    let _ = writeln!(r, "# AntonCut {} speed test\n", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(r, "- File: `{}`", a.video.file_name().unwrap_or_default().to_string_lossy());
    let _ = writeln!(r, "- Source: {}x{}, {:.1} s, codec {:?}", source.0, source.1, seconds, info.video_codec);
    let _ = writeln!(r, "- Preview: {}x{} at {:.2} frames a second", preview.0, preview.1, need_fps);
    let _ = writeln!(r, "- Processor threads: {}\n", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0));
    let _ = writeln!(r, "| Test | Result | Notes |\n|---|---|---|");

    // ---- seek: a random place, one frame ------------------------------------
    let mut seek_ms = Vec::new();
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    for _ in 0..a.seeks {
        // The same "random" places every run, so runs can be compared.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let at = (state % 10_000) as f64 / 10_000.0 * (seconds - 1.0);
        let t0 = Instant::now();
        let got = VideoReader::open(&a.video, Time::from_secs(at), source, preview, fps, None).ok().and_then(|mut rd| rd.next_frame());
        if got.is_some() {
            seek_ms.push(ms(t0));
        }
    }
    seek_ms.sort_by(|x, y| x.total_cmp(y));
    if seek_ms.is_empty() {
        let _ = writeln!(r, "| Seek to a random frame | failed | no frame came back; is ffmpeg installed? |");
    } else {
        let _ = writeln!(
            r,
            "| Seek to a random frame | median {:.0} ms, 95% under {:.0} ms, worst {:.0} ms | {} seeks; the plan's target is 95% under 50 ms |",
            at_share(&seek_ms, 0.5),
            at_share(&seek_ms, 0.95),
            at_share(&seek_ms, 1.0),
            seek_ms.len()
        );
    }

    // ---- playback: frames in a row ------------------------------------------
    let want = (need_fps * seconds.min(10.0)) as usize;
    let t0 = Instant::now();
    if let Ok(mut rd) = VideoReader::open(&a.video, Time::from_secs(seconds * 0.1), source, preview, fps, None) {
        let first = rd.next_frame().map(|_| ms(t0));
        let (run, mut last, mut frames, mut worst, mut late) = (Instant::now(), Instant::now(), 0_usize, 0.0_f64, 0_usize);
        let budget = 1000.0 / need_fps;
        while frames < want && rd.next_frame().is_some() {
            let gap = ms(last);
            last = Instant::now();
            frames += 1;
            worst = worst.max(gap);
            // A frame is late when it took over two frames' worth of time.
            if gap > budget * 2.0 {
                late += 1;
            }
        }
        let got_fps = frames as f64 / run.elapsed().as_secs_f64().max(1e-9);
        let _ = writeln!(
            r,
            "| Playback decode | {:.0} frames a second, {:.1}x the speed needed | {} frames; first frame after {:.0} ms; {} late; longest wait {:.0} ms |",
            got_fps,
            got_fps / need_fps,
            frames,
            first.unwrap_or(0.0),
            late,
            worst
        );
    } else {
        let _ = writeln!(r, "| Playback decode | failed | could not start ffmpeg |");
    }

    // ---- export: the first 20 seconds ---------------------------------------
    if a.export {
        for encoder in [Encoder::X264, Encoder::Nvenc] {
            let out = a.work.join(format!("antoncut-bench-{}-{:?}.mp4", std::process::id(), encoder));
            let job = ExportJob { plan: the_plan.clone(), size: the_plan.size, backdrop: None, captions: None, overlay_from: Time::ZERO, out: out.clone(), encoder };
            let t0 = Instant::now();
            match export(&job, |_, _| true) {
                Ok(rep) => {
                    let took = t0.elapsed().as_secs_f64();
                    let _ = writeln!(
                        r,
                        "| Export, {} | {:.1}x real time | {:.1} s of {}x{} video in {:.1} s, {} frames, {:.1} MB; includes AntonCut's check of the finished file |",
                        encoder.label(),
                        rep.seconds / took.max(1e-9),
                        rep.seconds,
                        rep.size.0,
                        rep.size.1,
                        took,
                        rep.frames,
                        rep.bytes as f64 / 1_048_576.0
                    );
                    let _ = std::fs::remove_file(&rep.path);
                }
                Err(e) => {
                    let _ = writeln!(r, "| Export, {} | not available | {} |", encoder.label(), e.lines().next().unwrap_or("failed"));
                }
            }
            let _ = std::fs::remove_file(&out);
        }
    }

    // ---- a big timeline: 4,000 clips ----------------------------------------
    let each = (seconds / 2.0).min(0.5);
    match project_of(&a.video, &info, 4000, each) {
        Ok(big) => {
            let t0 = Instant::now();
            for _ in 0..20 {
                std::hint::black_box(big.timeline.clone());
            }
            let undo = ms(t0) / 20.0;
            let t0 = Instant::now();
            let p = plan(&big);
            let _ = writeln!(
                r,
                "| 4,000-clip timeline | {:.2} ms for one undo step, {:.1} ms to plan playback | each edit copies the whole timeline for undo; the plan has {} video pieces |",
                undo,
                ms(t0),
                p.video.len()
            );
        }
        Err(e) => {
            let _ = writeln!(r, "| 4,000-clip timeline | failed | {e} |");
        }
    }

    // ---- a real project ------------------------------------------------------
    if let Some(path) = &a.project {
        let t0 = Instant::now();
        match Project::load(path) {
            Ok(project) => {
                let open = ms(t0);
                let t0 = Instant::now();
                for _ in 0..20 {
                    std::hint::black_box(project.timeline.clone());
                }
                let undo = ms(t0) / 20.0;
                let t0 = Instant::now();
                let p = plan(&project);
                let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                let _ = writeln!(
                    r,
                    "| Project `{}` | opens in {:.0} ms; {:.2} ms for one undo step; {:.1} ms to plan playback | {:.1} MB file, {} video pieces, {:.0} s long |",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    open,
                    undo,
                    ms(t0),
                    bytes as f64 / 1_048_576.0,
                    p.video.len(),
                    p.duration.secs()
                );
            }
            Err(e) => {
                let _ = writeln!(r, "| Project | failed | {e:?} |");
            }
        }
    }

    print!("{r}");
    if let Some(out) = &a.out {
        if let Err(e) = std::fs::write(out, &r) {
            eprintln!("could not write {}: {e}", out.display());
            std::process::exit(1);
        }
    }
}
