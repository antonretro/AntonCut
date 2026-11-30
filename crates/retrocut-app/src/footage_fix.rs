//! Footage fixes for top-down shots: Auto-frame (follow the lit phone / 3DS
//! with slow, hand-held-looking position keyframes) and Match tone (pull each
//! clip's desk colour to a reference clip with the existing white balance and
//! exposure controls). Heavy lifting is pure maths on small RGB frames so it
//! can be tested without ffmpeg.
use crate::App;
use eframe::egui;
use retrocut_core::{ClipId, Ease, Grade, Keyframe, Motion, Project, Time, Transform};

/// Side of the square analysis frame. Aspect is ignored on purpose: only
/// shares of the picture matter.
const SIDE: usize = 128;
/// Samples per second for the path analysis.
const FPS: f64 = 4.0;
/// Keyframes land at most this far apart (seconds).
const KEY_GAP: f64 = 1.2;
/// Zoom given to a clip that has none, so there is room to move.
pub const ROOM_SCALE: f32 = 1.15;

type Frame = Vec<u8>; // SIDE*SIDE*3, rgb24

/// Where a clip's source range is.
struct Source {
    path: std::path::PathBuf,
    size: (u32, u32),
    start: f64,
    /// Length of the source range (clip length x speed).
    len: f64,
    speed: f64,
    clip_len: f64,
}

fn source_of(project: &Project, id: ClipId) -> Result<Source, String> {
    let tl = &project.timeline;
    let (media, source_in, duration) = tl
        .clip(id)
        .map(|c| (c.media, c.source_in, c.duration))
        .or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| (c.media, c.source_in, c.duration)))
        .ok_or(format!("no clip with id {id}"))?;
    let item = project.media(media).filter(|m| m.has_video && !m.still && m.path.is_file()).ok_or(format!("clip {id} is not a real video clip"))?;
    let speed = crate::stabilization_ui::clip_speed(project, id);
    Ok(Source { path: item.path.clone(), size: (item.width, item.height), start: source_in.secs(), len: duration.secs() * speed.abs(), speed, clip_len: duration.secs() })
}

/// Decode `fps` samples a second of a source range as small RGB frames.
fn sample_frames(path: &std::path::Path, start: f64, len: f64, fps: f64, max_frames: usize) -> Result<Vec<Frame>, String> {
    let out = retrocut_media::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-threads", "2", "-ss", &format!("{:.3}", start.max(0.0)), "-t", &format!("{:.3}", len.max(0.2)), "-i"])
        .arg(path)
        .args(["-an", "-vf", &format!("fps={fps:.4},scale={SIDE}:{SIDE}:flags=area"), "-frames:v", &max_frames.to_string(), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("could not start ffmpeg: {e}"))?;
    let size = SIDE * SIDE * 3;
    let frames: Vec<Frame> = out.stdout.chunks_exact(size).map(|c| c.to_vec()).collect();
    if frames.is_empty() {
        return Err("could not read any picture from the clip".into());
    }
    Ok(frames)
}

fn luma(p: &[u8]) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}

/// Grow (`grow`) or shrink a mask by one pixel, 4-neighbour; outside counts as off.
fn morph(mask: &[bool], side: usize, grow: bool) -> Vec<bool> {
    (0..mask.len())
        .map(|i| {
            let (x, y) = (i % side, i / side);
            let at = |dx: isize, dy: isize| {
                let (nx, ny) = (x as isize + dx, y as isize + dy);
                nx >= 0 && ny >= 0 && (nx as usize) < side && (ny as usize) < side && mask[ny as usize * side + nx as usize]
            };
            let n = [at(1, 0), at(-1, 0), at(0, 1), at(0, -1)];
            if grow { mask[i] || n.iter().any(|&v| v) } else { mask[i] && n.iter().all(|&v| v) }
        })
        .collect()
}

fn morph_n(mut mask: Vec<bool>, side: usize, grow: bool, times: usize) -> Vec<bool> {
    for _ in 0..times {
        mask = morph(&mask, side, grow);
    }
    mask
}

/// Which pixels may be the device. On a warm desk (wood, under a warm lamp)
/// the hands and the desk can be as bright as the screen, so brightness
/// fails (it followed the hands, Nov 29); there the device is whatever is
/// NOT warm: a neutral or blue screen, a black screen, the phone body. On a
/// neutral desk, the lit screen is the brightest thing instead.
fn device_mask(frame: &[u8], n: usize) -> Vec<bool> {
    let px = |i: usize| &frame[i * 3..i * 3 + 3];
    let warmth = |i: usize| px(i)[0] as i32 - px(i)[2] as i32;
    let mut w: Vec<i32> = (0..n).map(warmth).collect();
    w.sort_unstable();
    let desk_warmth = w[n / 2];
    if desk_warmth >= 30 {
        let cut = 18.min(desk_warmth - 20);
        let side = (n as f64).sqrt() as usize;
        let m: Vec<bool> = (0..n).map(|i| warmth(i) < cut && px(i).iter().map(|&c| c as u32).sum::<u32>() > 24).collect();
        // Opening drops specks; closing joins the screen across dark UI text.
        let m = morph_n(morph_n(m, side, false, 1), side, true, 1);
        return morph_n(morph_n(m, side, true, 3), side, false, 3);
    }
    let l: Vec<f32> = (0..n).map(|i| luma(px(i))).collect();
    let mean = l.iter().sum::<f32>() / n as f32;
    let std = (l.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n as f32).sqrt();
    let thr = (mean + 1.2 * std).clamp(150.0, 235.0);
    l.iter().map(|&v| v >= thr).collect()
}

/// The box (shares of the picture: x0, y0, x1, y1) of the phone / 3DS /
/// Switch screen in a top-down shot. `None` when there is none.
pub fn device_box(frame: &[u8], side: usize) -> Option<[f32; 4]> {
    let n = side * side;
    if frame.len() < n * 3 {
        return None;
    }
    let mask = device_mask(frame, n);
    let mut seen = vec![false; n];
    // Every blob: area and bounding box (x0, y0, x1, y1).
    let mut blobs: Vec<(usize, [usize; 4])> = Vec::new();
    let mut stack = Vec::new();
    for s in 0..n {
        if !mask[s] || seen[s] {
            continue;
        }
        seen[s] = true;
        stack.push(s);
        let (mut area, mut bb) = (0usize, [usize::MAX, usize::MAX, 0, 0]);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % side, i / side);
            area += 1;
            bb = [bb[0].min(x), bb[1].min(y), bb[2].max(x), bb[3].max(y)];
            let mut push = |j: usize| {
                if mask[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                push(i - 1)
            }
            if x + 1 < side {
                push(i + 1)
            }
            if y > 0 {
                push(i - side)
            }
            if y + 1 < side {
                push(i + side)
            }
        }
        blobs.push((area, bb));
    }
    let &(area, main) = blobs.iter().max_by_key(|b| b.0)?;
    // Too small to be a device (a glint), or most of the picture (no device).
    if area < n / 120 || area > n * 3 / 4 {
        return None;
    }
    // A 3DS shows two screens split by the hinge: join every other big blob
    // close to the biggest into one box, so both screens stay framed and it
    // never flips between them.
    let centre = |b: &[usize; 4]| [(b[0] + b[2]) as f32 / 2.0, (b[1] + b[3]) as f32 / 2.0];
    let mc = centre(&main);
    let near = side as f32 * 0.45;
    let mut bb = main;
    for (a, b) in &blobs {
        let c = centre(b);
        if *a * 4 >= area && *a >= n / 120 && (c[0] - mc[0]).abs() < near && (c[1] - mc[1]).abs() < near {
            bb = [bb[0].min(b[0]), bb[1].min(b[1]), bb[2].max(b[2]), bb[3].max(b[3])];
        }
    }
    let s = side as f32;
    Some([bb[0] as f32 / s, bb[1] as f32 / s, (bb[2] + 1) as f32 / s, (bb[3] + 1) as f32 / s])
}

/// The centre (shares of the picture, 0..1) of the device. `None` when there is none.
pub fn find_device(frame: &[u8], side: usize) -> Option<[f32; 2]> {
    device_box(frame, side).map(|b| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0])
}

/// Fill the gaps (no device seen) by holding / blending the neighbours.
pub fn fill_gaps(raw: &[Option<[f32; 2]>]) -> Vec<[f32; 2]> {
    let known: Vec<usize> = raw.iter().enumerate().filter(|(_, v)| v.is_some()).map(|(i, _)| i).collect();
    if known.is_empty() {
        return vec![[0.5, 0.5]; raw.len()];
    }
    (0..raw.len())
        .map(|i| match raw[i] {
            Some(v) => v,
            None => {
                let prev = known.iter().rev().find(|&&k| k < i);
                let next = known.iter().find(|&&k| k > i);
                match (prev, next) {
                    (Some(&a), Some(&b)) => {
                        let t = (i - a) as f32 / (b - a) as f32;
                        let (pa, pb) = (raw[a].unwrap(), raw[b].unwrap());
                        [pa[0] + (pb[0] - pa[0]) * t, pa[1] + (pb[1] - pa[1]) * t]
                    }
                    (Some(&a), None) => raw[a].unwrap(),
                    (None, Some(&b)) => raw[b].unwrap(),
                    (None, None) => [0.5, 0.5],
                }
            }
        })
        .collect()
}

fn median_filter(path: &[[f32; 2]], radius: usize) -> Vec<[f32; 2]> {
    (0..path.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(radius), (i + radius + 1).min(path.len()));
            let mut out = [0.0; 2];
            for (axis, o) in out.iter_mut().enumerate() {
                let mut v: Vec<f32> = path[a..b].iter().map(|p| p[axis]).collect();
                v.sort_by(|x, y| x.total_cmp(y));
                *o = v[v.len() / 2];
            }
            out
        })
        .collect()
}

fn box_blur(path: &[[f32; 2]], radius: usize) -> Vec<[f32; 2]> {
    (0..path.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(radius), (i + radius + 1).min(path.len()));
            let n = (b - a) as f32;
            let mut s = [0.0; 2];
            for p in &path[a..b] {
                s[0] += p[0];
                s[1] += p[1];
            }
            [s[0] / n, s[1] / n]
        })
        .collect()
}

/// Smooth a path of samples taken `fps` a second: kill jumps, then blur
/// twice (about a 1.5 second spread) so only slow drifts are left.
pub fn smooth_path(path: &[[f32; 2]], fps: f64) -> Vec<[f32; 2]> {
    let r = ((1.25 * fps).round() as usize).max(1);
    let p = median_filter(path, 2);
    box_blur(&box_blur(&p, r), r)
}

/// How far (in shares of the frame) the picture's centre may sit from the
/// frame centre on each axis before an edge shows, for a picture that is
/// `pic` shares of the frame wide / tall.
pub fn max_shift(pic: [f32; 2]) -> [f32; 2] {
    [((pic[0] - 1.0) * 0.5).max(0.0), ((pic[1] - 1.0) * 0.5).max(0.0)]
}

/// Position that brings the device at `centre` (shares of the picture)
/// towards the middle of the frame, `strength` of the way, clamped so no
/// edge shows.
pub fn frame_position(centre: [f32; 2], pic: [f32; 2], strength: f32) -> [f32; 2] {
    let lim = max_shift(pic);
    let s = strength.clamp(0.0, 1.0);
    [(-(centre[0] - 0.5) * pic[0] * s).clamp(-lim[0], lim[0]), (-(centre[1] - 0.5) * pic[1] * s).clamp(-lim[1], lim[1])]
}

/// Value of a path (samples every `dt` clip seconds) at clip time `t`.
fn path_at(path: &[[f32; 2]], dt: f64, t: f64) -> [f32; 2] {
    if path.len() == 1 || dt <= 0.0 {
        return path[0];
    }
    let x = (t / dt).clamp(0.0, (path.len() - 1) as f64);
    let (i, f) = (x.floor() as usize, (x - x.floor()) as f32);
    let (a, b) = (path[i], path[(i + 1).min(path.len() - 1)]);
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
}

/// Times (clip seconds) for the keyframes: start, every ~`KEY_GAP`, end.
pub fn key_times(clip_len: f64) -> Vec<f64> {
    if clip_len <= 0.05 {
        return vec![0.0];
    }
    let n = (clip_len / KEY_GAP).ceil().max(1.0) as usize;
    (0..=n).map(|i| clip_len * i as f64 / n as f64).collect()
}

/// Build the new motion from the smoothed device path (`dt` = clip seconds
/// between samples). Keeps the old motion's other properties; replaces its
/// keys with eased position keys. `frame_fit` is the picture fitted to the
/// frame, as shares of the frame at scale 1.
pub fn build_motion(old: &Motion, smoothed: &[[f32; 2]], dt: f64, clip_len: f64, frame_fit: [f32; 2], strength: f32, zoom: Option<f32>) -> Motion {
    let bump = zoom.is_none() && old.keys.iter().map(|k| &k.value).chain([&old.base]).all(|t| t.scale <= 1.0001);
    let mut keys = Vec::new();
    for t in key_times(clip_len) {
        let mut v: Transform = old.at(t);
        if bump {
            v.scale = ROOM_SCALE;
        }
        if let Some(z) = zoom {
            v.scale = z;
        }
        let pic = [frame_fit[0] * v.scale, frame_fit[1] * v.scale * v.stretch];
        v.pos = frame_position(path_at(smoothed, dt, t), pic, strength);
        keys.push(Keyframe { at: Time::from_secs(t), value: v, ease: Ease::EaseInOut });
    }
    Motion { base: keys.first().map_or(old.base, |k| k.value), keys }
}

/// How big the device should end up in the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceSize {
    /// Leave the clip's zoom as it is (1.15 if it has none, for room).
    #[default]
    Keep,
    Small,
    Medium,
    Large,
}

impl DeviceSize {
    pub const ALL: [DeviceSize; 4] = [DeviceSize::Keep, DeviceSize::Small, DeviceSize::Medium, DeviceSize::Large];
    pub fn label(self) -> &'static str {
        match self {
            DeviceSize::Keep => "Keep zoom",
            DeviceSize::Small => "Small",
            DeviceSize::Medium => "Medium",
            DeviceSize::Large => "Large",
        }
    }
    /// Share of the frame's height the device fills.
    pub fn fill(self) -> Option<f32> {
        match self {
            DeviceSize::Keep => None,
            DeviceSize::Small => Some(0.45),
            DeviceSize::Medium => Some(0.56),
            DeviceSize::Large => Some(0.66),
        }
    }
    pub fn parse(s: &str) -> Option<DeviceSize> {
        DeviceSize::ALL.into_iter().find(|d| d.label().eq_ignore_ascii_case(s) || (s.eq_ignore_ascii_case("keep") && *d == DeviceSize::Keep))
    }
}

/// The zoom that makes a device `dev` (width, height as shares of the
/// picture) fill `fill` of the frame's height. On a tall (9:16) frame it is
/// also kept narrow enough to stay clear of the Shorts / Reels / TikTok
/// buttons down the right side; never below 1 (no edges show).
pub fn zoom_for(dev: [f32; 2], frame_fit: [f32; 2], fill: f32, tall: bool) -> f32 {
    let by_height = fill / (dev[1] * frame_fit[1]).max(0.01);
    let max_width = if tall { 0.70 } else { 0.90 };
    let by_width = max_width / (dev[0] * frame_fit[0]).max(0.01);
    by_height.min(by_width).clamp(1.0, 3.0)
}

/// One clip looked at: the smoothed device path and its typical size.
struct Analysed {
    id: ClipId,
    path: Vec<[f32; 2]>,
    dt: f64,
    clip_len: f64,
    frame_fit: [f32; 2],
    tall: bool,
    /// Median device width and height, shares of the picture.
    dev: [f32; 2],
}

fn analyse(project: &Project, id: ClipId) -> Result<Analysed, String> {
    let src = source_of(project, id)?;
    let frames = sample_frames(&src.path, src.start, src.len, FPS, (src.len * FPS).ceil() as usize + 2)?;
    let boxes: Vec<Option<[f32; 4]>> = frames.iter().map(|f| device_box(f, SIDE)).collect();
    let raw: Vec<Option<[f32; 2]>> = boxes.iter().map(|b| b.map(|b| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0])).collect();
    if raw.iter().all(|v| v.is_none()) {
        return Err(format!("could not find a lit phone or 3DS screen in clip {id}"));
    }
    let mut path = smooth_path(&fill_gaps(&raw), FPS);
    if src.speed < 0.0 {
        path.reverse();
    }
    let f = project.format();
    let fit = retrocut_playback::decode::fit_inside(src.size.0, src.size.1, (f.width, f.height));
    let median = |k: usize| {
        let mut v: Vec<f32> = boxes.iter().flatten().map(|b| b[k + 2] - b[k]).collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    Ok(Analysed {
        id,
        path,
        dt: 1.0 / FPS / src.speed.abs().max(0.01),
        clip_len: src.clip_len,
        frame_fit: [fit.0 as f32 / f.width.max(1) as f32, fit.1 as f32 / f.height.max(1) as f32],
        tall: f.height > f.width,
        dev: [median(0), median(1)],
    })
}

/// Clips framed together are usually the same device filmed the same way,
/// so a clip whose measured size is far from the others' was misread (a
/// half-black screen measures short; the desk joining in measures wide).
/// Such a reading is swapped for the typical size, and the centre on that
/// axis is not followed (it is off too). Returns which axes were swapped.
pub fn even_out_sizes(devs: &mut [[f32; 2]]) -> Vec<[bool; 2]> {
    let n = devs.len();
    if n < 3 {
        return vec![[false; 2]; n];
    }
    let typical = |k: usize| {
        let mut v: Vec<f32> = devs.iter().map(|d| d[k]).collect();
        v.sort_by(f32::total_cmp);
        v[n / 2]
    };
    let t = [typical(0), typical(1)];
    devs.iter_mut()
        .map(|d| {
            let mut odd = [false; 2];
            for k in 0..2 {
                if d[k] < t[k] * 0.75 || d[k] > t[k] * 1.33 {
                    d[k] = t[k];
                    odd[k] = true;
                }
            }
            odd
        })
        .collect()
}

/// Analyse the clips and return the new motion for each. With several
/// clips, odd size readings are evened out (see [`even_out_sizes`]).
pub fn auto_frame_many(project: &Project, ids: &[ClipId], strength: f32, size: DeviceSize) -> Result<Vec<(ClipId, Motion)>, String> {
    let mut all = ids.iter().map(|&id| analyse(project, id)).collect::<Result<Vec<_>, _>>()?;
    let mut devs: Vec<[f32; 2]> = all.iter().map(|a| a.dev).collect();
    let odd = even_out_sizes(&mut devs);
    Ok(all
        .iter_mut()
        .zip(devs.iter().zip(&odd))
        .map(|(a, (dev, odd))| {
            for (k, &o) in odd.iter().enumerate() {
                if o {
                    a.path.iter_mut().for_each(|p| p[k] = 0.5);
                }
            }
            let zoom = size.fill().map(|fill| zoom_for(*dev, a.frame_fit, fill, a.tall));
            let old = project.timeline.motion(a.id).cloned().unwrap_or_default();
            (a.id, build_motion(&old, &a.path, a.dt, a.clip_len, a.frame_fit, strength, zoom))
        })
        .collect())
}

/// Analyse one clip and return its new motion.
pub fn auto_frame_motion(project: &Project, id: ClipId, strength: f32, size: DeviceSize) -> Result<Motion, String> {
    Ok(auto_frame_many(project, &[id], strength, size)?.remove(0).1)
}

/// Average colour (0..1) of the desk: every pixel that is not a very bright
/// one (a lit white screen) or crushed black.
pub fn desk_colour(frames: &[Frame]) -> Option<[f32; 3]> {
    let pass = |skip: bool| {
        let (mut sum, mut n) = ([0.0f64; 3], 0usize);
        for f in frames {
            for p in f.chunks_exact(3) {
                if skip && (luma(p) > 185.0 || p.iter().any(|&c| c >= 245) || luma(p) < 14.0) {
                    continue;
                }
                for k in 0..3 {
                    sum[k] += p[k] as f64;
                }
                n += 1;
            }
        }
        (sum, n)
    };
    let total: usize = frames.iter().map(|f| f.len() / 3).sum();
    let (mut sum, mut n) = pass(true);
    if n * 20 < total {
        (sum, n) = pass(false);
    }
    (n > 0).then(|| [0, 1, 2].map(|k| (sum[k] / n as f64 / 255.0) as f32))
}

/// Measure a clip's desk colour.
pub fn measure_tone(project: &Project, id: ClipId) -> Result<[f32; 3], String> {
    let src = source_of(project, id)?;
    let frames = sample_frames(&src.path, src.start, src.len, (8.0 / src.len.max(1.0)).min(2.0), 8)?;
    desk_colour(&frames).ok_or_else(|| format!("could not measure the colour of clip {id}"))
}

/// The exposure (stops), temperature and tint that turn a desk colour of
/// `measured` into `target`, through the grade's own colour matrix. Each is
/// clamped to its slider's range.
pub fn tone_offset(measured: [f32; 3], target: [f32; 3]) -> (f32, f32, f32) {
    let g = |k: usize| target[k].max(0.01) / measured[k].max(0.01);
    let (gr, gg, gb) = (g(0), g(1), g(2));
    // Red / blue gains are e(1+0.3t) and e(1-0.3t).
    let ratio = gr / gb;
    let t = ((ratio - 1.0) / (0.3 * (ratio + 1.0))).clamp(-1.0, 1.0);
    let e = ((gr * gb).sqrt() / (1.0 - 0.09 * t * t).sqrt()).clamp(0.25, 4.0);
    // The green gain is e(1-0.25m).
    let m = ((1.0 - gg / e) / 0.25).clamp(-1.0, 1.0);
    (e.log2().clamp(-2.0, 2.0), t, m)
}

/// Apply a grade's colour matrix to a colour (0..1).
pub fn through_grade(g: &Grade, c: [f32; 3]) -> [f32; 3] {
    let m = g.matrix();
    [0, 1, 2].map(|i| (m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2]).clamp(0.0, 1.0))
}

/// Measure the reference and every other clip: (clip, new grade) for each,
/// with only exposure, temperature and tint changed.
pub fn tone_matched(project: &Project, ids: &[ClipId], reference: ClipId) -> Result<Vec<(ClipId, Grade)>, String> {
    let ref_grade = project.timeline.grade(reference).cloned().unwrap_or_default();
    let target = through_grade(&ref_grade, measure_tone(project, reference)?);
    let mut out = Vec::new();
    for &id in ids.iter().filter(|&&i| i != reference) {
        let measured = measure_tone(project, id)?;
        let mut g = project.timeline.grade(id).cloned().unwrap_or_default();
        (g.exposure, g.temperature, g.tint) = tone_offset(measured, target);
        out.push((id, g));
    }
    Ok(out)
}

impl App {
    fn footage_batch(&self, id: ClipId) -> Vec<ClipId> {
        if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
            self.tracks.multi.clone()
        } else {
            vec![id]
        }
    }

    /// The Motion panel's Auto-frame button.
    pub(crate) fn auto_frame_clips(&mut self, id: ClipId, ctx: &egui::Context, size: DeviceSize) {
        let new = match auto_frame_many(&self.project, &self.footage_batch(id), 0.6, size) {
            Ok(new) => new,
            Err(e) => {
                self.status = format!("Auto-frame: {e}");
                return;
            }
        };
        let n = new.len();
        self.edit("Auto-framed the footage", |t| {
            for (cid, m) in new {
                *t.motion_mut(cid).ok_or(retrocut_core::EditError::NoSuchClip(cid))? = m;
            }
            Ok(())
        });
        self.status = format!("Auto-framed {n} clip(s)");
        ctx.request_repaint();
    }

    /// The Look panel's Match tone button: with several clips selected they
    /// match the first; with one it matches the first other clip on the timeline.
    pub(crate) fn match_tone_clips(&mut self, id: ClipId, ctx: &egui::Context) {
        let ids = self.footage_batch(id);
        let reference = if ids.len() > 1 {
            ids[0]
        } else {
            match self.project.timeline.clips.iter().map(|c| c.id).find(|&c| c != id) {
                Some(c) => c,
                None => {
                    self.status = "Match tone: needs another clip to match".into();
                    return;
                }
            }
        };
        let grades = match tone_matched(&self.project, &ids, reference) {
            Ok(g) => g,
            Err(e) => {
                self.status = format!("Match tone: {e}");
                return;
            }
        };
        let n = grades.len();
        self.edit("Matched the tone", |t| {
            for (cid, g) in grades {
                *t.grade_mut(cid).ok_or(retrocut_core::EditError::NoSuchClip(cid))? = g;
            }
            Ok(())
        });
        self.status = format!("Matched the tone of {n} clip(s)");
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(bg: [u8; 3], rect: (usize, usize, usize, usize), fg: [u8; 3]) -> Frame {
        let mut f = vec![0u8; SIDE * SIDE * 3];
        for y in 0..SIDE {
            for x in 0..SIDE {
                let c = if x >= rect.0 && x < rect.2 && y >= rect.1 && y < rect.3 { fg } else { bg };
                f[(y * SIDE + x) * 3..][..3].copy_from_slice(&c);
            }
        }
        f
    }

    #[test]
    fn finds_the_bright_screen_on_a_wooden_desk() {
        let f = frame([120, 85, 50], (80, 20, 110, 70), [245, 245, 250]);
        let c = find_device(&f, SIDE).unwrap();
        assert!((c[0] - 95.0 / 128.0).abs() < 0.02 && (c[1] - 45.0 / 128.0).abs() < 0.02, "{c:?}");
        assert!(find_device(&frame([120, 85, 50], (0, 0, 0, 0), [0; 3]), SIDE).is_none());
    }

    fn paint(f: &mut Frame, rect: (usize, usize, usize, usize), c: [u8; 3]) {
        for y in rect.1..rect.3 {
            for x in rect.0..rect.2 {
                f[(y * SIDE + x) * 3..][..3].copy_from_slice(&c);
            }
        }
    }

    #[test]
    fn a_bright_hand_on_wood_is_not_the_phone() {
        // Warm lamp: the hand is brighter and bigger than the screen.
        let mut f = frame([150, 105, 70], (40, 30, 80, 90), [200, 215, 235]);
        paint(&mut f, (85, 60, 128, 128), [250, 205, 175]);
        let c = find_device(&f, SIDE).unwrap();
        assert!((c[0] - 60.0 / 128.0).abs() < 0.03 && (c[1] - 60.0 / 128.0).abs() < 0.03, "{c:?}");
    }

    #[test]
    fn a_dark_phone_screen_on_wood_is_found() {
        let f = frame([150, 105, 70], (40, 30, 80, 90), [20, 22, 28]);
        let c = find_device(&f, SIDE).unwrap();
        assert!((c[0] - 60.0 / 128.0).abs() < 0.03 && (c[1] - 60.0 / 128.0).abs() < 0.03, "{c:?}");
    }

    #[test]
    fn both_3ds_screens_are_framed_together() {
        // Top screen bigger, bottom screen under it past a warm hinge gap.
        let mut f = frame([150, 105, 70], (30, 20, 100, 60), [240, 240, 245]);
        paint(&mut f, (40, 72, 90, 110), [235, 235, 240]);
        let b = device_box(&f, SIDE).unwrap();
        assert!(b[1] < 0.17 && b[3] > 0.84, "{b:?}");
        let c = find_device(&f, SIDE).unwrap();
        assert!((c[1] - 65.0 / 128.0).abs() < 0.03, "{c:?}");
    }

    #[test]
    fn a_lit_screen_on_a_white_desk_is_still_found() {
        let f = frame([170, 170, 168], (70, 20, 110, 60), [252, 252, 255]);
        let c = find_device(&f, SIDE).unwrap();
        assert!((c[0] - 90.0 / 128.0).abs() < 0.03 && (c[1] - 40.0 / 128.0).abs() < 0.03, "{c:?}");
    }

    #[test]
    fn device_size_zooms_to_fill_but_stays_clear_of_the_shorts_buttons() {
        // A phone 30% wide and 50% tall of a 9:16 picture that fills the frame.
        let z = zoom_for([0.30, 0.50], [1.0, 1.0], DeviceSize::Medium.fill().unwrap(), true);
        assert!((0.50 * z - 0.56).abs() < 0.01, "{z}");
        // Large wants 0.66 tall (zoom 1.32) but the width cap (0.70) allows only 2.33: height wins.
        let z = zoom_for([0.30, 0.50], [1.0, 1.0], 0.66, true);
        assert!((z - 1.32).abs() < 0.01, "{z}");
        // A wide device (3DS open, 60% wide): the width cap wins on 9:16.
        let z = zoom_for([0.60, 0.40], [1.0, 1.0], 0.66, true);
        assert!(0.60 * z <= 0.7001, "{z}");
        // Never below 1, so no edges show.
        assert_eq!(zoom_for([0.9, 0.9], [1.0, 1.0], 0.45, true), 1.0);
        assert_eq!(DeviceSize::parse("large"), Some(DeviceSize::Large));
        assert_eq!(DeviceSize::parse("keep"), Some(DeviceSize::Keep));
    }

    #[test]
    fn an_odd_size_reading_among_several_clips_is_evened_out() {
        // Five clips of the same phone; one half-black screen measured short,
        // one with the desk joined in measured wide.
        let mut d = vec![[0.36, 0.44], [0.38, 0.45], [0.35, 0.16], [0.50, 0.41], [0.36, 0.44]];
        let odd = even_out_sizes(&mut d);
        assert_eq!(odd[2], [false, true]);
        assert_eq!(odd[3], [true, false]);
        assert!(odd[0] == [false, false] && odd[1] == [false, false]);
        assert_eq!(d[2][1], 0.44);
        assert_eq!(d[3][0], 0.36);
        // Two clips: nothing to compare against, left alone.
        let mut two = vec![[0.3, 0.2], [0.3, 0.5]];
        assert_eq!(even_out_sizes(&mut two), vec![[false; 2]; 2]);
    }

    #[test]
    fn gaps_are_filled_from_the_neighbours() {
        let p = fill_gaps(&[None, Some([0.2, 0.2]), None, Some([0.4, 0.6]), None]);
        assert_eq!(p[0], [0.2, 0.2]);
        assert!((p[2][0] - 0.3).abs() < 1e-6 && (p[2][1] - 0.4).abs() < 1e-6);
        assert_eq!(p[4], [0.4, 0.6]);
    }

    #[test]
    fn smoothing_removes_jitter_and_keeps_the_drift() {
        let path: Vec<[f32; 2]> = (0..80).map(|i| [0.5 + 0.1 * (i as f32 / 80.0) + if i % 2 == 0 { 0.03 } else { -0.03 }, 0.5]).collect();
        let s = smooth_path(&path, 4.0);
        let jitter = s.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
        assert!(jitter < 0.005, "{jitter}");
        assert!(s[70][0] > s[10][0] + 0.04);
        // a single wild sample does not move the path
        let mut spike = vec![[0.5, 0.5]; 40];
        spike[20] = [0.9, 0.1];
        assert!(smooth_path(&spike, 4.0).iter().all(|p| (p[0] - 0.5).abs() < 0.01));
    }

    #[test]
    fn position_never_shows_an_edge() {
        // Picture 1.15 times the frame: it may move 7.5% each way.
        let p = frame_position([0.0, 1.0], [1.15, 1.15], 1.0);
        assert!((p[0] - 0.075).abs() < 1e-6 && (p[1] + 0.075).abs() < 1e-6, "{p:?}");
        // No spare picture, no movement.
        assert_eq!(frame_position([0.1, 0.9], [1.0, 0.56], 1.0), [0.0, 0.0]);
        // Device on the right of the picture pulls the picture left.
        assert!(frame_position([0.55, 0.5], [1.15, 1.15], 1.0)[0] < 0.0);
        // Strength scales the move.
        let half = frame_position([0.55, 0.5], [1.15, 1.15], 0.5)[0];
        assert!((half * 2.0 - frame_position([0.55, 0.5], [1.15, 1.15], 1.0)[0]).abs() < 1e-6);
    }

    #[test]
    fn keys_are_sparse_eased_and_bump_a_scale_of_one() {
        assert_eq!(key_times(0.0), vec![0.0]);
        let times = key_times(10.0);
        assert!(times.first() == Some(&0.0) && (times.last().unwrap() - 10.0).abs() < 1e-9);
        assert!(times.windows(2).all(|w| w[1] - w[0] <= KEY_GAP + 1e-9));
        let path = vec![[0.6, 0.5]; 41];
        let m = build_motion(&Motion::default(), &path, 0.25, 10.0, [1.0, 1.0], 1.0, None);
        assert_eq!(m.keys.len(), times.len());
        assert!(m.keys.iter().all(|k| k.value.scale == ROOM_SCALE && k.ease == Ease::EaseInOut));
        assert!(m.keys.iter().all(|k| k.value.pos[0].abs() <= 0.075 + 1e-6));
        // a clip already zoomed keeps its zoom
        let mut zoomed = Motion::default();
        zoomed.base.scale = 1.5;
        assert!(build_motion(&zoomed, &path, 0.25, 4.0, [1.0, 1.0], 1.0, None).keys.iter().all(|k| k.value.scale == 1.5));
    }

    #[test]
    fn desk_colour_ignores_a_white_screen() {
        let f = frame([150, 100, 60], (0, 0, 64, 128), [250, 250, 250]);
        let c = desk_colour(&[f]).unwrap();
        assert!((c[0] - 150.0 / 255.0).abs() < 0.01 && (c[2] - 60.0 / 255.0).abs() < 0.01, "{c:?}");
    }

    #[test]
    fn tone_offset_lands_on_the_reference() {
        let measured = [0.62, 0.45, 0.28]; // orange desk
        let target = [0.5, 0.42, 0.34];
        let (e, t, m) = tone_offset(measured, target);
        assert!(t < 0.0, "warm clip should be cooled: {t}");
        let g = Grade { exposure: e, temperature: t, tint: m, ..Default::default() };
        let out = through_grade(&g, measured);
        for k in 0..3 {
            assert!((out[k] - target[k]).abs() < 0.02, "{out:?} vs {target:?}");
        }
        // matching a colour to itself changes nothing
        let (e, t, m) = tone_offset(target, target);
        assert!(e.abs() < 1e-4 && t.abs() < 1e-4 && m.abs() < 1e-4);
        // wild differences stay inside the slider ranges
        let (e, t, m) = tone_offset([0.9, 0.05, 0.05], [0.05, 0.05, 0.9]);
        assert!(e.abs() <= 2.0 && t.abs() <= 1.0 && m.abs() <= 1.0);
    }
}
