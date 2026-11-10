//! The Edit page's Inspector (Transform, Cropping, Composite, Dynamic Zoom,
//! ResolveFX) on a clip, turned into a RetroCut [`Transform`].
//!
//! In `EffectFiltersBA` each Inspector section is one effect with a fixed
//! list of slots (an empty slot = the default). Ids were found by scanning
//! every project in Anthony's Resolve database:
//!
//! | effect | section | slot order: id = meaning |
//! |---|---|---|
//! | 4 | Transform | 42 zoom X, 43 zoom Y (1 = fit; each can be set alone), 44 zoom link (no effect on the picture), 40 position X (share of frame width), 41 position Y (share of height, up is positive), 47 rotation angle (degrees, anticlockwise), 48, 49, 45, 46 (anchor point and pitch/yaw: only in two projects, never verified, so reported), two slots never used (flips). 52 belongs to Text titles. |
//! | 6 | Cropping | 54 left, 55 right (shares of frame width), 56 top, 57 bottom (shares of height), a softness slot never used, 151 "Retain Image Position" (int, 1 = on) |
//! | 2 | Composite | slot 1 = id 1, opacity in percent; slot 0 (composite mode) never used |
//! | 118 | Dynamic Zoom | 59 (int, only on clips where it was switched on), 60 position and 61 size, both keyframed. 60/61 are stored on hundreds of clips with the default 0.8 to 1.0 move. |
//! | 50 | ResolveFX plug-in | `com.blackmagicdesign.resolvefx.<name>` |
//!
//! Parameters with keyframes carry field 10 instead of a value (field 3).

use crate::blob::{Effect, Key};
use retrocut_core::motion::{Ease, Transform};
use std::collections::{BTreeMap, BTreeSet};

/// The clip's Transform and anything that couldn't be carried over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inspector {
    pub t: Transform,
    /// Keyframes: (source frame, the whole transform there, the curve to the
    /// next one). Source frames count like a clip's `In`.
    pub keys: Vec<(f64, Transform, Ease)>,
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

/// A setting's value at a source frame, from its keyframes (straight lines
/// between them, held before the first and after the last).
fn at(keys: &[Key], f: f64) -> f64 {
    let Some(first) = keys.first() else { return 0.0 };
    if f <= first.frame {
        return first.value;
    }
    for w in keys.windows(2) {
        if f <= w[1].frame {
            let k = if w[1].frame > w[0].frame { (f - w[0].frame) / (w[1].frame - w[0].frame) } else { 1.0 };
            return w[0].value + (w[1].value - w[0].value) * k;
        }
    }
    keys.last().map_or(0.0, |k| k.value)
}

/// The transform for one set of settings; `get(effect, id)` gives each value.
fn transform(get: &dyn Fn(u64, u64) -> Option<f32>, pw: f32, ph: f32, fw: f32, fh: f32) -> Transform {
    let mut t = Transform::default();
    let (zx, zy) = (get(4, 42).unwrap_or(1.0), get(4, 43).unwrap_or(1.0));
    t.scale = zx;
    t.stretch = zy / zx.max(1e-4);
    t.pos = [get(4, 40).unwrap_or(0.0), -get(4, 41).unwrap_or(0.0)];
    // Resolve turns anticlockwise for a positive angle; RetroCut clockwise.
    t.rotation = -get(4, 47).unwrap_or(0.0);
    if let Some(o) = get(2, 1) {
        t.opacity = (o / 100.0).clamp(0.0, 1.0);
    }
    // Resolve measures crops on the frame; RetroCut on the picture.
    let c = |id| get(6, id).unwrap_or(0.0);
    let crop = [c(54) * fw / pw, c(56) * fh / ph, c(55) * fw / pw, c(57) * fh / ph].map(|c| c.clamp(0.0, 0.99));
    if crop.iter().any(|c| *c > 0.0) {
        t.crop = crop;
        // Resolve leaves the rest of the picture where it was; RetroCut
        // centres what is left, so move it back. (Seen in the 3DS eShop edit:
        // a 400×480 capture cropped to its top screen, zoomed 1.78 and moved
        // down 482 px, which only fills the frame if the crop stays put.)
        t.pos[0] += (crop[0] - crop[2]) / 2.0 * pw * t.scale / fw;
        t.pos[1] += (crop[1] - crop[3]) / 2.0 * ph * t.scale * t.stretch / fh;
    }
    t
}

/// Reads the Inspector effects of a clip whose source picture is `src`
/// pixels, on a timeline of `frame` pixels.
pub fn read(effects: &[Effect], src: (u32, u32), frame: (u32, u32)) -> Inspector {
    let mut out = Inspector::default();
    let (pw, ph) = fit(src, frame);
    let (fw, fh) = (frame.0 as f32, frame.1 as f32);
    let mut fixed: BTreeMap<(u64, u64), f32> = BTreeMap::new();
    let mut keyed: BTreeMap<(u64, u64), Vec<Key>> = BTreeMap::new();
    for e in effects {
        if matches!(e.kind, 2 | 4 | 6) {
            for (id, v) in &e.numbers {
                fixed.insert((e.kind, *id), *v as f32);
            }
            for (id, k) in &e.keys {
                keyed.insert((e.kind, *id), k.clone());
            }
            let lost: Vec<u64> = e.animated.iter().filter(|id| !e.keys.contains_key(id)).copied().collect();
            if !lost.is_empty() {
                out.skipped.push(format!("keyframes on Inspector setting(s) {lost:?} in a layout not understood (left at the default)"));
            }
        }
        // A setting that is really in use: a non-zero number, other data, or
        // keyframes with a non-zero value.
        let used = |id: &u64| {
            e.numbers.get(id).is_some_and(|v| v.abs() > 1e-6) || (e.raw.contains_key(id) && !e.numbers.contains_key(id)) || e.keys.get(id).is_some_and(|ks| ks.iter().any(|k| k.value.abs() > 1e-6))
        };
        let ids: BTreeSet<u64> = e.numbers.keys().chain(e.raw.keys()).chain(e.keys.keys()).filter(|k| **k < 1000).copied().collect();
        match e.kind {
            4 => {
                let other: Vec<u64> = ids.iter().filter(|k| !matches!(k, 40..=44 | 47 | 52) && used(k)).copied().collect();
                if !other.is_empty() {
                    out.skipped.push(format!("Inspector anchor point / pitch / yaw (setting ids {other:?})"));
                }
            }
            6 => {
                if e.numbers.get(&151).is_some_and(|v| *v > 0.5) && ids.iter().any(|k| matches!(k, 54..=57)) {
                    out.close.push("crop has \"Retain Image Position\" on; drawn as with it off (not checked against Resolve)".into());
                }
                let other: Vec<u64> = ids.iter().filter(|k| !matches!(k, 54..=57 | 151) && used(k)).copied().collect();
                if !other.is_empty() {
                    out.skipped.push(format!("crop softness (setting ids {other:?})"));
                }
            }
            2 => {
                let other: Vec<u64> = ids.iter().filter(|k| **k != 1 && used(k)).copied().collect();
                if !other.is_empty() {
                    out.skipped.push(format!("composite mode (setting ids {other:?}); drawn as Normal"));
                }
            }
            118 if e.numbers.contains_key(&59) => out.skipped.push("Dynamic Zoom (Ken Burns move)".into()),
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
    }
    let first = |e: u64, id: u64| keyed.get(&(e, id)).and_then(|k| k.first()).map(|k| k.value as f32).or(fixed.get(&(e, id)).copied());
    out.t = transform(&first, pw, ph, fw, fh);
    // Keyframes: the whole transform at every frame any setting has a key.
    let mut frames: Vec<f64> = keyed.values().flatten().map(|k| k.frame).collect();
    frames.sort_by(f64::total_cmp);
    frames.dedup();
    if frames.len() > 1 {
        // A key with curve handles leaves (and arrives) gently: the curve from
        // one key to the next eases at whichever ends are smooth.
        let smooth = |f: f64| keyed.values().flatten().any(|k| k.frame == f && k.smooth);
        for (i, f) in frames.iter().enumerate() {
            let get = |e: u64, id: u64| keyed.get(&(e, id)).map(|k| at(k, *f) as f32).or(fixed.get(&(e, id)).copied());
            let t = transform(&get, pw, ph, fw, fh);
            let next = frames.get(i + 1).is_some_and(|n| smooth(*n));
            let ease = match (smooth(*f), next) {
                (true, true) => Ease::EaseInOut,
                (true, false) => Ease::EaseIn,
                (false, true) => Ease::EaseOut,
                (false, false) => Ease::Linear,
            };
            out.keys.push((*f, t, ease));
        }
        if out.keys.iter().any(|k| k.2 != Ease::Linear) {
            out.close.push("curved Inspector keyframes are drawn with RetroCut's standard ease (the handle lengths aren't read)".into());
        }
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
        stretch: outer.stretch * inner.stretch,
        flip: [outer.flip[0] != inner.flip[0], outer.flip[1] != inner.flip[1]],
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
        assert!((i.t.scale - 0.65).abs() < 1e-4 && (i.t.stretch - 1.0).abs() < 1e-4);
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
    fn every_inspector_setting_found_comes_across() {
        // Unlinked zoom, a 90° turn, 52% opacity, and Y zoom set alone.
        let i = read(&[fx(4, &[(42, 0.84), (43, 0.89), (47, 90.0)]), fx(2, &[(1, 51.91)])], (1920, 1080), (1920, 1080));
        assert!((i.t.scale - 0.84).abs() < 1e-4 && (i.t.scale * i.t.stretch - 0.89).abs() < 1e-4);
        assert_eq!(i.t.rotation, -90.0);
        assert!((i.t.opacity - 0.5191).abs() < 1e-4);
        assert!(i.skipped.is_empty() && i.close.is_empty(), "{i:?}");
        let y = read(&[fx(4, &[(43, 1.5)])], (1920, 1080), (1920, 1080));
        assert_eq!((y.t.scale, y.t.stretch), (1.0, 1.5));
        // Anchor/pitch/yaw are listed, not guessed.
        let a = read(&[fx(4, &[(45, -0.031), (46, 0.235)])], (1920, 1080), (1920, 1080));
        assert_eq!(a.skipped.len(), 1);
    }

    #[test]
    fn keyframes_become_whole_transforms() {
        use crate::blob::Key;
        // PaintraShort: zoom 14.04 held, then out to 1.71 (smooth end) while
        // position X goes to the middle; zoom Y has the same keys.
        let k = |frame: f64, value: f64, smooth: bool| Key { frame, value, smooth };
        let zoom = vec![k(15817.0, 14.04, false), k(15858.0, 14.04, false), k(15862.0, 1.71, true)];
        let mut e = fx(4, &[]);
        e.keys.insert(42, zoom.clone());
        e.keys.insert(43, zoom);
        e.keys.insert(40, vec![k(15817.0, 0.9167, false), k(15862.0, 0.0, false)]);
        let i = read(&[e], (1920, 1080), (1080, 1920));
        assert_eq!(i.keys.iter().map(|k| k.0).collect::<Vec<_>>(), [15817.0, 15858.0, 15862.0]);
        assert!((i.t.scale - 14.04).abs() < 1e-3);
        // Position is a straight line across all three keys.
        assert!((i.keys[1].1.pos[0] - 0.9167 * 4.0 / 45.0).abs() < 1e-3, "{:?}", i.keys[1]);
        assert_eq!(i.keys[1].2, Ease::EaseOut);
        assert!((i.keys[2].1.scale - 1.71).abs() < 1e-3 && (i.keys[2].1.stretch - 1.0).abs() < 1e-4);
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
