//! Abstract moving backgrounds drawn by the app itself: Aurora, Glass, Orbs,
//! Ribbons, Prism and Dotwave (the looks made for the AntonCut launch video).
//!
//! These are too involved for an ffmpeg expression, and a bundled or cached
//! video would cost disk space, so each frame is drawn here from the time
//! alone and handed to ffmpeg as raw video over a local socket (see
//! [`stream_args`]). Nothing is written to disk. The viewer, the export and
//! the thumbnails all call [`Renderer::frame`], so they cannot differ.
//!
//! Every movement turns a whole number of times in [`LOOP_SECS`], so each
//! look repeats exactly and never jumps, however long the clip is.
//!
//! Positions are measured in half short sides from the middle of the frame,
//! so a 9:16 Short and a 4:5 post get the same shapes as a 16:9 video, laid
//! out for their own frame.

use std::ffi::OsString;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

/// Every look repeats exactly after this many seconds.
pub const LOOP_SECS: f64 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scene {
    /// Warm flowing gradient.
    Aurora,
    /// Teal, blue and white flowing gradient.
    Glass,
    /// Shaded glowing balls on dark.
    Orbs,
    /// Neon wave bands.
    Ribbons,
    /// A turning, glowing wireframe icosahedron.
    Prism,
    /// A field of dots rolling towards the camera.
    Dotwave,
}

impl Scene {
    pub const ALL: [Scene; 6] = [Self::Aurora, Self::Glass, Self::Orbs, Self::Ribbons, Self::Prism, Self::Dotwave];

    pub fn slug(self) -> &'static str {
        match self {
            Self::Aurora => "aurora",
            Self::Glass => "glass",
            Self::Orbs => "orbs",
            Self::Ribbons => "ribbons",
            Self::Prism => "prism",
            Self::Dotwave => "dotwave",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Aurora => "Aurora",
            Self::Glass => "Glass",
            Self::Orbs => "Orbs",
            Self::Ribbons => "Ribbons",
            Self::Prism => "Prism",
            Self::Dotwave => "Dotwave",
        }
    }

    pub fn parse(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.slug() == slug)
    }
}

/// Five colours that recolour a look (see [`THEMES`]).
pub type Colours = [[u8; 3]; 5];

/// Colour schemes any look can use instead of its own.
pub const THEMES: [(&str, Colours); 10] = [
    ("Sunset", [[255, 94, 58], [255, 170, 60], [255, 64, 129], [120, 40, 160], [255, 210, 120]]),
    ("Ocean", [[0, 200, 220], [40, 110, 255], [120, 230, 255], [20, 60, 140], [90, 255, 200]]),
    ("Neon", [[255, 40, 200], [0, 240, 255], [170, 60, 255], [40, 20, 120], [255, 255, 90]]),
    ("Forest", [[60, 200, 110], [170, 230, 90], [20, 140, 120], [20, 70, 50], [240, 220, 120]]),
    ("Candy", [[255, 130, 190], [150, 200, 255], [255, 200, 230], [180, 120, 255], [255, 240, 150]]),
    ("Anton Red", [[230, 0, 18], [255, 90, 60], [255, 255, 255], [90, 0, 10], [255, 170, 60]]),
    ("Gold", [[255, 200, 60], [255, 150, 30], [255, 240, 180], [120, 70, 10], [255, 230, 120]]),
    ("Ice", [[200, 240, 255], [120, 190, 255], [240, 250, 255], [40, 80, 140], [160, 220, 255]]),
    ("Lava", [[255, 60, 20], [255, 140, 0], [255, 220, 80], [80, 10, 0], [200, 30, 60]]),
    ("Mono", [[240, 240, 245], [160, 165, 175], [90, 95, 110], [30, 32, 40], [200, 200, 210]]),
];

/// The name of a scheme, or "Custom" for colours of your own.
pub fn theme_name(c: &Colours) -> &'static str {
    THEMES.iter().find(|t| t.1 == *c).map_or("Custom", |t| t.0)
}

/// Colours as text for a path: five hex colours joined by dots.
pub fn colours_slug(c: &Colours) -> String {
    c.iter().map(|x| format!("{:02x}{:02x}{:02x}", x[0], x[1], x[2])).collect::<Vec<_>>().join(".")
}

pub fn parse_colours(s: &str) -> Option<Colours> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 5 {
        return None;
    }
    let mut out = [[0u8; 3]; 5];
    for (o, p) in out.iter_mut().zip(parts) {
        if p.len() != 6 || !p.is_ascii() {
            return None;
        }
        for k in 0..3 {
            o[k] = u8::from_str_radix(&p[k * 2..k * 2 + 2], 16).ok()?;
        }
    }
    Some(out)
}

/// The colours a look is drawn with: its own, or a scheme's.
#[derive(Clone, Copy)]
struct Pal {
    flow: [[f32; 3]; 4],
    five: [[f32; 3]; 5],
    inner: [f32; 3],
    dots: ([f32; 3], [f32; 3]),
}

impl Pal {
    fn new(scene: Scene, colours: Option<Colours>) -> Pal {
        let Some(c) = colours else {
            let flow = match scene {
                Scene::Glass => GLASS,
                Scene::Prism => PRISM_BACK,
                _ => AURORA,
            };
            let five = if scene == Scene::Ribbons { RIBBONS } else { ORBS };
            return Pal { flow, five, inner: [255.0, 120.0, 90.0], dots: ([255.0, 80.0, 120.0], [90.0, 160.0, 255.0]) };
        };
        let f = |x: [u8; 3]| x.map(f32::from);
        let five = c.map(f);
        // The fourth colour, darkened, is the gradient's shadows; Prism's
        // backdrop is the whole scheme kept dim behind the shape.
        let mut flow = [five[0], five[1], five[2], five[3].map(|v| v * 0.22)];
        if scene == Scene::Prism {
            flow = flow.map(|x| x.map(|v| v * 0.3));
        }
        Pal { flow, five, inner: five[4], dots: (five[0], five[2]) }
    }
}

const AURORA: [[f32; 3]; 4] = [[255.0, 80.0, 60.0], [255.0, 170.0, 60.0], [110.0, 60.0, 255.0], [20.0, 10.0, 60.0]];
const GLASS: [[f32; 3]; 4] = [[0.0, 220.0, 200.0], [40.0, 110.0, 255.0], [240.0, 240.0, 255.0], [10.0, 20.0, 70.0]];
const PRISM_BACK: [[f32; 3]; 4] = [[40.0, 10.0, 90.0], [10.0, 40.0, 110.0], [120.0, 20.0, 80.0], [8.0, 8.0, 30.0]];
const ORBS: [[f32; 3]; 5] = [[255.0, 92.0, 60.0], [255.0, 190.0, 70.0], [120.0, 90.0, 255.0], [60.0, 210.0, 255.0], [255.0, 70.0, 150.0]];
const RIBBONS: [[f32; 3]; 5] = [[0.0, 225.0, 255.0], [70.0, 130.0, 255.0], [150.0, 80.0, 255.0], [255.0, 70.0, 190.0], [255.0, 140.0, 90.0]];

/// The angle of something that turns `turns` whole times per loop, at `t`
/// seconds. Whole turns are what make the loop exact.
fn phase(t: f64, turns: u32) -> f32 {
    ((t / LOOP_SECS * turns as f64).rem_euclid(1.0) * std::f64::consts::TAU) as f32
}

/// The frame's shape. `s` is half the short side in pixels; `ex` and `ey`
/// are how far the frame reaches from the middle, in those units; `k` is
/// the size against the 960x540 the looks were designed at.
#[derive(Clone, Copy)]
struct Geo {
    w: usize,
    h: usize,
    s: f32,
    ex: f32,
    ey: f32,
    k: f32,
}

impl Geo {
    fn new(w: usize, h: usize) -> Self {
        let s = w.min(h) as f32 / 2.0;
        Geo { w, h, s, ex: w as f32 / (2.0 * s), ey: h as f32 / (2.0 * s), k: s / 270.0 }
    }
    fn x(&self, px: f32) -> f32 {
        (px - self.w as f32 / 2.0) / self.s
    }
    fn y(&self, py: f32) -> f32 {
        (py - self.h as f32 / 2.0) / self.s
    }
    /// How much smaller the soft layers (gradients, glows) are worked out
    /// at: they have no fine detail, so about 270 rows is plenty.
    fn coarse(&self) -> usize {
        ((self.w.min(self.h) as f32 / 270.0).round() as usize).max(1)
    }
}

/// Runs `f(row number, row)` over every row of `buf`, on a few threads when
/// the picture is big enough to be worth it.
fn par_rows<T: Send, F: Fn(usize, &mut [T]) + Sync>(buf: &mut [T], row_len: usize, f: F) {
    let rows = buf.len() / row_len.max(1);
    let threads = if buf.len() < 60_000 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(4).min(rows.max(1)) };
    if threads <= 1 {
        for (y, row) in buf.chunks_mut(row_len).enumerate() {
            f(y, row);
        }
        return;
    }
    let per = rows.div_ceil(threads);
    std::thread::scope(|sc| {
        for (i, band) in buf.chunks_mut(per * row_len).enumerate() {
            let f = &f;
            sc.spawn(move || {
                for (j, row) in band.chunks_mut(row_len).enumerate() {
                    f(i * per + j, row);
                }
            });
        }
    });
}

/// A fixed fine pattern between 0 and 1, added before rounding to whole
/// levels so smooth gradients don't show bands.
fn dither(x: usize, y: usize) -> f32 {
    (52.982_918 * (0.067_110_56 * x as f32 + 0.005_837_15 * y as f32).fract()).fract()
}

fn put(row: &mut [u8], x: usize, y: usize, c: [f32; 3]) {
    let d = dither(x, y);
    for n in 0..3 {
        row[x * 3 + n] = (c[n] + d).clamp(0.0, 255.0) as u8;
    }
}

/// A small colour picture stretched smoothly over the frame: point `i`
/// sits on pixel `i * f`.
struct Coarse {
    f: usize,
    cw: usize,
    data: Vec<f32>,
}

impl Coarse {
    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let (i, j) = (x / self.f, y / self.f);
        let (fx, fy) = ((x % self.f) as f32 / self.f as f32, (y % self.f) as f32 / self.f as f32);
        let p = |i: usize, j: usize, c: usize| self.data[(j * self.cw + i) * 3 + c];
        std::array::from_fn(|c| {
            let top = p(i, j, c) + (p(i + 1, j, c) - p(i, j, c)) * fx;
            let bottom = p(i, j + 1, c) + (p(i + 1, j + 1, c) - p(i, j + 1, c)) * fx;
            top + (bottom - top) * fy
        })
    }
}

/// The flowing gradient behind Aurora, Glass and Prism: four colours whose
/// strengths are waves bent by other waves.
fn flow(g: &Geo, t: f64, pal: &[[f32; 3]; 4], gain: f32) -> Coarse {
    let f = g.coarse();
    let (cw, ch) = ((g.w - 1) / f + 2, (g.h - 1) / f + 2);
    let p = [2, 4, 2, 3, 2, 1, 2, 1].map(|turns| phase(t, turns));
    let xs: Vec<f32> = (0..cw).map(|i| g.x((i * f) as f32 + 0.5)).collect();
    let ys: Vec<f32> = (0..ch).map(|j| g.y((j * f) as f32 + 0.5)).collect();
    let bend_x: Vec<f32> = ys.iter().map(|&y| 0.35 * (y * 2.2 + p[0]).sin() + 0.15 * (y * 5.0 - p[1]).sin()).collect();
    let bend_y: Vec<f32> = xs.iter().map(|&x| 0.35 * (x * 1.7 - p[2]).sin() + 0.12 * (x * 4.0 + p[3]).sin()).collect();
    let mut data = vec![0.0f32; cw * ch * 3];
    par_rows(&mut data, cw * 3, |j, row| {
        let y = ys[j];
        for i in 0..cw {
            let x = xs[i];
            let (u, v) = (x + bend_x[j], y + bend_y[i]);
            let wts = [
                (2.2 * (u * 1.9 + p[4]).sin()).exp(),
                (2.2 * (v * 2.4 - p[5] + 1.0).sin()).exp(),
                (2.2 * ((u + v) * 1.4 + p[6] + 2.0).sin()).exp(),
                (2.0 * ((u - v) * 1.1 - p[7] + 4.0).sin()).exp(),
            ];
            let total: f32 = wts.iter().sum();
            // Darker towards the edges.
            let shade = gain * (1.0 - 0.25 * (0.95 * (x / g.ex).powi(2) + (y / g.ey).powi(2))) / total;
            for c in 0..3 {
                row[i * 3 + c] = shade * (wts[0] * pal[0][c] + wts[1] * pal[1][c] + wts[2] * pal[2][c] + wts[3] * pal[3][c]);
            }
        }
    });
    Coarse { f, cw, data }
}

/// A picture `f` times smaller than the frame, for glows.
struct Low {
    f: usize,
    w: usize,
    h: usize,
    ch: usize,
    data: Vec<f32>,
}

impl Low {
    /// The value under frame pixel (`x`, `y`), smoothly.
    fn at(&self, x: usize, y: usize, c: usize) -> f32 {
        let u = ((x as f32 + 0.5) / self.f as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
        let v = ((y as f32 + 0.5) / self.f as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (i, j) = ((u as usize).min(self.w.saturating_sub(2)), (v as usize).min(self.h.saturating_sub(2)));
        let (i1, j1) = ((i + 1).min(self.w - 1), (j + 1).min(self.h - 1));
        let (fx, fy) = (u - i as f32, v - j as f32);
        let p = |i: usize, j: usize| self.data[(j * self.w + i) * self.ch + c];
        let top = p(i, j) + (p(i1, j) - p(i, j)) * fx;
        let bottom = p(i, j1) + (p(i1, j1) - p(i, j1)) * fx;
        top + (bottom - top) * fy
    }

    /// A Gaussian blur, `sigma` in this picture's own pixels.
    fn blur(&mut self, sigma: f32) {
        let (w, h, ch) = (self.w, self.h, self.ch);
        let r = (sigma * 3.0).ceil().max(1.0) as isize;
        let mut k: Vec<f32> = (-r..=r).map(|i| (-((i * i) as f32) / (2.0 * sigma * sigma)).exp()).collect();
        let sum: f32 = k.iter().sum();
        k.iter_mut().for_each(|v| *v /= sum);
        let mut tmp = vec![0.0f32; self.data.len()];
        let src = &self.data;
        par_rows(&mut tmp, w * ch, |y, row| {
            let line = &src[y * w * ch..(y + 1) * w * ch];
            for x in 0..w {
                for c in 0..ch {
                    let mut acc = 0.0;
                    for (n, kv) in k.iter().enumerate() {
                        let xx = (x as isize + n as isize - r).clamp(0, w as isize - 1) as usize;
                        acc += kv * line[xx * ch + c];
                    }
                    row[x * ch + c] = acc;
                }
            }
        });
        let src = &tmp;
        par_rows(&mut self.data, w * ch, |y, row| {
            row.fill(0.0);
            for (n, kv) in k.iter().enumerate() {
                let yy = (y as isize + n as isize - r).clamp(0, h as isize - 1) as usize;
                for (o, v) in row.iter_mut().zip(&src[yy * w * ch..(yy + 1) * w * ch]) {
                    *o += kv * v;
                }
            }
        });
    }
}

/// `src` (a `w` x `h` picture of `ch` channels) averaged down by `f`.
fn shrink(src: &[f32], w: usize, h: usize, ch: usize, f: usize) -> Low {
    let (lw, lh) = (w.div_ceil(f), h.div_ceil(f));
    let mut data = vec![0.0f32; lw * lh * ch];
    par_rows(&mut data, lw * ch, |j, row| {
        let (y0, y1) = (j * f, ((j + 1) * f).min(h));
        for i in 0..lw {
            let (x0, x1) = (i * f, ((i + 1) * f).min(w));
            let n = ((y1 - y0) * (x1 - x0)) as f32;
            for c in 0..ch {
                let mut acc = 0.0;
                for y in y0..y1 {
                    for x in x0..x1 {
                        acc += src[(y * w + x) * ch + c];
                    }
                }
                row[i * ch + c] = acc / n;
            }
        }
    });
    Low { f, w: lw, h: lh, ch, data }
}

/// Draws a round-ended line of half-width `hw` pixels from `a` to `b` over
/// what is there (a dot when they are the same point).
fn stroke(buf: &mut [f32], w: usize, h: usize, a: (f32, f32), b: (f32, f32), hw: f32, col: [f32; 3]) {
    let pad = hw + 1.0;
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let y0 = (a.1.min(b.1) - pad).floor().max(0.0) as usize;
    let y1 = ((a.1.max(b.1) + pad).ceil().max(0.0) as usize).min(h);
    for y in y0..y1 {
        // The part of the line near this row, so only pixels beside it are visited.
        let (lo, hi) = if dy.abs() < 1e-3 {
            (a.0.min(b.0), a.0.max(b.0))
        } else {
            let ta = ((y as f32 - pad - a.1) / dy).clamp(0.0, 1.0);
            let tb = ((y as f32 + 1.0 + pad - a.1) / dy).clamp(0.0, 1.0);
            let (xa, xb) = (a.0 + ta * dx, a.0 + tb * dx);
            (xa.min(xb), xa.max(xb))
        };
        let x0 = (lo - pad).floor().max(0.0) as usize;
        let x1 = ((hi + pad).ceil().max(0.0) as usize).min(w);
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
            let along = if len2 > 0.0 { ((px * dx + py * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let dist = (px - along * dx).hypot(py - along * dy);
            let cover = (hw + 0.5 - dist).clamp(0.0, 1.0);
            if cover > 0.0 {
                let o = &mut buf[(y * w + x) * 3..(y * w + x) * 3 + 3];
                for c in 0..3 {
                    o[c] += (col[c] - o[c]) * cover;
                }
            }
        }
    }
}

/// The twelve corners of an icosahedron one unit from the middle, and its
/// thirty edges.
fn icosahedron() -> ([[f32; 3]; 12], Vec<(usize, usize)>) {
    let phi = (1.0 + 5.0f32.sqrt()) / 2.0;
    let n = 1.0f32.hypot(phi);
    let raw = [
        [-1.0, phi, 0.0], [1.0, phi, 0.0], [-1.0, -phi, 0.0], [1.0, -phi, 0.0],
        [0.0, -1.0, phi], [0.0, 1.0, phi], [0.0, -1.0, -phi], [0.0, 1.0, -phi],
        [phi, 0.0, -1.0], [phi, 0.0, 1.0], [-phi, 0.0, -1.0], [-phi, 0.0, 1.0],
    ];
    let v = raw.map(|p| p.map(|c| c / n));
    let edge = 2.0 / n;
    let mut edges = Vec::new();
    for a in 0..12 {
        for b in a + 1..12 {
            let d = (0..3).map(|c| (v[a][c] - v[b][c]).powi(2)).sum::<f32>().sqrt();
            if (d - edge).abs() < 1e-4 {
                edges.push((a, b));
            }
        }
    }
    (v, edges)
}

/// Draws one look, frame after frame, keeping its working pictures between
/// frames.
pub struct Renderer {
    scene: Scene,
    pal: Pal,
    g: Geo,
    out: Vec<u8>,
    drawn_at: Option<f64>,
    /// Working pictures (Prism's lines, Dotwave's dots).
    plane: Vec<f32>,
    /// Prism's backdrop, which doesn't move.
    still: Option<Coarse>,
}

impl Renderer {
    pub fn new(scene: Scene, size: (u32, u32)) -> Self {
        Self::with_colours(scene, None, size)
    }

    /// A look in a colour scheme of its own (`None` = its usual colours).
    pub fn with_colours(scene: Scene, colours: Option<Colours>, size: (u32, u32)) -> Self {
        let (w, h) = (size.0.clamp(2, 16384) as usize, size.1.clamp(2, 16384) as usize);
        Renderer { scene, pal: Pal::new(scene, colours), g: Geo::new(w, h), out: vec![0; w * h * 3], drawn_at: None, plane: Vec::new(), still: None }
    }

    /// The picture at `t` seconds, as RGB bytes, top row first.
    pub fn frame(&mut self, t: f64) -> &[u8] {
        if self.drawn_at != Some(t) {
            match self.scene {
                Scene::Aurora => self.gradient(t, &self.pal.flow.clone()),
                Scene::Glass => self.gradient(t + 9.0, &self.pal.flow.clone()),
                Scene::Orbs => self.orbs(t),
                Scene::Ribbons => self.ribbons(t),
                Scene::Prism => self.prism(t),
                Scene::Dotwave => self.dotwave(t),
            }
            self.drawn_at = Some(t);
        }
        &self.out
    }

    fn gradient(&mut self, t: f64, pal: &[[f32; 3]; 4]) {
        let field = flow(&self.g, t, pal, 1.0);
        par_rows(&mut self.out, self.g.w * 3, |y, row| {
            for x in 0..row.len() / 3 {
                put(row, x, y, field.at(x, y));
            }
        });
    }

    fn orbs(&mut self, t: f64) {
        let g = self.g;
        let (slow, quick) = (phase(t, 2), phase(t, 3));
        // (depth, middle x, middle y, radius, colour), farthest first.
        let mut balls: Vec<(f32, f32, f32, f32, [f32; 3])> = self.pal.five
            .iter()
            .enumerate()
            .map(|(n, &c)| {
                let ph = n as f32 * 1.256;
                let z = (quick + ph * 2.0).sin();
                (z, 0.646 * g.ex * (slow + ph).cos(), 0.55 * g.ey * (quick + ph * 1.7).sin(), 0.26 + 0.09 * z, c)
            })
            .collect();
        balls.sort_by(|a, b| a.0.total_cmp(&b.0));
        par_rows(&mut self.out, g.w * 3, |py, row| {
            let y = g.y(py as f32 + 0.5);
            for px in 0..g.w {
                let x = g.x(px as f32 + 0.5);
                let haze = (1.0 - (x * 1.78 / g.ex).hypot(y / g.ey + 0.3) / 2.2).clamp(0.0, 1.0).powi(2);
                let mut c = [10.0 + haze * 40.0, 10.0 + haze * 24.0, 18.0 + haze * 70.0];
                for &(_, cx, cy, r, col) in &balls {
                    let (lx, ly) = ((x - cx) / r, (y - cy) / r);
                    let d2 = lx * lx + ly * ly;
                    if d2 > 16.0 {
                        continue;
                    }
                    let d = d2.sqrt();
                    if d > 1.0 {
                        let glow = (-(d - 1.0) * 3.2).exp() * 0.35;
                        for n in 0..3 {
                            c[n] += glow * col[n];
                        }
                        continue;
                    }
                    // A lit ball: light from the top left, with a highlight.
                    let inside = ((1.0 - d) * r * g.s / 1.5).clamp(0.0, 1.0);
                    let nz = (1.0 - d2).max(0.0).sqrt();
                    let lit = 0.18 + 0.95 * (nz * 0.75 - lx * 0.35 - ly * 0.5).clamp(0.0, 1.0);
                    let shine = (nz * 0.8 - (lx + 0.35) * 0.4 - (ly + 0.4) * 0.45).clamp(0.0, 1.0).powi(24) * 255.0;
                    for n in 0..3 {
                        c[n] += (lit * col[n] + shine - c[n]) * inside;
                    }
                }
                put(row, px, py, c);
            }
        });
    }

    fn ribbons(&mut self, t: f64) {
        let g = self.g;
        let ripple = phase(t, 5);
        // The top edge of each band at every column.
        let edges: Vec<Vec<f32>> = (0..5)
            .map(|k| {
                let kf = k as f32;
                let sway = phase(t, [3, 4, 4, 5, 5][k]);
                (0..g.w)
                    .map(|px| {
                        let x = g.x(px as f32 + 0.5);
                        (-0.35 + kf * 0.24) * g.ey + 0.22 * (x * (1.3 + kf * 0.25) + sway + kf).sin() + 0.08 * (x * 4.1 - ripple + kf * 2.0).sin()
                    })
                    .collect()
            })
            .collect();
        let bands = self.pal.five;
        par_rows(&mut self.out, g.w * 3, |py, row| {
            let y = g.y(py as f32 + 0.5);
            let sky = (1.0 - (y / g.ey + 1.0) / 2.4).clamp(0.0, 1.0);
            for px in 0..g.w {
                let mut c = [6.0 + sky * 10.0, 8.0 + sky * 20.0, 22.0 + sky * 60.0];
                for (k, col) in bands.iter().enumerate() {
                    let dy = y - edges[k][px];
                    if dy > 0.0 {
                        let below = (dy * 90.0).min(1.0);
                        let fill = below * (-dy * 2.0 / g.ey).exp() * 0.55;
                        for n in 0..3 {
                            c[n] = c[n] * (1.0 - below * 0.55) + fill * col[n];
                        }
                    }
                    if dy.abs() < 0.25 {
                        let line = (-dy.abs() * 55.0).exp();
                        for n in 0..3 {
                            c[n] += line * (col[n] * 0.6 + 100.0);
                        }
                    }
                }
                put(row, px, py, c);
            }
        });
    }

    fn prism(&mut self, t: f64) {
        let g = self.g;
        let (w, h) = (g.w, g.h);
        if self.still.is_none() {
            self.still = Some(flow(&g, 3.0, &self.pal.flow, 0.55));
        }
        let mut lines = std::mem::take(&mut self.plane);
        lines.clear();
        lines.resize(w * h * 3, 0.0);
        let (corners, edges) = icosahedron();
        let (a, b) = (phase(t, 3), phase(t, 2));
        let (ca, sa, cb, sb) = (a.cos(), a.sin(), b.cos(), b.sin());
        let turn_y = |p: [f32; 3]| [ca * p[0] + sa * p[2], p[1], -sa * p[0] + ca * p[2]];
        let turn_x = |p: [f32; 3]| [p[0], cb * p[1] - sb * p[2], sb * p[1] + cb * p[2]];
        // A white shape, and a smaller orange one inside turning its own way.
        for (scale, col, width) in [(1.0f32, [255.0f32, 255.0, 255.0], 3.0f32), (0.55, self.pal.inner, 2.0)] {
            let at = corners.map(|v| {
                let v = v.map(|c| c * scale);
                let p = if scale == 1.0 { turn_y(turn_x(v)) } else { turn_x(turn_y(v)) };
                let near = 3.2 / (3.2 + p[2]) * 0.78 * g.s;
                (p[0] * near + w as f32 / 2.0, p[1] * near + h as f32 / 2.0, p[2])
            });
            let hw = (width * g.k / 2.0).max(0.6);
            for &(e0, e1) in &edges {
                let depth = (at[e0].2 + at[e1].2) / 2.0;
                let fade = 0.45 + 0.55 * (1.0 - (depth + scale) / (2.0 * scale));
                stroke(&mut lines, w, h, (at[e0].0, at[e0].1), (at[e1].0, at[e1].1), hw, col.map(|c| c * fade));
            }
            for p in at {
                stroke(&mut lines, w, h, (p.0, p.1), (p.0, p.1), (5.0 * g.k).max(1.0), col);
            }
        }
        // The glow is wide and soft, so half the usual detail is enough.
        let f = if w.min(h) >= 270 { g.coarse() * 2 } else { 1 };
        let mut glow = shrink(&lines, w, h, 3, f);
        glow.blur((9.0 * g.k / f as f32).max(0.5));
        let back = self.still.as_ref().expect("made above");
        let tint = [2.2, 2.2 * 0.55, 2.2 * 0.9];
        par_rows(&mut self.out, w * 3, |y, row| {
            for x in 0..w {
                let bg = back.at(x, y);
                let line = &lines[(y * w + x) * 3..(y * w + x) * 3 + 3];
                put(row, x, y, std::array::from_fn(|c| bg[c] + line[c] + glow.at(x, y, c) * tint[c]));
            }
        });
        self.plane = lines;
    }

    fn dotwave(&mut self, t: f64) {
        let g = self.g;
        let (w, h) = (g.w, g.h);
        let mut dots = std::mem::take(&mut self.plane);
        dots.clear();
        dots.resize(w * h, 0.0);
        let f = g.coarse();
        let mut glow = Low { f, w: w.div_ceil(f), h: h.div_ceil(f), ch: 1, data: vec![0.0; w.div_ceil(f) * h.div_ceil(f)] };
        // Rows of dots come towards the camera; 201 rows pass in one loop.
        let gap = 6.6 / 69.0;
        let shift = (t / LOOP_SECS * 201.0).rem_euclid(1.0) as f32 * gap;
        let (roll, swell) = (phase(t, 5), phase(t, 3));
        let sigma = (1.1 * g.k).max(0.5);
        let reach = (sigma * 3.0).ceil() as isize;
        let mut wx = vec![0.0f32; 2 * reach as usize + 1];
        let mut wy = wx.clone();
        // Rows start nearer than the camera can see and fade in at the far
        // end, so none ever pops in or out.
        for j in -3..=69 {
            let z = 0.4 + j as f32 * gap - shift;
            if z <= 0.12 {
                continue;
            }
            let lift = (z * 1.1 - swell).cos();
            let strength = ((1.6 / z).min(3.0) * 90.0 / 255.0).min(1.0) * ((7.0 - z) / gap).clamp(0.0, 1.0);
            for i in 0..90 {
                let gx = -3.0 + 6.0 * i as f32 / 89.0;
                let height = 0.42 * (gx * 1.5 + roll).sin() * lift + 0.75;
                let px = gx / z * 0.9 * g.s + w as f32 / 2.0;
                let py = (height / z - 0.25) * g.ey * g.s + h as f32 / 2.0;
                let edge = reach as f32 + 1.0;
                if px < -edge || py < -edge || px > w as f32 + edge || py > h as f32 + edge {
                    continue;
                }
                // The sharp dot.
                let (cx, cy) = (px.floor() as isize, py.floor() as isize);
                for n in 0..wx.len() {
                    let off = n as isize - reach;
                    let (ddx, ddy) = ((cx + off) as f32 + 0.5 - px, (cy + off) as f32 + 0.5 - py);
                    wx[n] = (-ddx * ddx / (2.0 * sigma * sigma)).exp();
                    wy[n] = (-ddy * ddy / (2.0 * sigma * sigma)).exp() * strength;
                }
                for (ny, vy) in wy.iter().enumerate() {
                    let yy = cy + ny as isize - reach;
                    if yy < 0 || yy >= h as isize {
                        continue;
                    }
                    for (nx, vx) in wx.iter().enumerate() {
                        let xx = cx + nx as isize - reach;
                        if xx >= 0 && xx < w as isize {
                            dots[yy as usize * w + xx as usize] += vx * vy;
                        }
                    }
                }
                // Its share of the glow, spread later.
                let (u, v) = (px / f as f32 - 0.5, py / f as f32 - 0.5);
                let (iu, iv) = (u.floor(), v.floor());
                for (jj, wv) in [(iv as isize, 1.0 - (v - iv)), (iv as isize + 1, v - iv)] {
                    for (ii, wu) in [(iu as isize, 1.0 - (u - iu)), (iu as isize + 1, u - iu)] {
                        if ii >= 0 && jj >= 0 && (ii as usize) < glow.w && (jj as usize) < glow.h {
                            glow.data[jj as usize * glow.w + ii as usize] += strength * wu * wv;
                        }
                    }
                }
            }
        }
        glow.blur((7.0 * g.k / f as f32).max(0.5));
        // Brightness as on the 540-row design: a dot's middle, and the glow
        // of one dot spread over the design's pixels.
        let (left, right) = self.pal.dots;
        let dot_gain = 2.4 / (std::f32::consts::TAU * 1.1 * 1.1);
        let glow_gain = 5.0 * (g.k / f as f32).powi(2);
        par_rows(&mut self.out, w * 3, |y, row| {
            let haze = (1.0 - (g.y(y as f32 + 0.5) / g.ey + 0.25).abs() * 2.5).clamp(0.0, 1.0).powi(2);
            for x in 0..w {
                let hue = x as f32 / w as f32;
                let col: [f32; 3] = std::array::from_fn(|c| left[c] + (right[c] - left[c]) * hue);
                let (dot, soft) = (dots[y * w + x] * dot_gain, glow.at(x, y, 0) * glow_gain);
                let base = [8.0 + haze * 60.0, 7.0 + haze * 20.0, 16.0 + haze * 70.0];
                put(row, x, y, std::array::from_fn(|c| base[c] + dot * (col[c] * 0.6 + 110.0) + soft * col[c]));
            }
        });
        self.plane = dots;
    }
}

/// One frame of `scene` at `t` seconds, as RGB bytes.
pub fn render(scene: Scene, size: (u32, u32), t: f64) -> Vec<u8> {
    render_with(scene, None, size, t)
}

/// One frame in a colour scheme of its own.
pub fn render_with(scene: Scene, colours: Option<Colours>, size: (u32, u32), t: f64) -> Vec<u8> {
    let mut r = Renderer::with_colours(scene, colours, size);
    r.frame(t);
    r.out
}

/// One frame as RGBA bytes, for thumbnails.
pub fn render_rgba(scene: Scene, size: (u32, u32), t: f64) -> Vec<u8> {
    render_rgba_with(scene, None, size, t)
}

pub fn render_rgba_with(scene: Scene, colours: Option<Colours>, size: (u32, u32), t: f64) -> Vec<u8> {
    render_with(scene, colours, size, t).chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
}

// ---- handing frames to ffmpeg ----------------------------------------------

#[derive(Clone, Copy)]
struct Job {
    scene: Scene,
    colours: Option<Colours>,
    size: (u32, u32),
    fps: (u32, u32),
    frames: u64,
    offset: f64,
    speed: f64,
}

impl Job {
    /// The look's own time at output frame `n`.
    fn time(&self, n: u64) -> f64 {
        (self.offset + n as f64 * self.fps.1 as f64 / self.fps.0 as f64) * self.speed
    }
}

/// ffmpeg input arguments that play `scene` at `size`, `len` seconds long,
/// starting `offset` seconds into its movement, at `speed` times normal.
///
/// The frames are drawn by a thread of this app and read by ffmpeg from a
/// socket on this PC only, as they are needed. The socket waits two minutes
/// for ffmpeg to start, and serves it again if it is restarted with the same
/// arguments. `None` when no socket can be opened.
pub fn stream_args(scene: Scene, size: (u32, u32), fps: (u32, u32), len: f64, offset: f64, speed: f64) -> Option<Vec<OsString>> {
    stream_args_with(scene, None, size, fps, len, offset, speed)
}

/// [`stream_args`] in a colour scheme of its own.
pub fn stream_args_with(scene: Scene, colours: Option<Colours>, size: (u32, u32), fps: (u32, u32), len: f64, offset: f64, speed: f64) -> Option<Vec<OsString>> {
    let fps = (fps.0.max(1), fps.1.max(1));
    let len = len.max(0.001);
    let job = Job {
        scene,
        colours,
        size,
        fps,
        frames: (len * fps.0 as f64 / fps.1 as f64).ceil() as u64 + 2,
        offset: offset.max(0.0),
        speed: speed.clamp(0.0, 10.0),
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    listener.set_nonblocking(true).ok()?;
    std::thread::Builder::new().name("antoncut-scene".into()).spawn(move || serve(listener, job)).ok()?;
    Some(
        [
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgb24",
            "-video_size",
            &format!("{}x{}", size.0, size.1),
            "-framerate",
            &format!("{}/{}", fps.0, fps.1),
            "-t",
            &format!("{len:.6}"),
            "-i",
            &format!("tcp://127.0.0.1:{port}"),
        ]
        .map(OsString::from)
        .to_vec(),
    )
}

/// Waits for ffmpeg to connect and sends it the frames. Gives up when
/// nothing has connected for a while.
fn serve(listener: TcpListener, job: Job) {
    let mut quiet_since = Instant::now();
    let mut patience = Duration::from_secs(120);
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                std::thread::Builder::new().name("antoncut-scene".into()).spawn(move || send(stream, job)).ok();
                // ffmpeg may be run again with the same arguments shortly after.
                quiet_since = Instant::now();
                patience = Duration::from_secs(20);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                let waited = quiet_since.elapsed();
                if waited > patience {
                    return;
                }
                std::thread::sleep(Duration::from_millis(if waited < Duration::from_secs(3) { 4 } else { 40 }));
            }
            Err(_) => return,
        }
    }
}

fn send(mut stream: TcpStream, job: Job) {
    stream.set_nonblocking(false).ok();
    stream.set_write_timeout(Some(Duration::from_secs(600))).ok();
    let mut renderer = Renderer::with_colours(job.scene, job.colours, job.size);
    for n in 0..job.frames {
        // ffmpeg closing the socket (a seek, or the end) stops the drawing.
        if stream.write_all(renderer.frame(job.time(n))).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    const SHAPES: [(u32, u32); 3] = [(320, 180), (180, 320), (216, 270)];

    fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
        a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).abs()).sum::<f64>() / a.len() as f64
    }

    #[test]
    fn slugs_round_trip() {
        for s in Scene::ALL {
            assert_eq!(Scene::parse(s.slug()), Some(s));
        }
        assert_eq!(Scene::parse("stars"), None);
    }

    #[test]
    fn every_look_draws_a_real_picture_at_every_shape() {
        for scene in Scene::ALL {
            for size in SHAPES {
                let p = render(scene, size, 4.0);
                assert_eq!(p.len(), (size.0 * size.1 * 3) as usize);
                let (lo, hi) = (*p.iter().min().unwrap(), *p.iter().max().unwrap());
                assert!(hi - lo > 60, "{scene:?} {size:?} is nearly flat: {lo}..{hi}");
                assert_eq!(p, render(scene, size, 4.0), "{scene:?} is not the same twice");
            }
        }
    }

    #[test]
    fn the_picture_fills_tall_and_wide_frames() {
        // No look leaves a quarter of the frame black: each quarter of a
        // tall frame has something in it.
        for scene in [Scene::Aurora, Scene::Glass, Scene::Ribbons] {
            let (w, h) = (180usize, 320usize);
            let p = render(scene, (w as u32, h as u32), 2.0);
            for q in 0..4 {
                let band = &p[q * h / 4 * w * 3..(q + 1) * h / 4 * w * 3];
                assert!(*band.iter().max().unwrap() > 40, "{scene:?} quarter {q} is empty");
            }
        }
    }

    #[test]
    fn every_look_repeats_exactly_after_one_loop() {
        for scene in Scene::ALL {
            for t in [0.0, 5.3, 23.99] {
                let (a, b) = (render(scene, (320, 180), t), render(scene, (320, 180), t + LOOP_SECS));
                let worst = a.iter().zip(&b).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
                assert!(worst <= 2, "{scene:?} at {t}: off by {worst} a loop later");
                // And it has moved in between.
                assert!(mean_diff(&a, &render(scene, (320, 180), t + 7.0)) > 0.5, "{scene:?} does not move");
            }
        }
    }

    #[test]
    fn nothing_jumps_from_one_frame_to_the_next() {
        // Two seconds of frames across the loop point (and many Dotwave
        // rows passing): no step is much bigger than the usual one.
        for scene in Scene::ALL {
            let mut r = Renderer::new(scene, (320, 180));
            let mut last = r.frame(LOOP_SECS - 1.0).to_vec();
            let mut steps = Vec::new();
            for n in 1..=60 {
                let now = r.frame(LOOP_SECS - 1.0 + n as f64 / 30.0).to_vec();
                steps.push(mean_diff(&last, &now));
                last = now;
            }
            let mut sorted = steps.clone();
            sorted.sort_by(f64::total_cmp);
            let (usual, worst) = (sorted[30], sorted[59]);
            assert!(usual > 0.0, "{scene:?} stands still");
            assert!(worst < usual * 2.5 + 0.2, "{scene:?} jumps: usual step {usual:.3}, worst {worst:.3}");
        }
    }

    #[test]
    fn frames_arrive_over_the_socket_at_the_right_times() {
        let size = (64, 36);
        let args = stream_args(Scene::Orbs, size, (30, 1), 0.5, 2.0, 1.5).unwrap();
        let args: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(&args[..10], ["-f", "rawvideo", "-pixel_format", "rgb24", "-video_size", "64x36", "-framerate", "30/1", "-t", "0.500000"]);
        let addr = args[11].strip_prefix("tcp://").unwrap();
        let frame = (size.0 * size.1 * 3) as usize;
        // Twice, as when ffmpeg is restarted with the same arguments.
        for _ in 0..2 {
            let mut got = Vec::new();
            TcpStream::connect(addr).unwrap().read_to_end(&mut got).unwrap();
            assert_eq!(got.len(), frame * 17, "0.5 s at 30 fps is 15 frames, and 2 spare");
            assert_eq!(&got[..frame], render(Scene::Orbs, size, 2.0 * 1.5));
            assert_eq!(&got[frame..frame * 2], render(Scene::Orbs, size, (2.0 + 1.0 / 30.0) * 1.5));
        }
    }
}
