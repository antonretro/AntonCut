//! The Edit page's Inspector (Transform, Cropping, Composite, Dynamic Zoom,
//! ResolveFX) on a clip, turned into a RetroCut [`Transform`].
//!
//! In `EffectFiltersBA` each Inspector section is one effect:
//!
//! | effect | section | parameters (id: meaning) |
//! |---|---|---|
//! | 4 | Transform | 42/43 zoom X/Y (1 = fit), 40 position X as a share of the frame width, 41 position Y as a share of the height, up is positive. Unset slots are defaults. |
//! | 6 | Cropping | 54 left, 55 right (shares of the frame width), 56 top, 57 bottom (shares of the height) |
//! | 2 | Composite | mode and opacity. Every slot was empty (Normal, 100%) in the projects looked at. |
//! | 118 | Dynamic Zoom | keyframed start/end (field 10), not decoded |
//! | 50 | ResolveFX plug-in | `com.blackmagicdesign.resolvefx.<name>` |
//!
//! Parameters with keyframes carry field 10 instead of a value (3).

use crate::blob::Effect;
use retrocut_core::motion::Transform;

/// The clip's Transform and anything that couldn't be carried over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inspector {
    pub t: Transform,
    /// Notes for the import report (what isn't drawn the same).
    pub close: Vec<String>,
    pub skipped: Vec<String>,
}

/// Size of a `src` picture fitted inside `frame` (as Resolve's default
/// "scale to fit" and RetroCut both do).
fn fit(src: (u32, u32), frame: (u32, u32)) -> (f32, f32) {
    let (fw, fh) = (frame.0 as f32, frame.1 as f32);
    if src.0 == 0 || src.1 == 0 {
        return (fw, fh);
    }
    let k = (fw / src.0 as f32).min(fh / src.1 as f32);
    (src.0 as f32 * k, src.1 as f32 * k)
}

/// Reads the Inspector effects of a clip whose source picture is `src`
/// pixels, on a timeline of `frame` pixels.
pub fn read(effects: &[Effect], src: (u32, u32), frame: (u32, u32)) -> Inspector {
    let mut out = Inspector::default();
    let (pw, ph) = fit(src, frame);
    let (fw, fh) = (frame.0 as f32, frame.1 as f32);
    let mut crop = [0.0f32; 4];
    for e in effects {
        let num = |id: u64| e.numbers.get(&id).map(|v| *v as f32);
        match e.kind {
            4 => {
                let (zx, zy) = (num(42).unwrap_or(1.0), num(43).unwrap_or(num(42).unwrap_or(1.0)));
                out.t.scale = (zx + zy) / 2.0;
                if (zx - zy).abs() > 0.005 {
                    out.close.push(format!("zoom X {zx:.2} and Y {zy:.2} differ: drawn at {:.2} both ways", out.t.scale));
                }
                out.t.pos = [num(40).unwrap_or(0.0), -num(41).unwrap_or(0.0)];
                let other: Vec<u64> = e.numbers.iter().filter(|(k, v)| !matches!(k, 40..=43) && !(**k == 52 && v.abs() < 1e-6)).map(|(k, _)| *k).collect();
                if !other.is_empty() {
                    out.skipped.push(format!("Inspector transform setting(s) {other:?} (rotation, anchor, pitch/yaw or flip)"));
                }
            }
            6 => {
                // Resolve measures crops on the frame; RetroCut on the picture.
                crop = [num(54).unwrap_or(0.0) * fw / pw, num(56).unwrap_or(0.0) * fh / ph, num(55).unwrap_or(0.0) * fw / pw, num(57).unwrap_or(0.0) * fh / ph];
                crop = crop.map(|c| c.clamp(0.0, 0.99));
                if e.numbers.keys().any(|k| !matches!(k, 54..=57)) {
                    out.close.push("crop softness or \"Retain Image Position\" is not drawn".into());
                }
            }
            2 if !e.numbers.is_empty() || !e.raw.is_empty() => {
                out.skipped.push("composite mode or opacity from the Inspector".into());
            }
            118 => out.skipped.push("Dynamic Zoom (Ken Burns move)".into()),
            50 => {
                let name = match e.plugin.as_deref() {
                    Some("dropshadow") => "Drop Shadow".to_string(),
                    Some("gaussianblur") => "Gaussian Blur".to_string(),
                    Some("ofx3dkeyer") => "3D Keyer (green screen): the green is not keyed out".to_string(),
                    Some(p) => format!("ResolveFX \"{p}\""),
                    None => "a ResolveFX effect".to_string(),
                };
                out.skipped.push(name);
            }
            _ => {}
        }
        if matches!(e.kind, 2 | 4 | 6) && !e.animated.is_empty() {
            out.skipped.push(format!("keyframes on Inspector setting(s) {:?} (the first value is used)", e.animated));
        }
    }
    if crop.iter().any(|c| *c > 0.0) {
        out.t.crop = crop;
        // Resolve leaves the rest of the picture where it was; RetroCut
        // centres what is left, so move it back. (Seen in the 3DS eShop edit:
        // a 400×480 capture cropped to its top screen, zoomed 1.78 and moved
        // down 482 px, which only fills the frame if the crop stays put.)
        let s = out.t.scale;
        out.t.pos[0] += (crop[0] - crop[2]) / 2.0 * pw * s / fw;
        out.t.pos[1] += (crop[1] - crop[3]) / 2.0 * ph * s / fh;
    }
    out
}

/// `inner` seen through `outer` (a clip inside a compound clip that has
/// its own Inspector move). Crops on the compound clip are not combined.
pub fn compose(outer: &Transform, inner: &Transform) -> Transform {
    Transform {
        pos: [outer.pos[0] + inner.pos[0] * outer.scale, outer.pos[1] + inner.pos[1] * outer.scale],
        scale: outer.scale * inner.scale,
        rotation: outer.rotation + inner.rotation,
        opacity: outer.opacity * inner.opacity,
        crop: inner.crop,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn fx(kind: u64, nums: &[(u64, f64)]) -> Effect {
        Effect { kind, numbers: nums.iter().copied().collect::<BTreeMap<_, _>>(), ..Effect::default() }
    }

    #[test]
    fn subscribe_button_moves_right_and_down() {
        // Resolve: zoom 0.65, position X +430 px, Y -354 px on 1920×1080.
        let i = read(&[fx(4, &[(42, 0.65), (43, 0.65), (40, 0.2239583), (41, -0.3277778)])], (1920, 1080), (1920, 1080));
        assert!((i.t.scale - 0.65).abs() < 1e-4);
        assert!((i.t.pos[0] - 0.2239583).abs() < 1e-4 && (i.t.pos[1] - 0.3277778).abs() < 1e-4);
        assert!(i.close.is_empty() && i.skipped.is_empty());
    }

    #[test]
    fn crop_keeps_the_rest_of_the_picture_in_place() {
        // The 3DS eShop edit: a 400×480 capture (fitted 900×1080) cropped to
        // its top screen, zoomed 1.78 and moved down 482 px fills the frame.
        let i = read(&[fx(4, &[(42, 1.78), (43, 1.78), (41, -0.4462963)]), fx(6, &[(57, 0.5009264)])], (400, 480), (1920, 1080));
        assert!((i.t.crop[3] - 0.5009264).abs() < 1e-4);
        assert!(i.t.pos[1].abs() < 0.002, "{:?}", i.t.pos);
        // On a 4:3 picture (fitted to 1440 wide), 240 px off the left is a sixth of it.
        let j = read(&[fx(6, &[(54, 0.125)])], (640, 480), (1920, 1080));
        assert!((j.t.crop[0] - 240.0 / 1440.0).abs() < 1e-4);
    }

    #[test]
    fn compound_moves_combine() {
        let outer = Transform { pos: [0.1, 0.0], scale: 0.5, ..Transform::default() };
        let inner = Transform { pos: [0.2, 0.2], scale: 0.5, ..Transform::default() };
        let c = compose(&outer, &inner);
        assert_eq!(c.scale, 0.25);
        assert!((c.pos[0] - 0.2).abs() < 1e-6 && (c.pos[1] - 0.1).abs() < 1e-6);
    }
}
