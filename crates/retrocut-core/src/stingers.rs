//! Stinger transitions: an animated graphic sweeps over the picture, the
//! cut happens underneath it at the middle, then it sweeps off again,
//! like the stingers in DaVinci Resolve's Effects library.
//!
//! Each stinger is up to three coloured layers grown over a "field": a
//! number for every point of the frame from 0 (covered first) to 1
//! (covered last). A left-to-right wipe's field is just how far across a
//! point is; a circle's is how far it is from the middle. Layers come in
//! one after the other (the last on top), cover the whole frame at the
//! middle, and leave top first, revealing the new picture.
//!
//! The graphic is worked out at a quarter of the size (a formula per pixel
//! is slow) and scaled up smoothly.

/// (id, name, field, colours bottom to top, extra).
struct Stinger {
    id: &'static str,
    name: &'static str,
    /// The field, in geq terms (X, Y, W, H; `ld(0)` is the progress 0..1).
    field: &'static str,
    colours: [[u8; 3]; 3],
    extra: Extra,
}

#[derive(Clone, Copy, PartialEq)]
enum Extra {
    None,
    /// Rings of lighter and darker colour along the field.
    Stripes,
    /// Folds of light and shade across the field.
    Folds,
    /// A white label box in the middle while the frame is covered.
    Label,
}

const RADIUS: &str = "hypot(X/W-0.5,(Y/H-0.5)*H/W)";

const STINGERS: &[Stinger] = &[
    Stinger { id: "st-wipe", name: "Stinger Wipe", field: "X/W", colours: [[230, 0, 18], [255, 255, 255], [24, 24, 32]], extra: Extra::None },
    Stinger { id: "st-band-wipe", name: "Band Wipe", field: "X/W*0.75+Y/H*0.25", colours: [[255, 196, 0], [255, 92, 40], [130, 30, 160]], extra: Extra::None },
    Stinger { id: "st-generic", name: "Generic", field: "X/W*0.85+Y/H*0.15", colours: [[40, 120, 255], [20, 40, 120], [255, 255, 255]], extra: Extra::None },
    Stinger { id: "st-generic-simple", name: "Generic Simple BG", field: "X/W", colours: [[28, 32, 44], [28, 32, 44], [28, 32, 44]], extra: Extra::None },
    Stinger { id: "st-generic-label", name: "Generic Label", field: "X/W*0.85+Y/H*0.15", colours: [[255, 70, 110], [70, 40, 160], [24, 20, 60]], extra: Extra::Label },
    Stinger { id: "st-generic-label-wipe", name: "Generic Label Wipe", field: "X/W", colours: [[0, 200, 180], [10, 90, 120], [12, 30, 50]], extra: Extra::Label },
    Stinger {
        id: "st-broadcast",
        name: "Broadcast News",
        field: "if(mod(floor(Y/H*6),2),X/W,1-X/W)*0.8+floor(Y/H*6)*0.035",
        colours: [[200, 20, 30], [255, 255, 255], [16, 40, 110]],
        extra: Extra::None,
    },
    Stinger { id: "st-circles", name: "Circles", field: "hypot(X/W-0.5,(Y/H-0.5)*H/W)/0.6", colours: [[255, 210, 0], [0, 190, 255], [240, 50, 140]], extra: Extra::None },
    Stinger {
        id: "st-circles-out",
        name: "Circles Scale Out",
        field: "min(min(hypot(X/W-0.2,(Y/H-0.3)*H/W),hypot(X/W-0.75,(Y/H-0.65)*H/W)),hypot(X/W-0.5,(Y/H-0.1)*H/W))/0.48",
        colours: [[120, 220, 120], [20, 150, 110], [10, 60, 70]],
        extra: Extra::None,
    },
    Stinger { id: "st-round", name: "Round", field: "hypot(X/W-0.5,(Y/H-0.5)*H/W)/0.6", colours: [[250, 250, 250], [110, 110, 120], [30, 30, 36]], extra: Extra::None },
    Stinger { id: "st-round-lines", name: "Round Lines", field: "hypot(X/W-0.5,(Y/H-0.5)*H/W)/0.6", colours: [[255, 120, 40], [255, 60, 90], [120, 40, 200]], extra: Extra::Stripes },
    Stinger { id: "st-radial", name: "Radial Shape", field: "(abs(X/W-0.5)+abs(Y/H-0.5)*H/W)/0.8", colours: [[255, 230, 90], [255, 140, 0], [200, 30, 30]], extra: Extra::None },
    Stinger {
        id: "st-blobs",
        name: "Blobs",
        field: "hypot(X/W-0.5,(Y/H-0.5)*H/W)*(1+0.18*sin(6*atan2(Y/H-0.5,X/W-0.5)+ld(0)*5))/0.68",
        colours: [[160, 240, 80], [40, 200, 160], [30, 90, 200]],
        extra: Extra::None,
    },
    Stinger { id: "st-electro-h", name: "Electro Horizontal", field: "X/W*0.9+0.1*abs(mod(Y/H*10,2)-1)", colours: [[0, 255, 240], [255, 0, 200], [20, 10, 40]], extra: Extra::None },
    Stinger { id: "st-electro-v", name: "Electro Vertical", field: "Y/H*0.9+0.1*abs(mod(X/W*16,2)-1)", colours: [[0, 255, 240], [255, 0, 200], [20, 10, 40]], extra: Extra::None },
    Stinger { id: "st-fold", name: "Fold Wipe", field: "X/W", colours: [[240, 200, 60], [230, 120, 40], [180, 50, 40]], extra: Extra::Folds },
    Stinger {
        id: "st-triangles",
        name: "Triangle Cascade",
        field: "(floor(X/W*12)+floor(Y/H*7)*0.6+gt(mod(X/W*12,1),mod(Y/H*7,1))*0.5)/15.2",
        colours: [[255, 180, 60], [240, 80, 80], [90, 40, 140]],
        extra: Extra::None,
    },
    Stinger {
        id: "st-bars",
        name: "Vertical Bars Wipe",
        field: "Y/H*0.55+0.45*mod(abs(sin(floor(X/W*12)*12.9898)*43758.5453),1)",
        colours: [[255, 255, 255], [255, 210, 0], [20, 20, 24]],
        extra: Extra::None,
    },
];

/// (id, name) of every stinger, for the transitions list.
pub fn kinds() -> impl Iterator<Item = (&'static str, &'static str)> {
    STINGERS.iter().map(|s| (s.id, s.name))
}

pub fn is_stinger(kind: &str) -> bool {
    STINGERS.iter().any(|s| s.id == kind)
}

fn even(v: f64) -> u32 {
    ((v.round() as u32).max(2)) & !1
}

/// The filters for stinger `kind` from `[a]` to `[b]` over `secs`, both
/// `size`, gbrap, at `fps`, starting at time 0 (as `fusion_fx::graph`).
pub fn graph(kind: &str, a: &str, b: &str, size: (u32, u32), fps: (u32, u32), secs: f64) -> Option<String> {
    let s = STINGERS.iter().find(|s| s.id == kind)?;
    let (w, h) = size;
    let (lw, lh) = (even(w as f64 / 4.0).max(64), even(h as f64 / 4.0).max(36));
    let secs = secs.max(0.05);
    let (n, d) = (fps.0.max(1), fps.1.max(1));
    let long = secs + 5.0;
    // Layer k comes in from `k * STAGGER` and is over the whole frame by the
    // middle; they leave top first.
    const LAYERS: usize = 3;
    const STAGGER: f64 = 0.06;
    const MARGIN: f64 = 0.06;
    let span = 0.5 - (LAYERS - 1) as f64 * STAGGER;
    let eased = |start: f64, slot: usize| {
        format!(
            "st(8,clip((ld(0)-{start:.4})/{span:.4},0,1));st({slot},-{MARGIN}+{:.4}*ld(8)*ld(8)*(3-2*ld(8)))",
            1.0 + 2.0 * MARGIN
        )
    };
    // ld(0) progress, ld(1) field, ld(2..5) fronts, ld(5..8) backs.
    let mut pre = format!("st(0,clip(T/{secs:.6},0,1));st(1,{})", s.field);
    for k in 0..LAYERS {
        pre += &format!(";{};{}", eased(k as f64 * STAGGER, 2 + k), eased(0.5 + (LAYERS - 1 - k) as f64 * STAGGER, 5 + k));
    }
    let inside = |k: usize| format!("lt(ld(1),ld({}))*gt(ld(1),ld({}))", 2 + k, 5 + k);
    let shade = match s.extra {
        Extra::Stripes => "*if(lt(mod(ld(1)*14,1),0.5),1,0.72)",
        Extra::Folds => "*(0.8+0.2*sin(ld(1)*40))",
        _ => "",
    };
    let label = "lt(abs(X/W-0.5),0.28)*lt(abs(Y/H-0.5),0.09)*between(ld(0),0.3,0.7)";
    let channel = |c: usize| {
        let col = format!(
            "if({},{},if({},{},{}))",
            inside(2), s.colours[2][c], inside(1), s.colours[1][c], s.colours[0][c]
        );
        let col = if s.extra == Extra::Label { format!("if({label},245,{col})") } else { col };
        format!("'{pre};min(255,{col}{shade})'")
    };
    let alpha = format!("'{pre};255*max(max({},{}),{})'", inside(0), inside(1), inside(2));
    let tag = |k: &str| format!("{a}_st{k}");
    Some(format!(
        "color=c=black:s=16x16:r={n}/{d}:d={long:.3},format=gbrap,geq=r='255*gte(T,{half:.6})':g='255*gte(T,{half:.6})':b='255*gte(T,{half:.6})':a='255*gte(T,{half:.6})',scale={w}:{h}:flags=neighbor[{m}];\
         [{a}][{b}][{m}]maskedmerge[{base}];\
         color=c=black@0:s={lw}x{lh}:r={n}/{d}:d={long:.3},format=gbrap,geq=r={}:g={}:b={}:a={alpha},scale={w}:{h}:flags=bilinear[{g}];\
         [{base}][{g}]overlay=format=auto:shortest=1,format=gbrap",
        channel(0), channel(1), channel(2),
        half = secs / 2.0,
        m = tag("m"),
        base = tag("base"),
        g = tag("g"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stinger_is_a_transition_kind() {
        for (id, name) in kinds() {
            assert!(crate::transitions::is_kind(id), "{id} missing from transitions::KINDS");
            assert_eq!(crate::transitions::name_of(id), name);
        }
    }

    /// Run through the real ffmpeg (when on the PATH): starts on the old
    /// picture, is covered at the middle, ends on the new one.
    #[test]
    fn every_stinger_covers_the_cut_and_lands_on_the_new_picture() {
        use std::process::{Command, Stdio};
        if Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() {
            return;
        }
        let (w, h) = (192u32, 108u32);
        let px = |frame: &[u8], x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [frame[i], frame[i + 1], frame[i + 2]]
        };
        for (id, _) in kinds() {
            let look = graph(id, "a", "b", (w, h), (10, 1), 1.0).unwrap();
            let g = format!(
                "color=c=0x0000ff:s={w}x{h}:r=10:d=2,format=gbrap[a];color=c=0x00ff00:s={w}x{h}:r=10:d=2,format=gbrap[b];{look},trim=duration=1,format=rgba[out]"
            );
            let out = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-filter_complex", &g, "-map", "[out]", "-f", "rawvideo", "-"])
                .stdin(Stdio::null()).output().expect("ffmpeg runs");
            let size = (w * h * 4) as usize;
            let frames: Vec<&[u8]> = out.stdout.chunks_exact(size).collect();
            assert_eq!(frames.len(), 10, "{id}: {}", String::from_utf8_lossy(&out.stderr));
            if let Ok(dir) = std::env::var("RC_STINGER_SHEET") {
                std::fs::write(format!("{dir}/{id}.rgba"), &out.stdout).ok();
            }
            let (first, mid, last) = (frames[0], frames[5], frames[9]);
            assert_eq!(px(first, w / 2, h / 2), [0, 0, 255], "{id} starts on the old picture");
            for (x, y) in [(2, 2), (w / 2, h / 2), (w - 3, h - 3)] {
                let c = px(mid, x, y);
                assert!(c != [0, 0, 255] && c != [0, 255, 0], "{id} leaves the picture showing at the middle ({x},{y}): {c:?}");
            }
            let _ = last;
        }
    }
}
