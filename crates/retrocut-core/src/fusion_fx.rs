//! Transitions rebuilt from DaVinci Resolve's Fusion transition templates.
//!
//! Resolve ships its Fusion transitions as plain-text node graphs
//! (`Fusion/Templates/Templates.drfx`, a zip of `.setting` files). Each one
//! is a handful of standard nodes (Transform, Merge, Dissolve) driven by
//! "Anim Curves" modifiers. The numbers below (easing names, scales, offsets,
//! curve keys, edge modes) were read from those files; nothing was taken from
//! Resolve's programs. See `docs/resolve-fusion-templates.md` for the notes,
//! node by node, and for what is inferred rather than read.
//!
//! Every transition here becomes a small ffmpeg filter graph (`graph`), so
//! the viewer and the export still draw the same thing through
//! `decode::blend_graph`.

use std::f64::consts::PI;

/// Fusion's easing names (Anim Curves > Ease In / Ease Out).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Sine,
    Quad,
    Cubic,
    Quart,
    Quint,
    Expo,
    Elastic,
    Bounce,
}

fn bounce_out(t: f64) -> f64 {
    let (n, d) = (7.5625, 2.75);
    if t < 1.0 / d {
        n * t * t
    } else if t < 2.0 / d {
        let t = t - 1.5 / d;
        n * t * t + 0.75
    } else if t < 2.5 / d {
        let t = t - 2.25 / d;
        n * t * t + 0.9375
    } else {
        let t = t - 2.625 / d;
        n * t * t + 0.984375
    }
}

impl Ease {
    /// The "in" half: slow start. These are the standard easing equations
    /// (Fusion's own are not published; see the doc).
    pub fn ease_in(self, t: f64) -> f64 {
        match self {
            Ease::Sine => 1.0 - (t * PI / 2.0).cos(),
            Ease::Quad => t * t,
            Ease::Cubic => t.powi(3),
            Ease::Quart => t.powi(4),
            Ease::Quint => t.powi(5),
            Ease::Expo => {
                if t <= 0.0 {
                    0.0
                } else {
                    2f64.powf(10.0 * (t - 1.0))
                }
            }
            Ease::Elastic => {
                if t <= 0.0 || t >= 1.0 {
                    t.clamp(0.0, 1.0)
                } else {
                    let p = 0.3;
                    -(2f64.powf(10.0 * (t - 1.0)) * ((t - 1.0 - p / 4.0) * 2.0 * PI / p).sin())
                }
            }
            Ease::Bounce => 1.0 - bounce_out(1.0 - t),
        }
    }

    pub fn ease_out(self, t: f64) -> f64 {
        1.0 - self.ease_in(1.0 - t)
    }
}

/// One key of a custom Anim Curves spline (`LUTBezier`): the point, then
/// its left and right handles, all as absolute (x, y).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub at: (f64, f64),
    pub left: (f64, f64),
    pub right: (f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Linear,
    /// Curve = "Easing". With both set, the first half eases in and the
    /// second eases out.
    Easing(Option<Ease>, Option<Ease>),
    /// Curve = "Custom". Before the first key and after the last, the end
    /// values hold.
    Custom(&'static [Key]),
}

/// An Anim Curves modifier: 0..1 over the transition, shaped, then
/// `offset + scale × value`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    pub shape: Shape,
    /// Plays to the end by the half-way point, then back.
    pub mirror: bool,
    /// Runs from 1 down to 0.
    pub invert: bool,
    pub scale: f64,
    pub offset: f64,
}

impl Curve {
    pub const fn new(shape: Shape) -> Curve {
        Curve { shape, mirror: false, invert: false, scale: 1.0, offset: 0.0 }
    }
    pub const fn ease(e: Ease) -> Curve {
        Curve::new(Shape::Easing(Some(e), Some(e)))
    }
    pub const fn mirror(mut self) -> Curve {
        self.mirror = true;
        self
    }
    pub const fn invert(mut self) -> Curve {
        self.invert = true;
        self
    }
    pub const fn scale(mut self, scale: f64, offset: f64) -> Curve {
        self.scale = scale;
        self.offset = offset;
        self
    }

    /// The value at `t` (0 = start of the transition, 1 = end).
    pub fn at(&self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        let t = if self.mirror { 1.0 - (2.0 * t - 1.0).abs() } else { t };
        let v = match self.shape {
            Shape::Linear => t,
            Shape::Easing(None, None) => t,
            Shape::Easing(Some(i), None) => i.ease_in(t),
            Shape::Easing(None, Some(o)) => o.ease_out(t),
            Shape::Easing(Some(i), Some(o)) => {
                if t < 0.5 {
                    i.ease_in(2.0 * t) / 2.0
                } else {
                    0.5 + o.ease_out(2.0 * t - 1.0) / 2.0
                }
            }
            Shape::Custom(keys) => bezier(keys, t),
        };
        let v = if self.invert { 1.0 - v } else { v };
        self.offset + self.scale * v
    }

    /// The curve as an ffmpeg expression of `ld(0)` (0..1): straight lines
    /// between `STEPS` samples, found with a binary search. One Rust
    /// function is the only place each curve is defined.
    fn expr(&self) -> String {
        fn part(c: &Curve, lo: usize, hi: usize) -> String {
            if hi - lo == 1 {
                let (a, b) = (c.at(lo as f64 / STEPS as f64), c.at(hi as f64 / STEPS as f64));
                format!("({a:.5}+(ld(0)*{STEPS}-{lo})*{:.5})", b - a)
            } else {
                let mid = (lo + hi) / 2;
                format!("if(lt(ld(0),{:.6}),{},{})", mid as f64 / STEPS as f64, part(c, lo, mid), part(c, mid, hi))
            }
        }
        part(self, 0, STEPS)
    }
}

const STEPS: usize = 64;

/// A cubic Bézier spline through `keys`, as Fusion's spline editor draws it.
fn bezier(keys: &[Key], x: f64) -> f64 {
    let (first, last) = (keys[0], keys[keys.len() - 1]);
    if x <= first.at.0 {
        return first.at.1;
    }
    if x >= last.at.0 {
        return last.at.1;
    }
    let i = keys.windows(2).position(|w| x <= w[1].at.0).unwrap_or(keys.len() - 2);
    let (a, b) = (keys[i], keys[i + 1]);
    let point = |s: f64, p0: f64, p1: f64, p2: f64, p3: f64| {
        let r = 1.0 - s;
        r * r * r * p0 + 3.0 * r * r * s * p1 + 3.0 * r * s * s * p2 + s * s * s * p3
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if point(mid, a.at.0, a.right.0, b.left.0, b.at.0) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    point((lo + hi) / 2.0, a.at.1, a.right.1, b.left.1, b.at.1)
}

/// "Slide and Hold": moves 30% of the way, holds, then finishes.
const SLIDE_HOLD: &[Key] = &[
    Key { at: (0.0, 0.0), left: (0.0, 0.0), right: (0.166752492242688, 0.0) },
    Key { at: (0.259615765498118, 0.3), left: (0.0928632732554301, 0.3), right: (0.428579916815211, 0.3) },
    Key { at: (0.766508219449396, 0.32), left: (0.597544068132304, 0.32), right: (0.935247903875355, 0.32) },
    Key { at: (1.0, 1.0), left: (0.788479566910939, 0.992592592592592), right: (1.0, 1.0) },
];
/// "Inverse Flash": the cut happens between 45% and 55%.
const FLASH_CUT: &[Key] = &[Key { at: (0.45, 0.0), left: (0.45, 0.0), right: (0.483333333333333, 0.333333333333333) }, Key { at: (0.55, 1.0), left: (0.516666666666667, 0.666666666666667), right: (0.55, 1.0) }];
/// "Inverse Flash": the negative comes on over the last fifth (mirrored, so
/// it peaks in the middle).
const FLASH_NEG: &[Key] = &[Key { at: (0.8, 0.0), left: (0.8, 0.0), right: (0.866666666666667, 0.333333333333333) }, Key { at: (1.0, 1.0), left: (0.933333333333333, 0.666666666666667), right: (1.0, 1.0) }];

/// The Vector modifier's `ImageAspect` in the templates. A distance is a
/// share of the frame width; going up or down it is multiplied by this.
const ASPECT: f64 = 1.777778;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    /// Slide Left/Right/Up/Down: both pictures pan together past mirrored
    /// copies of themselves while they dissolve.
    Slide(Dir, Ease, f64),
    /// Slide and Hold: the new picture pushes the old one out.
    Push(Dir),
    ZoomIn,
    ZoomInOut,
    PopWobble,
    FallBounce,
    BrightnessFlash,
    Rotate(f64),
    InverseFlash,
    CameraFlash,
    GlitchCut,
    WobbleWipe,
    /// Halftone dots in a checker grid grow over the old picture, sweeping
    /// the way of `Dir` (or out from the middle for `None`), showing the new
    /// picture inside them until they join up and cover it all.
    Dots(Option<Dir>),
}

/// (id, Resolve's template name, look). Ids start with `fu-`.
const LOOKS: &[(&str, &str, Look)] = &[
    ("fu-slide-left", "Slide Left", Look::Slide(Dir::Left, Ease::Expo, 1.0)),
    ("fu-slide-right", "Slide Right", Look::Slide(Dir::Right, Ease::Cubic, 1.0)),
    ("fu-slide-up", "Slide Up", Look::Slide(Dir::Up, Ease::Cubic, 0.562)),
    ("fu-slide-down", "Slide Down", Look::Slide(Dir::Down, Ease::Cubic, 0.562)),
    ("fu-whip-left", "Whip Pan Left", Look::Slide(Dir::Left, Ease::Quint, 1.0)),
    ("fu-whip-right", "Whip Pan Right", Look::Slide(Dir::Right, Ease::Quint, 1.0)),
    ("fu-whip-up", "Whip Pan Up", Look::Slide(Dir::Up, Ease::Quint, 0.562)),
    ("fu-whip-down", "Whip Pan Down", Look::Slide(Dir::Down, Ease::Quint, 0.562)),
    ("fu-elastic-left", "Elastic Slide Left", Look::Slide(Dir::Left, Ease::Elastic, 1.0)),
    ("fu-elastic-right", "Elastic Slide Right", Look::Slide(Dir::Right, Ease::Elastic, 1.0)),
    ("fu-bounce-slide-down", "Bounce Slide Down", Look::Slide(Dir::Down, Ease::Bounce, 0.562)),
    ("fu-hold-up", "Slide and Hold", Look::Push(Dir::Up)),
    ("fu-hold-down", "Slide and Hold (Down)", Look::Push(Dir::Down)),
    ("fu-hold-left", "Slide and Hold (Left)", Look::Push(Dir::Left)),
    ("fu-hold-right", "Slide and Hold (Right)", Look::Push(Dir::Right)),
    ("fu-zoom-in", "Zoom In", Look::ZoomIn),
    ("fu-zoom-in-out", "Zoom In and Out", Look::ZoomInOut),
    ("fu-pop-wobble", "Pop Wobble", Look::PopWobble),
    ("fu-fall-bounce", "Fall and Bounce", Look::FallBounce),
    ("fu-brightness-flash", "Brightness Flash", Look::BrightnessFlash),
    ("fu-camera-flash", "Camera Flash", Look::CameraFlash),
    ("fu-rotate", "Rotate", Look::Rotate(180.0)),
    ("fu-spin-360", "Spin 360°", Look::Rotate(360.0)),
    ("fu-spin-ccw", "Spin Counter-Clockwise", Look::Rotate(-180.0)),
    ("fu-inverse-flash", "Inverse Flash", Look::InverseFlash),
    ("fu-glitch-flash", "Glitch Cut", Look::GlitchCut),
    ("fu-wobble-wipe", "Wobble Wipe", Look::WobbleWipe),
    ("fu-dots-left", "Dots Left", Look::Dots(Some(Dir::Left))),
    ("fu-dots-right", "Dots Right", Look::Dots(Some(Dir::Right))),
    ("fu-dots-up", "Dots Up", Look::Dots(Some(Dir::Up))),
    ("fu-dots-down", "Dots Down", Look::Dots(Some(Dir::Down))),
    ("fu-dots-out", "Dots Out", Look::Dots(None)),
];

/// (id, name shown) of every transition in this module, for the picker.
pub fn kinds() -> impl Iterator<Item = (&'static str, &'static str)> {
    LOOKS.iter().map(|l| (l.0, l.1))
}

/// The id for a Resolve Fusion transition template ("Slide Right", or its
/// whole `Templates/Edit/Transitions/…` path). `None` when it isn't rebuilt
/// here.
pub fn kind_for_template(name: &str) -> Option<&'static str> {
    let n = name.rsplit('/').next().unwrap_or(name).trim();
    LOOKS.iter().find(|l| l.1.eq_ignore_ascii_case(n)).map(|l| l.0)
}

/// Whether `kind` is one of the transitions drawn by this module.
pub fn is_fusion(kind: &str) -> bool {
    LOOKS.iter().any(|l| l.0 == kind)
}

// ---- the filter graphs ------------------------------------------------------
//
// Each look is built from ffmpeg's ordinary (fast, threaded) filters. A
// curve becomes an expression of the frame's time, worked out once per
// frame: `crop` and `overlay` move things, `scale` and `rotate` zoom and
// turn them, and a Dissolve with a curved Mix is `maskedmerge` with a flat
// grey mask whose level follows the curve.

struct Ctx<'a> {
    /// Label of the outgoing picture; this transition's own labels start
    /// with it.
    a: &'a str,
    w: u32,
    h: u32,
    fps: (u32, u32),
    secs: f64,
}

impl Ctx<'_> {
    /// `c` as an expression of the time variable `t` or `T`, with
    /// `wrap.0` before the value and `wrap.1` after it: `-1080*(…)`.
    fn timed(&self, c: &Curve, var: &str, wrap: (&str, &str)) -> String {
        format!("st(0,clip({var}/{:.6},0,1));{}{}{}", self.secs.max(1e-3), wrap.0, c.expr(), wrap.1)
    }

    /// A label of this transition's own.
    fn l(&self, name: &str) -> String {
        format!("{}_{name}", self.a)
    }

    /// A flat mask the size of the frame, 0 → 255 along `c`, as `[name]`.
    fn mask(&self, name: &str, c: &Curve) -> String {
        let e = self.timed(c, "T", ("255*", ""));
        format!(
            "color=c=black:s=16x16:r={}/{}:d={:.3},format=gbrap,geq=r='{e}':g='{e}':b='{e}':a='{e}',scale={}:{}:flags=neighbor[{}];",
            self.fps.0,
            self.fps.1,
            self.secs + 5.0,
            self.w,
            self.h,
            self.l(name)
        )
    }

    /// A Dissolve between `[from]` and `[to]` whose Mix follows `c`. No
    /// output label, so more filters can follow.
    fn dissolve(&self, from: &str, to: &str, name: &str, c: &Curve) -> String {
        format!("{}[{from}][{to}][{}]maskedmerge", self.mask(name, c), self.l(name))
    }

    /// `[from]` zoomed about the centre by `size` (a curve, 1 or more). No
    /// output label.
    fn zoom(&self, from: &str, name: &str, size: &Curve) -> String {
        let (w, h) = (self.w, self.h);
        let sw = self.timed(size, "t", (&format!("max(2,2*trunc({w}*("), ")/2))"));
        let sh = self.timed(size, "t", (&format!("max(2,2*trunc({h}*("), ")/2))"));
        let (base, big) = (self.l(&format!("{name}0")), self.l(&format!("{name}1")));
        format!("[{from}]split[{base}][{big}];[{big}]scale=w='{sw}':h='{sh}':eval=frame:flags=bilinear[{big}s];[{base}][{big}s]overlay=x='({w}-w)/2':y='({h}-h)/2':eval=frame:format=auto,format=gbrap")
    }
}

fn even_up(v: f64) -> u32 {
    (v.ceil() as u32 + 1) & !1
}

/// The filters that draw transition `kind` from `[a]` (outgoing) to `[b]`
/// (incoming) over `secs`: both must be `size`, in gbrap, at `fps`, starting
/// at time 0. The result has no label, so the caller can carry on the
/// chain. `None` for kinds that aren't from this module (ffmpeg's own
/// `xfade` looks).
pub fn graph(kind: &str, a: &str, b: &str, size: (u32, u32), fps: (u32, u32), secs: f64) -> Option<String> {
    let look = LOOKS.iter().find(|l| l.0 == kind)?.2;
    let (w, h) = size;
    let x = Ctx { a, w, h, fps, secs };
    Some(match look {
        Look::Slide(dir, ease, scale) => {
            // BG: Transform, Center from a Vector whose Distance is the
            // eased curve, Edges = Mirror. The incoming picture goes through
            // a copy of that Transform with a flip, so once it has moved one
            // whole frame the mirror shows it the right way round. A Dissolve
            // with the same curve mixes the two.
            //
            // Here: each picture sits next to its mirror image and a window
            // slides along the pair.
            let c = Curve::ease(ease);
            let horizontal = matches!(dir, Dir::Left | Dir::Right);
            let (flip, stack, len, far) = if horizontal { ("hflip", "hstack", w, scale) } else { ("vflip", "vstack", h, scale * ASPECT) };
            // Moving right or down, the window starts on the second picture
            // of the pair and moves back to the first.
            let back = matches!(dir, Dir::Right | Dir::Down);
            let reach = len as f64 * far;
            let at = if back { x.timed(&c, "t", (&format!("{len}-{reach:.3}*("), ")")) } else { x.timed(&c, "t", (&format!("{reach:.3}*("), ")")) };
            let window = if horizontal { format!("crop={w}:{h}:x='{at}':y=0") } else { format!("crop={w}:{h}:x=0:y='{at}'") };
            let strip = |src: &str, tag: &str, flipped_first: bool| {
                let (p, q, f) = (x.l(&format!("{tag}p")), x.l(&format!("{tag}q")), x.l(&format!("{tag}f")));
                let order = if flipped_first { format!("[{f}][{q}]") } else { format!("[{q}][{f}]") };
                format!("[{src}]split[{p}][{q}];[{p}]{flip}[{f}];{order}{stack},{window}[{}];", x.l(tag))
            };
            // Outgoing: [mirror | picture] when the window moves back.
            // Incoming is the flipped one, so its pair is the other way.
            format!("{}{}{}", strip(a, "sa", back), strip(b, "sb", !back), x.dissolve(&x.l("sa"), &x.l("sb"), "m", &c))
        }
        Look::Push(dir) => {
            // Merge: the incoming picture under the outgoing one, placed one
            // frame away with Edges = Wrap, so it tiles all round. One
            // Transform then moves the lot along the custom curve.
            let c = Curve::new(Shape::Custom(SLIDE_HOLD));
            let horizontal = matches!(dir, Dir::Left | Dir::Right);
            let len = if horizontal { w } else { h };
            let back = matches!(dir, Dir::Right | Dir::Down);
            let at = if back { x.timed(&c, "t", (&format!("{len}-{len}*("), ")")) } else { x.timed(&c, "t", (&format!("{len}*("), ")")) };
            let order = if back { format!("[{b}][{a}]") } else { format!("[{a}][{b}]") };
            if horizontal {
                format!("{order}hstack,crop={w}:{h}:x='{at}':y=0")
            } else {
                format!("{order}vstack,crop={w}:{h}:x=0:y='{at}'")
            }
        }
        Look::ZoomIn => {
            // BG: Size 1 → 2 (cubic). FG: the same Transform but Size
            // 0.6 → 1, Edges = Mirror. Dissolve on the same cubic curve.
            let c = Curve::ease(Ease::Cubic);
            let (cw, ch) = (even_up(w as f64 / 0.6), even_up(h as f64 / 0.6));
            let (bx, by) = ((cw - w) / 2, (ch - h) / 2);
            let small = Curve::ease(Ease::Cubic).scale(0.4, 0.6);
            let sw = x.timed(&small, "t", (&format!("max(2,2*trunc({cw}*("), ")/2))"));
            let sh = x.timed(&small, "t", (&format!("max(2,2*trunc({ch}*("), ")/2))"));
            let (za, zb, b0, b1) = (x.l("za"), x.l("zb"), x.l("b0"), x.l("b1"));
            format!(
                "{}[{za}];[{b}]split[{b0}][{b1}];\
                 [{b1}]pad={cw}:{ch}:{bx}:{by},fillborders=left={bx}:right={}:top={by}:bottom={}:mode=mirror,scale=w='{sw}':h='{sh}':eval=frame:flags=bilinear[{b1}s];\
                 [{b0}][{b1}s]overlay=x='({w}-w)/2':y='({h}-h)/2':eval=frame:format=auto,format=gbrap[{zb}];{}",
                x.zoom(a, "a", &Curve::ease(Ease::Cubic).scale(1.0, 1.0)),
                cw - w - bx,
                ch - h - by,
                x.dissolve(&za, &zb, "m", &c)
            )
        }
        Look::ZoomInOut => {
            // Dissolve (its curve is left on Linear), then one Transform
            // whose Size goes 1 → 1.938 → 1 (quad, mirrored).
            let d = x.l("d");
            format!("[{a}][{b}]xfade=transition=fade:duration={secs:.6}:offset=0[{d}];{}", x.zoom(&d, "z", &Curve::ease(Ease::Quad).mirror().scale(0.938, 1.0)))
        }
        Look::PopWobble => {
            // Merge: the incoming picture's Size follows an elastic ease out
            // (0 → overshoot → 1) over the outgoing one.
            let c = Curve::new(Shape::Easing(None, Some(Ease::Elastic)));
            let sw = x.timed(&c, "t", (&format!("max(2,2*trunc({w}*("), ")/2))"));
            let sh = x.timed(&c, "t", (&format!("max(2,2*trunc({h}*("), ")/2))"));
            let shown = x.timed(&c, "t", ("gt(", ",0.004)"));
            let s = x.l("s");
            format!("[{b}]scale=w='{sw}':h='{sh}':eval=frame:flags=bilinear[{s}];[{a}][{s}]overlay=x='({w}-w)/2':y='({h}-h)/2':eval=frame:format=auto:enable='{shown}',format=gbrap")
        }
        Look::FallBounce => {
            // Merge: the incoming picture's Center comes down from a Vector
            // (angle 90, distance 1 → 0 on a bounce ease out, inverted).
            let c = Curve::new(Shape::Easing(None, Some(Ease::Bounce))).invert().scale(ASPECT, 0.0);
            let y = x.timed(&c, "t", (&format!("-{h}*("), ")"));
            format!("[{a}][{b}]overlay=x=0:y='{y}':eval=frame:format=auto,format=gbrap")
        }
        Look::BrightnessFlash => {
            // Dissolve (quart), then Brightness/Contrast with Brightness
            // 0.67 and Saturation 1.83, blended in and out (sine, mirrored).
            // Blending a brightness and saturation change by `k` is the same
            // change at `k` times the strength.
            let blend = Curve::ease(Ease::Sine).mirror();
            let bright = x.timed(&blend, "t", ("0.67*(", ")"));
            let sat = x.timed(&blend, "t", ("1+0.83*(", ")"));
            format!("{},format=yuva444p,eq=brightness='{bright}':saturation='{sat}':eval=frame,format=gbrap", x.dissolve(a, b, "m", &Curve::ease(Ease::Quart)))
        }
        Look::Rotate(degrees) => {
            // Dissolve (quint) between the outgoing picture and the incoming
            // one flipped both ways, then one Transform that turns the result
            // half a turn (quint), Edges = Mirror. Positive is anticlockwise
            // in Fusion and clockwise in ffmpeg.
            let c = Curve::ease(Ease::Quint);
            let d = even_up(((w as f64).powi(2) + (h as f64).powi(2)).sqrt());
            // The mirrored border can be no wider than the picture.
            let (cw, ch) = (d.min(3 * w - 2), d.min(3 * h - 2));
            let (bx, by) = ((cw - w) / 2, (ch - h) / 2);
            let angle = x.timed(&c, "t", (&format!("-{:.6}*(", degrees * PI / 180.0), ")"));
            let f = x.l("f");
            format!(
                "[{b}]hflip,vflip[{f}];{},pad={cw}:{ch}:{bx}:{by},fillborders=left={bx}:right={}:top={by}:bottom={}:mode=mirror,rotate=a='{angle}':ow={w}:oh={h}:c=black@0",
                x.dissolve(a, &f, "m", &c),
                cw - w - bx,
                ch - h - by
            )
        }
        Look::InverseFlash => {
            // Dissolve (a quick cut, 45% → 55%), then Channel Booleans set
            // to Negative, blended in around the middle.
            let (mix, neg) = (Curve::new(Shape::Custom(FLASH_CUT)), Curve::new(Shape::Custom(FLASH_NEG)).mirror());
            let (d0, d1, n) = (x.l("d0"), x.l("d1"), x.l("n"));
            format!("{},split[{d0}][{d1}];[{d1}]negate[{n}];{}", x.dissolve(a, b, "m", &mix), x.dissolve(&d0, &n, "k", &neg))
        }
        Look::CameraFlash => {
            // Quick cut with a bright white exposure flash peaking at the midpoint.
            let cut = Curve::new(Shape::Custom(FLASH_CUT));
            let flash = Curve::ease(Ease::Expo).mirror();
            let bright = x.timed(&flash, "t", ("0.95*(", ")"));
            format!("{},format=yuva444p,eq=brightness='{bright}':eval=frame,format=gbrap", x.dissolve(a, b, "m", &cut))
        }
        Look::GlitchCut => {
            // Quick cut with RGB chromatic aberration split peaking at the midpoint.
            let cut = Curve::new(Shape::Custom(FLASH_CUT));
            let shift = ((w as f64 * 0.014).round() as i32).max(4);
            let neg = Curve::new(Shape::Custom(FLASH_NEG)).mirror();
            let (d0, d1, rgb) = (x.l("d0"), x.l("d1"), x.l("rgb"));
            format!(
                "{},split[{d0}][{d1}];[{d1}]rgbashift=rh={shift}:bh=-{shift}:edge=smear[{rgb}];{}",
                x.dissolve(a, b, "m", &cut),
                x.dissolve(&d0, &rgb, "k", &neg)
            )
        }
        Look::WobbleWipe => {
            // Elastic wipe with a vertical sine wobble along the transition edge.
            let c = Curve::new(Shape::Easing(None, Some(Ease::Elastic)));
            let wipe_x = x.timed(&c, "T", ("(", &format!(")*{w}")));
            let amp = ((w as f64) * 0.035).max(8.0);
            let mask = x.l("wm");
            let expr = format!("if(lt(X,({wipe_x})+{amp:.1}*sin(Y*0.04+T*18)),255,0)");
            let mut m = format!(
                "color=c=black:s={w}x{h}:r={}/{}:d={:.6},format=gbrap,\
                 geq=r='{expr}':g='{expr}':b='{expr}':a='{expr}'[{mask}];",
                x.fps.0, x.fps.1, x.secs + 2.0,
            );
            m.push_str(&format!("[{a}][{b}][{mask}]maskedmerge"));
            m
        }
        Look::Dots(dir) => {
            // The mask is worked out at a quarter of the size (the per-pixel
            // expression is the slow part) and scaled up smoothly, which also
            // softens the dots' edges.
            let (mw, mh) = ((w / 4).max(16), (h / 4).max(16));
            // Dot spacing: about 18 across the shorter side.
            let cell = (mw.min(mh) as f64 / 18.0).max(3.0);
            // How far along the sweep each dot starts, as a share of the
            // transition: dots further on start later, all done by the end.
            let spread = 0.6;
            let p = x.timed(&Curve::ease(Ease::Sine), "T", ("st(5,", ")"));
            // Registers: 1 row, 2 row's half-cell shift (the checker),
            // 3 and 4 the dot's centre, 6 where it sits along the sweep,
            // 7 how grown it is.
            let along = match dir {
                Some(Dir::Left) => "1-ld(3)/W".to_string(),
                Some(Dir::Right) => "ld(3)/W".to_string(),
                Some(Dir::Up) => "1-ld(4)/H".to_string(),
                Some(Dir::Down) => "ld(4)/H".to_string(),
                None => "hypot(ld(3)-W/2,ld(4)-H/2)/hypot(W/2,H/2)".to_string(),
            };
            let c = format!("{cell:.3}");
            let expr = format!(
                "{p};st(1,floor(Y/{c}));st(2,mod(ld(1),2)*{c}/2);st(3,(floor((X-ld(2))/{c})+0.5)*{c}+ld(2));st(4,(ld(1)+0.5)*{c});\
                 st(6,{along});st(7,clip((ld(5)*(1+{spread})-ld(6))/{spread},0,1));if(lt(hypot(X-ld(3),Y-ld(4)),ld(7)*0.72*{c}),255,0)"
            );
            let mask = x.l("dm");
            format!(
                "color=c=black:s={mw}x{mh}:r={}/{}:d={:.6},format=gray,geq=lum='{expr}',scale={w}:{h}:flags=bicubic,format=gbrap[{mask}];\
                 [{a}][{b}][{mask}]maskedmerge",
                x.fps.0,
                x.fps.1,
                x.secs + 2.0,
            )
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn dot_transitions_build_a_small_checker_mask_for_every_direction() {
        for kind in ["fu-dots-left", "fu-dots-right", "fu-dots-up", "fu-dots-down", "fu-dots-out"] {
            assert!(crate::transitions::is_kind(kind) && is_fusion(kind), "{kind}");
            let g = graph(kind, "a", "b", (1080, 1920), (30, 1), 1.0).unwrap();
            // Worked out at a quarter size, rows shifted by half a dot, then mixed.
            assert!(g.contains("s=270x480") && g.contains("mod(ld(1),2)") && g.ends_with("[a][b][a_dm]maskedmerge"), "{g}");
        }
    }

    #[test]
    fn easings_start_at_0_end_at_1_and_meet_in_the_middle() {
        for e in [Ease::Sine, Ease::Quad, Ease::Cubic, Ease::Quart, Ease::Quint, Ease::Expo, Ease::Elastic, Ease::Bounce] {
            assert!(e.ease_in(0.0).abs() < 2e-3 && near(e.ease_in(1.0), 1.0), "{e:?}");
            assert!(near(e.ease_out(0.0), 0.0) && (e.ease_out(1.0) - 1.0).abs() < 2e-3, "{e:?}");
            let c = Curve::ease(e);
            assert!((c.at(0.5) - 0.5).abs() < 2e-3, "{e:?} in-out passes through the middle");
            assert!(c.at(0.25) < 0.25 + 1e-9, "{e:?} starts slowly");
        }
        assert!(near(Ease::Cubic.ease_in(0.5), 0.125));
        assert!(near(Curve::ease(Ease::Cubic).at(0.25), 0.0625));
        // Elastic out overshoots, which is the "wobble".
        let pop = Curve::new(Shape::Easing(None, Some(Ease::Elastic)));
        assert!((0..100).any(|i| pop.at(i as f64 / 100.0) > 1.05));
    }

    #[test]
    fn mirror_invert_scale_and_offset_follow_the_templates() {
        // Zoom In and Out: Size is 1 at both ends and 1.938 in the middle.
        let size = Curve::ease(Ease::Quad).mirror().scale(0.938, 1.0);
        assert!(near(size.at(0.0), 1.0) && near(size.at(0.5), 1.938) && near(size.at(1.0), 1.0));
        // Fall and Bounce: starts a frame and more above, lands at 1.
        let fall = Curve::new(Shape::Easing(None, Some(Ease::Bounce))).invert().scale(ASPECT, 0.0);
        assert!(near(fall.at(0.0), ASPECT) && near(fall.at(1.0), 0.0));
        // The first touch-down of a bounce ease out is at 1 / 2.75.
        assert!(fall.at(1.0 / 2.75).abs() < 1e-6);
    }

    #[test]
    fn custom_curves_pass_through_their_keys_and_hold_outside_them() {
        let hold = Curve::new(Shape::Custom(SLIDE_HOLD));
        assert!(near(hold.at(0.0), 0.0) && near(hold.at(1.0), 1.0));
        assert!((hold.at(0.259615765498118) - 0.3).abs() < 1e-4);
        // The hold: barely moves for half the transition.
        assert!((hold.at(0.5) - 0.31).abs() < 0.011);
        let cut = Curve::new(Shape::Custom(FLASH_CUT));
        assert!(near(cut.at(0.2), 0.0) && (cut.at(0.5) - 0.5).abs() < 1e-6 && near(cut.at(0.8), 1.0));
        let neg = Curve::new(Shape::Custom(FLASH_NEG)).mirror();
        assert!(near(neg.at(0.3), 0.0) && near(neg.at(0.5), 1.0) && (neg.at(0.45) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_baked_curve_matches_the_real_one() {
        // Evaluate the generated straight-line pieces by hand.
        let c = Curve::ease(Ease::Cubic);
        for i in 0..=200 {
            let t = i as f64 / 200.0;
            let k = ((t * STEPS as f64).floor() as usize).min(STEPS - 1);
            let (a, b) = (c.at(k as f64 / STEPS as f64), c.at((k + 1) as f64 / STEPS as f64));
            let baked = a + (t * STEPS as f64 - k as f64) * (b - a);
            assert!((baked - c.at(t)).abs() < 1e-3, "{t}");
        }
        assert!(c.expr().starts_with("if(lt(ld(0),0.500000),"));
    }

    #[test]
    fn every_look_is_one_well_formed_graph() {
        for (id, name, _) in LOOKS {
            let g = graph(id, "x0", "x1", (1920, 1080), (60, 1), 1.0).unwrap();
            assert_eq!(g.matches('(').count(), g.matches(')').count(), "{id}");
            assert_eq!(g.matches('\'').count() % 2, 0, "{id}");
            assert!(g.contains("[x0]") && g.contains("[x1]"), "{id} uses both pictures");
            assert!(!g.ends_with(']') && !g.ends_with(';'), "{id} leaves its result unlabelled");
            // Its own labels can't clash with another transition's.
            for (i, _) in g.match_indices('[') {
                let label: String = g[i + 1..].chars().take_while(|c| *c != ']').collect();
                assert!(label.starts_with("x0") || label == "x1", "{id}: [{label}]");
            }
            assert_eq!(kind_for_template(name), Some(*id));
            assert!(is_fusion(id));
            assert!(crate::transitions::is_kind(id), "{id} is missing from transitions::KINDS");
            assert_eq!(crate::transitions::name_of(id), *name);
        }
        assert!(graph("wipeleft", "a", "b", (1920, 1080), (60, 1), 1.0).is_none());
        assert!(!is_fusion("fade"));
        assert_eq!(kind_for_template("Templates/Edit/Transitions/Slide Right"), Some("fu-slide-right"));
        assert_eq!(kind_for_template("Shatter"), None);
    }

    #[test]
    fn a_slide_moves_one_whole_frame_and_a_fall_starts_above_it() {
        let g = graph("fu-slide-right", "x0", "x1", (1920, 1080), (60, 1), 0.5).unwrap();
        // The window starts a frame along and comes back, over the half second.
        assert!(g.contains("crop=1920:1080:x='st(0,clip(t/0.500000,0,1));1920-1920.000*("), "{g}");
        assert!(g.contains("hflip") && g.contains("maskedmerge"));
        // Slide Up's distance is 0.562 of the width, which is one height on 16:9.
        let up = graph("fu-slide-up", "x0", "x1", (1920, 1080), (60, 1), 1.0).unwrap();
        assert!(up.contains("y='st(0,clip(t/1.000000,0,1));1079.040*("), "{up}");
        let fall = graph("fu-fall-bounce", "x0", "x1", (1920, 1080), (60, 1), 1.0).unwrap();
        assert!(fall.contains("y='st(0,clip(t/1.000000,0,1));-1080*("), "{fall}");
    }
}
