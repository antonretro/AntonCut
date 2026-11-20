//! Titles: text on top of the video, attached to a storyline clip so they
//! move with it (like connected clips).
//!
//! The look is plain data so it can be stored, shown in the viewer and
//! burned into the export the same way (as ASS subtitle events).

use crate::time::Time;
use crate::timeline::{ClipId, Timeline};
use serde::{Deserialize, Serialize};

pub type TitleId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Anim {
    None,
    #[default]
    Fade,
    /// Grows in with a little overshoot.
    Pop,
    SlideUp,
    /// Drops into place from above (the partner of `SlideUp`).
    SlideDown,
    /// Letters appear one by one.
    Typewriter,
    /// Elastic spring bounce with two oscillations.
    Bounce,
    /// Slides in from the left edge.
    SlideLeft,
    /// Slams down from 220% scale to 100%.
    ZoomSlam,
    /// Stepped CRT / terminal flicker-in.
    GlitchIn,
    /// Resolve "Crash Zoom" title curve (0.6x -> 1.0x Quad in, 1.0x -> 1.4x out).
    CrashZoom,
    /// Animated `#10 -> #1` ranking number countdown during entry.
    CountDown,
}

impl Anim {
    pub const ALL: [Anim; 12] = [
        Anim::None,
        Anim::Fade,
        Anim::Pop,
        Anim::SlideUp,
        Anim::SlideDown,
        Anim::Typewriter,
        Anim::Bounce,
        Anim::SlideLeft,
        Anim::ZoomSlam,
        Anim::GlitchIn,
        Anim::CrashZoom,
        Anim::CountDown,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Anim::None => "None",
            Anim::Fade => "Fade",
            Anim::Pop => "Pop",
            Anim::SlideUp => "Slide up",
            Anim::SlideDown => "Slide down",
            Anim::Typewriter => "Typewriter",
            Anim::Bounce => "Bounce",
            Anim::SlideLeft => "Slide left",
            Anim::ZoomSlam => "Zoom slam",
            Anim::GlitchIn => "Glitch in",
            Anim::CrashZoom => "Crash zoom",
            Anim::CountDown => "Count Down",
        }
    }
}

/// Computes the display string at `local` seconds; for [`Anim::CountDown`],
/// the first `#<n>` token ticks down from `#(n + 9)` to `#n` before locking in.
pub fn animated_text(text: &str, anim: Anim, local: f64, anim_secs: f32) -> String {
    if anim != Anim::CountDown {
        return text.to_string();
    }
    let secs = anim_secs.max(0.05) as f64;
    let p = (local / secs).clamp(0.0, 1.0);
    if p >= 0.88 {
        return text.to_string();
    }
    if let Some(hash_pos) = text.find('#') {
        let rest = &text[hash_pos + 1..];
        let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len > 0 {
            if let Ok(target) = rest[..digits_len].parse::<i32>() {
                let start_num = (target + 9).min(99);
                let steps = (start_num - target).max(1);
                let idx = ((p / 0.88) * steps as f64).floor() as i32;
                let shown = (start_num - idx).max(target);
                let mut out = String::with_capacity(text.len() + 2);
                out.push_str(&text[..hash_pos]);
                out.push('#');
                out.push_str(&shown.to_string());
                out.push_str(&rest[digits_len..]);
                return out;
            }
        }
    }
    text.to_string()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TitleLook {
    /// Font name as installed (e.g. "Poppins Black").
    pub font: String,
    /// Letter size as a fraction of the frame's shorter side.
    pub size: f32,
    /// Size of the second and later lines, relative to the first.
    pub sub_size: f32,
    pub fill: [u8; 3],
    pub outline: [u8; 3],
    /// Outline width (or box padding) as a fraction of the letter size.
    pub outline_size: f32,
    pub shadow: bool,
    /// Shadow distance, times the usual.
    pub shadow_size: f32,
    /// How dark the shadow is, 0 to 1.
    pub shadow_dark: f32,
    /// The shadow's colour.
    pub shadow_colour: [u8; 3],
    /// Which way the shadow falls, degrees: 0 right, 90 down.
    pub shadow_angle: f32,
    /// How soft the shadow is, as a share of the letter size (0 = sharp).
    pub shadow_blur: f32,
    /// Text on a solid box (in `outline`'s colour) instead of an outline.
    pub boxed: bool,
    /// Where the anchor point sits, as fractions of the frame (0..1).
    pub pos: [f32; 2],
    /// Which point of the text block sits at `pos`, as a numpad digit:
    /// 7 8 9 top, 4 5 6 middle, 1 2 3 bottom.
    pub anchor: u8,
    pub anim: Anim,
    /// Fade out at the end.
    pub fade_out: bool,
    /// Length of the in animation, seconds.
    pub anim_secs: f32,
    /// Colour of the word being spoken, for word-by-word captions (as the
    /// AutoSubs captions in Resolve draw them). `None` = no highlight.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<[u8; 3]>,
    /// Seconds from the title's start when each word (split on spaces,
    /// line after line) becomes the spoken one. Used with `highlight`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub word_starts: Vec<f32>,
    /// Zoom, see-through and shift over time on top of the animation, kept
    /// as keyframes so they stay editable. A Resolve transition on a
    /// title's edge (Zoom In and Out, Crash Zoom, a dissolve) comes in as these.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<TitleKey>,
    /// The "impact" entrance the keys were made from, so its settings can be
    /// shown and changed (see [`impact_keys`]). `None` for other keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impact: Option<Impact>,
}

/// Settings of an impact entrance: where it comes from, how far, how long
/// until it settles, and how much it bounces (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Impact {
    pub from_above: bool,
    pub travel: f32,
    pub secs: f32,
    pub bounce: f32,
}

impl Impact {
    pub fn keys(&self) -> Vec<TitleKey> {
        impact_keys(self.from_above, self.travel, self.secs, self.bounce)
    }
}

/// One keyframe of a title's [`TitleLook::keys`]. Values in between are
/// straight lines; before the first and after the last they hold.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TitleKey {
    /// Seconds from the title's start.
    pub at: f32,
    /// Size, about the middle of the frame (Resolve zooms a whole title
    /// layer that way, so the text moves outwards as it grows).
    pub zoom: f32,
    pub opacity: f32,
    /// Move, as shares of the frame (right and down are positive).
    pub shift: [f32; 2],
}

impl Default for TitleKey {
    fn default() -> Self {
        TitleKey { at: 0.0, zoom: 1.0, opacity: 1.0, shift: [0.0, 0.0] }
    }
}

impl TitleKey {
    /// Where a point of the frame (`pos`, shares of the frame) ends up.
    pub fn place(&self, pos: [f32; 2]) -> [f32; 2] {
        [0.5 + (pos[0] - 0.5) * self.zoom + self.shift[0], 0.5 + (pos[1] - 0.5) * self.zoom + self.shift[1]]
    }
}

/// An "impact" entrance as keyframes (so it stays editable): the title
/// falls in from above (`from_above`) or shoots up from below, speeding up
/// like it's thrown, overshoots its place on impact, then bounces back and
/// settles. Two titles made with opposite directions and the same timing
/// hit each other in the middle at the same moment.
///
/// - `travel`: how far it comes from, as a share of the frame's height.
/// - `secs`: time until it settles (the hit lands at about 55% of this).
/// - `bounce`: 0 (no overshoot) to 1 (springy).
pub fn impact_keys(from_above: bool, travel: f32, secs: f32, bounce: f32) -> Vec<TitleKey> {
    let dir = if from_above { -1.0 } else { 1.0 }; // where it starts: up is negative
    let (travel, secs, bounce) = (travel.clamp(0.02, 1.5), secs.clamp(0.1, 3.0), bounce.clamp(0.0, 1.0));
    let hit = secs * 0.55;
    // The overshoot past its place on impact, then two smaller rebounds.
    let over = 0.045 * bounce;
    let rebounds = [(hit + (secs - hit) * 0.35, -over * 0.45), (hit + (secs - hit) * 0.7, over * 0.15), (secs, 0.0)];
    let mut keys = Vec::new();
    // The fall: ease in (speeding up), sampled every frame or so.
    let steps = ((hit * 40.0).ceil() as usize).max(4);
    for i in 0..=steps {
        let t = hit * i as f32 / steps as f32;
        let x = i as f32 / steps as f32;
        let eased = x * x * x; // cubic ease-in: slow start, fast hit
        // Lands `over` past its place, on the far side from where it came.
        let y = dir * travel * (1.0 - eased) - dir * over * eased;
        let opacity = (x * 4.0).min(1.0);
        keys.push(TitleKey { at: t, zoom: 1.0, opacity, shift: [0.0, y] });
    }
    // Bounce back towards where it came from, ease out between rebounds.
    let mut last = (hit, -dir * over);
    for (at, off) in rebounds {
        let target = -dir * off;
        let n = (((at - last.0) * 40.0).ceil() as usize).max(2);
        for i in 1..=n {
            let x = i as f32 / n as f32;
            let e = 1.0 - (1.0 - x) * (1.0 - x); // ease out
            keys.push(TitleKey { at: last.0 + (at - last.0) * x, zoom: 1.0, opacity: 1.0, shift: [0.0, last.1 + (target - last.1) * e] });
        }
        last = (at, target);
    }
    keys
}

/// The title's keyframed zoom, opacity and shift at `local` seconds.
pub fn key_state(look: &TitleLook, local: f64) -> TitleKey {
    let keys = &look.keys;
    let local = local as f32;
    let Some(first) = keys.first() else { return TitleKey::default() };
    if local <= first.at {
        return TitleKey { at: local, ..*first };
    }
    for w in keys.windows(2) {
        if local < w[1].at {
            let k = (local - w[0].at) / (w[1].at - w[0].at).max(1e-6);
            let l = |a: f32, b: f32| a + (b - a) * k;
            return TitleKey {
                at: local,
                zoom: l(w[0].zoom, w[1].zoom),
                opacity: l(w[0].opacity, w[1].opacity),
                shift: [l(w[0].shift[0], w[1].shift[0]), l(w[0].shift[1], w[1].shift[1])],
            };
        }
    }
    keys.last().map_or_else(TitleKey::default, |k| TitleKey { at: local, ..*k })
}

/// Which word (counted over all lines) is being spoken at `local` seconds,
/// for a title with a highlight colour and word timings.
pub fn spoken_word(look: &TitleLook, local: f64) -> Option<usize> {
    look.highlight?;
    look.word_starts.iter().rposition(|s| (*s as f64) <= local + 1e-6)
}

/// The softest a title's shadow goes ([`TitleLook::shadow_blur`]), as a
/// share of the letter size. Softer than this, a blur loses the letters'
/// shape and becomes a grey cloud.
pub const SHADOW_BLUR_MAX: f32 = 0.15;

impl TitleLook {
    /// Where the shadow falls from the text, as shares of the letter size.
    pub fn shadow_offset(&self) -> (f32, f32) {
        let d = 0.05 * std::f32::consts::SQRT_2 * self.shadow_size.clamp(0.0, 4.0);
        let a = self.shadow_angle.to_radians();
        (d * a.cos(), d * a.sin())
    }
}

impl Default for TitleLook {
    fn default() -> Self {
        TitleLook {
            font: "Open Sans ExtraBold".into(),
            size: 0.09,
            sub_size: 0.6,
            fill: [255, 255, 255],
            outline: [0, 0, 0],
            outline_size: 0.08,
            shadow: true,
            shadow_size: 1.0,
            shadow_dark: 0.5,
            shadow_colour: [0, 0, 0],
            shadow_angle: 45.0,
            shadow_blur: 0.0,
            boxed: false,
            pos: [0.5, 0.5],
            anchor: 5,
            anim: Anim::Fade,
            fade_out: true,
            anim_secs: 0.4,
            highlight: None,
            word_starts: Vec::new(),
            keys: Vec::new(),
            impact: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Title {
    pub id: TitleId,
    /// The storyline clip it is attached to.
    pub anchor: ClipId,
    /// Start, measured from the anchor clip's start.
    pub offset: Time,
    pub duration: Time,
    /// Lines separated by "\n".
    pub text: String,
    pub look: TitleLook,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_caption: bool,
    /// Title layer row (`Some(1)` = T1, `Some(2)` = T2...). `None` packs
    /// automatically onto the first free row so overlapping titles never cover
    /// each other on the timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane: Option<usize>,
}

/// Ready-made looks: (id, name, default text, look).
pub fn presets() -> Vec<(&'static str, &'static str, &'static str, TitleLook)> {
    let base = TitleLook::default();
    let accent = [255, 122, 26];
    vec![
        (
            "top10_must_have",
            "Top 10 Must Have",
            "TOP 10",
            // Big and plain over the footage; "MUST HAVE" rises in under it
            // (see `preset_companions`), so the two meet in the middle.
            TitleLook { font: "Gilroy Black".into(), size: 0.42, fill: [255, 255, 255], outline: [0, 0, 0], outline_size: 0.0, shadow: true, shadow_blur: 0.35, shadow_dark: 0.45, pos: [0.5, 0.37], anchor: 5, anim: Anim::None, keys: impact_keys(true, 0.45, 0.7, 0.8), impact: Some(Impact { from_above: true, travel: 0.45, secs: 0.7, bounce: 0.8 }), ..base.clone() },
        ),
        (
            "top10_switch_card",
            "Switch Top 10 Hero",
            "#10\nSUPER MARIO ODYSSEY",
            TitleLook { font: "LEMON MILK Bold".into(), size: 0.14, sub_size: 0.48, fill: [255, 255, 255], outline: [0, 0, 0], outline_size: 0.08, shadow: true, pos: [0.5, 0.5], anchor: 5, anim: Anim::CrashZoom, anim_secs: 0.35, ..base.clone() },
        ),
        (
            "rank_ticker",
            "🔢 #10→#1 Rank Ticker",
            "#1\nGAME OF THE YEAR",
            TitleLook { font: "LEMON MILK Bold Italic".into(), size: 0.16, sub_size: 0.42, fill: [255, 225, 74], outline: [0, 0, 0], outline_size: 0.09, shadow: true, pos: [0.5, 0.5], anchor: 5, anim: Anim::CountDown, anim_secs: 0.85, ..base.clone() },
        ),
        (
            "top10_switch_corner",
            "Switch Top 10 Lower",
            "#10  SUPER MARIO ODYSSEY\nNintendo Switch · 2017",
            TitleLook { font: "LEMON MILK Bold Italic".into(), size: 0.062, sub_size: 0.55, fill: [255, 255, 255], outline: [230, 0, 18], outline_size: 0.28, boxed: true, shadow: false, pos: [0.06, 0.86], anchor: 1, anim: Anim::SlideLeft, anim_secs: 0.35, ..base.clone() },
        ),
        (
            "lemon_milk_hero",
            "Lemon Milk Statement",
            "TOP 10 SWITCH GAMES",
            TitleLook { font: "LEMON MILK Bold".into(), size: 0.11, fill: [255, 255, 255], outline: [0, 0, 0], outline_size: 0.09, shadow: true, pos: [0.5, 0.5], anchor: 5, anim: Anim::CrashZoom, anim_secs: 0.35, ..base.clone() },
        ),
        (
            "shorts_hook",
            "Shorts Hook Title",
            "WAIT FOR IT...",
            TitleLook { font: "Open Sans SemiCondensed ExtraBold".into(), size: 0.095, fill: [255, 225, 74], outline: [0, 0, 0], outline_size: 0.10, shadow: true, pos: [0.5, 0.22], anchor: 8, anim: Anim::Pop, anim_secs: 0.28, ..base.clone() },
        ),
        ("basic", "Basic Title", "Your title", base.clone()),
        (
            "big",
            "Big Bold",
            "NO WAY",
            TitleLook { font: "Poppins Black".into(), size: 0.16, outline_size: 0.1, anim: Anim::Pop, anim_secs: 0.35, ..base.clone() },
        ),
        (
            "lower",
            "Lower Third",
            "Anton Retro\nRetro gaming & decomps",
            TitleLook { size: 0.055, sub_size: 0.62, outline: accent, outline_size: 0.28, boxed: true, shadow: false, pos: [0.06, 0.86], anchor: 1, anim: Anim::SlideUp, ..base.clone() },
        ),
        (
            "number",
            "Top 10 Number",
            "#10\nGame name",
            TitleLook { font: "Poppins Black".into(), size: 0.2, sub_size: 0.32, fill: [255, 225, 74], outline_size: 0.07, pos: [0.06, 0.5], anchor: 4, anim: Anim::Pop, ..base.clone() },
        ),
        (
            "boxed",
            "Boxed",
            "Step 1: Back up your SD card",
            TitleLook { size: 0.06, fill: [0, 0, 0], outline: [255, 255, 255], outline_size: 0.3, boxed: true, shadow: false, pos: [0.5, 0.12], anchor: 8, ..base.clone() },
        ),
        (
            "chapter",
            "Chapter Card",
            "Chapter 2\nThe decomp begins",
            TitleLook { size: 0.1, sub_size: 0.45, outline_size: 0.05, anim: Anim::Fade, anim_secs: 0.7, ..base.clone() },
        ),
        (
            "subscribe",
            "Subscribe",
            "SUBSCRIBE",
            TitleLook { font: "Poppins Black".into(), size: 0.06, outline: [230, 33, 23], outline_size: 0.35, boxed: true, shadow: false, pos: [0.5, 0.85], anchor: 2, anim: Anim::Pop, ..base.clone() },
        ),
        (
            "retro",
            "Retro Pixel",
            "PLAYER 1 START",
            TitleLook { font: "Press Start 2P".into(), size: 0.055, fill: [255, 225, 74], outline: [120, 20, 10], outline_size: 0.12, anim: Anim::Typewriter, anim_secs: 0.8, ..base.clone() },
        ),
        (
            "caption",
            "Typewriter Note",
            "loading save file...",
            TitleLook { font: "Open Sans ExtraBold".into(), size: 0.05, outline_size: 0.1, pos: [0.5, 0.88], anchor: 2, anim: Anim::Typewriter, anim_secs: 1.0, ..base.clone() },
        ),
        (
            "switch_banner",
            "Nintendo Banner",
            "Super Mario 64\nNintendo 64 · 1996",
            TitleLook { font: "Poppins Black".into(), size: 0.056, sub_size: 0.58, fill: [255, 255, 255], outline: [230, 0, 18], outline_size: 0.30, boxed: true, shadow: false, pos: [0.06, 0.12], anchor: 7, anim: Anim::SlideLeft, anim_secs: 0.4, ..base.clone() },
        ),
        (
            "source_card",
            "Source Citation",
            "Source: GitHub / decomp",
            TitleLook { font: "Open Sans ExtraBold".into(), size: 0.038, fill: [240, 240, 245], outline: [24, 26, 36], outline_size: 0.28, boxed: true, shadow: false, pos: [0.94, 0.08], anchor: 9, anim: Anim::Fade, anim_secs: 0.35, ..base.clone() },
        ),
        (
            "vs_badge",
            "VS Comparison",
            "ORIGINAL  vs  DECOMP",
            TitleLook { font: "Poppins Black".into(), size: 0.072, fill: [255, 225, 74], outline: [0, 0, 0], outline_size: 0.12, pos: [0.5, 0.10], anchor: 8, anim: Anim::ZoomSlam, anim_secs: 0.3, ..base.clone() },
        ),
        (
            "alert_stamp",
            "Alert Stamp",
            "PATCHED",
            TitleLook { font: "Poppins Black".into(), size: 0.12, fill: [255, 255, 255], outline: [230, 0, 18], outline_size: 0.26, boxed: true, shadow: false, pos: [0.5, 0.5], anchor: 5, anim: Anim::ZoomSlam, anim_secs: 0.28, ..base.clone() },
        ),
        (
            "boss_intro",
            "Boss / Level Intro",
            "WORLD 8-4\nTHE FINAL FORTRESS",
            TitleLook { font: "Press Start 2P".into(), size: 0.065, sub_size: 0.52, fill: [255, 255, 255], outline: [0, 0, 0], outline_size: 0.12, pos: [0.5, 0.5], anchor: 5, anim: Anim::GlitchIn, anim_secs: 0.65, ..base.clone() },
        ),
        (
            "corner_bug",
            "Corner Watermark",
            "@AntonRetro",
            TitleLook { font: "Poppins Black".into(), size: 0.036, fill: [255, 255, 255], outline: [0, 0, 0], outline_size: 0.09, pos: [0.94, 0.92], anchor: 3, anim: Anim::Fade, anim_secs: 0.4, ..base.clone() },
        ),
        (
            "breaking_news",
            "Breaking News",
            "BREAKING NEWS\nUpdate just dropped",
            TitleLook { font: "Poppins Black".into(), size: 0.058, sub_size: 0.62, fill: [255, 255, 255], outline: [200, 16, 24], outline_size: 0.34, boxed: true, shadow: false, pos: [0.06, 0.88], anchor: 1, anim: Anim::SlideLeft, anim_secs: 0.3, ..base.clone() },
        ),
        (
            "vhs_timestamp",
            "VHS Timestamp",
            "PLAY  00:01:24\nNOV 14 1998",
            TitleLook { font: "Press Start 2P".into(), size: 0.036, sub_size: 0.85, fill: [240, 245, 255], outline: [0, 0, 0], outline_size: 0.12, shadow: true, pos: [0.05, 0.08], anchor: 7, anim: Anim::GlitchIn, anim_secs: 0.35, ..base.clone() },
        ),
        (
            "gaming_hud",
            "Gaming Score HUD",
            "SCORE  009450\nWORLD 1-1",
            TitleLook { font: "Press Start 2P".into(), size: 0.038, sub_size: 0.82, fill: [255, 225, 74], outline: [18, 22, 42], outline_size: 0.14, shadow: false, pos: [0.05, 0.08], anchor: 7, anim: Anim::None, anim_secs: 0.25, ..base.clone() },
        ),
        (
            "meme_impact",
            "Meme Bold",
            "WAIT A MINUTE",
            TitleLook { font: "Poppins Black".into(), size: 0.11, fill: [255, 255, 255], outline: [0, 0, 0], outline_size: 0.14, shadow: false, pos: [0.5, 0.12], anchor: 8, anim: Anim::Pop, anim_secs: 0.22, ..base.clone() },
        ),
        (
            "neon_cyber",
            "Neon Cyber",
            "NEXT LEVEL\nARCADE EDITION",
            TitleLook { font: "LEMON MILK Bold".into(), size: 0.095, sub_size: 0.45, fill: [80, 245, 255], outline: [180, 20, 140], outline_size: 0.10, shadow: true, pos: [0.5, 0.5], anchor: 5, anim: Anim::GlitchIn, anim_secs: 0.45, ..base.clone() },
        ),
        (
            "comic_callout",
            "Comic Pop",
            "BOOM!",
            TitleLook { font: "Poppins Black".into(), size: 0.17, fill: [255, 230, 50], outline: [15, 15, 20], outline_size: 0.14, shadow: true, pos: [0.5, 0.48], anchor: 5, anim: Anim::Bounce, anim_secs: 0.45, ..base.clone() },
        ),
        (
            "quote_card",
            "Quote Card",
            "\"It just works.\"\n— Developer Notes",
            TitleLook { font: "Open Sans SemiCondensed ExtraBold".into(), size: 0.068, sub_size: 0.52, fill: [245, 245, 250], outline: [0, 0, 0], outline_size: 0.06, shadow: true, pos: [0.5, 0.5], anchor: 5, anim: Anim::Fade, anim_secs: 0.6, ..base.clone() },
        ),
        (
            "like_bell",
            "Like & Bell",
            "LIKE + SUBSCRIBE",
            TitleLook { font: "Poppins Black".into(), size: 0.052, fill: [18, 18, 22], outline: [255, 214, 48], outline_size: 0.34, boxed: true, shadow: false, pos: [0.5, 0.87], anchor: 2, anim: Anim::Bounce, anim_secs: 0.45, ..base.clone() },
        ),
        (
            "spoiler_warn",
            "Spoiler Warning",
            "SPOILER WARNING\nSkip ahead if you haven't played",
            TitleLook { font: "LEMON MILK Bold".into(), size: 0.064, sub_size: 0.52, fill: [255, 225, 74], outline: [180, 18, 24], outline_size: 0.28, boxed: true, shadow: false, pos: [0.5, 0.16], anchor: 8, anim: Anim::ZoomSlam, anim_secs: 0.3, ..base.clone() },
        ),
        (
            "minimal_credit",
            "Minimal Credit",
            "Edited in AntonCut",
            TitleLook { font: "Open Sans ExtraBold".into(), size: 0.04, fill: [220, 226, 238], outline: [0, 0, 0], outline_size: 0.07, shadow: true, pos: [0.05, 0.92], anchor: 1, anim: Anim::Fade, anim_secs: 0.5, ..base },
        ),
    ]
}

pub fn preset(id: &str) -> Option<(&'static str, TitleLook)> {
    presets().into_iter().find(|p| p.0 == id).map(|p| (p.2, p.3))
}

/// More titles a preset adds alongside its own, at the same time and for
/// the same length: "Top 10 Must Have" is two lines that come in from
/// opposite sides, so each is a title of its own.
pub fn preset_companions(id: &str) -> Vec<(&'static str, TitleLook)> {
    match id {
        "top10_must_have" => {
            let (_, top) = preset(id).expect("listed above");
            vec![("MUST HAVE", TitleLook { size: 0.27, pos: [0.5, 0.67], keys: impact_keys(false, 0.45, 0.7, 0.8), impact: Some(Impact { from_above: false, travel: 0.45, secs: 0.7, bounce: 0.8 }), ..top })]
        }
        _ => Vec::new(),
    }
}

pub const DEFAULT_SECS: f64 = 4.0;

impl Timeline {
    pub fn title(&self, id: TitleId) -> Option<&Title> {
        self.titles.iter().find(|t| t.id == id)
    }

    /// Timeline start of a title.
    pub fn title_start(&self, t: &Title) -> Option<Time> {
        self.span_of(t.anchor).ok().map(|s| s.start + t.offset)
    }

    /// Add a title at timeline time `at`, attached to the storyline clip there
    /// (or the last clip when `at` is past the end).
    pub fn add_title(&mut self, at: Time, duration: Time, text: &str, look: TitleLook) -> Result<TitleId, crate::EditError> {
        if duration <= Time::ZERO {
            return Err(crate::EditError::ZeroLength);
        }
        let span = self.span_at(at).or_else(|| self.spans().last().copied()).ok_or(crate::EditError::NothingThere)?;
        let id = self.fresh_id();
        let offset = (at - span.start).max(Time::ZERO);
        self.titles.push(Title { id, anchor: span.id, offset, duration, text: text.into(), look, is_caption: false, lane: None });
        Ok(id)
    }

    pub fn remove_title(&mut self, id: TitleId) -> Result<Title, crate::EditError> {
        let i = self.titles.iter().position(|t| t.id == id).ok_or(crate::EditError::NoSuchClip(id))?;
        Ok(self.titles.remove(i))
    }

    /// Move a title so it starts at timeline time `at` (re-attaching it to
    /// the clip there).
    pub fn move_title(&mut self, id: TitleId, at: Time) -> Result<(), crate::EditError> {
        self.move_title_to(id, at, None)
    }

    /// Move a title to timeline time `at`, and optionally to title layer `lane`
    /// (`Some(1)` = T1, `Some(2)` = T2...).
    pub fn move_title_to(&mut self, id: TitleId, at: Time, lane: Option<usize>) -> Result<(), crate::EditError> {
        let span = self.span_at(at).or_else(|| self.spans().last().copied()).ok_or(crate::EditError::NothingThere)?;
        let t = self.titles.iter_mut().find(|t| t.id == id).ok_or(crate::EditError::NoSuchClip(id))?;
        t.anchor = span.id;
        t.offset = (at - span.start).max(Time::ZERO);
        if let Some(l) = lane {
            t.lane = Some(l.max(1));
        }
        Ok(())
    }

    /// Stretch or trim the start edge of a title by `delta`, keeping its end time fixed.
    pub fn trim_title_start(&mut self, id: TitleId, delta: Time) -> Result<(), crate::EditError> {
        let t = self.title(id).ok_or(crate::EditError::NoSuchClip(id))?;
        let orig_start = self.title_start(t).ok_or(crate::EditError::NothingThere)?;
        let orig_end = orig_start + t.duration;
        let new_start = orig_start + delta;
        if new_start < Time::ZERO {
            return Err(crate::EditError::OutOfMedia);
        }
        let new_dur = orig_end - new_start;
        if new_dur < Time::from_secs(0.1) {
            return Err(crate::EditError::TooShort);
        }
        let span = self.span_at(new_start).or_else(|| self.spans().last().copied()).ok_or(crate::EditError::NothingThere)?;
        let t = self.titles.iter_mut().find(|t| t.id == id).ok_or(crate::EditError::NoSuchClip(id))?;
        t.anchor = span.id;
        t.offset = (new_start - span.start).max(Time::ZERO);
        t.duration = new_dur;
        Ok(())
    }

    /// Stretch or trim the end edge of a title by `delta`, keeping its start time fixed.
    pub fn trim_title_end(&mut self, id: TitleId, delta: Time) -> Result<(), crate::EditError> {
        let t = self.titles.iter_mut().find(|t| t.id == id).ok_or(crate::EditError::NoSuchClip(id))?;
        let new_dur = t.duration + delta;
        if new_dur < Time::from_secs(0.1) {
            return Err(crate::EditError::TooShort);
        }
        t.duration = new_dur;
        Ok(())
    }

    /// Change a title's text, look or length.
    pub fn update_title(&mut self, id: TitleId, f: impl FnOnce(&mut Title)) -> Result<(), crate::EditError> {
        let t = self.titles.iter_mut().find(|t| t.id == id).ok_or(crate::EditError::NoSuchClip(id))?;
        f(t);
        if t.duration <= Time::ZERO {
            return Err(crate::EditError::ZeroLength);
        }
        Ok(())
    }
}

// ---- burned-in titles (ASS) ------------------------------------------------

fn colour(c: [u8; 3]) -> String {
    format!("&H{:02X}{:02X}{:02X}&", c[2], c[1], c[0])
}

fn ass_time(t: f64) -> String {
    let cs = (t.max(0.0) * 100.0).round() as u64;
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}

fn clean(s: &str) -> String {
    s.replace('{', "(").replace('}', ")").replace('\\', "/")
}

/// The two styles titles use: outlined text, and text on a box.
pub const ASS_STYLES: &str = "Style: Title,Arial,40,&H00FFFFFF,&H00FFFFFF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,0,0,5,0,0,0,1\n\
Style: TitleBox,Arial,40,&H00FFFFFF,&H00FFFFFF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,3,0,0,5,0,0,0,1\n";

/// ASS alpha byte for an opacity (00 = solid, FF = clear).
fn alpha(opacity: f32) -> String {
    format!("&H{:02X}&", ((1.0 - opacity.clamp(0.0, 1.0)) * 255.0).round() as u8)
}

/// The text of one event: lines (the first at full size, the rest at
/// `sub_size`), letters appearing for Typewriter, and the spoken word
/// coloured for word-by-word captions. `from_ms` is where the event starts
/// in the title and `len_ms` how long it lasts, so changes land on time.
fn ass_body(t: &Title, fs: f32, from_ms: i64, len_ms: i64) -> String {
    let l = &t.look;
    let ms = (l.anim_secs.max(0.0) * 1000.0).round() as i64;
    let total_chars: usize = t.text.chars().filter(|c| *c != '\n').count().max(1);
    let highlight = l.highlight.filter(|_| !l.word_starts.is_empty());
    let mut shown = 0usize;
    let mut word = 0usize;
    let mut body = String::new();
    for (i, line) in t.text.split('\n').enumerate() {
        if i > 0 {
            body += &format!("\\N{{\\fs{:.1}}}", fs * l.sub_size);
        }
        let line = clean(line);
        if let Some(hl) = highlight {
            // Each word: its colour when this event starts, then a change
            // when it starts and stops being spoken.
            for (k, w) in line.split(' ').enumerate() {
                if k > 0 {
                    body.push(' ');
                }
                if w.is_empty() {
                    continue;
                }
                let start = l.word_starts.get(word).map(|s| (*s as f64 * 1000.0).round() as i64 - from_ms);
                let end = l.word_starts.get(word + 1).map(|s| (*s as f64 * 1000.0).round() as i64 - from_ms);
                let on = start.is_some_and(|s| s <= 0) && end.is_none_or(|e| e > 0);
                let mut tags = format!("\\1c{}", colour(if on { hl } else { l.fill }));
                if let Some(s) = start.filter(|s| *s > 0 && *s < len_ms) {
                    tags += &format!("\\t({s},{},\\1c{})", s + 1, colour(hl));
                }
                if let Some(e) = end.filter(|e| *e > 0 && *e < len_ms) {
                    tags += &format!("\\t({e},{},\\1c{})", e + 1, colour(l.fill));
                }
                body += &format!("{{{tags}}}{w}");
                word += 1;
            }
        } else if l.anim == Anim::Typewriter {
            // Each letter turns visible at its moment.
            for ch in line.chars() {
                let at = (ms as usize * shown / total_chars) as i64 - from_ms;
                if at <= 0 {
                    // Shown from the start: the renderer ignores a change that takes no time.
                    body.push(ch);
                } else {
                    body += &format!("{{\\alpha&HFF&\\t({at},{},\\alpha&H00&)}}{ch}", at + 1);
                }
                shown += 1;
            }
        } else {
            body += &line;
        }
    }
    body
}

/// One ASS event per title, in timeline time. `font(name)` gives the name
/// the font file uses and its line height / letter size, so the export
/// matches the viewer.
///
/// A title with keyframes ([`TitleLook::keys`]) is written as one event per
/// stretch between keys, each moving, sizing and fading from one key to the
/// next (ASS allows one move per event).
pub fn ass_events(titles: &[(Time, &Title)], size: (u32, u32), font: &dyn Fn(&str) -> (String, f32)) -> String {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let short = w.min(h);
    let mut out = String::new();
    for (start, t) in titles {
        let l = &t.look;
        let letter = l.size * short;
        let (font_name, scale) = font(&l.font);
        let fs = letter * scale;
        let (a, b) = (start.secs(), (*start + t.duration).secs());
        let (x, y) = (l.pos[0] * w, l.pos[1] * h);
        let ms = (l.anim_secs.max(0.0) * 1000.0).round() as i64;
        let out_ms = if l.fade_out { 300.min((t.duration.secs() * 1000.0 / 3.0) as i64) } else { 0 };
        let pad = letter * l.outline_size;
        let (sx, sy) = l.shadow_offset();
        let (sx, sy) = (sx * letter, sy * letter);
        // The shadow is its own event under the title, drawn with the
        // renderer's shadow of letters that are all but see-through. That
        // shadow is the letters and outline as one shape, blurred as a whole
        // and faded as a whole: its colour stays, opacity only fades it. (The
        // letters themselves in the shadow colour would blur only the outline,
        // and where letter and outline overlap a faded shadow shows twice.)
        // The renderer draws no shadow at no distance, so it keeps a hair's.
        let soft = l.shadow && !l.boxed;
        let (sx, sy) = if sx.abs() < 0.01 && sy.abs() < 0.01 { (0.01, 0.0) } else { (sx, sy) };
        let head = format!("\\an{}\\fn{}\\fs{:.1}", l.anchor.clamp(1, 9), font_name, fs);
        let base = format!("{head}\\c{}\\3c{}\\bord{:.1}\\shad0", colour(l.fill), colour(l.outline), pad);
        let hidden = "&HFE&";
        let shadow_base = format!(
            "{head}\\c{0}\\3c{0}\\bord{pad:.1}\\xshad{sx:.2}\\yshad{sy:.2}\\blur{1:.1}\\1a{hidden}\\3a{hidden}\\4c{0}\\4a{2}",
            colour(l.shadow_colour),
            l.shadow_blur.clamp(0.0, SHADOW_BLUR_MAX) * letter,
            alpha(l.shadow_dark)
        );
        let plain = Title { look: TitleLook { highlight: None, ..l.clone() }, ..(*t).clone() };
        let shadow_body = |from: i64, len: i64| ass_body(&plain, fs, from, len).replace("\\alpha&H00&", &format!("\\1a{hidden}\\3a{hidden}\\4a{}", alpha(l.shadow_dark)));
        let style = if l.boxed { "TitleBox" } else { "Title" };
        if l.keys.is_empty() {
            let place = |x: f32, y: f32| match l.anim {
                Anim::SlideUp => format!("\\move({x:.0},{:.0},{x:.0},{y:.0},0,{ms})", y + letter * 1.2),
                Anim::SlideDown => format!("\\move({x:.0},{:.0},{x:.0},{y:.0},0,{ms})", y - letter * 1.2),
                Anim::SlideLeft => format!("\\move({:.0},{y:.0},{x:.0},{y:.0},0,{ms})", x - letter * 2.5),
                _ => format!("\\pos({x:.0},{y:.0})"),
            };
            let mut tags = base + &place(x, y);
            let mut stags = shadow_base.clone() + &place(x, y);
            let before = tags.len();
            match l.anim {
                Anim::Fade | Anim::SlideUp | Anim::SlideDown | Anim::SlideLeft => tags += &format!("\\fad({ms},{out_ms})"),
                Anim::Pop => {
                    let mid = ms * 6 / 10;
                    tags += &format!("\\fscx30\\fscy30\\t(0,{mid},\\fscx112\\fscy112)\\t({mid},{ms},\\fscx100\\fscy100)\\fad({},{out_ms})", ms / 3);
                }
                Anim::Bounce => {
                    let t1 = ms * 4 / 10;
                    let t2 = ms * 7 / 10;
                    tags += &format!("\\fscx20\\fscy20\\t(0,{t1},\\fscx122\\fscy122)\\t({t1},{t2},\\fscx92\\fscy92)\\t({t2},{ms},\\fscx100\\fscy100)\\fad({},{out_ms})", ms / 4);
                }
                Anim::ZoomSlam => {
                    let hit = (ms * 6 / 10).max(1);
                    tags += &format!("\\fscx220\\fscy220\\t(0,{hit},\\fscx96\\fscy96)\\t({hit},{ms},\\fscx100\\fscy100)\\fad({},{out_ms})", ms / 4);
                }
                Anim::GlitchIn => {
                    tags += &format!("\\fad({},{out_ms})", ms / 2);
                }
                Anim::CrashZoom | Anim::CountDown => {
                    tags += &format!("\\fscx60\\fscy60\\t(0,{ms},\\fscx100\\fscy100)\\fad({},{out_ms})", ms / 2);
                }
                _ => tags += &format!("\\fad(0,{out_ms})"),
            }
            let len = ((b - a) * 1000.0).round() as i64;
            if soft {
                stags += &tags[before..];
                out += &format!("Dialogue: 0,{},{},Title,,0,0,0,,{{{stags}}}{}\n", ass_time(a), ass_time(b), shadow_body(0, len));
            }
            let body = ass_body(t, fs, 0, len);
            out += &format!("Dialogue: 1,{},{},{style},,0,0,0,,{{{tags}}}{body}\n", ass_time(a), ass_time(b));
            continue;
        }
        // Keyed: cut the title at every key (and at its ends).
        let dur = t.duration.secs() as f32;
        let mut cuts: Vec<f32> = std::iter::once(0.0).chain(l.keys.iter().map(|k| k.at.clamp(0.0, dur))).chain(std::iter::once(dur)).collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|p, q| (*p - *q).abs() < 0.005);
        for seg in cuts.windows(2) {
            let (s0, s1) = (seg[0] as f64, seg[1] as f64);
            let (k0, k1) = (key_state(l, s0), key_state(l, s1));
            let (p0, p1) = (k0.place(l.pos), k1.place(l.pos));
            let len = ((s1 - s0) * 1000.0).round() as i64;
            if len <= 0 {
                continue;
            }
            let fade = |o: f32| format!("\\1a{0}\\3a{0}", alpha(o));
            let mut tags = base.clone();
            tags += &format!("\\move({:.1},{:.1},{:.1},{:.1},0,{len})", p0[0] * w, p0[1] * h, p1[0] * w, p1[1] * h);
            tags += &format!("\\fscx{0:.1}\\fscy{0:.1}{1}", k0.zoom * 100.0, fade(k0.opacity));
            if k1.zoom != k0.zoom || k1.opacity != k0.opacity {
                tags += &format!("\\t(0,{len},\\fscx{0:.1}\\fscy{0:.1}{1})", k1.zoom * 100.0, fade(k1.opacity));
            }
            if soft {
                let sfade = |o: f32| format!("\\4a{}", alpha(o * l.shadow_dark));
                let mut st = shadow_base.clone();
                st += &format!("\\move({:.1},{:.1},{:.1},{:.1},0,{len})", p0[0] * w, p0[1] * h, p1[0] * w, p1[1] * h);
                st += &format!("\\fscx{0:.1}\\fscy{0:.1}{1}", k0.zoom * 100.0, sfade(k0.opacity));
                if k1.zoom != k0.zoom || k1.opacity != k0.opacity {
                    st += &format!("\\t(0,{len},\\fscx{0:.1}\\fscy{0:.1}{1})", k1.zoom * 100.0, sfade(k1.opacity));
                }
                out += &format!("Dialogue: 0,{},{},Title,,0,0,0,,{{{st}}}{}\n", ass_time(a + s0), ass_time(a + s1), shadow_body((s0 * 1000.0).round() as i64, len));
            }
            let body = ass_body(t, fs, (s0 * 1000.0).round() as i64, len);
            out += &format!("Dialogue: 1,{},{},{style},,0,0,0,,{{{tags}}}{body}\n", ass_time(a + s0), ass_time(a + s1));
        }
    }
    out
}

/// How a title looks at `local` seconds after it starts, for the viewer:
/// (opacity, scale, upward offset as a fraction of the letter size,
/// letters shown).
pub fn anim_state(look: &TitleLook, local: f64, duration: f64, letters: usize) -> (f32, f32, f32, usize) {
    let secs = look.anim_secs.max(0.001) as f64;
    let p = (local / secs).clamp(0.0, 1.0) as f32;
    let out_secs = if look.fade_out { (0.3f64).min(duration / 3.0) } else { 0.0 };
    let fade_out = if out_secs > 0.0 { ((duration - local) / out_secs).clamp(0.0, 1.0) as f32 } else { 1.0 };
    let (mut alpha, mut scale, mut lift, mut shown) = (1.0, 1.0, 0.0, letters);
    match look.anim {
        Anim::None => {}
        Anim::Fade => alpha = p,
        Anim::SlideUp => {
            alpha = p;
            lift = -1.2 * (1.0 - p);
        }
        Anim::SlideDown => {
            alpha = p;
            lift = 1.2 * (1.0 - p);
        }
        Anim::Pop => {
            alpha = (p * 3.0).min(1.0);
            scale = if p < 0.6 { 0.3 + (1.12 - 0.3) * p / 0.6 } else { 1.12 - 0.12 * (p - 0.6) / 0.4 };
        }
        Anim::Bounce => {
            alpha = (p * 4.0).min(1.0);
            scale = if p < 0.4 {
                0.2 + (1.22 - 0.2) * (p / 0.4)
            } else if p < 0.7 {
                1.22 - (1.22 - 0.92) * ((p - 0.4) / 0.3)
            } else {
                0.92 + (1.0 - 0.92) * ((p - 0.7) / 0.3)
            };
        }
        Anim::SlideLeft => {
            alpha = p;
            lift = 0.0;
        }
        Anim::ZoomSlam => {
            alpha = (p * 4.0).min(1.0);
            scale = if p < 0.6 {
                2.2 - (2.2 - 0.96) * (p / 0.6)
            } else {
                0.96 + 0.04 * ((p - 0.6) / 0.4)
            };
        }
        Anim::GlitchIn => {
            let step = (p * 6.0).floor() / 6.0;
            alpha = if p < 1.0 && ((p * 18.0) as i32 % 3 == 1) { 0.25 } else { step.max(0.2) };
            scale = if p < 1.0 && ((p * 12.0) as i32 % 2 == 0) { 1.04 } else { 1.0 };
        }
        Anim::CrashZoom | Anim::CountDown => {
            let ease = 1.0 - (1.0 - p) * (1.0 - p);
            alpha = p * p * (3.0 - 2.0 * p);
            scale = 0.6 + 0.4 * ease;
        }
        Anim::Typewriter => shown = ((letters as f32) * p).floor() as usize + usize::from(p >= 1.0) * letters,
    }
    (alpha * fade_out, scale, lift, shown.min(letters))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    #[test]
    fn impact_falls_in_overshoots_and_settles_where_it_belongs() {
        let k = impact_keys(true, 0.4, 0.7, 1.0);
        assert!((k[0].shift[1] + 0.4).abs() < 1e-4, "starts above: {:?}", k[0]);
        // Speeds up: the second half of the fall covers more than the first.
        let hit = k.iter().position(|x| x.at >= 0.385).unwrap();
        let mid = k.iter().position(|x| x.at >= 0.19).unwrap();
        assert!((k[hit].shift[1] - k[mid].shift[1]) > (k[mid].shift[1] - k[0].shift[1]));
        // Overshoots past its place (downwards), then comes to rest at it.
        assert!(k.iter().any(|x| x.shift[1] > 0.02));
        assert_eq!(k.last().unwrap().shift[1], 0.0);
        assert!((k.last().unwrap().at - 0.7).abs() < 1e-4);
        // From below it mirrors, and no bounce means no overshoot.
        let up = impact_keys(false, 0.4, 0.7, 1.0);
        assert!(up[0].shift[1] > 0.39 && up.iter().any(|x| x.shift[1] < -0.02));
        assert!(impact_keys(true, 0.4, 0.7, 0.0).iter().all(|x| x.shift[1] <= 1e-6));
    }

    #[test]
    fn titles_ride_along_with_their_clip_and_go_with_it() {
        let mut t = Timeline::default();
        let a = t.append(1, "a", s(0.0), s(4.0), s(10.0)).unwrap();
        let b = t.append(2, "b", s(0.0), s(4.0), s(10.0)).unwrap();
        let id = t.add_title(s(5.0), s(2.0), "Hello", TitleLook::default()).unwrap();
        let start = |t: &Timeline| t.title_start(t.title(id).unwrap()).unwrap();
        assert_eq!((t.title(id).unwrap().anchor, start(&t)), (b, s(5.0)));
        t.move_clip(b, 0).unwrap();
        assert_eq!(start(&t), s(1.0), "moves with its clip");
        t.split_at(s(0.5)).unwrap();
        assert_eq!(start(&t), s(1.0), "a cut before it doesn't move it");
        t.move_title(id, s(6.0)).unwrap();
        assert_eq!(start(&t), s(6.0));
        assert_eq!(t.title(id).unwrap().anchor, a);
        t.check().unwrap();
        t.remove(a).unwrap();
        assert!(t.titles.is_empty(), "deleting the clip deletes its title");
        t.check().unwrap();
    }

    #[test]
    fn every_preset_uses_its_own_id_and_has_text() {
        let p = presets();
        let mut ids: Vec<_> = p.iter().map(|x| x.0).collect();
        ids.dedup();
        assert_eq!(ids.len(), p.len());
        assert!(p.iter().all(|x| !x.2.is_empty() && x.3.size > 0.0));
        assert!(preset("lower").unwrap().1.boxed);
    }

    #[test]
    fn burned_in_title_has_its_place_size_and_animation() {
        let mut t = Timeline::default();
        t.append(1, "a", s(0.0), s(10.0), s(10.0)).unwrap();
        let (_, look) = preset("lower").unwrap();
        let id = t.add_title(s(2.0), s(3.0), "Anton\nRetro {gaming}", look).unwrap();
        let title = t.title(id).unwrap();
        let ev = ass_events(&[(s(2.0), title)], (1920, 1080), &|n| (n.to_string(), 1.5));
        // Lower third: bottom-left anchor, slides up, on a box, second line smaller.
        assert!(ev.starts_with("Dialogue: 1,0:00:02.00,0:00:05.00,TitleBox,"), "{ev}");
        assert!(ev.contains("\\an1"));
        assert!(ev.contains("\\move(115,1000,115,929,0,400)"), "{ev}");
        assert!(ev.contains("\\fs89.1"), "{ev}"); // 5.5% of 1080, times 1.5
        assert!(ev.contains("Anton\\N{\\fs55.2}Retro (gaming)"), "{ev}");
    }

    #[test]
    fn a_title_shadow_keeps_its_colour_and_fades_as_one_soft_shape() {
        let mut t = Timeline::default();
        t.append(1, "a", s(0.0), s(10.0), s(10.0)).unwrap();
        let look = TitleLook { anim: Anim::None, fade_out: false, outline_size: 0.1, shadow_dark: 0.25, shadow_size: 0.0, shadow_blur: 0.3, ..TitleLook::default() };
        let id = t.add_title(s(1.0), s(2.0), "TOP 10", look).unwrap();
        let ev = ass_events(&[(s(1.0), t.title(id).unwrap())], (1920, 1080), &|n| (n.to_string(), 1.0));
        let shadow = ev.lines().next().unwrap();
        assert!(shadow.starts_with("Dialogue: 0,"), "{ev}");
        // Black stays black; the opacity is only the shadow's alpha (75% clear).
        assert!(shadow.contains("\\4c&H000000&\\4a&HBF&"), "{shadow}");
        // The letters and outline are one shape: hidden themselves, so only
        // the renderer's shadow of them shows, and they never show twice.
        assert!(shadow.contains("\\1a&HFE&\\3a&HFE&") && shadow.contains("\\bord9.7"), "{shadow}");
        // Distance 0 is an even glow (the renderer needs a hair's offset).
        assert!(shadow.contains("\\xshad0.01\\yshad0.00"), "{shadow}");
        // Softness past the maximum is held at it (15% of 97 px).
        assert!(shadow.contains("\\blur14.6"), "{shadow}");
        // The title itself has no shadow of its own.
        assert!(ev.lines().nth(1).unwrap().contains("\\shad0"), "{ev}");
    }

    #[test]
    fn old_looks_load_without_the_new_settings() {
        let l: TitleLook = serde_json::from_str(r#"{"font":"Impact","size":0.1}"#).unwrap();
        assert!(l.highlight.is_none() && l.word_starts.is_empty() && l.keys.is_empty());
        // And the new ones are left out when unused, so files stay as they were.
        assert!(!serde_json::to_string(&TitleLook::default()).unwrap().contains("keys"));
    }

    #[test]
    fn the_spoken_word_is_highlighted_in_the_export_and_the_viewer() {
        let mut t = Timeline::default();
        t.append(1, "a", s(0.0), s(10.0), s(10.0)).unwrap();
        let look = TitleLook { anim: Anim::None, fade_out: false, highlight: Some([255, 225, 74]), word_starts: vec![0.0, 0.5, 1.0], ..TitleLook::default() };
        let id = t.add_title(s(1.0), s(2.0), "one two\nthree", look).unwrap();
        let title = t.title(id).unwrap();
        assert_eq!(spoken_word(&title.look, 0.2), Some(0));
        assert_eq!(spoken_word(&title.look, 1.5), Some(2));
        let ev = ass_events(&[(s(1.0), title)], (1080, 1920), &|n| (n.to_string(), 1.0));
        // "one" starts yellow and turns white at 0.5 s; "two" the other way round.
        assert!(ev.contains("{\\1c&H4AE1FF&\\t(500,501,\\1c&HFFFFFF&)}one"), "{ev}");
        assert!(ev.contains("{\\1c&HFFFFFF&\\t(500,501,\\1c&H4AE1FF&)\\t(1000,1001,\\1c&HFFFFFF&)}two"), "{ev}");
    }

    #[test]
    fn keyed_titles_zoom_about_the_middle_of_the_frame() {
        let mut t = Timeline::default();
        t.append(1, "a", s(0.0), s(10.0), s(10.0)).unwrap();
        let keys = vec![TitleKey { at: 0.0, zoom: 1.938, opacity: 0.0, ..TitleKey::default() }, TitleKey { at: 0.5, ..TitleKey::default() }];
        let look = TitleLook { pos: [0.5, 0.75], anim: Anim::None, fade_out: false, keys, ..TitleLook::default() };
        let mid = key_state(&look, 0.25);
        assert!((mid.zoom - 1.469).abs() < 1e-3 && (mid.opacity - 0.5).abs() < 1e-3);
        // A caption low in the frame moves further down as it grows.
        assert!((look.keys[0].place(look.pos)[1] - (0.5 + 0.25 * 1.938)).abs() < 1e-4);
        let id = t.add_title(s(0.0), s(2.0), "Hi", look).unwrap();
        let ev = ass_events(&[(s(0.0), t.title(id).unwrap())], (1000, 1000), &|n| (n.to_string(), 1.0));
        // The title's events (its shadow has its own, under it).
        let lines: Vec<&str> = ev.lines().filter(|l| l.starts_with("Dialogue: 1,")).collect();
        assert_eq!(lines.len(), 2, "{ev}");
        assert_eq!(ev.lines().count(), 4, "{ev}");
        assert!(lines[0].contains("\\move(500.0,984.5,500.0,750.0,0,500)") && lines[0].contains("\\fscx193.8"), "{ev}");
        assert!(lines[1].starts_with("Dialogue: 1,0:00:00.50,0:00:02.00,"), "{ev}");
    }

    #[test]
    fn the_viewer_animation_matches_the_export_timing() {
        let mut look = TitleLook { anim: Anim::Pop, anim_secs: 0.5, ..TitleLook::default() };
        let (_, s0, ..) = anim_state(&look, 0.0, 4.0, 5);
        let (_, s_peak, ..) = anim_state(&look, 0.3, 4.0, 5);
        let (a_end, s_end, ..) = anim_state(&look, 1.0, 4.0, 5);
        assert!((s0 - 0.3).abs() < 1e-4 && (s_peak - 1.12).abs() < 1e-4 && (s_end - 1.0).abs() < 1e-4);
        assert_eq!(a_end, 1.0);
        // Fades out over the last 0.3 s.
        assert!((anim_state(&look, 3.85, 4.0, 5).0 - 0.5).abs() < 0.01);
        look.anim = Anim::Typewriter;
        assert_eq!(anim_state(&look, 0.25, 4.0, 10).3, 5);
        assert_eq!(anim_state(&look, 2.0, 4.0, 10).3, 10);
        assert_eq!(animated_text("#1\nGAME", Anim::CountDown, 0.0, 1.0), "#10\nGAME");
        assert_eq!(animated_text("#1\nGAME", Anim::CountDown, 0.95, 1.0), "#1\nGAME");
    }

    #[test]
    fn title_edges_can_be_stretched_and_shortened_across_clips() {
        let mut t = Timeline::default();
        t.append(1, "a", s(0.0), s(3.0), s(3.0)).unwrap();
        t.append(2, "b", s(0.0), s(4.0), s(4.0)).unwrap();
        let id = t.add_title(s(2.0), s(2.0), "Hold longer", TitleLook::default()).unwrap();

        // Stretch end right across the next clip and beyond.
        t.trim_title_end(id, s(3.5)).unwrap();
        let ti = t.title(id).unwrap();
        assert!((t.title_start(ti).unwrap().secs() - 2.0).abs() < 1e-6);
        assert!((ti.duration.secs() - 5.5).abs() < 1e-6);

        // Stretch start left across the first clip, keeping end at 7.5s.
        t.trim_title_start(id, s(-1.5)).unwrap();
        let ti = t.title(id).unwrap();
        assert!((t.title_start(ti).unwrap().secs() - 0.5).abs() < 1e-6);
        assert!((ti.duration.secs() - 7.0).abs() < 1e-6);

        // Cannot drag start before timeline 0.0 or shrink shorter than 0.1s.
        assert!(t.trim_title_start(id, s(-1.0)).is_err());
        assert!(t.trim_title_end(id, s(-6.95)).is_err());
        assert!(t.trim_title_start(id, s(6.95)).is_err());
    }
}
