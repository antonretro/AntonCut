//! ResolveFX plug-ins on a clip (effect 50) turned into AntonCut effects.
//!
//! A plug-in's record (parameter 109) names it
//! (`com.blackmagicdesign.resolvefx.<name>`) and then lists the settings
//! that were touched as `{5: {1: name, 2: value}}`, where the value is
//! `{2: f64}`, `{3: int}` or `{7: {1: f32 r, 2: f32 g, 3: f32 b}}` for a
//! colour. Untouched settings are not stored. Names seen across all of
//! Anthony's projects:
//!
//! - Drop Shadow: `shadowStrength`, `shadowAngle` (degrees), `ShadowDistance`
//!   (stored on almost every one, nearly always 0), `shadowBlur`,
//!   `shadowColor`, `isLegacyComp`.
//! - Gaussian Blur: `HStrength`, `VStrength` (0..1, often 1).
//!
//! What a missing setting means (its default) and how Resolve's units turn
//! into pixels are not stored anywhere; the guesses are in [`SHADOW_GUESS`]
//! and [`BLUR_GUESS`] and the import report says so.

use crate::blob::{proto, Effect, Pv};
use retrocut_core::effects::Effect as Fx;
use std::collections::BTreeMap;

/// A plug-in setting's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Num(f64),
    Colour([f32; 3]),
}

/// The settings stored in a plug-in record, by name.
pub fn settings(record: &[u8]) -> BTreeMap<String, Val> {
    let mut out = BTreeMap::new();
    for (f, v) in proto(record).unwrap_or_default() {
        let (5, Pv::Bytes(kv)) = (f, v) else { continue };
        let Some(kv) = proto(kv) else { continue };
        let name = kv.iter().find_map(|(f, v)| match (f, v) { (1, Pv::Bytes(n)) => std::str::from_utf8(n).ok(), _ => None });
        let value = kv.iter().find_map(|(f, v)| match (f, v) { (2, Pv::Bytes(b)) => Some(*b), _ => None });
        let (Some(name), Some(value)) = (name, value) else { continue };
        let val = match proto(value).as_deref() {
            Some([(2, Pv::Fixed64(d))]) => Val::Num(f64::from_le_bytes(*d)),
            Some([(1 | 3 | 4, Pv::Varint(x))]) => Val::Num(*x as i64 as f64),
            Some([(7, Pv::Bytes(c))]) => {
                let mut rgb = [0.0f32; 3];
                for (f, v) in proto(c).unwrap_or_default() {
                    if let (1..=3, Pv::Fixed32(x)) = (f, v) {
                        rgb[f as usize - 1] = f32::from_le_bytes(x);
                    }
                }
                Val::Colour(rgb)
            }
            _ => continue,
        };
        out.insert(name.to_string(), val);
    }
    out
}

/// Drop Shadow defaults used when a setting isn't stored: strength 0.5,
/// angle 90°, distance 0, blur 0.5 (guesses; the values most often stored
/// are 90°, 0 and 0.5, which look like Resolve writing its defaults).
pub const SHADOW_GUESS: &str = "Drop Shadow: settings Resolve didn't store are taken as strength 0.5, angle 90°, distance 0, blur 0.5, and blur 1 is drawn as AntonCut softness 1 (not checked against a Resolve render)";
/// Gaussian Blur: a missing strength is taken as 0.5, and strength maps
/// straight onto AntonCut's amount (1 = AntonCut's strongest blur).
pub const BLUR_GUESS: &str = "Gaussian Blur: strength 1 drawn as AntonCut's strongest blur, an unset strength as 0.5 (not checked against a Resolve render)";

/// The AntonCut effects for a clip's ResolveFX plug-ins, in order, with
/// notes for the report. `frame` is the timeline's size.
pub fn read(effects: &[Effect], frame: (u32, u32)) -> (Vec<Fx>, Vec<String>) {
    let mut out = Vec::new();
    let mut notes = Vec::new();
    let short = frame.0.min(frame.1).max(1) as f64;
    for e in effects.iter().filter(|e| e.kind == 50) {
        let s = e.raw.get(&109).map(|r| settings(r)).unwrap_or_default();
        let num = |k: &str, d: f64| match s.get(k) {
            Some(Val::Num(n)) if n.is_finite() => *n,
            _ => d,
        };
        match e.plugin.as_deref() {
            Some("gaussianblur") => {
                let (h, v) = (num("HStrength", 0.5), num("VStrength", 0.5));
                if h <= 0.0 && v <= 0.0 {
                    continue;
                }
                let mut fx = Fx::new("blur");
                fx.amount = ((h + v) / 2.0).clamp(0.0, 1.0) as f32;
                if (h - v).abs() > 0.01 {
                    notes.push("Gaussian Blur with different across and up-down strengths: drawn even".into());
                }
                notes.push(BLUR_GUESS.into());
                out.push(fx);
            }
            Some("dropshadow") => {
                let mut fx = Fx::new("shadow");
                fx.amount = num("shadowStrength", 0.5).clamp(0.0, 1.0) as f32;
                fx.dials.insert("softness".into(), num("shadowBlur", 0.5).clamp(0.0, 1.0) as f32);
                // Distance is a share of the frame width; AntonCut's is a
                // percentage of the shorter side.
                let dist = num("ShadowDistance", 0.0) * frame.0 as f64 / short * 100.0;
                fx.dials.insert("distance".into(), dist.clamp(0.0, 10.0) as f32);
                // Resolve's angle is where the shadow falls; AntonCut's is
                // where the light comes from, the opposite way.
                fx.dials.insert("angle".into(), (num("shadowAngle", 90.0) + 180.0).rem_euclid(360.0) as f32);
                if let Some(Val::Colour(c)) = s.get("shadowColor") {
                    fx.colour = Some(c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8));
                }
                notes.push(SHADOW_GUESS.into());
                out.push(fx);
            }
            _ => {}
        }
    }
    (out, notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, value: &[u8]) -> Vec<u8> {
        let mut kv = vec![0x0a, name.len() as u8];
        kv.extend(name.as_bytes());
        kv.push(0x12);
        kv.push(value.len() as u8);
        kv.extend(value);
        let mut e = vec![0x2a, kv.len() as u8];
        e.extend(kv);
        e
    }

    fn dbl(x: f64) -> Vec<u8> {
        let mut v = vec![0x11];
        v.extend(x.to_le_bytes());
        v
    }

    fn plugin(name: &str, entries: &[Vec<u8>]) -> Effect {
        let id = format!("com.blackmagicdesign.resolvefx.{name}");
        let mut rec = vec![0x08, 0x01, 0x12, id.len() as u8];
        rec.extend(id.as_bytes());
        for e in entries {
            rec.extend(e);
        }
        let mut fx = Effect { kind: 50, plugin: Some(name.into()), ..Effect::default() };
        fx.raw.insert(109, rec);
        fx
    }

    #[test]
    fn drop_shadow_from_the_paintra_logo() {
        // PaintraShort's logo: distance 0, angle −254.2°, strength 0.494.
        let e = plugin("dropshadow", &[entry("ShadowDistance", &dbl(0.0)), entry("shadowAngle", &dbl(-254.1999969482422)), entry("shadowStrength", &dbl(0.49399998784065247))]);
        let s = settings(&e.raw[&109]);
        assert_eq!(s.get("shadowStrength"), Some(&Val::Num(0.49399998784065247)));
        let (fx, notes) = read(&[e], (1080, 1920));
        assert_eq!(fx.len(), 1);
        assert_eq!(fx[0].kind, "shadow");
        assert!((fx[0].amount - 0.494).abs() < 1e-3);
        assert_eq!(fx[0].dial("distance"), 0.0);
        assert!((fx[0].dial("angle") - 285.8).abs() < 0.01, "{}", fx[0].dial("angle"));
        assert_eq!(fx[0].dial("softness"), 0.5);
        assert_eq!(fx[0].colour, Some([0, 0, 0]));
        assert_eq!(notes, [SHADOW_GUESS]);
    }

    #[test]
    fn white_shadow_and_distance_on_a_wide_frame() {
        // A white glow-like shadow seen in other projects: {1: 1.0, 2: 1.0, 3: 1.0}.
        let colour = [vec![0x3a, 0x0f], vec![0x0d, 0, 0, 0x80, 0x3f, 0x15, 0, 0, 0x80, 0x3f, 0x1d, 0, 0, 0x80, 0x3f]].concat();
        let e = plugin("dropshadow", &[entry("shadowColor", &colour), entry("ShadowDistance", &dbl(0.0109)), entry("shadowBlur", &dbl(0.341))]);
        let (fx, _) = read(&[e], (1920, 1080));
        assert_eq!(fx[0].colour, Some([255, 255, 255]));
        // 0.0109 of 1920 px = 20.9 px = 1.94% of 1080.
        assert!((fx[0].dial("distance") - 1.9378).abs() < 1e-3);
        assert!((fx[0].dial("softness") - 0.341).abs() < 1e-6);
    }

    #[test]
    fn gaussian_blur_strength() {
        let (fx, _) = read(&[plugin("gaussianblur", &[])], (1080, 1920));
        assert_eq!((fx[0].kind.as_str(), fx[0].amount), ("blur", 0.5));
        let (fx, _) = read(&[plugin("gaussianblur", &[entry("HStrength", &dbl(1.0)), entry("VStrength", &dbl(1.0))])], (1080, 1920));
        assert_eq!(fx[0].amount, 1.0);
        let (fx, _) = read(&[plugin("gaussianblur", &[entry("HStrength", &dbl(0.0)), entry("VStrength", &dbl(0.0))])], (1080, 1920));
        assert!(fx.is_empty());
    }
}
