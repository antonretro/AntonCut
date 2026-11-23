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
    /// A user font's file (loaded only when a title uses it); None for the
    /// built-in ones.
    path: Option<PathBuf>,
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

pub(crate) fn font_dirs() -> Vec<PathBuf> {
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

/// The fonts picked for titles, loaded at start (a short list).
fn built_in() -> &'static [TitleFont] {
    static FONTS: OnceLock<Vec<TitleFont>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let dirs = font_dirs();
        WANTED
            .iter()
            .filter_map(|(name, files)| {
                let bytes = files.iter().flat_map(|f| dirs.iter().map(move |d| d.join(f))).find_map(|p| std::fs::read(p).ok())?;
                let (ass, scale) = read_font(&bytes)?;
                Some(TitleFont { name, ass, scale, family: format!("title:{name}"), bytes, path: None })
            })
            .collect()
    })
}

/// Every title font: the built-in ones, then every font installed "for this
/// user only" (the usual double-click install: a game's font, a channel's
/// font) under the full name in its file. Not the whole Windows folder,
/// which holds hundreds.
///
/// User fonts are known by name from a small index saved on disk (their
/// files are read once, and again only when they change); a font's file is
/// loaded for the viewer only when a title uses it (see [`ensure`]).
pub fn list() -> &'static [TitleFont] {
    static FONTS: OnceLock<Vec<TitleFont>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut all: Vec<TitleFont> = built_in()
            .iter()
            .map(|f| TitleFont { name: f.name, ass: f.ass.clone(), scale: f.scale, family: f.family.clone(), bytes: Vec::new(), path: None })
            .collect();
        for f in user_fonts() {
            if !all.iter().any(|k| k.ass == f.ass || k.name == f.name) {
                all.push(f);
            }
        }
        all
    })
}

/// One indexed font file: size, modified (s), full name, line-height factor.
type Indexed = (u64, u64, String, f32);

/// The fonts in the user's own fonts folder, sorted by name, one per name.
/// Uses and refreshes the saved index.
fn user_fonts() -> Vec<TitleFont> {
    let Some(dir) = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Microsoft").join("Windows").join("Fonts")) else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let index_path = retrocut_media::cache::root_dir().join("user_fonts.json");
    let old: std::collections::HashMap<String, Indexed> = std::fs::read_to_string(&index_path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let mut index: std::collections::HashMap<String, Indexed> = std::collections::HashMap::new();
    let mut out: Vec<TitleFont> = Vec::new();
    let mut entries: Vec<std::fs::DirEntry> = rd.flatten().filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf"))).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let file = e.file_name().to_string_lossy().into_owned();
        let Ok(meta) = e.metadata() else { continue };
        let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        let known = old.get(&file).filter(|(size, m, ..)| *size == meta.len() && *m == modified).map(|(_, _, n, s)| (n.clone(), *s));
        let Some((ass, scale)) = known.or_else(|| std::fs::read(e.path()).ok().and_then(|b| read_font(&b))) else { continue };
        index.insert(file, (meta.len(), modified, ass.clone(), scale));
        if out.iter().any(|f| f.ass == ass) {
            continue;
        }
        let name: &'static str = Box::leak(ass.clone().into_boxed_str());
        out.push(TitleFont { name, ass, scale, family: format!("title:{name}"), bytes: Vec::new(), path: Some(e.path()) });
    }
    if index != old {
        let _ = std::fs::create_dir_all(retrocut_media::cache::root_dir());
        let _ = std::fs::write(&index_path, serde_json::to_string(&index).unwrap_or_default());
    }
    out.sort_by(|a, b| a.name.cmp(b.name));
    out
}

pub fn find(name: &str) -> Option<&'static TitleFont> {
    list().iter().find(|f| f.name == name)
}

/// For the export: the font's name in its file, and its line-height factor.
/// Unknown fonts fall back to Open Sans's numbers.
pub fn ass_info(name: &str) -> (String, f32) {
    find(name).map_or((name.to_string(), 1.362), |f| (f.ass.clone(), f.scale))
}

/// Whether a font is one of the user's own (listed by name only, so the
/// list doesn't load hundreds of files).
pub fn is_user_font(f: &TitleFont) -> bool {
    f.path.is_some()
}

/// User fonts handed to egui, and the pass they were added in: egui can
/// draw them from the pass after.
fn loaded() -> &'static std::sync::Mutex<std::collections::HashMap<String, u64>> {
    static L: OnceLock<std::sync::Mutex<std::collections::HashMap<String, u64>>> = OnceLock::new();
    L.get_or_init(Default::default)
}

/// The pass being drawn (see [`family`]).
static PASS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Make sure the viewer can draw `name`: a user font's file is loaded the
/// first time a title uses it. Built-in fonts are always there.
pub fn ensure(ctx: &eframe::egui::Context, name: &str) {
    PASS.store(ctx.cumulative_pass_nr(), std::sync::atomic::Ordering::Relaxed);
    let Some(f) = find(name) else { return };
    let Some(path) = &f.path else { return };
    let mut map = loaded().lock().unwrap();
    if map.contains_key(&f.family) {
        return;
    }
    let Ok(bytes) = std::fs::read(path) else { return };
    ctx.add_font(eframe::epaint::text::FontInsert::new(
        &f.family,
        eframe::egui::FontData::from_owned(bytes),
        vec![eframe::epaint::text::InsertFontFamily {
            family: eframe::egui::FontFamily::Name(f.family.clone().into()),
            priority: eframe::epaint::text::FontPriority::Highest,
        }],
    ));
    map.insert(f.family.clone(), ctx.cumulative_pass_nr());
    ctx.request_repaint();
}

/// The egui family to draw a title font with (the caption font while it is
/// missing, or a user font still loading).
pub fn family(name: &str) -> eframe::egui::FontFamily {
    let fallback = eframe::egui::FontFamily::Name("captions".into());
    let Some(f) = find(name) else { return fallback };
    if f.path.is_some() {
        let pass = PASS.load(std::sync::atomic::Ordering::Relaxed);
        if !loaded().lock().unwrap().get(&f.family).is_some_and(|added| pass > *added) {
            return fallback;
        }
    }
    eframe::egui::FontFamily::Name(f.family.clone().into())
}

/// Add the built-in title fonts to egui's fonts (user fonts come one at a
/// time, as titles use them).
pub fn install(fonts: &mut eframe::egui::FontDefinitions) {
    let fallback = fonts.families.get(&eframe::egui::FontFamily::Proportional).cloned().unwrap_or_default();
    for f in built_in() {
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
