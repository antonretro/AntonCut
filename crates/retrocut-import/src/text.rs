//! The Edit page's Text title ("Rich" generator), read exactly: its words,
//! font, size, colour, stroke, drop shadow and placement.
//!
//! The title's settings are effects on the item (see `blob::effects`), with
//! ids found by comparing every Text title in Anthony's projects (1,200 of
//! them, nearly all captions in "Shorts"):
//!
//! | effect | id | meaning |
//! |---|---|---|
//! | 48 Text | 15 | the rich text (layout below) |
//! | 48 | 17 | Position: two big-endian f64, x from the left and y from the **bottom**, as shares of the frame |
//! | 48 | 42, 43 | the text's own Zoom X / Y (1 = as set) |
//! | 56 Stroke | 23 | colour: `[spec u8][alpha u16][r u16][g u16][b u16]`, spec 0 = no colour (no stroke) |
//! | 56 | 24 | size in pixels (stored default 2) |
//! | 16 Drop Shadow | 38 | offset, two big-endian f64 shares of the frame (default (2, −2) px) |
//! | 16 | 36 | blur (30 unless changed) |
//! | 16 | 39 | strength, 0..255 (200 unless changed) |
//!
//! The rich text is little-endian: `[u32 total][u32 version]` then records
//! `[u32 length incl. itself][payload]`. The first record is a descriptor,
//! one UTF-16 letter per record that follows: `b` paragraph, `a` a run of
//! text (`[u32 len][UTF-16]`), `` ` `` a run's font (`[u32 len][family,
//! NUL-ended]`, `[f32 size in pixels]`, an optional `[u32 len][style]`,
//! then the colour as `#rrggbb` text). The family is cut at 31 letters, as
//! Windows font names are ("Open Sans SemiCondensed ExtraBo").

use crate::blob::Effect;

/// A Text title as Resolve stores it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextTitle {
    /// Lines of text (runs end a line at U+2028 or a new run).
    pub text: String,
    /// Font family and style, joined ("LEMON MILK Bold").
    pub font: String,
    /// Fonts used by the other runs, when they differ.
    pub other_fonts: Vec<String>,
    /// Letter size in pixels on the timeline's frame.
    pub size: f32,
    /// The second line's size relative to the first (1 = the same).
    pub sub_size: f32,
    pub fill: [u8; 3],
    /// Runs in other colours (Resolve can colour single words).
    pub mixed_colours: bool,
    /// Placement: (x, y from the top), shares of the frame.
    pub pos: [f32; 2],
    /// The text's own zoom.
    pub zoom: f32,
    /// Stroke colour and width in pixels.
    pub stroke: Option<([u8; 3], f32)>,
    /// Drop shadow: offset (pixels, right and down), blur, strength 0..1.
    pub shadow: Option<([f32; 2], f32, f32)>,
}

fn le32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

fn utf16(b: &[u8]) -> String {
    String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
}

/// A `[u32 length incl. itself][UTF-16]` string at `i`, and where it ends.
fn lstring(b: &[u8], i: usize) -> Option<(String, usize)> {
    let n = le32(b, i)? as usize;
    if n < 4 || n % 2 != 0 || n > 512 {
        return None;
    }
    Some((utf16(b.get(i + 4..i + n)?).trim_end_matches('\0').to_string(), i + n))
}

const STYLES: [&str; 14] = ["Regular", "Bold", "Italic", "Bold Italic", "Medium", "Light", "Black", "Semibold", "SemiBold", "ExtraBold", "Thin", "Heavy", "Demi", "Book"];

/// Puts back a style word Windows cut off ("ExtraBo" -> "ExtraBold").
fn whole_name(family: &str) -> String {
    let Some((head, last)) = family.rsplit_once(' ') else { return family.to_string() };
    match STYLES.iter().find(|s| s.len() > last.len() && s.starts_with(last) && last.len() >= 3) {
        Some(full) if family.chars().count() >= 31 => format!("{head} {full}"),
        _ => family.to_string(),
    }
}

struct Run {
    text: String,
}

struct Font {
    name: String,
    size: f32,
    colour: Option<[u8; 3]>,
}

fn font_record(p: &[u8]) -> Option<Font> {
    let (family, mut i) = lstring(p, 0)?;
    let size = f32::from_le_bytes(p.get(i..i + 4)?.try_into().ok()?);
    i += 4;
    let mut name = whole_name(&family);
    // An optional style name follows the size.
    if let Some((style, _)) = lstring(p, i).filter(|(s, _)| STYLES.contains(&s.as_str())) {
        if style != "Regular" && !name.ends_with(&style) {
            name = format!("{name} {style}");
        }
    }
    // The colour is the first "#rrggbb" in the rest.
    let rest = utf16(p.get(i..)?.get(..(p.len() - i) & !1)?);
    let colour = rest.find('#').and_then(|k| {
        let h: String = rest[k + 1..].chars().take(6).collect();
        let v = u32::from_str_radix(&h, 16).ok().filter(|_| h.len() == 6)?;
        Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    });
    // The other byte parity (records are not 2-byte aligned inside).
    let colour = colour.or_else(|| {
        let rest = utf16(p.get(i + 1..)?.get(..(p.len() - i - 1) & !1)?);
        let k = rest.find('#')?;
        let h: String = rest[k + 1..].chars().take(6).collect();
        let v = u32::from_str_radix(&h, 16).ok().filter(|_| h.len() == 6)?;
        Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
    });
    (size.is_finite() && size > 0.0).then_some(Font { name, size, colour })
}

/// Reads the rich text record list. `None` if the layout doesn't fit.
fn rich(b: &[u8]) -> Option<(Vec<Run>, Vec<Font>)> {
    let mut recs = Vec::new();
    let mut i = 8;
    while i + 4 <= b.len() {
        let n = le32(b, i)? as usize;
        if n < 4 || i + n > b.len() {
            break;
        }
        recs.push(&b[i + 4..i + n]);
        i += n;
    }
    let desc: Vec<char> = utf16(recs.first()?).chars().collect();
    if desc.first() != Some(&'b') {
        return None;
    }
    let (mut runs, mut fonts) = (Vec::new(), Vec::new());
    for (code, p) in desc.iter().zip(recs.iter().skip(1)) {
        match code {
            'a' => runs.push(Run { text: lstring(p, 0)?.0 }),
            '`' => fonts.push(font_record(p)?),
            _ => {}
        }
    }
    (!runs.is_empty()).then_some((runs, fonts))
}

/// Two big-endian f64 (a point setting, field 7).
fn be_pair(b: &[u8]) -> Option<[f64; 2]> {
    let x = f64::from_be_bytes(b.get(0..8)?.try_into().ok()?);
    let y = f64::from_be_bytes(b.get(8..16)?.try_into().ok()?);
    (x.is_finite() && y.is_finite()).then_some([x, y])
}

/// The point stored in a parameter's raw bytes (`{7: 16 bytes}`).
fn point(e: &Effect, id: u64) -> Option<[f64; 2]> {
    let raw = e.raw.get(&id)?;
    let inner = match crate::blob::proto(raw).as_deref() {
        Some([(7, crate::blob::Pv::Bytes(b))]) => b.to_vec(),
        _ => raw.clone(),
    };
    be_pair(&inner)
}

/// A whole-number setting, stored as `{1: varint}` (not the usual f64).
fn num(e: &Effect, id: u64) -> Option<f64> {
    if let Some(n) = e.numbers.get(&id) {
        return Some(*n);
    }
    match crate::blob::proto(e.raw.get(&id)?).as_deref() {
        Some([(_, crate::blob::Pv::Varint(x))]) => Some(*x as i64 as f64),
        _ => None,
    }
}

/// Stroke colour bytes: `[spec][alpha u16][r u16][g u16][b u16]`.
fn qcolour(e: &Effect, id: u64) -> Option<[u8; 3]> {
    let raw = e.raw.get(&id)?;
    let b = match crate::blob::proto(raw).as_deref() {
        Some([(6, crate::blob::Pv::Bytes(b))]) => b.to_vec(),
        _ => raw.clone(),
    };
    if b.first() != Some(&1) || b.len() < 9 {
        return None;
    }
    let c = |k: usize| (u16::from_be_bytes([b[k], b[k + 1]]) >> 8) as u8;
    Some([c(3), c(5), c(7)])
}

/// Reads a Text title from the item's effects; `frame` is the timeline size.
pub fn read(effects: &[Effect], frame: (u32, u32)) -> Option<TextTitle> {
    let text_fx = effects.iter().find(|e| e.kind == 48)?;
    let (runs, fonts) = rich(text_fx.raw.get(&15)?)?;
    let first = fonts.first()?;
    let mut out = TextTitle { font: first.name.clone(), size: first.size, fill: first.colour.unwrap_or([255, 255, 255]), zoom: 1.0, pos: [0.5, 0.5], sub_size: 1.0, ..TextTitle::default() };
    if let Some(second) = fonts.get(1) {
        out.sub_size = second.size / first.size.max(1.0);
    }
    for f in fonts.iter().skip(1) {
        if f.name != out.font && !out.other_fonts.contains(&f.name) {
            out.other_fonts.push(f.name.clone());
        }
        if f.colour.is_some_and(|c| c != out.fill) {
            out.mixed_colours = true;
        }
    }
    out.text = runs.iter().map(|r| r.text.replace('\u{2028}', "\n").trim_end_matches('\n').to_string()).collect::<Vec<_>>().join("\n").trim().to_string();
    if out.text.is_empty() {
        return None;
    }
    if let Some([x, y]) = point(text_fx, 17) {
        out.pos = [x as f32, 1.0 - y as f32];
    }
    out.zoom = text_fx.numbers.get(&42).copied().unwrap_or(1.0) as f32;
    let (fw, fh) = (frame.0 as f32, frame.1 as f32);
    if let Some(s) = effects.iter().find(|e| e.kind == 56) {
        let width = num(s, 24).unwrap_or(2.0) as f32;
        if let Some(c) = qcolour(s, 23).filter(|_| width > 0.0) {
            out.stroke = Some((c, width));
        }
    }
    if let Some(d) = effects.iter().find(|e| e.kind == 16) {
        let off = point(d, 38).unwrap_or([0.00185, -0.00104]);
        let blur = num(d, 36).unwrap_or(30.0) as f32;
        let strength = (num(d, 39).unwrap_or(200.0) as f32 / 255.0).clamp(0.0, 1.0);
        out.shadow = Some(([off[0] as f32 * fw, -off[1] as f32 * fh], blur, strength));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn unhex(h: &str) -> Vec<u8> {
        (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect()
    }

    /// A caption from the "Switch 2 Features" Short: "Features" in LEMON
    /// MILK Bold, 77 px, white.
    const FEATURES: &str = "840000000bb100000a0000006200610060000f0000000800000001000000380400200000001600000046006500610074007500720065007300282002000000010043000000220000004c0045004d004f004e0020004d0049004c004b00200042006f006c00640000009a42044b00120000002300660066006600660066006600ecf71e03";

    #[test]
    fn reads_a_caption_from_the_shorts() {
        let mut text = Effect { kind: 48, ..Effect::default() };
        text.raw.insert(15, unhex(FEATURES));
        // Position (0.5, 0.61875) as Resolve stores it.
        let mut pos = vec![0x3a, 0x10];
        pos.extend(unhex("3fe00000000000003fe3ccccc0000000"));
        text.raw.insert(17, pos);
        let mut stroke = Effect { kind: 56, numbers: BTreeMap::from([(24, 18.0)]), ..Effect::default() };
        stroke.raw.insert(23, [vec![0x32, 0x0b], unhex("01ffff0000000000000000")].concat());
        let mut shadow = Effect { kind: 16, numbers: BTreeMap::from([(36, 30.0), (39, 200.0)]), ..Effect::default() };
        shadow.raw.insert(38, [vec![0x3a, 0x10], unhex("3f5e573ac0000000bf51111120000000")].concat());
        let t = read(&[text, stroke, shadow], (1080, 1920)).unwrap();
        assert_eq!(t.text, "Features");
        assert_eq!(t.font, "LEMON MILK Bold");
        assert_eq!((t.size, t.fill, t.sub_size), (77.0, [255, 255, 255], 1.0));
        assert!((t.pos[0] - 0.5).abs() < 1e-6 && (t.pos[1] - 0.38125).abs() < 1e-5, "{:?}", t.pos);
        assert_eq!(t.stroke, Some(([0, 0, 0], 18.0)));
        let (off, blur, strength) = t.shadow.unwrap();
        assert!((off[0] - 2.0).abs() < 0.01 && (off[1] - 2.0).abs() < 0.01, "{off:?}");
        assert_eq!(blur, 30.0);
        assert!((strength - 200.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn cut_off_font_names_and_styles() {
        assert_eq!(whole_name("Open Sans SemiCondensed ExtraBo"), "Open Sans SemiCondensed ExtraBold");
        assert_eq!(whole_name("LEMON MILK Bold"), "LEMON MILK Bold");
        // "Open Sans SemiCondensed ExtraBo" + style "Regular", 45 px, from Shorts.
        let rec = unhex("420000004f00700065006e002000530061006e0073002000530065006d00690043006f006e00640065006e0073006500640020004500780074007200610042006f00000034421200000052006500670075006c006100720004000088c15100120000002300660066006600660066006600");
        let f = font_record(&rec).unwrap();
        assert_eq!((f.name.as_str(), f.size, f.colour), ("Open Sans SemiCondensed ExtraBold", 45.0, Some([255, 255, 255])));
    }

    #[test]
    fn no_stroke_colour_means_no_stroke() {
        let mut text = Effect { kind: 48, ..Effect::default() };
        text.raw.insert(15, unhex(FEATURES));
        let mut stroke = Effect { kind: 56, numbers: BTreeMap::from([(24, 2.0)]), ..Effect::default() };
        stroke.raw.insert(23, unhex("00ffff0000000000000000"));
        let t = read(&[text, stroke], (1080, 1920)).unwrap();
        assert_eq!(t.stroke, None);
        assert_eq!(t.pos, [0.5, 0.5]);
    }
}
