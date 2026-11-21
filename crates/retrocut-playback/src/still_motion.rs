//! Slow moves and zooms on still pictures, drawn exactly.
//!
//! ffmpeg places and sizes pictures in whole pixels (even ones, often), so a
//! slow Ken Burns zoom on a logo or photo shimmered back and forth by half a
//! pixel or more every frame, like an old console. None of ffmpeg's
//! resamplers can move by fractions of a pixel over time fast enough
//! (perspective never advances, libplacebo rounds, geq is about 50x too
//! slow). So for a still picture with a slow move, AntonCut draws every frame
//! itself: an exact bicubic resample at fractional positions, split across
//! the processor's cores. The frames go into a lossless clip (FFV1, with the
//! see-through part kept) named by everything that goes into it, kept in the
//! cache, and played as an ordinary video overlay at the frame's top left.
//!
//! Measured on the Fix a Theme Park trailer's end card (a 1920x1080 logo
//! zooming 1.0x to 1.2x over 8.4 s), tracking 8 points to a tenth of a
//! pixel: before, they jumped 0.47-0.96 px a frame and changed direction on
//! about half the frames; a perfect zoom of the same picture: 0.01-0.10 px,
//! no direction changes.

use crate::decode::fit_inside;
use crate::plan::{Overlay, VideoSource};
use retrocut_core::motion::Motion;
use retrocut_core::Time;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Moves faster than this many pixels a frame are left to ffmpeg: the
/// rounding doesn't show when everything moves several pixels a frame.
const SLOW_PX: f64 = 2.5;

/// Whether `o` is a still picture with a slow, plain move: size and place
/// only (no turn, crop, flip or fade), no effects or grade, never shrunk
/// below half its biggest size, nothing else drawn with it.
pub fn eligible(o: &Overlay, size: (u32, u32), fps: (u32, u32)) -> bool {
    let m = &o.motion;
    if !o.src.still || o.blend.is_some() || o.src.grade.is_some() || o.src.effects.iter().any(|e| e.on) || m.keys.len() < 2 {
        return false;
    }
    if retrocut_media::background::parse(&o.src.path).is_some() || retrocut_core::effects::is_layer(&o.src.path) || !o.src.path.is_file() {
        return false;
    }
    let plain = |t: &retrocut_core::motion::Transform| t.rotation.abs() < 1e-4 && t.crop == [0.0; 4] && !t.flip[0] && !t.flip[1] && (t.opacity - 1.0).abs() < 1e-4;
    if !m.keys.iter().all(|k| plain(&k.value)) {
        return false;
    }
    let first = &m.keys[0].value;
    if m.keys.iter().all(|k| k.value.scale == first.scale && k.value.stretch == first.stretch && k.value.pos == first.pos) {
        return false;
    }
    let scales: Vec<f32> = m.keys.iter().map(|k| k.value.scale.max(0.01)).collect();
    let (least, most) = (scales.iter().copied().fold(f32::MAX, f32::min), scales.iter().copied().fold(0.0, f32::max));
    if least / most < 0.5 {
        return false;
    }
    // Fastest movement between keys, in pixels a frame.
    let (fw, fh) = fit_inside(o.src.width, o.src.height, size);
    let frame_rate = fps.0 as f64 / fps.1.max(1) as f64;
    let fastest = m
        .keys
        .windows(2)
        .map(|k| {
            let dt = (k[1].at.secs() - k[0].at.secs()).max(1e-3) * frame_rate;
            let ds = (k[1].value.scale - k[0].value.scale).abs() as f64 * fw.max(fh) as f64;
            let dp = ((k[1].value.pos[0] - k[0].value.pos[0]).abs() as f64 * size.0 as f64).max((k[1].value.pos[1] - k[0].value.pos[1]).abs() as f64 * size.1 as f64);
            (ds + dp) / dt
        })
        .fold(0.0, f64::max);
    fastest < SLOW_PX
}

/// The cached drawing of `o` for a segment `len` long, made if missing.
/// None if it can't be made (then ffmpeg draws it the usual way).
pub fn render(o: &Overlay, size: (u32, u32), fps: (u32, u32), len: Time) -> Option<PathBuf> {
    let modified = std::fs::metadata(&o.src.path).and_then(|m| m.modified()).ok();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("still-motion v1|{:?}|{modified:?}|{:?}|{:.6}|{:?}|{size:?}|{fps:?}", o.src.path, o.motion, o.offset, len).hash(&mut h);
    let dir = retrocut_media::cache::root_dir().join("stills");
    let out = dir.join(format!("{:016x}.mkv", h.finish()));
    if out.is_file() {
        return Some(out);
    }
    std::fs::create_dir_all(&dir).ok()?;
    let (fw, fh) = fit_inside(o.src.width, o.src.height, size);
    let pic = load(&o.src.path, fw, fh)?;
    let frame_rate = fps.0 as f64 / fps.1.max(1) as f64;
    let frames = (len.secs() * frame_rate).round().max(1.0) as usize;
    let part = out.with_extension("part.mkv");
    let (w, h) = size;
    let mut child = retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{w}x{h}"), "-r", &format!("{}/{}", fps.0, fps.1), "-i", "-", "-c:v", "ffv1", "-level", "3", "-pix_fmt", "bgra"])
        .arg(&part)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let mut buf = vec![0u8; (w * h * 4) as usize];
    for k in 0..frames {
        let t = o.offset + k as f64 / frame_rate;
        draw(&pic, (fw, fh), &o.motion, t, size, &mut buf);
        if stdin.write_all(&buf).is_err() {
            let _ = child.kill();
            return None;
        }
    }
    drop(stdin);
    if !child.wait().ok()?.success() {
        let _ = std::fs::remove_file(&part);
        return None;
    }
    std::fs::rename(&part, &out).ok()?;
    Some(out)
}

/// `o` as an ordinary video overlay of its exact drawing, if it qualifies
/// and the drawing could be made.
pub fn prepare(o: &Overlay, size: (u32, u32), fps: (u32, u32), len: Time) -> Option<Overlay> {
    if !eligible(o, size, fps) {
        return None;
    }
    let path = render(o, size, fps, len)?;
    Some(Overlay {
        clip_id: o.clip_id,
        src: VideoSource { path, source_in: Time::ZERO, still: false, width: size.0, height: size.1, grade: None, effects: Vec::new() },
        motion: Motion::default(),
        offset: 0.0,
        blend: None,
    })
}

/// The picture at its fitted size, premultiplied, as floats (RGBA).
fn load(path: &Path, w: u32, h: u32) -> Option<Vec<[f32; 4]>> {
    let mut child = retrocut_media::command("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-frames:v", "1", "-vf", &format!("scale={w}:{h}:flags=lanczos,format=rgba"), "-f", "rawvideo", "-"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut raw = Vec::new();
    child.stdout.take()?.read_to_end(&mut raw).ok()?;
    let _ = child.wait();
    if raw.len() < (w * h * 4) as usize {
        return None;
    }
    Some(
        raw.chunks_exact(4)
            .take((w * h) as usize)
            .map(|p| {
                let a = p[3] as f32 / 255.0;
                [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, p[3] as f32]
            })
            .collect(),
    )
}

/// Catmull-Rom weights for the four taps around a sample point.
fn weights(f: f32) -> [f32; 4] {
    let (f2, f3) = (f * f, f * f * f);
    [
        -0.5 * f3 + f2 - 0.5 * f,
        1.5 * f3 - 2.5 * f2 + 1.0,
        -1.5 * f3 + 2.0 * f2 + 0.5 * f,
        0.5 * f3 - 0.5 * f2,
    ]
}

/// Draw frame `t` (seconds into the clip) of the picture with `motion` into
/// `out` (RGBA, straight alpha, `size`), placed exactly as AntonCut places
/// clips: centred at the middle plus `pos` shares of the frame, `scale`
/// times its fitted size (height by `scale × stretch`).
pub fn draw(pic: &[[f32; 4]], (pw, ph): (u32, u32), motion: &Motion, t: f64, (w, h): (u32, u32), out: &mut [u8]) {
    let tr = motion.at(t);
    let (sx, sy) = (tr.scale.max(0.01), tr.scale.max(0.01) * tr.stretch.max(0.01));
    let (cx, cy) = (w as f32 / 2.0 + tr.pos[0] * w as f32, h as f32 / 2.0 + tr.pos[1] * h as f32);
    let (pw_i, ph_i) = (pw as i64, ph as i64);
    let px = |x: i64, y: i64| -> [f32; 4] {
        if x < 0 || y < 0 || x >= pw_i || y >= ph_i {
            [0.0; 4]
        } else {
            pic[(y * pw_i + x) as usize]
        }
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16);
    let rows_per = (h as usize).div_ceil(threads);
    std::thread::scope(|s| {
        for (chunk_i, chunk) in out.chunks_mut(rows_per * w as usize * 4).enumerate() {
            let px = &px;
            s.spawn(move || {
                for (r, row) in chunk.chunks_mut(w as usize * 4).enumerate() {
                    let y = (chunk_i * rows_per + r) as f32 + 0.5;
                    // Where this row falls in the picture (pixel centres).
                    let v = (y - cy) / sy + ph as f32 / 2.0 - 0.5;
                    let (vy, fy) = (v.floor() as i64, v - v.floor());
                    let wy = weights(fy);
                    for x in 0..w as usize {
                        let u = (x as f32 + 0.5 - cx) / sx + pw as f32 / 2.0 - 0.5;
                        let o = &mut row[x * 4..x * 4 + 4];
                        if u < -2.0 || v < -2.0 || u > pw as f32 + 1.0 || v > ph as f32 + 1.0 {
                            o.copy_from_slice(&[0, 0, 0, 0]);
                            continue;
                        }
                        let (ux, fx) = (u.floor() as i64, u - u.floor());
                        let wx = weights(fx);
                        let mut acc = [0.0f32; 4];
                        for (j, wyj) in wy.iter().enumerate() {
                            for (i, wxi) in wx.iter().enumerate() {
                                let p = px(ux - 1 + i as i64, vy - 1 + j as i64);
                                let k = wxi * wyj;
                                for c in 0..4 {
                                    acc[c] += p[c] * k;
                                }
                            }
                        }
                        let a = acc[3].clamp(0.0, 255.0);
                        if a < 0.5 {
                            o.copy_from_slice(&[0, 0, 0, 0]);
                            continue;
                        }
                        // Back to straight alpha.
                        let un = 255.0 / a;
                        for c in 0..3 {
                            o[c] = (acc[c] * un).clamp(0.0, 255.0).round() as u8;
                        }
                        o[3] = a.round() as u8;
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrocut_core::motion::{Ease, Keyframe, Transform};

    fn zoom() -> Motion {
        let id = Transform::default();
        Motion {
            base: id,
            keys: vec![
                Keyframe { at: Time::ZERO, value: id, ease: Ease::Linear },
                Keyframe { at: Time::from_secs(8.0), value: Transform { scale: 1.2, pos: [0.04, -0.03], ..id }, ease: Ease::Linear },
            ],
        }
    }

    /// A checker picture: sharp edges to follow.
    fn checker(w: u32, h: u32) -> Vec<[f32; 4]> {
        (0..h).flat_map(|y| (0..w).map(move |x| if (x / 8 + y / 8) % 2 == 0 { [255.0; 4] } else { [0.0, 0.0, 0.0, 255.0] })).collect()
    }

    /// Where the first white-to-black edge after `from` is along row `y`, to
    /// a fraction of a pixel (where brightness crosses half).
    fn edge(buf: &[u8], w: usize, y: usize, from: usize) -> f32 {
        let lum = |x: usize| buf[(y * w + x) * 4] as f32;
        for x in from..w - 1 {
            if lum(x) >= 127.5 && lum(x + 1) < 127.5 {
                return x as f32 + (lum(x) - 127.5) / (lum(x) - lum(x + 1));
            }
        }
        f32::NAN
    }

    #[test]
    fn a_slow_zoom_moves_every_frame_the_same_way_by_a_fraction_of_a_pixel() {
        let (w, h) = (320u32, 180u32);
        let pic = checker(w, h);
        let m = zoom();
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut xs = Vec::new();
        for k in 0..30 {
            draw(&pic, (w, h), &m, k as f64 / 60.0, (w, h), &mut buf);
            xs.push(edge(&buf, w as usize, 140, 250));
        }
        // Never backwards, never more than a fraction of a pixel. (Finding a
        // hard edge between pixels is a little biased by where it falls, so
        // the steps aren't all the same size; ffmpeg's whole-pixel drawing
        // held still, then jumped a pixel, and went backwards.)
        let steps: Vec<f32> = xs.windows(2).map(|p| p[1] - p[0]).collect();
        assert!(steps.iter().all(|s| *s > 0.0 && *s < 0.2), "{steps:?}");
        // And over half a second it moved a pixel or two, as the zoom says.
        assert!((xs[29] - xs[0]) > 0.5 && (xs[29] - xs[0]) < 4.0, "{}", xs[29] - xs[0]);
    }

    #[test]
    fn at_its_start_it_is_the_picture_itself() {
        let (w, h) = (64u32, 36u32);
        let pic = checker(w, h);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        draw(&pic, (w, h), &zoom(), 0.0, (w, h), &mut buf);
        let same = buf.chunks_exact(4).zip(&pic).filter(|(o, p)| (o[0] as f32 - p[0]).abs() < 2.0).count();
        assert_eq!(same, (w * h) as usize);
    }
}
