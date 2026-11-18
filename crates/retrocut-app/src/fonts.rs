//! The fonts titles can use, found on this PC.
//!
//! For each font the file itself is read for two things: the full name the
//! subtitle renderer (libass, used for the export) knows it by, and its line
//! height compared with its letter size. The export sizes text by line
//! height and the viewer by letter size, so this keeps them the same.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub struct TitleFont {
    /// Name shown and stored in projects.
    pub name: &'static str,
    /// Name in the font file, for the export.
    pub ass: String,
    /// Line height / letter size.
    pub scale: f32,
    /// egui font family for the viewer.
    pub family: String,
    bytes: Vec<u8>,
}

/// (name, files to look for). The first one found is used.
const WANTED: &[(&str, &[&str])] = &[
    ("Open Sans ExtraBold", &["OpenSans-ExtraBold.ttf"]),
    ("Open Sans Bold", &["OpenSans-Bold.ttf"]),
    ("Poppins Black", &["Poppins-Black.ttf"]),
    ("Poppins Bold", &["Poppins-Bold.ttf"]),
    ("Gilroy Black", &["Gilroy-Black.ttf"]),
    ("Arial Black", &["ariblk.ttf"]),
    ("Impact", &["impact.ttf"]),
    ("Press Start 2P", &["PressStart2P.ttf", "PressStart2P-Regular.ttf"]),
    ("Segoe UI Bold", &["segoeuib.ttf"]),
    ("Georgia Bold", &["georgiab.ttf"]),
    // Editorial looks: an italic serif with a heavy grotesk.
    ("Georgia Italic", &["georgiai.ttf"]),
    ("Georgia", &["georgia.ttf"]),
    ("Roboto Black", &["Roboto-Black.ttf"]),
    ("Segoe UI", &["segoeui.ttf"]),
    ("Segoe UI Light", &["segoeuil.ttf"]),
    // Used in Anthony's Resolve titles (they come across by name).
    ("LEMON MILK Medium Italic", &["LEMONMILK-MediumItalic.otf"]),
    ("LEMON MILK Medium", &["LEMONMILK-Medium.otf"]),
    ("LEMON MILK Bold", &["LEMONMILK-Bold.otf"]),
    ("LEMON MILK Bold Italic", &["LEMONMILK-BoldItalic.otf"]),
    ("LEMON MILK Regular", &["LEMONMILK-Regular.otf"]),
    ("Open Sans Semibold", &["OpenSans-Semibold.ttf", "OpenSans-SemiBold.ttf"]),
    // His Shorts' captions (Resolve Text titles).
    ("Open Sans SemiCondensed ExtraBold", &["OpenSans_SemiCondensed-ExtraBold.ttf"]),
    ("Open Sans", &["OpenSans-Regular.ttf"]),
];

fn font_dirs() -> Vec<PathBuf> {
    [("WINDIR", "Fonts"), ("LOCALAPPDATA", "Microsoft/Windows/Fonts")]
        .iter()
        .filter_map(|(var, sub)| std::env::var_os(var).map(|b| PathBuf::from(b).join(sub)))
        .collect()
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]))
}

fn table(b: &[u8], tag: &[u8; 4]) -> Option<usize> {
    let n = u16_at(b, 4)? as usize;
    (0..n).map(|k| 12 + k * 16).find(|&r| b.get(r..r + 4) == Some(tag)).and_then(|r| {
        let off = u32::from_be_bytes(b.get(r + 8..r + 12)?.try_into().ok()?);
        Some(off as usize)
    })
}

/// (full name, line height / letter size) from a TrueType/OpenType file.
pub fn read_font(b: &[u8]) -> Option<(String, f32)> {
    let head = table(b, b"head")?;
    let hhea = table(b, b"hhea")?;
    let upm = u16_at(b, head + 18)? as f32;
    // libass sizes text by the Windows ascent + descent (OS/2 table) when the
    // font has them, else by the hhea ascent - descent. Use the same here.
    let win = table(b, b"OS/2").and_then(|t| Some((u16_at(b, t + 74)? as f32, u16_at(b, t + 76)? as f32))).filter(|(a, d)| a + d > 0.0);
    let height = match win {
        Some((a, d)) => a + d,
        None => u16_at(b, hhea + 4)? as i16 as f32 - u16_at(b, hhea + 6)? as i16 as f32,
    };
    let scale = height / upm.max(1.0);
    // The Windows full name (name id 4), in US English when the file has
    // several languages, else the first one.
    let name = table(b, b"name").and_then(|t| {
        let (count, strings) = (u16_at(b, t + 2)? as usize, t + u16_at(b, t + 4)? as usize);
        let full = |k: usize| -> Option<(u16, String)> {
            let r = t + 6 + k * 12;
            let (platform, lang, id) = (u16_at(b, r)?, u16_at(b, r + 4)?, u16_at(b, r + 6)?);
            if platform != 3 || id != 4 {
                return None;
            }
            let (len, off) = (u16_at(b, r + 8)? as usize, u16_at(b, r + 10)? as usize);
            let raw = b.get(strings + off..strings + off + len)?;
            let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            Some((lang, String::from_utf16(&units).ok()?))
        };
        let names: Vec<(u16, String)> = (0..count).filter_map(full).collect();
        names.iter().find(|(lang, _)| *lang == 0x0409).or(names.first()).map(|(_, n)| n.clone())
    });
    Some((name?, scale))
}

pub fn list() -> &'static [TitleFont] {
    static FONTS: OnceLock<Vec<TitleFont>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let dirs = font_dirs();
        WANTED
            .iter()
            .filter_map(|(name, files)| {
                let bytes = files.iter().flat_map(|f| dirs.iter().map(move |d| d.join(f))).find_map(|p| std::fs::read(p).ok())?;
                let (ass, scale) = read_font(&bytes)?;
                Some(TitleFont { name, ass, scale, family: format!("title:{name}"), bytes })
            })
            .collect()
    })
}

pub fn find(name: &str) -> Option<&'static TitleFont> {
    list().iter().find(|f| f.name == name)
}

/// For the export: the font's name in its file, and its line-height factor.
/// Unknown fonts fall back to Open Sans's numbers.
pub fn ass_info(name: &str) -> (String, f32) {
    find(name).map_or((name.to_string(), 1.362), |f| (f.ass.clone(), f.scale))
}

/// The egui family to draw a title font with (the caption font if missing).
pub fn family(name: &str) -> eframe::egui::FontFamily {
    match find(name) {
        Some(f) => eframe::egui::FontFamily::Name(f.family.clone().into()),
        None => eframe::egui::FontFamily::Name("captions".into()),
    }
}

/// Add every title font to egui's fonts.
pub fn install(fonts: &mut eframe::egui::FontDefinitions) {
    let fallback = fonts.families.get(&eframe::egui::FontFamily::Proportional).cloned().unwrap_or_default();
    for f in list() {
        fonts.font_data.insert(f.family.clone(), Arc::new(eframe::egui::FontData::from_owned(f.bytes.clone())));
        let mut chain = vec![f.family.clone()];
        chain.extend(fallback.iter().cloned());
        fonts.families.insert(eframe::egui::FontFamily::Name(f.family.clone().into()), chain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_name_and_line_height_from_a_real_font() {
        let Some(dir) = font_dirs().into_iter().find(|d| d.join("arialbd.ttf").is_file()) else { return };
        let (name, scale) = read_font(&std::fs::read(dir.join("arialbd.ttf")).unwrap()).unwrap();
        assert_eq!(name, "Arial Bold");
        assert!((scale - 1.117).abs() < 0.01, "{scale}");
    }
}
