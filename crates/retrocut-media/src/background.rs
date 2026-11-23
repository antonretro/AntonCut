//! Built-in backgrounds: the moving Anton Retro pattern from the
//! antonretro.com "background only" page, and plain colours.
//!
//! A background is a library item with no real file. Its path is a name
//! such as `antoncut-bg:anton-retro?size=1200` or `antoncut-bg:color/E60012`,
//! and everywhere a clip's file would be opened, ffmpeg makes the picture
//! instead (see [`input_args`]). It has no end, so it can be stretched to
//! any length.
//!
//! The pattern is layered the way the website does it: Anton Retro red,
//! the pattern tiled and turned 25 degrees at a quarter strength and
//! sliding 10 pixels a second, a soft colour wash at 10%, then black at 10%.
//! It is sized by the frame's short side, so a 9:16 Short gets the same
//! tiles as a 16:9 video and nothing is stretched.
//!
//! Turning the pattern every frame would be slow, so the turned, tiled
//! pattern is drawn once into a big picture (kept on disk) and each frame
//! is a window cut out of it that slides with time. Sliding by a whole tile
//! looks the same, so it carries on forever without a seam.
//!
//! The abstract looks (Aurora, Orbs, Prism and the rest) are the exception:
//! the app draws those itself and streams them to ffmpeg. See [`crate::scenes`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

pub use crate::scenes::Scene;
pub use crate::generators::Generator;

/// Every background path starts with this.
pub const PREFIX: &str = "antoncut-bg:";
/// The project backdrop that shows the clip itself, blurred, behind it.
/// Not a background clip: it is only ever a backdrop choice.
pub const BLURRED_CLIP: &str = "antoncut-bg:blurred-clip";
/// Anton Retro red (#E60012), the site's `bg-ar-red`.
pub const RED: [u8; 3] = [0xE6, 0x00, 0x12];
/// Pattern tile widths on a 1080-pixel-high frame. Medium is the site's own.
pub const SIZES: [(&str, u32); 3] = [("Small", 800), ("Medium", 1200), ("Large", 1800)];
pub const DEFAULT_SIZE: u32 = 1200;

/// The pattern and wash pictures, built into the app so it stays one file.
const PATTERN: &[u8] = include_bytes!("../../retrocut-app/assets/backgrounds/anton-retro-pattern.webp");
const WASH: &[u8] = include_bytes!("../../retrocut-app/assets/backgrounds/anton-retro-gradient.webp");
/// 8-frame stop-motion crumpled paper sprite sheet (4x2 grid of 1280x720 frames).
const PAPER_FRAMES_SHEET: &[u8] = include_bytes!("../../retrocut-app/assets/backgrounds/crumpled-paper-frames.webp");
const PAPER_COLS: u32 = 4;
const PAPER_ROWS: u32 = 2;
const PAPER_FRAME_COUNT: u32 = PAPER_COLS * PAPER_ROWS;
const PAPER_TILE_W: u32 = 1280;
const PAPER_TILE_H: u32 = 720;
const PAPER_FPS: u32 = 8;

/// The pattern's turn (the site's `rotate(-25deg)`, counter-clockwise).
const TURN_DEG: f64 = 25.0;
/// Pattern movement on a 1080-pixel frame: the site's `bgScroll` moves the
/// pattern 1200 px in 120 s on both axes.
const PIXELS_PER_SEC: f64 = 10.0;
/// The pattern picture is 16:9 (1920x1080).
const TILE_ASPECT: (u32, u32) = (16, 9);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GradientPreset {
    Sunset,
    Ocean,
    Aurora,
    Neon,
    Midnight,
    CottonCandy,
    Crimson,
    WarmPaper,
    Synthwave,
    CyberGrid,
    Emerald,
    Volcano,
    Lavender,
    Obsidian,
}

impl GradientPreset {
    pub const ALL: [GradientPreset; 14] = [
        Self::Sunset,
        Self::Ocean,
        Self::Aurora,
        Self::Neon,
        Self::Midnight,
        Self::CottonCandy,
        Self::Crimson,
        Self::WarmPaper,
        Self::Synthwave,
        Self::CyberGrid,
        Self::Emerald,
        Self::Volcano,
        Self::Lavender,
        Self::Obsidian,
    ];

    pub fn slug(self) -> &'static str {
        match self {
            Self::Sunset => "sunset",
            Self::Ocean => "ocean",
            Self::Aurora => "aurora",
            Self::Neon => "neon",
            Self::Midnight => "midnight",
            Self::CottonCandy => "cotton-candy",
            Self::Crimson => "crimson",
            Self::WarmPaper => "warm-paper",
            Self::Synthwave => "synthwave",
            Self::CyberGrid => "cyber-grid",
            Self::Emerald => "emerald",
            Self::Volcano => "volcano",
            Self::Lavender => "lavender",
            Self::Obsidian => "obsidian",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sunset => "Sunset",
            Self::Ocean => "Ocean",
            Self::Aurora => "Aurora",
            Self::Neon => "Neon pulse",
            Self::Midnight => "Midnight",
            Self::CottonCandy => "Cotton candy",
            Self::Crimson => "Crimson",
            Self::WarmPaper => "Warm paper",
            Self::Synthwave => "Synthwave 80s",
            Self::CyberGrid => "Cyber pulse",
            Self::Emerald => "Emerald",
            Self::Volcano => "Volcano",
            Self::Lavender => "Lavender haze",
            Self::Obsidian => "Obsidian",
        }
    }

    pub fn parse(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.slug() == slug)
    }

    /// Two RGB endpoints (0..255) for the gradient blend.
    fn colors(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::Sunset => ([255, 110, 64], [122, 36, 148]),
            Self::Ocean => ([20, 184, 212], [18, 48, 128]),
            Self::Aurora => ([34, 211, 153], [109, 40, 217]),
            Self::Neon => ([244, 63, 94], [59, 130, 246]),
            Self::Midnight => ([30, 41, 82], [10, 12, 24]),
            Self::CottonCandy => ([249, 168, 212], [125, 211, 252]),
            Self::Crimson => ([230, 0, 18], [56, 8, 20]),
            Self::WarmPaper => ([248, 241, 227], [220, 204, 178]),
            Self::Synthwave => ([255, 42, 133], [36, 18, 92]),
            Self::CyberGrid => ([0, 240, 255], [140, 20, 255]),
            Self::Emerald => ([16, 185, 129], [6, 78, 59]),
            Self::Volcano => ([251, 146, 60], [127, 29, 29]),
            Self::Lavender => ([196, 181, 253], [91, 33, 182]),
            Self::Obsidian => ([38, 42, 54], [12, 13, 18]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StarburstPreset {
    Sun,
    Retro,
    Sky,
    Cyber,
    Gold,
    Mint,
}

impl StarburstPreset {
    pub const ALL: [StarburstPreset; 6] = [Self::Sun, Self::Retro, Self::Sky, Self::Cyber, Self::Gold, Self::Mint];

    pub fn slug(self) -> &'static str {
        match self {
            Self::Sun => "sun",
            Self::Retro => "retro",
            Self::Sky => "sky",
            Self::Cyber => "cyber",
            Self::Gold => "gold",
            Self::Mint => "mint",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sun => "Sunburst",
            Self::Retro => "Retro starburst",
            Self::Sky => "Sky starburst",
            Self::Cyber => "Cyber starburst",
            Self::Gold => "Gold starburst",
            Self::Mint => "Mint starburst",
        }
    }

    pub fn parse(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.slug() == slug)
    }

    fn colors(self) -> ([u8; 3], [u8; 3]) {
        match self {
            Self::Sun => ([255, 204, 72], [234, 118, 24]),
            Self::Retro => ([230, 0, 18], [138, 12, 28]),
            Self::Sky => ([96, 208, 255], [29, 98, 216]),
            Self::Cyber => ([236, 72, 153], [76, 29, 149]),
            Self::Gold => ([253, 224, 71], [161, 98, 7]),
            Self::Mint => ([110, 231, 183], [13, 148, 136]),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Background {
    CrumpledPaper { moving: bool },
    CrumpledPaperFrame(u8),
    Wood { moving: bool },
    Gradient { preset: GradientPreset, moving: bool },
    Starburst { preset: StarburstPreset, moving: bool },
    Grid,
    Checker,
    /// An abstract moving look drawn by the app (see [`crate::scenes`]),
    /// in its own colours or a scheme's.
    Scene(Scene, Option<crate::scenes::Colours>),
    /// The moving pattern. `size` is the tile width on a 1080-pixel frame.
    AntonRetro { size: u32 },
    /// One plain colour.
    Color([u8; 3]),
    /// A pattern from Resolve's Generators list (see [`crate::generators`]).
    Generator(Generator),
}

impl Background {
    pub fn path(self) -> PathBuf {
        match self {
            Background::CrumpledPaper { moving } => PathBuf::from(format!("{PREFIX}crumpled-paper{}", if moving { "" } else { "-still" })),
            Background::CrumpledPaperFrame(n) => PathBuf::from(format!("{PREFIX}crumpled-paper-{}", n.clamp(1, 8))),
            Background::Wood { moving } => PathBuf::from(format!("{PREFIX}wood{}", if moving { "" } else { "-still" })),
            Background::Gradient { preset, moving } => {
                PathBuf::from(format!("{PREFIX}gradient/{}{}", preset.slug(), if moving { "" } else { "-still" }))
            }
            Background::Starburst { preset, moving } => {
                PathBuf::from(format!("{PREFIX}starburst/{}{}", preset.slug(), if moving { "" } else { "-still" }))
            }
            Background::Grid => PathBuf::from(format!("{PREFIX}grid")),
            Background::Checker => PathBuf::from(format!("{PREFIX}checker")),
            Background::Scene(s, None) => PathBuf::from(format!("{PREFIX}scene/{}", s.slug())),
            Background::Scene(s, Some(c)) => PathBuf::from(format!("{PREFIX}scene/{}/{}", s.slug(), crate::scenes::colours_slug(&c))),
            Background::AntonRetro { size } if size == DEFAULT_SIZE => PathBuf::from(format!("{PREFIX}anton-retro")),
            Background::AntonRetro { size } => PathBuf::from(format!("{PREFIX}anton-retro?size={size}")),
            Background::Color(c) => PathBuf::from(format!("{PREFIX}color/{}", hex(c))),
            Background::Generator(g) => PathBuf::from(format!("{PREFIX}gen/{}", g.slug())),
        }
    }

    /// What the library and the timeline call it.
    pub fn name(self) -> String {
        match self {
            Background::CrumpledPaper { moving } => if moving { "Crumpled paper" } else { "Crumpled paper (still)" }.into(),
            Background::CrumpledPaperFrame(n) => format!("Crumpled paper {}", n.clamp(1, 8)),
            Background::Wood { moving } => if moving { "Walnut drift" } else { "Walnut (still)" }.into(),
            Background::Gradient { preset, moving } => {
                if moving { format!("{} drift", preset.label()) } else { preset.label().into() }
            }
            Background::Starburst { preset, moving } => {
                if moving { preset.label().into() } else { format!("{} (still)", preset.label()) }
            }
            Background::Grid => "Synthwave grid".into(),
            Background::Checker => "Checker drift".into(),
            Background::Scene(s, None) => s.label().into(),
            Background::Scene(s, Some(c)) => format!("{} ({})", s.label(), crate::scenes::theme_name(&c)),
            Background::AntonRetro { size } => match SIZES.iter().find(|s| s.1 == size) {
                Some((_, DEFAULT_SIZE)) => "Anton Retro".into(),
                Some((label, _)) => format!("Anton Retro ({})", label.to_lowercase()),
                None => format!("Anton Retro ({size} px)"),
            },
            Background::Color([0, 0, 0]) => "Black".into(),
            Background::Color([255, 255, 255]) => "White".into(),
            Background::Color(RED) => "Anton Retro red".into(),
            Background::Color(c) => format!("Colour #{}", hex(c)),
            Background::Generator(g) => g.label().into(),
        }
    }

    pub fn animated(self) -> bool {
        matches!(
            self,
            Background::AntonRetro { .. }
                | Background::CrumpledPaper { moving: true }
                | Background::Wood { moving: true }
                | Background::Gradient { moving: true, .. }
                | Background::Starburst { moving: true, .. }
                | Background::Grid
                | Background::Checker
                | Background::Scene(..)
        ) || matches!(self, Background::Generator(g) if g.animated())
    }
}

fn hex(c: [u8; 3]) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// The background a path names, or `None` for a real file.
pub fn parse(path: &Path) -> Option<Background> {
    let rest = path.to_str()?.strip_prefix(PREFIX)?;
    match rest {
        "crumpled-paper" => return Some(Background::CrumpledPaper { moving: true }),
        "crumpled-paper-still" => return Some(Background::CrumpledPaper { moving: false }),
        _ => {}
    }
    if let Some(num) = rest.strip_prefix("crumpled-paper-") {
        if let Ok(n) = num.parse::<u8>() {
            if (1..=8).contains(&n) {
                return Some(Background::CrumpledPaperFrame(n));
            }
        }
    }
    match rest {
        "wood" => return Some(Background::Wood { moving: true }),
        "wood-still" => return Some(Background::Wood { moving: false }),
        "grid" => return Some(Background::Grid),
        "checker" => return Some(Background::Checker),
        _ => {}
    }
    if let Some(g) = rest.strip_prefix("gradient/") {
        let (slug, moving) = match g.strip_suffix("-still") {
            Some(s) => (s, false),
            None => (g, true),
        };
        return GradientPreset::parse(slug).map(|preset| Background::Gradient { preset, moving });
    }
    if let Some(s) = rest.strip_prefix("starburst/") {
        let (slug, moving) = match s.strip_suffix("-still") {
            Some(st) => (st, false),
            None => (s, true),
        };
        return StarburstPreset::parse(slug).map(|preset| Background::Starburst { preset, moving });
    }
    if let Some(slug) = rest.strip_prefix("gen/") {
        return Generator::parse(slug).map(Background::Generator);
    }
    if let Some(slug) = rest.strip_prefix("scene/") {
        let (slug, colours) = match slug.split_once('/') {
            Some((s, c)) => (s, Some(crate::scenes::parse_colours(c)?)),
            None => (slug, None),
        };
        return Scene::parse(slug).map(|s| Background::Scene(s, colours));
    }
    if let Some(hex) = rest.strip_prefix("color/") {
        if hex.len() != 6 || !hex.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        return Some(Background::Color([byte(0)?, byte(2)?, byte(4)?]));
    }
    let (name, query) = rest.split_once('?').unwrap_or((rest, ""));
    if name != "anton-retro" {
        return None;
    }
    // The site's zoom goes from 400 to 3000 px.
    let size = query.split('&').find_map(|kv| kv.strip_prefix("size=")).and_then(|v| v.parse::<u32>().ok()).unwrap_or(DEFAULT_SIZE).clamp(400, 3000);
    Some(Background::AntonRetro { size })
}

/// Whether a path is a built-in background (or the blurred-clip backdrop)
/// rather than a file, so it is never "missing".
pub fn is_generated(path: &Path) -> bool {
    path.to_str().is_some_and(|s| s.starts_with(PREFIX))
}

pub fn is_blurred_clip(path: &Path) -> bool {
    path.to_str() == Some(BLURRED_CLIP)
}

// ---- the pattern's geometry ------------------------------------------------

fn turn() -> (f64, f64) {
    let a = TURN_DEG.to_radians();
    (a.cos(), a.sin())
}

/// How much bigger than a 1080-pixel frame this one is, by its short side.
pub fn frame_scale(frame: (u32, u32)) -> f64 {
    frame.0.min(frame.1).max(1) as f64 / 1080.0
}

/// Pattern tile size in pixels for `frame`. The width is a multiple of 16
/// so the 16:9 height is a whole number and the tiles meet exactly.
pub fn tile_size(size: u32, frame: (u32, u32)) -> (u32, u32) {
    let w = ((size as f64 * frame_scale(frame) / 16.0).round() as u32 * 16).max(32);
    (w, w * TILE_ASPECT.1 / TILE_ASPECT.0)
}

/// Speed of the pattern in pixels a second for `frame`.
pub fn speed(frame: (u32, u32)) -> f64 {
    PIXELS_PER_SEC * frame_scale(frame)
}

/// Top-left of the window at time 0. The window moves up and left from
/// here by at most one tile in the turned directions, so this keeps it on
/// the picture.
fn crop_origin(tile: (u32, u32)) -> (f64, f64) {
    let (c, s) = turn();
    let (tw, th) = (tile.0 as f64, tile.1 as f64);
    ((c * tw + s * th).ceil() + 1.0, (c * th).ceil() + 1.0)
}

/// Side of the square turned-pattern picture: enough for the window at any
/// time, for a frame either way round (so a 16:9 and a 9:16 frame of the
/// same short side share one picture).
pub fn texture_side(tile: (u32, u32), frame: (u32, u32)) -> u32 {
    let (_, s) = turn();
    let (bx, by) = crop_origin(tile);
    let reach = bx.max(by + (s * tile.0 as f64).ceil());
    let side = reach as u32 + frame.0.max(frame.1) + 2;
    side + side % 2
}

/// How many tiles across and down to lay out before turning, so the turned
/// layout covers the whole square: the layout's inscribed circle must reach
/// the square's corners.
pub fn tile_grid(tile: (u32, u32), side: u32) -> (u32, u32) {
    let need = side as f64 * std::f64::consts::SQRT_2 + 4.0;
    ((need / tile.0 as f64).ceil() as u32, (need / tile.1 as f64).ceil() as u32)
}

/// Where the window's top-left is at `t` seconds: the same sum ffmpeg works
/// out from [`crop_exprs`] each frame.
pub fn crop_at(tile: (u32, u32), speed: f64, t: f64) -> (f64, f64) {
    let (c, s) = turn();
    let (bx, by) = crop_origin(tile);
    let mx = (speed * t).rem_euclid(tile.0 as f64);
    let my = (speed * t).rem_euclid(tile.1 as f64);
    // The pattern slides right and down in its own (turned) frame, so the
    // window slides the opposite way across the turned picture.
    (bx - (c * mx + s * my), by + s * mx - c * my)
}

/// [`crop_at`] as ffmpeg crop expressions, starting `offset` seconds in.
pub fn crop_exprs(tile: (u32, u32), speed: f64, offset: f64) -> (String, String) {
    let (c, s) = turn();
    let (bx, by) = crop_origin(tile);
    let m = |period: u32| format!("mod({speed:.6}*(t+{offset:.6}),{period})");
    let (mx, my) = (m(tile.0), m(tile.1));
    (format!("{bx}-({c:.6}*{mx}+{s:.6}*{my})"), format!("{by}+{s:.6}*{mx}-{c:.6}*{my}"))
}

// ---- files on disk -----------------------------------------------------------

/// Where the pictures and turned patterns are kept.
pub fn cache_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("RetroCut")
        .join("backgrounds")
}

/// Only one thread makes the files at a time, so two never write the same one.
static MAKING: Mutex<()> = Mutex::new(());

/// Writes a built-in picture to the cache folder if it isn't there yet.
fn ensure_asset(name: &str, bytes: &[u8]) -> Option<PathBuf> {
    let dir = cache_dir();
    let path = dir.join(name);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64) {
        return Some(path);
    }
    std::fs::create_dir_all(&dir).ok()?;
    let part = dir.join(format!("{name}.{}.part", std::process::id()));
    std::fs::write(&part, bytes).ok()?;
    std::fs::rename(&part, &path).ok()?;
    Some(path)
}

/// The turned, tiled pattern picture for these tiles and this size of
/// square, made once with ffmpeg and kept.
fn ensure_texture(tile: (u32, u32), side: u32) -> Option<PathBuf> {
    let path = cache_dir().join(format!("pattern-{}x{}-{side}.png", tile.0, tile.1));
    if path.is_file() {
        return Some(path);
    }
    let _one_at_a_time = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    if path.is_file() {
        return Some(path); // another thread made it while this one waited
    }
    let pattern = ensure_asset("anton-retro-pattern.webp", PATTERN)?;
    let (cols, rows) = tile_grid(tile, side);
    let part = cache_dir().join(format!("pattern-{}x{}-{side}.{}.part.png", tile.0, tile.1, std::process::id()));
    let ok = crate::command("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y", "-loop", "1", "-i"])
        .arg(&pattern)
        .args([
            "-vf",
            &format!(
                "scale={}:{}:flags=lanczos,format=rgba,tile={cols}x{rows},rotate=-{TURN_DEG}*PI/180:ow={side}:oh={side}:c=black@0",
                tile.0, tile.1
            ),
            "-frames:v",
            "1",
        ])
        .arg(&part)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        std::fs::remove_file(&part).ok();
        return None;
    }
    std::fs::rename(&part, &path).ok()?;
    Some(path)
}

/// A path written so ffmpeg's filter options read it as one value.
fn filter_path(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/").replace(':', "\\:").replace('\'', "");
    format!("'{s}'")
}

fn even(v: u32) -> u32 {
    v.max(2) & !1
}

/// High-resolution (2240x2240) anti-aliased starburst texture cached on disk
/// so rotating or displaying starbursts at 1080p/4K is razor-sharp and fast.
fn ensure_starburst_texture(preset: StarburstPreset) -> Option<PathBuf> {
    let side: u32 = 2240;
    let name = format!("starburst-{}-{side}.ppm", preset.slug());
    let path = cache_dir().join(&name);
    if path.is_file() {
        return Some(path);
    }
    let _one_at_a_time = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    if path.is_file() {
        return Some(path);
    }
    std::fs::create_dir_all(cache_dir()).ok()?;
    let (a, b) = preset.colors();
    let header = format!("P6\n{side} {side}\n255\n");
    let mut buf = Vec::with_capacity(header.len() + (side * side * 3) as usize);
    buf.extend_from_slice(header.as_bytes());
    let half = side as f32 * 0.5;
    let rays = 12.0_f32;
    for y in 0..side {
        let dy = y as f32 - half + 0.5;
        for x in 0..side {
            let dx = x as f32 - half + 0.5;
            let dist = (dx * dx + dy * dy).sqrt().max(1.0);
            let angle = dy.atan2(dx);
            // Anti-aliased ray edge: transition width scales with radius so rays are crisp everywhere.
            let aa = (dist * 0.45).clamp(2.0, 80.0);
            let t = (0.5 + (rays * angle).sin() * aa).clamp(0.0, 1.0);
            let r = (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8;
            let g = (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8;
            let bl = (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8;
            buf.push(r);
            buf.push(g);
            buf.push(bl);
        }
    }
    let part = cache_dir().join(format!("{name}.{}.part", std::process::id()));
    std::fs::write(&part, &buf).ok()?;
    std::fs::rename(&part, &path).ok()?;
    Some(path)
}

/// The ffmpeg filter graph (a lavfi source) that draws `bg` at `frame`
/// size, starting `offset` seconds into its movement. `None` when the
/// pattern pictures can't be made; the caller falls back to plain red.
pub fn source_graph(bg: Background, frame: (u32, u32), fps: (u32, u32), offset: f64) -> Option<String> {
    source_graph_with_speed(bg, frame, fps, offset, 1.0)
}

/// Like [`source_graph`], with a movement speed multiplier (`1.0` = normal).
pub fn source_graph_with_speed(bg: Background, frame: (u32, u32), fps: (u32, u32), offset: f64, speed_mul: f64) -> Option<String> {
    let spd = speed_mul.clamp(0.0, 10.0);
    let (w, h) = (even(frame.0), even(frame.1));
    let (n, d) = (fps.0.max(1), fps.1.max(1));
    let color = |c: [u8; 3]| format!("color=c=0x{}:s={w}x{h}:r={n}/{d}", hex(c));
    let size = match bg {
        Background::Color(c) => return Some(color(c)),
        Background::Generator(g) => return Some(g.graph(w, h, n, d, &format!("(T*{spd:.4}+{:.6})", offset.max(0.0) * spd))),
        // Drawn by the app, not by a filter: see `input_args_with_speed`.
        Background::Scene(..) => return None,
        Background::Gradient { preset, moving } => {
            let (a, b) = preset.colors();
            let mix = if moving {
                format!("(0.5+0.5*sin(2*PI*(X/W*0.55+Y/H*0.45+(T*{spd:.4}+{:.6})*0.18)))", offset.max(0.0) * spd)
            } else {
                "(X/W*0.6+Y/H*0.4)".to_string()
            };
            let chan = |c0: u8, c1: u8| format!("'{c0}+({c1}-{c0})*{mix}'", c1 = c1 as i32, c0 = c0 as i32);
            return Some(format!(
                "color=c=black:s=320x180:r={n}/{d},format=rgb24,geq=r={}:g={}:b={},scale={w}:{h}:flags=bicubic,setsar=1",
                chan(a[0], b[0]), chan(a[1], b[1]), chan(a[2], b[2])
            ));
        }
        Background::Starburst { preset, moving } => {
            if let Some(tex) = ensure_starburst_texture(preset) {
                let diag = (((w as f64).hypot(h as f64)).ceil() as u32 + 4).max(2240);
                let prep = if diag > 2240 {
                    format!(",scale={diag}:{diag}:flags=lanczos")
                } else {
                    String::new()
                };
                if moving && spd > 0.001 {
                    let rate = 0.45 * spd;
                    let phase = offset.max(0.0) * rate;
                    return Some(format!(
                        "movie=filename={}{prep},loop=-1:1,setpts=N*{d}/{n}/TB,rotate=a='t*{rate:.5}+{phase:.6}':ow={w}:oh={h}:bilinear=1,setsar=1",
                        filter_path(&tex),
                    ));
                } else {
                    return Some(format!(
                        "movie=filename={}{prep},loop=-1:1,setpts=N*{d}/{n}/TB,crop={w}:{h}:x='(in_w-out_w)/2':y='(in_h-out_h)/2',setsar=1",
                        filter_path(&tex),
                    ));
                }
            }
            let (a, b) = preset.colors();
            let spin = if moving { format!("(T*{spd:.4}+{:.6})*0.45", offset.max(0.0) * spd) } else { "0".to_string() };
            let ray = format!("clip(0.5+16*sin(12*(atan2(Y-H/2,X-W/2)+{spin})),0,1)");
            let chan = |c0: u8, c1: u8| format!("'{c0}+({c1}-{c0})*{ray}'", c1 = c1 as i32, c0 = c0 as i32);
            return Some(format!(
                "color=c=black:s={w}x{h}:r={n}/{d},format=rgb24,geq=r={}:g={}:b={},setsar=1",
                chan(a[0], b[0]), chan(a[1], b[1]), chan(a[2], b[2])
            ));
        }
        Background::Grid => {
            let t = format!("(T*{spd:.4}+{:.6})", offset.max(0.0) * spd);
            let line = format!("max(lt(mod(X/60+{t}*0.8,1),0.045),lt(mod(Y/60+{t}*0.5,1),0.045))");
            return Some(format!(
                "color=c=black:s=960x540:r={n}/{d},format=rgb24,geq=r='16+214*{line}':g='8+64*{line}':b='36+204*{line}',scale={w}:{h}:flags=lanczos,setsar=1"
            ));
        }
        Background::Checker => {
            let t = format!("(T*{spd:.4}+{:.6})", offset.max(0.0) * spd);
            let cell = format!("lt(mod(floor(X/48+{t}*1.2)+floor(Y/48+{t}*0.8),2),1)");
            return Some(format!(
                "color=c=black:s=960x540:r={n}/{d},format=rgb24,geq=r='28+24*{cell}':g='30+24*{cell}':b='38+28*{cell}',scale={w}:{h}:flags=neighbor,setsar=1"
            ));
        }
        Background::CrumpledPaper { moving: true } => {
            let sheet = ensure_asset("crumpled-paper-frames.webp", PAPER_FRAMES_SHEET)?;
            let time = if (spd - 1.0).abs() < 1e-4 {
                format!("(t+{:.6})", offset.max(0.0))
            } else {
                format!("(t*{spd:.4}+{:.6})", offset.max(0.0) * spd)
            };
            let idx = format!("mod(floor({time}*{PAPER_FPS}),{PAPER_FRAME_COUNT})");
            let x = format!("mod({idx},{PAPER_COLS})*{PAPER_TILE_W}");
            let y = format!("floor({idx}/{PAPER_COLS})*{PAPER_TILE_H}");
            return Some(format!(
                "movie=filename={},loop=-1:1,setpts=N*{d}/{n}/TB,crop={PAPER_TILE_W}:{PAPER_TILE_H}:x='{x}':y='{y}',scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1",
                filter_path(&sheet),
            ));
        }
        Background::CrumpledPaperFrame(frame) => {
            let sheet = ensure_asset("crumpled-paper-frames.webp", PAPER_FRAMES_SHEET)?;
            let idx = (frame.saturating_sub(1) as u32).min(PAPER_FRAME_COUNT - 1);
            let col = (idx % PAPER_COLS) * PAPER_TILE_W;
            let row = (idx / PAPER_COLS) * PAPER_TILE_H;
            return Some(format!(
                "movie=filename={},loop=-1:1,setpts=N*{d}/{n}/TB,crop={PAPER_TILE_W}:{PAPER_TILE_H}:{col}:{row},scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},setsar=1",
                filter_path(&sheet),
            ));
        }
        Background::CrumpledPaper { moving: false } | Background::Wood { .. } => {
            let wood = matches!(bg, Background::Wood { .. });
            let moving = matches!(bg, Background::Wood { moving: true });
            let image = if wood {
                ensure_asset("walnut.webp", include_bytes!("../../retrocut-app/assets/backgrounds/walnut.webp"))?
            } else {
                ensure_asset("crumpled-paper.webp", include_bytes!("../../retrocut-app/assets/backgrounds/crumpled-paper.webp"))?
            };
            let time = format!("(t*{spd:.4}+{:.6})", offset.max(0.0) * spd);
            let (pad, x, y) = match (moving, wood) {
                (false, _) => (0, "0".into(), "0".into()),
                (true, true) => (56, format!("22*sin({time}*0.43)"), format!("15*cos({time}*0.31)")),
                (true, false) => unreachable!(),
            };
            let (wide, high) = (w + pad, h + pad);
            return Some(format!(
                "movie=filename={},loop=-1:1,setpts=N*{d}/{n}/TB,scale={wide}:{high}:force_original_aspect_ratio=increase,crop={w}:{h}:x='(in_w-out_w)/2+{x}':y='(in_h-out_h)/2+{y}',setsar=1",
                filter_path(&image),
            ));
        }
        Background::AntonRetro { size } => size,
    };
    let tile = tile_size(size, (w, h));
    let side = texture_side(tile, (w, h));
    let texture = ensure_texture(tile, side)?;
    let wash = ensure_asset("anton-retro-gradient.webp", WASH)?;
    let (x, y) = crop_exprs(tile, speed((w, h)) * spd, offset.max(0.0));
    Some(format!(
        "{base},format=rgba[base];\
         movie=filename={tex},loop=-1:1,setpts=N*{d}/{n}/TB,crop={w}:{h}:x='{x}':y='{y}',format=rgba,colorchannelmixer=aa=0.25[pat];\
         movie=filename={wash},loop=-1:1,setpts=N*{d}/{n}/TB,scale={w}:{h},format=rgba,colorchannelmixer=aa=0.10[wash];\
         color=c=black@0.1:s={w}x{h}:r={n}/{d},format=rgba[dark];\
         [base][pat]overlay=shortest=1:format=rgb[a];[a][wash]overlay=shortest=1:format=rgb[b];[b][dark]overlay=shortest=1:format=rgb",
        base = color(RED),
        tex = filter_path(&texture),
        wash = filter_path(&wash),
    ))
}

/// ffmpeg input arguments for `bg` at `frame` size, `len` seconds long,
/// `offset` seconds into its movement (the clip's source time, so a
/// trimmed or split clip carries on where it was).
///
/// May run ffmpeg once to make the pattern picture, so call it off the UI
/// thread.
pub fn input_args(bg: Background, frame: (u32, u32), fps: (u32, u32), len: f64, offset: f64) -> Vec<OsString> {
    input_args_with_speed(bg, frame, fps, len, offset, 1.0)
}

/// Like [`input_args`], with a movement speed multiplier (`1.0` = normal).
pub fn input_args_with_speed(bg: Background, frame: (u32, u32), fps: (u32, u32), len: f64, offset: f64, speed_mul: f64) -> Vec<OsString> {
    let (w, h) = (even(frame.0), even(frame.1));
    if let Background::Scene(scene, colours) = bg {
        // The app draws these and ffmpeg reads the frames from it.
        if let Some(args) = crate::scenes::stream_args_with(scene, colours, (w, h), fps, len, offset, speed_mul) {
            return args;
        }
    }
    let graph = source_graph_with_speed(bg, frame, fps, offset, speed_mul)
        .unwrap_or_else(|| format!("color=c=0x{}:s={w}x{h}:r={}/{}", hex(RED), fps.0.max(1), fps.1.max(1)));
    ["-f", "lavfi", "-t", &format!("{:.6}", len.max(0.001)), "-i", &graph].map(OsString::from).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_round_trip() {
        for bg in [
            Background::AntonRetro { size: DEFAULT_SIZE },
            Background::AntonRetro { size: 800 },
            Background::Color([0, 0, 0]),
            Background::Color(RED),
            Background::Color([0x12, 0xab, 0xff]),
            Background::Scene(Scene::Aurora, None),
            Background::Scene(Scene::Glass, None),
            Background::Scene(Scene::Orbs, None),
            Background::Scene(Scene::Ribbons, None),
            Background::Scene(Scene::Prism, None),
            Background::Scene(Scene::Dotwave, None),
        ] {
            assert_eq!(parse(&bg.path()), Some(bg), "{:?}", bg.path());
            assert!(is_generated(&bg.path()));
        }
        assert_eq!(Background::AntonRetro { size: DEFAULT_SIZE }.path(), PathBuf::from("antoncut-bg:anton-retro"));
    }

    #[test]
    fn real_files_and_nonsense_are_not_backgrounds() {
        for p in ["C:/clips/a.mp4", "antoncut-bg:color/12345", "antoncut-bg:color/zzzzzz", "antoncut-bg:stars", "antoncut-bg:blurred-clip"] {
            assert_eq!(parse(Path::new(p)), None, "{p}");
        }
        assert!(!is_generated(Path::new("C:/clips/a.mp4")));
        assert!(is_generated(Path::new(BLURRED_CLIP)) && is_blurred_clip(Path::new(BLURRED_CLIP)));
    }

    #[test]
    fn pattern_size_is_read_and_kept_in_the_sites_range() {
        assert_eq!(parse(Path::new("antoncut-bg:anton-retro?size=1800")), Some(Background::AntonRetro { size: 1800 }));
        assert_eq!(parse(Path::new("antoncut-bg:anton-retro?size=99999")), Some(Background::AntonRetro { size: 3000 }));
        assert_eq!(parse(Path::new("antoncut-bg:anton-retro?size=x")), Some(Background::AntonRetro { size: DEFAULT_SIZE }));
    }

    #[test]
    fn names_read_well() {
        assert_eq!(Background::AntonRetro { size: 1200 }.name(), "Anton Retro");
        assert_eq!(Background::AntonRetro { size: 800 }.name(), "Anton Retro (small)");
        assert_eq!(Background::Color(RED).name(), "Anton Retro red");
        assert_eq!(Background::Color([1, 2, 3]).name(), "Colour #010203");
        assert_eq!(Background::Scene(Scene::Dotwave, None).name(), "Dotwave");
        assert_eq!(Background::Scene(Scene::Prism, None).path(), PathBuf::from("antoncut-bg:scene/prism"));
        assert!(Background::Scene(Scene::Orbs, None).animated());
    }

    #[test]
    fn a_short_gets_the_same_tiles_as_a_widescreen_video() {
        assert_eq!(tile_size(1200, (1920, 1080)), (1200, 675));
        assert_eq!(tile_size(1200, (1080, 1920)), (1200, 675));
        // 4K is twice the size; the preview is about half.
        assert_eq!(tile_size(1200, (3840, 2160)), (2400, 1350));
        assert_eq!(tile_size(1200, (960, 540)), (608, 342));
        assert_eq!(speed((1080, 1920)), 10.0);
        // Both shapes share one turned picture.
        assert_eq!(texture_side((1200, 675), (1920, 1080)), texture_side((1200, 675), (1080, 1920)));
    }

    #[test]
    fn the_turned_layout_covers_the_whole_square() {
        for frame in [(1920, 1080), (1080, 1920), (96, 54), (3840, 2160)] {
            let tile = tile_size(1200, frame);
            let side = texture_side(tile, frame);
            let (cols, rows) = tile_grid(tile, side);
            let radius = (cols * tile.0).min(rows * tile.1) as f64 / 2.0;
            assert!(radius >= side as f64 * 0.7072, "{frame:?}: radius {radius}, side {side}");
        }
    }

    #[test]
    fn the_window_stays_on_the_picture_over_a_full_cycle() {
        for size in [800, 1200, 1800] {
            for frame in [(1920u32, 1080u32), (1080, 1920)] {
                let tile = tile_size(size, frame);
                let side = texture_side(tile, frame) as f64;
                let v = speed(frame);
                // Both axes repeat within 2 x 120 s at every size here.
                let mut t = 0.0;
                while t < 2.0 * size as f64 / v {
                    let (x, y) = crop_at(tile, v, t);
                    assert!(x >= 0.0 && y >= 0.0, "{size} {frame:?} at {t}: {x},{y}");
                    assert!(x + frame.0 as f64 <= side && y + frame.1 as f64 <= side, "{size} {frame:?} at {t}: {x},{y} side {side}");
                    t += 0.05;
                }
                // Just under a whole tile in each direction too.
                for (mx, my) in [(0.999, 0.0), (0.0, 0.999), (0.999, 0.999)] {
                    let (c, s) = turn();
                    let (bx, by) = crop_origin(tile);
                    let (mx, my) = (mx * tile.0 as f64, my * tile.1 as f64);
                    let (x, y) = (bx - (c * mx + s * my), by + s * mx - c * my);
                    assert!(x >= 0.0 && y >= 0.0 && x + frame.0 as f64 <= side && y + frame.1 as f64 <= side);
                }
            }
        }
    }

    #[test]
    fn moving_one_whole_tile_lands_on_the_same_window() {
        // Across repeats every 120 s (1200 px), down every 67.5 s (675 px);
        // after 1080 s both have, so the window is back where it was.
        let tile = (1200, 675);
        let (a, b) = (crop_at(tile, 10.0, 3.0), crop_at(tile, 10.0, 3.0 + 1080.0));
        assert!((a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6);
    }

    #[test]
    fn crop_expressions_carry_the_offset() {
        let (x, y) = crop_exprs((1200, 675), 10.0, 42.5);
        assert!(x.contains("t+42.500000") && y.contains("mod(10.000000*(t+42.500000),675)"), "{x} / {y}");
        assert!(x.starts_with("1374-"), "{x}");
    }

    #[test]
    fn filter_paths_escape_the_drive_colon() {
        assert_eq!(filter_path(Path::new("C:\\Users\\a b\\x.png")), "'C\\:/Users/a b/x.png'");
    }

    #[test]
    fn colours_need_no_files() {
        let g = source_graph(Background::Color([0, 0, 0]), (1080, 1920), (30, 1), 0.0).unwrap();
        assert_eq!(g, "color=c=0x000000:s=1080x1920:r=30/1");
    }

    #[test]
    fn an_abstract_look_reaches_ffmpeg_exactly_as_the_app_draws_it() {
        // What the viewer and the export read is the app's own drawing, at
        // the clip's own time: 12.5 s in, the second frame.
        for (frame, bg) in [((160, 90), Scene::Ribbons), ((90, 160), Scene::Dotwave), ((96, 120), Scene::Prism)] {
            let out = crate::command("ffmpeg")
                .args(["-v", "error", "-nostdin"])
                .args(input_args(Background::Scene(bg, None), frame, (30, 1), 0.5, 12.5))
                .args(["-vf", r"select=eq(n\,1)", "-frames:v", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .expect("ffmpeg runs");
            assert!(out.stdout == crate::scenes::render(bg, frame, 12.5 + 1.0 / 30.0), "{bg:?} at {frame:?}: {} bytes", out.stdout.len());
        }
    }

    #[test]
    fn crumpled_paper_animated_steps_through_sprite_sheet() {
        let g = source_graph(Background::CrumpledPaper { moving: true }, (1920, 1080), (30, 1), 0.0).unwrap();
        assert!(g.contains("crumpled-paper-frames.webp"), "{g}");
        assert!(g.contains("crop=1280:720:x='mod(mod(floor((t+0.000000)*8),8),4)*1280'"), "{g}");
        let still = source_graph(Background::CrumpledPaper { moving: false }, (1920, 1080), (30, 1), 0.0).unwrap();
        assert!(still.contains("crumpled-paper.webp"), "{still}");
    }
}
