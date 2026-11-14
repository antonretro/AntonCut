//! A clip's colour grade and retro look (the Look page).
//!
//! A grade is turned into one ffmpeg filter chain. The viewer and the export
//! both run that same chain, so what you see is what you ship. Sizes that
//! depend on the picture (big pixels, scanline spacing) are worked out from
//! the picture's size, so the look is the same at preview size and at full
//! size: big pixels are an exact number of rows, and scanlines are 270
//! lines, which divides 540, 1080 and 2160 evenly.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A limited colour palette, applied after the colour grade.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Palette {
    #[default]
    Full,
    Mono,
    Sepia,
    /// Four shades of green.
    GameBoy,
    /// Four levels per channel: 64 colours.
    EightBit,
}

impl Palette {
    pub const ALL: [(Palette, &'static str); 5] = [
        (Palette::Full, "Full colour"),
        (Palette::Mono, "Black & white"),
        (Palette::Sepia, "Sepia"),
        (Palette::GameBoy, "Game Boy"),
        (Palette::EightBit, "8-bit (64 colours)"),
    ];

    pub fn name(self) -> &'static str {
        Palette::ALL.iter().find(|(p, _)| *p == self).map_or("", |(_, n)| n)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grade {
    /// Brightness in stops, -2 to 2.
    pub exposure: f32,
    /// -1 (flat) to 1 (punchy).
    pub contrast: f32,
    /// -1 (grey) to 1 (double).
    pub saturation: f32,
    /// -1 (cool, blue) to 1 (warm, orange).
    pub temperature: f32,
    /// -1 (green) to 1 (magenta).
    pub tint: f32,
    /// Colour wheels: a point in the unit circle for shadows, midtones and
    /// highlights. The angle is the colour pushed in, the distance how much.
    pub shadows: [f32; 2],
    pub midtones: [f32; 2],
    pub highlights: [f32; 2],
    /// A `.cube` LUT, applied first (like a camera LUT).
    pub lut: Option<PathBuf>,
    pub palette: Palette,
    /// Pixelate to this many rows of big pixels (0 = off).
    pub pixel_rows: u32,
    /// Dark lines across the picture, 0 to 1.
    pub scanlines: f32,
    /// Darker corners, 0 to 1.
    pub vignette: f32,
    /// Film grain / tape noise, 0 to 1.
    pub grain: f32,
    /// Tone curves (points from 0 to 1; none = straight).
    pub curves: Curves,
    /// Change one range of colours: for reds, yellows, greens, cyans, blues
    /// and magentas, a hue turn (-1..1 = -180..180 degrees), saturation and
    /// lightness (-1..1).
    pub ranges: [[f32; 3]; 6],
    /// A power window: the colour part of the grade only shows inside (or
    /// outside) this shape. Retro filters always cover the whole picture.
    pub mask: Option<Mask>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curves {
    pub master: Vec<[f32; 2]>,
    pub red: Vec<[f32; 2]>,
    pub green: Vec<[f32; 2]>,
    pub blue: Vec<[f32; 2]>,
}

impl Curves {
    pub fn is_straight(&self) -> bool {
        [&self.master, &self.red, &self.green, &self.blue].iter().all(|c| straight(c))
    }

    pub fn channel_mut(&mut self, i: usize) -> &mut Vec<[f32; 2]> {
        match i {
            1 => &mut self.red,
            2 => &mut self.green,
            3 => &mut self.blue,
            _ => &mut self.master,
        }
    }

    pub fn channel(&self, i: usize) -> &Vec<[f32; 2]> {
        match i {
            1 => &self.red,
            2 => &self.green,
            3 => &self.blue,
            _ => &self.master,
        }
    }
}

fn straight(points: &[[f32; 2]]) -> bool {
    points.iter().all(|p| (p[0] - p[1]).abs() < 1e-3)
}

/// A curve's value at `x` (0..1): the natural cubic spline through the
/// points, the same as ffmpeg's `curves` filter. No points is a straight line.
pub fn curve_at(points: &[[f32; 2]], x: f32) -> f32 {
    let mut p: Vec<[f32; 2]> = points.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]));
    p.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-4);
    match p.len() {
        0 => return x.clamp(0.0, 1.0),
        1 => return p[0][1].clamp(0.0, 1.0),
        _ => {}
    }
    if x <= p[0][0] {
        return p[0][1].clamp(0.0, 1.0);
    }
    if x >= p[p.len() - 1][0] {
        return p[p.len() - 1][1].clamp(0.0, 1.0);
    }
    let n = p.len();
    let h: Vec<f32> = (0..n - 1).map(|i| p[i + 1][0] - p[i][0]).collect();
    // Second derivatives, natural ends (zero at both ends).
    let mut m = vec![0.0f32; n];
    if n > 2 {
        let k = n - 2;
        let (mut a, mut b, mut c, mut d) = (vec![0.0f32; k], vec![0.0f32; k], vec![0.0f32; k], vec![0.0f32; k]);
        for i in 0..k {
            a[i] = h[i];
            b[i] = 2.0 * (h[i] + h[i + 1]);
            c[i] = h[i + 1];
            d[i] = 6.0 * ((p[i + 2][1] - p[i + 1][1]) / h[i + 1] - (p[i + 1][1] - p[i][1]) / h[i]);
        }
        for i in 1..k {
            let w = a[i] / b[i - 1];
            b[i] -= w * c[i - 1];
            d[i] -= w * d[i - 1];
        }
        m[k] = d[k - 1] / b[k - 1];
        for i in (0..k - 1).rev() {
            m[i + 1] = (d[i] - c[i] * m[i + 2]) / b[i];
        }
    }
    let i = (0..n - 1).find(|&i| x <= p[i + 1][0]).unwrap_or(n - 2);
    let (t, hi) = (x - p[i][0], h[i]);
    let (y0, y1) = (p[i][1], p[i + 1][1]);
    let b = (y1 - y0) / hi - hi * (2.0 * m[i] + m[i + 1]) / 6.0;
    let v = y0 + b * t + m[i] / 2.0 * t * t + (m[i + 1] - m[i]) / (6.0 * hi) * t * t * t;
    v.clamp(0.0, 1.0)
}

/// The six colour ranges, in `Grade::ranges` order: (ffmpeg name, label, colour).
pub const RANGES: [(&str, &str, [u8; 3]); 6] = [
    ("r", "Reds", [230, 60, 60]),
    ("y", "Yellows", [230, 210, 60]),
    ("g", "Greens", [70, 200, 80]),
    ("c", "Cyans", [60, 210, 220]),
    ("b", "Blues", [70, 100, 235]),
    ("m", "Magentas", [215, 70, 210]),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaskShape {
    #[default]
    Oval,
    Box,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mask {
    pub shape: MaskShape,
    /// Middle of the shape, as a share of the picture (0..1).
    pub center: [f32; 2],
    /// Half width and half height, as a share of the picture.
    pub size: [f32; 2],
    /// Soft edge, 0 (hard) to 1 (very soft).
    pub feather: f32,
    /// Grade the outside instead of the inside.
    pub invert: bool,
}

impl Default for Mask {
    fn default() -> Mask {
        Mask { shape: MaskShape::Oval, center: [0.5, 0.5], size: [0.25, 0.3], feather: 0.3, invert: false }
    }
}

impl Mask {
    /// How much of the grade shows at (x, y) in the picture, 0 to 1. The
    /// same sum as the ffmpeg expression, for drawing it in the viewer.
    pub fn amount(&self, x: f32, y: f32) -> f32 {
        let dx = (x - self.center[0]) / self.size[0].max(0.001);
        let dy = (y - self.center[1]) / self.size[1].max(0.001);
        let d = match self.shape {
            MaskShape::Oval => (dx * dx + dy * dy).sqrt(),
            MaskShape::Box => dx.abs().max(dy.abs()),
        };
        let m = ((1.0 - d) / self.feather.max(0.01)).clamp(0.0, 1.0);
        if self.invert { 1.0 - m } else { m }
    }

    fn expr(&self) -> String {
        let dx = format!("(X/W-{})/{}", n(self.center[0]), n(self.size[0].max(0.001)));
        let dy = format!("(Y/H-{})/{}", n(self.center[1]), n(self.size[1].max(0.001)));
        let d = match self.shape {
            MaskShape::Oval => format!("hypot({dx},{dy})"),
            MaskShape::Box => format!("max(abs({dx}),abs({dy}))"),
        };
        let m = format!("clip((1-{d})/{},0,1)", n(self.feather.max(0.01)));
        if self.invert { format!("255*(1-{m})") } else { format!("255*{m}") }
    }
}

/// Rec. 709 luma weights.
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// A wheel point as red, green and blue pushes that add up to zero.
pub fn wheel_rgb(p: [f32; 2]) -> [f32; 3] {
    let amount = (p[0] * p[0] + p[1] * p[1]).sqrt().min(1.0);
    if amount < 1e-4 {
        return [0.0; 3];
    }
    let a = p[1].atan2(p[0]);
    let third = std::f32::consts::TAU / 3.0;
    let k = amount * 0.4;
    [k * a.cos(), k * (a - third).cos(), k * (a + third).cos()]
}

fn n(x: f32) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}

fn mixer(m: [[f32; 3]; 3]) -> String {
    let c = ["r", "g", "b"];
    let mut parts = Vec::new();
    for (i, row) in m.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            parts.push(format!("{}{}={}", c[i], c[j], n(*v)));
        }
    }
    format!("colorchannelmixer={}", parts.join(":"))
}

/// Escape a path for an ffmpeg filter option in single quotes.
fn filter_path(p: &std::path::Path) -> String {
    p.to_string_lossy().replace('\\', "/").replace('\'', "").replace(':', "\\:")
}

impl Grade {
    pub fn is_neutral(&self) -> bool {
        *self == Grade::default()
    }

    /// True when any retro filter is on.
    pub fn has_retro(&self) -> bool {
        self.palette != Palette::Full || self.pixel_rows > 0 || self.scanlines > 0.0 || self.vignette > 0.0 || self.grain > 0.0
    }

    /// Clear the colour part, keeping the retro filters.
    pub fn reset_colour(&mut self) {
        let keep = Grade { palette: self.palette, pixel_rows: self.pixel_rows, scanlines: self.scanlines, vignette: self.vignette, grain: self.grain, ..Grade::default() };
        *self = keep;
    }

    /// Clear the retro filters, keeping the colour.
    pub fn reset_retro(&mut self) {
        self.palette = Palette::Full;
        self.pixel_rows = 0;
        self.scanlines = 0.0;
        self.vignette = 0.0;
        self.grain = 0.0;
    }

    /// One-click retro looks. They set only the retro filters.
    pub fn retro_presets() -> Vec<(&'static str, Grade)> {
        let g = |palette, pixel_rows, scanlines, vignette, grain| Grade { palette, pixel_rows, scanlines, vignette, grain, ..Grade::default() };
        vec![
            ("CRT TV", g(Palette::Full, 0, 0.35, 0.35, 0.08)),
            ("Game Boy", g(Palette::GameBoy, 144, 0.0, 0.0, 0.0)),
            ("Arcade", g(Palette::EightBit, 240, 0.3, 0.2, 0.0)),
            ("VHS tape", g(Palette::Full, 0, 0.15, 0.25, 0.35)),
            ("Old film", g(Palette::Sepia, 0, 0.0, 0.5, 0.4)),
            ("Black & white", g(Palette::Mono, 0, 0.0, 0.15, 0.1)),
        ]
    }

    /// Copy the retro filters from `other`.
    pub fn take_retro(&mut self, other: &Grade) {
        self.palette = other.palette;
        self.pixel_rows = other.pixel_rows;
        self.scanlines = other.scanlines;
        self.vignette = other.vignette;
        self.grain = other.grain;
    }

    /// The colour matrix for exposure, white balance and saturation
    /// (rows are output channels). Shared with the viewer's GPU grade.
    pub fn matrix(&self) -> [[f32; 3]; 3] {
        let e = 2f32.powf(self.exposure.clamp(-4.0, 4.0));
        let t = self.temperature.clamp(-1.0, 1.0);
        let m = self.tint.clamp(-1.0, 1.0);
        let gains = [e * (1.0 + 0.3 * t), e * (1.0 - 0.25 * m), e * (1.0 - 0.3 * t)];
        let s = (1.0 + self.saturation).clamp(0.0, 3.0);
        let mut out = [[0.0; 3]; 3];
        for (i, row) in out.iter_mut().enumerate() {
            for (j, v) in row.iter_mut().enumerate() {
                let sat = (1.0 - s) * LUMA[j] + if i == j { s } else { 0.0 };
                *v = sat * gains[j];
            }
        }
        out
    }

    /// The colour part (everything a mask can limit), as filters.
    fn colour_filters(&self) -> Vec<String> {
        let mut f: Vec<String> = Vec::new();
        let m = self.matrix();
        let identity = (0..3).all(|i| (0..3).all(|j| (m[i][j] - if i == j { 1.0 } else { 0.0 }).abs() < 1e-4));
        if !identity {
            f.push(mixer(m));
        }
        if self.contrast.abs() > 1e-4 {
            let c = n((1.0 + self.contrast.clamp(-1.0, 1.0) * 0.6).max(0.05));
            let e = format!("'clip((val-128)*{c}+128,0,255)'");
            f.push(format!("lutrgb=r={e}:g={e}:b={e}"));
        }
        let (s, m, h) = (wheel_rgb(self.shadows), wheel_rgb(self.midtones), wheel_rgb(self.highlights));
        if [s, m, h].iter().flatten().any(|v| v.abs() > 1e-4) {
            f.push(format!(
                "colorbalance=rs={}:gs={}:bs={}:rm={}:gm={}:bm={}:rh={}:gh={}:bh={}",
                n(s[0]), n(s[1]), n(s[2]), n(m[0]), n(m[1]), n(m[2]), n(h[0]), n(h[1]), n(h[2])
            ));
        }
        if !self.curves.is_straight() {
            let pts = |c: &Vec<[f32; 2]>| {
                let mut c = c.clone();
                c.sort_by(|a, b| a[0].total_cmp(&b[0]));
                c.iter().map(|p| format!("{}/{}", n(p[0].clamp(0.0, 1.0)), n(p[1].clamp(0.0, 1.0)))).collect::<Vec<_>>().join(" ")
            };
            let mut parts = Vec::new();
            for (name, c) in [("master", &self.curves.master), ("red", &self.curves.red), ("green", &self.curves.green), ("blue", &self.curves.blue)] {
                if !straight(c) {
                    parts.push(format!("{name}='{}'", pts(c)));
                }
            }
            f.push(format!("curves={}", parts.join(":")));
        }
        for (i, r) in self.ranges.iter().enumerate() {
            if r.iter().any(|v| v.abs() > 1e-4) {
                f.push(format!(
                    "huesaturation=hue={}:saturation={}:intensity={}:colors={}",
                    n(r[0].clamp(-1.0, 1.0) * 180.0),
                    n(r[1].clamp(-1.0, 1.0)),
                    n(r[2].clamp(-1.0, 1.0) * 0.5),
                    RANGES[i].0
                ));
            }
        }
        f
    }

    /// The ffmpeg filter chain for this grade, for a picture of `size`
    /// pixels. `None` when there is nothing to do. `tag` makes the labels
    /// inside a masked grade unique when several sit in one filter graph.
    pub fn filter(&self, size: (u32, u32), tag: &str) -> Option<String> {
        let (width, height) = (size.0.max(1), size.1.max(1));
        let mut f: Vec<String> = Vec::new();
        if let Some(lut) = &self.lut {
            f.push(format!("lut3d=file='{}'", filter_path(lut)));
        }
        let colour = self.colour_filters();
        match &self.mask {
            Some(mask) if !colour.is_empty() => {
                // Graded copy and original mixed through a soft mask, worked
                // out small (cheap) and scaled up.
                let l = |k: u8| format!("[{tag}m{k}]");
                f.push(format!(
                    "format=gbrp,split=3{}{}{};{}{},format=gbrp{};{}scale=192:108,format=gray,geq=lum='{}',scale={width}:{height}:flags=bilinear,format=gbrp{};{}{}{}maskedmerge",
                    l(0), l(1), l(2),
                    l(1), colour.join(","), l(3),
                    l(2), mask.expr(), l(4),
                    l(0), l(3), l(4)
                ));
            }
            _ => f.extend(colour),
        }
        if self.pixel_rows > 0 && self.pixel_rows < height {
            // Shrink to exactly that many rows, then blow back up with sharp
            // edges, so the blocks are the same at any size.
            let rows = self.pixel_rows;
            let cols = ((width as f32 * rows as f32 / height as f32).round() as u32).max(1);
            f.push(format!("scale={cols}:{rows}:flags=area,scale={width}:{height}:flags=neighbor"));
        }
        let mono = [LUMA, LUMA, LUMA];
        match self.palette {
            Palette::Full => {}
            Palette::Mono => f.push(mixer(mono)),
            Palette::Sepia => f.push(mixer([[0.393, 0.769, 0.189], [0.349, 0.686, 0.168], [0.272, 0.534, 0.131]])),
            Palette::GameBoy => {
                f.push(mixer(mono));
                let shade = |v: [u8; 4]| format!("'if(lt(val,64),{},if(lt(val,128),{},if(lt(val,192),{},{})))'", v[0], v[1], v[2], v[3]);
                f.push(format!("lutrgb=r={}:g={}:b={}", shade([15, 48, 139, 155]), shade([56, 98, 172, 188]), shade([15, 48, 15, 15])));
            }
            Palette::EightBit => {
                let e = "'min(floor(val/64)*85,255)'";
                f.push(format!("lutrgb=r={e}:g={e}:b={e}"));
            }
        }
        if self.scanlines > 0.0 {
            // 270 lines, like an old TV, whatever the size.
            let gap = ((height as f32 / 270.0).round() as u32).max(2);
            f.push(format!("drawgrid=w=0:h={gap}:t={}:c=black@{}", (gap / 2).max(1), n(self.scanlines.clamp(0.0, 1.0) * 0.8)));
        }
        if self.vignette > 0.0 {
            f.push(format!("vignette=angle={}", n(0.15 + self.vignette.clamp(0.0, 1.0) * 0.75)));
        }
        if self.grain > 0.0 {
            f.push(format!("noise=alls={}:allf=t+u:all_seed=7", ((self.grain.clamp(0.0, 1.0) * 40.0).round() as u32).max(1)));
        }
        (!f.is_empty()).then(|| f.join(","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_grade_adds_nothing() {
        assert!(Grade::default().is_neutral());
        assert_eq!(Grade::default().filter((1920, 1080), "a"), None);
    }

    #[test]
    fn wheels_push_the_colour_they_point_at() {
        // Right is red, and the pushes always balance out.
        let r = wheel_rgb([1.0, 0.0]);
        assert!(r[0] > 0.39 && r[1] < 0.0 && r[2] < 0.0);
        assert!(r.iter().sum::<f32>().abs() < 1e-5);
        assert_eq!(wheel_rgb([0.0, 0.0]), [0.0; 3]);
    }

    #[test]
    fn saturation_minus_one_is_grey() {
        let g = Grade { saturation: -1.0, ..Grade::default() };
        let f = g.filter((1920, 1080), "a").unwrap();
        assert!(f.starts_with("colorchannelmixer=rr=0.2126:rg=0.7152:rb=0.0722:gr=0.2126"), "{f}");
    }

    #[test]
    fn sizes_follow_the_picture_height() {
        let g = Grade { pixel_rows: 144, scanlines: 0.5, ..Grade::default() };
        assert!(g.filter((1920, 1080), "a").unwrap().contains("scale=256:144:flags=area,scale=1920:1080:flags=neighbor"));
        assert!(g.filter((960, 540), "a").unwrap().contains("scale=256:144:flags=area,scale=960:540:flags=neighbor"));
        // 270 lines at both sizes.
        assert!(g.filter((1920, 1080), "a").unwrap().contains("drawgrid=w=0:h=4:t=2:c=black@0.4"));
        assert!(g.filter((960, 540), "a").unwrap().contains("drawgrid=w=0:h=2:t=1:c=black@0.4"));
        // Already smaller than the big pixels: nothing to do.
        assert!(!Grade { pixel_rows: 240, ..Grade::default() }.filter((400, 240), "a").is_some_and(|f| f.contains("scale")));
    }

    #[test]
    fn lut_paths_are_escaped_for_ffmpeg() {
        let g = Grade { lut: Some(PathBuf::from(r"C:\LUTs\My Look.cube")), ..Grade::default() };
        assert_eq!(g.filter((1920, 1080), "a").unwrap(), r"lut3d=file='C\:/LUTs/My Look.cube'");
    }

    #[test]
    fn curves_match_a_straight_line_and_bend_through_their_points() {
        assert_eq!(curve_at(&[], 0.3), 0.3);
        let pts = [[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]];
        assert!((curve_at(&pts, 0.5) - 0.7).abs() < 1e-5);
        assert!(curve_at(&pts, 0.25) > 0.25);
        let g = Grade { curves: Curves { red: pts.to_vec(), ..Curves::default() }, ..Grade::default() };
        assert_eq!(g.filter((1920, 1080), "a").unwrap(), "curves=red='0/0 0.5/0.7 1/1'");
        // Points on the diagonal are a straight curve: nothing to do.
        assert!(Grade { curves: Curves { master: vec![[0.0, 0.0], [1.0, 1.0]], ..Curves::default() }, ..Grade::default() }.is_neutral() == false);
        assert_eq!(Grade { curves: Curves { master: vec![[0.0, 0.0], [1.0, 1.0]], ..Curves::default() }, ..Grade::default() }.filter((1920, 1080), "a"), None);
    }

    #[test]
    fn a_colour_range_turns_only_that_range() {
        let mut g = Grade::default();
        g.ranges[4] = [0.5, -1.0, 0.0];
        assert_eq!(g.filter((1920, 1080), "a").unwrap(), "huesaturation=hue=90:saturation=-1:intensity=0:colors=b");
    }

    #[test]
    fn a_mask_limits_the_colour_but_not_the_retro_filters() {
        let g = Grade { saturation: -1.0, scanlines: 0.5, mask: Some(Mask::default()), ..Grade::default() };
        let f = g.filter((1920, 1080), "v3").unwrap();
        assert!(f.starts_with("format=gbrp,split=3[v3m0][v3m1][v3m2];[v3m1]colorchannelmixer="), "{f}");
        assert!(f.contains("[v3m0][v3m3][v3m4]maskedmerge,drawgrid"), "{f}");
        let m = Mask::default();
        assert_eq!(m.amount(0.5, 0.5), 1.0);
        assert_eq!(m.amount(0.0, 0.0), 0.0);
        assert_eq!(Mask { invert: true, ..m }.amount(0.0, 0.0), 1.0);
        // A mask with nothing to limit adds nothing.
        assert_eq!(Grade { mask: Some(Mask::default()), ..Grade::default() }.filter((1920, 1080), "a"), None);
    }

    #[test]
    fn presets_only_touch_retro_filters() {
        let mut g = Grade { exposure: 0.5, ..Grade::default() };
        for (_, p) in Grade::retro_presets() {
            g.take_retro(&p);
            assert_eq!(g.exposure, 0.5);
            assert!(g.has_retro());
        }
        g.reset_retro();
        assert!(!g.has_retro());
    }
}
