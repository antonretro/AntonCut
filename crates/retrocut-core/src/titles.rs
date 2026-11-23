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
    /// Words pop in one after another.
    Words,
}

impl Anim {
    pub const ALL: [Anim; 13] = [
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
        Anim::Words,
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
            Anim::Words => "Word by word",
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

/// Rounded lower-third / badge card styling for a [`TitleLook`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CardStyle {
    /// Text inside the left accent badge (e.g. `"#10"`, `"HM"`). Empty draws a slim accent bar.
    pub badge: String,
    /// Left badge fill RGB.
    pub badge_colour: [u8; 3],
    /// Badge text RGB.
    pub badge_text: [u8; 3],
    /// Font used for the badge label.
    pub badge_font: String,
    /// Font used for line 2+ subtitle text.
    pub sub_font: String,
    /// Subtitle text RGB.
    pub sub_colour: [u8; 3],
    /// Card body fill RGB.
    pub card_colour: [u8; 3],
    /// Card body fill opacity (0..1).
    pub card_opacity: f32,
    /// Subtle hairline border RGB.
    pub border_colour: [u8; 3],
    /// Hairline border opacity (0..1).
    pub border_opacity: f32,
    /// Corner radius as a fraction of the main letter size.
    pub radius: f32,
    /// A small label in a tab above the card ("HONORABLE MENTION"); empty for none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kicker: String,
}

impl Default for CardStyle {
    fn default() -> Self {
        CardStyle {
            badge: "#10".into(),
            badge_colour: [230, 0, 18],
            badge_text: [255, 255, 255],
            badge_font: "LEMON MILK Bold Italic".into(),
            sub_font: "Open Sans ExtraBold".into(),
            sub_colour: [200, 210, 228],
            card_colour: [18, 20, 28],
            card_opacity: 0.93,
            border_colour: [255, 255, 255],
            border_opacity: 0.18,
            radius: 0.45,
            kicker: String::new(),
        }
    }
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
    /// Rounded lower-third card styling (`None` for plain/boxed text titles).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<CardStyle>,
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
            // A soft drop shadow by default, so titles read on any picture.
            shadow: true,
            shadow_size: 2.0,
            shadow_dark: 0.6,
            shadow_colour: [0, 0, 0],
            shadow_angle: 60.0,
            shadow_blur: 0.12,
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
            card: None,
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
    let switch_card = TitleLook {
        font: "LEMON MILK Bold".into(),
        size: 0.044,
        sub_size: 0.57,
        fill: [255, 255, 255],
        outline: [18, 20, 28],
        outline_size: 0.0,
        shadow: true,
        shadow_size: 2.8,
        shadow_dark: 0.65,
        shadow_colour: [0, 0, 0],
        shadow_angle: 60.0,
        shadow_blur: 0.14,
        boxed: false,
        pos: [0.05, 0.90],
        anchor: 1,
        anim: Anim::SlideLeft,
        fade_out: true,
        anim_secs: 0.35,
        card: Some(CardStyle::default()),
        ..base.clone()
    };
    let mut v = vec![
        (
            "switch_rank_card",
            "Switch Rank Card",
            "METROID DREAD\nNintendo / MercurySteam · 2021",
            switch_card.clone(),
        ),
        (
            "hm_rank_card",
            "Honorable Mention Card",
            "METROID PRIME REMASTERED\nNintendo / Retro Studios · 2023",
            TitleLook {
                card: Some(CardStyle {
                    badge: String::new(),
                    kicker: "HONORABLE MENTION".into(),
                    badge_colour: [42, 114, 224],
                    ..CardStyle::default()
                }),
                ..switch_card.clone()
            },
        ),
        (
            "clean_pill_card",
            "Clean Lower Third",
            "SUPER MARIO ODYSSEY\nNintendo · 2017",
            TitleLook {
                card: Some(CardStyle {
                    badge: String::new(),
                    badge_colour: accent,
                    card_colour: [22, 24, 34],
                    card_opacity: 0.90,
                    border_opacity: 0.20,
                    radius: 0.50,
                    ..CardStyle::default()
                }),
                ..switch_card
            },
        ),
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
            TitleLook { font: "LEMON MILK Bold Italic".into(), size: 0.062, sub_size: 0.55, fill: [255, 255, 255], outline: [230, 0, 18], outline_size: 0.28, boxed: true, shadow: true, shadow_blur: 0.08, shadow_dark: 0.45, pos: [0.06, 0.86], anchor: 1, anim: Anim::SlideLeft, anim_secs: 0.35, ..base.clone() },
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
            TitleLook { size: 0.055, sub_size: 0.62, outline: accent, outline_size: 0.28, boxed: true, shadow: true, shadow_blur: 0.08, shadow_dark: 0.45, pos: [0.06, 0.86], anchor: 1, anim: Anim::SlideUp, ..base.clone() },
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
            TitleLook { size: 0.06, fill: [0, 0, 0], outline: [255, 255, 255], outline_size: 0.3, boxed: true, shadow: true, shadow_blur: 0.08, shadow_dark: 0.45, pos: [0.5, 0.12], anchor: 8, ..base.clone() },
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
            TitleLook { font: "Poppins Black".into(), size: 0.06, outline: [230, 33, 23], outline_size: 0.35, boxed: true, shadow: true, shadow_blur: 0.08, shadow_dark: 0.45, pos: [0.5, 0.85], anchor: 2, anim: Anim::Pop, ..base.clone() },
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
            TitleLook { font: "Poppins Black".into(), size: 0.056, sub_size: 0.58, fill: [255, 255, 255], outline: [230, 0, 18], outline_size: 0.30, boxed: true, shadow: true, shadow_blur: 0.08, shadow_dark: 0.45, pos: [0.06, 0.12], anchor: 7, anim: Anim::SlideLeft, anim_secs: 0.4, ..base.clone() },
        ),
        (
            "source_card",
            "Source Citation",
            "Source: GitHub / decomp",
            TitleLook { font: "Open Sans ExtraBold".into(), size: 0.038, fill: [240, 240, 245], outline: [24, 26, 36], outline_size: 0.28, boxed: true, shadow: true, shadow_blur: 0.08, shadow_dark: 0.45, pos: [0.94, 0.08], anchor: 9, anim: Anim::Fade, anim_secs: 0.35, ..base.clone() },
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
            TitleLook { font: "Poppins Black".into(), size: 0.12, fill: [255, 255, 255], outline: [230, 0, 18], outline_size: 0.26, boxed: true, shadow: true, shadow_blur: 0.08, shadow_dark: 0.45, pos: [0.5, 0.5], anchor: 5, anim: Anim::ZoomSlam, anim_secs: 0.28, ..base.clone() },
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
            TitleLook { font: "Poppins Black".into(), size: 0.058, sub_size: 0.62, fill: [255, 255, 255], outline: [200, 16, 24], outline_size: 0.34, boxed: true, shadow: true, shadow_blur: 0.08, shadow_dark: 0.45, pos: [0.06, 0.88], anchor: 1, anim: Anim::SlideLeft, anim_secs: 0.3, ..base.clone() },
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
            TitleLook { font: "Press Start 2P".into(), size: 0.038, sub_size: 0.82, fill: [255, 225, 74], outline: [18, 22, 42], outline_size: 0.14, shadow: true, shadow_blur: 0.0, shadow_size: 1.2, pos: [0.05, 0.08], anchor: 7, anim: Anim::None, anim_secs: 0.25, ..base.clone() },
        ),
        (
            "meme_impact",
            "Meme Bold",
            "WAIT A MINUTE",
            TitleLook { font: "Poppins Black".into(), size: 0.11, fill: [255, 255, 255], outline: [0, 0, 0], outline_size: 0.14, shadow: true, pos: [0.5, 0.12], anchor: 8, anim: Anim::Pop, anim_secs: 0.22, ..base.clone() },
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
            TitleLook { font: "Poppins Black".into(), size: 0.052, fill: [18, 18, 22], outline: [255, 214, 48], outline_size: 0.34, boxed: true, shadow: true, shadow_blur: 0.08, shadow_dark: 0.45, pos: [0.5, 0.87], anchor: 2, anim: Anim::Bounce, anim_secs: 0.45, ..base.clone() },
        ),
        (
            "spoiler_warn",
            "Spoiler Warning",
            "SPOILER WARNING\nSkip ahead if you haven't played",
            TitleLook { font: "LEMON MILK Bold".into(), size: 0.064, sub_size: 0.52, fill: [255, 225, 74], outline: [180, 18, 24], outline_size: 0.28, boxed: true, shadow: true, shadow_blur: 0.08, shadow_dark: 0.45, pos: [0.5, 0.16], anchor: 8, anim: Anim::ZoomSlam, anim_secs: 0.3, ..base.clone() },
        ),
        (
            "minimal_credit",
            "Minimal Credit",
            "Edited in AntonCut",
            TitleLook { font: "Open Sans ExtraBold".into(), size: 0.04, fill: [220, 226, 238], outline: [0, 0, 0], outline_size: 0.07, shadow: true, pos: [0.05, 0.92], anchor: 1, anim: Anim::Fade, anim_secs: 0.5, ..base },
        ),
    ];
    v.extend(resolve_presets());
    v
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

// ---- Titles from DaVinci Resolve's Titles list ------------------------------
//
// Each is an ordinary preset: a look plus an animation (and, for the ones
// that move, keyframes), so every part of it stays editable afterwards.

/// Keyframes from `from` to the title's resting place over `secs`, easing
/// out (fast start, gentle landing), sampled finely enough to look smooth.
pub fn ease_in_keys(from: TitleKey, secs: f32) -> Vec<TitleKey> {
    let secs = secs.max(0.05);
    let steps = ((secs * 40.0).ceil() as usize).max(6);
    (0..=steps)
        .map(|i| {
            let x = i as f32 / steps as f32;
            let e = 1.0 - (1.0 - x).powi(3);
            let l = |a: f32, b: f32| a + (b - a) * e;
            TitleKey {
                at: secs * x,
                zoom: l(from.zoom, 1.0),
                opacity: l(from.opacity, 1.0),
                shift: [l(from.shift[0], 0.0), l(from.shift[1], 0.0)],
            }
        })
        .collect()
}

/// A slow push in (or out) over `secs`, for moody titles.
pub fn drift_keys(zoom_to: f32, secs: f32) -> Vec<TitleKey> {
    vec![TitleKey { at: 0.0, zoom: 1.0, opacity: 0.0, shift: [0.0, 0.0] }, TitleKey { at: 0.6, zoom: 1.0 + (zoom_to - 1.0) * 0.6 / secs, opacity: 1.0, shift: [0.0, 0.0] }, TitleKey { at: secs, zoom: zoom_to, opacity: 1.0, shift: [0.0, 0.0] }]
}

/// Small random jumps for the first `secs`, then still.
pub fn jitter_keys(secs: f32) -> Vec<TitleKey> {
    let n = (secs * 20.0).ceil() as usize;
    let mut keys: Vec<TitleKey> = (0..n)
        .map(|i| {
            let r = |k: f32| (((i as f32 + k) * 12.9898).sin() * 43758.547).fract().abs() - 0.5;
            let calm = 1.0 - i as f32 / n as f32;
            TitleKey { at: i as f32 / 20.0, zoom: 1.0, opacity: if i == 0 { 0.0 } else { 1.0 }, shift: [r(1.0) * 0.03 * calm, r(7.0) * 0.03 * calm] }
        })
        .collect();
    keys.push(TitleKey { at: secs, ..TitleKey::default() });
    keys
}

/// Credits that roll up from below the frame to above it over `secs`.
pub fn scroll_keys(secs: f32) -> Vec<TitleKey> {
    vec![TitleKey { at: 0.0, shift: [0.0, 0.75], ..TitleKey::default() }, TitleKey { at: secs, shift: [0.0, -0.75], ..TitleKey::default() }]
}

/// Resolve's titles as AntonCut presets: (id, Resolve's name, example text, look).
pub fn resolve_presets() -> Vec<(&'static str, &'static str, &'static str, TitleLook)> {
    let base = TitleLook::default();
    const WHITE: [u8; 3] = [255, 255, 255];
    const BLACK: [u8; 3] = [0, 0, 0];
    let centre = ([0.5, 0.5], 5u8);
    let lower_left = ([0.06, 0.86], 1u8);
    let lower_mid = ([0.5, 0.88], 2u8);
    let lower_right = ([0.94, 0.86], 3u8);
    let top = ([0.5, 0.12], 8u8);
    // A look from the parts most titles differ in.
    let look = |font: &str, size: f32, fill: [u8; 3], outline: [u8; 3], ow: f32, boxed: bool, anim: Anim, secs: f32, at: ([f32; 2], u8)| TitleLook {
        font: font.into(),
        size,
        fill,
        outline,
        outline_size: ow,
        boxed,
        anim,
        anim_secs: secs,
        pos: at.0,
        anchor: at.1,
        shadow_blur: if boxed { 0.08 } else { base.shadow_blur },
        shadow_dark: if boxed { 0.45 } else { base.shadow_dark },
        ..base.clone()
    };
    let with_keys = |l: TitleLook, keys: Vec<TitleKey>| TitleLook { anim: Anim::None, keys, ..l };
    let from = |dx: f32, dy: f32, zoom: f32| TitleKey { at: 0.0, zoom, opacity: 0.0, shift: [dx, dy] };
    let os = "Open Sans ExtraBold";
    let osc = "Open Sans SemiCondensed ExtraBold";
    let pop = "Poppins Black";
    let lemon = "LEMON MILK Bold";
    let lemon_i = "LEMON MILK Bold Italic";
    let pixel = "Press Start 2P";
    let lt = |fill: [u8; 3], box_c: [u8; 3], anim: Anim, at: ([f32; 2], u8)| TitleLook { sub_size: 0.62, ..look(os, 0.052, fill, box_c, 0.28, true, anim, 0.4, at) };
    let plain_lt = |at: ([f32; 2], u8)| TitleLook { sub_size: 0.65, outline_size: 0.0, ..look(os, 0.05, WHITE, BLACK, 0.0, false, Anim::Fade, 0.5, at) };
    let two = "YOUR TITLE\nA line under it";
    let one = "YOUR TITLE";
    vec![
        // Titles
        ("rs_left_lower_third", "Left Lower Third", two, plain_lt(lower_left)),
        ("rs_middle_lower_third", "Middle Lower Third", two, plain_lt(lower_mid)),
        ("rs_right_lower_third", "Right Lower Third", two, plain_lt(lower_right)),
        ("rs_text", "Text", "Your text", TitleLook { shadow: false, outline_size: 0.0, anim: Anim::None, ..base.clone() }),
        ("rs_text_plus", "Text+", "Your text", TitleLook { anim: Anim::None, ..base.clone() }),
        ("rs_scroll", "Scroll", "DIRECTED BY\nYou\n\nEDITED IN\nAntonCut\n\nTHANKS FOR WATCHING", with_keys(TitleLook { sub_size: 1.0, fade_out: false, ..look(os, 0.05, WHITE, BLACK, 0.06, false, Anim::None, 0.4, centre) }, scroll_keys(10.0))),
        // Fusion titles A-C
        ("rs_background_reveal", "Background Reveal", one, look(pop, 0.08, WHITE, [230, 0, 18], 0.3, true, Anim::SlideLeft, 0.45, centre)),
        ("rs_background_reveal_lt", "Background Reveal Lower Third", two, lt(WHITE, [230, 0, 18], Anim::SlideLeft, lower_left)),
        ("rs_barrel", "Barrel", one, with_keys(look(lemon, 0.1, WHITE, BLACK, 0.08, false, Anim::None, 0.5, centre), ease_in_keys(from(0.0, -0.1, 0.4), 0.6))),
        ("rs_black_border", "Black Border", one, look(pop, 0.08, WHITE, BLACK, 0.35, true, Anim::Fade, 0.4, centre)),
        ("rs_blue_prints", "Blue Prints", "PLAN 01\nblueprint", look(pixel, 0.05, [220, 236, 255], [28, 70, 160], 0.4, true, Anim::Typewriter, 0.9, centre)),
        ("rs_call_out", "Call Out", "Look here!", look(os, 0.045, BLACK, WHITE, 0.35, true, Anim::Pop, 0.3, ([0.3, 0.3], 5))),
        ("rs_callout_modern", "Callout Modern Lines", "Look here!", look(osc, 0.045, WHITE, [30, 34, 46], 0.35, true, Anim::SlideLeft, 0.35, ([0.3, 0.3], 5))),
        ("rs_callout_left", "Callout Title Left", "CALLOUT\nDetails here", lt(WHITE, [255, 122, 26], Anim::SlideLeft, ([0.06, 0.3], 4))),
        ("rs_callout_right", "Callout Title Right", "CALLOUT\nDetails here", lt(WHITE, [255, 122, 26], Anim::SlideLeft, ([0.94, 0.3], 6))),
        ("rs_candy", "Candy", "SWEET!", look(pop, 0.14, [255, 120, 190], WHITE, 0.16, false, Anim::Bounce, 0.5, centre)),
        ("rs_center_reveal", "Center Reveal", one, with_keys(look(lemon, 0.09, WHITE, BLACK, 0.06, false, Anim::None, 0.5, centre), ease_in_keys(from(0.0, 0.0, 0.6), 0.7))),
        ("rs_chalk", "Chalk", "Lesson one", TitleLook { shadow: false, ..look(osc, 0.08, [236, 236, 226], BLACK, 0.0, false, Anim::Typewriter, 1.0, centre) }),
        ("rs_circus", "Circus", "ROLL UP!", look(lemon, 0.12, [230, 40, 40], [255, 210, 0], 0.14, false, Anim::Bounce, 0.5, centre)),
        ("rs_clean_simple", "Clean and Simple", one, TitleLook { outline_size: 0.0, ..look(osc, 0.08, WHITE, BLACK, 0.0, false, Anim::Fade, 0.6, centre) }),
        ("rs_clean_simple_heading_lt", "Clean and Simple Heading Lower Third", "HEADING\nA line under it", TitleLook { sub_size: 0.55, ..plain_lt(lower_left) }),
        ("rs_clean_simple_lt", "Clean and Simple Lower Third", two, plain_lt(lower_left)),
        ("rs_colorful_split", "Colorful Split", "SPLIT\nCOLOURS", look(pop, 0.1, [255, 90, 60], [40, 200, 255], 0.12, false, Anim::Pop, 0.35, centre)),
        ("rs_comic_title", "Comic Title", "KA-POW!", look(pop, 0.15, [255, 225, 50], [20, 20, 24], 0.16, false, Anim::ZoomSlam, 0.3, centre)),
        // Fusion titles D-F
        ("rs_dark_box", "Dark Box Text", one, look(os, 0.07, WHITE, [16, 16, 20], 0.32, true, Anim::Fade, 0.4, centre)),
        ("rs_dark_box_lt", "Dark Box Text Lower Third", two, lt(WHITE, [16, 16, 20], Anim::Fade, lower_left)),
        ("rs_deep", "Deep", one, TitleLook { shadow_size: 4.0, shadow_blur: 0.0, shadow_dark: 0.85, shadow_angle: 45.0, ..look(pop, 0.12, WHITE, BLACK, 0.0, false, Anim::Fade, 0.5, centre) }),
        ("rs_digital_glitch", "Digital Glitch", "SYSTEM ERROR", look(lemon, 0.09, [80, 245, 255], [200, 20, 140], 0.08, false, Anim::GlitchIn, 0.5, centre)),
        ("rs_digital_glitch_lt", "Digital Glitch Lower Third", two, TitleLook { sub_size: 0.6, ..look(lemon, 0.05, [80, 245, 255], [200, 20, 140], 0.08, false, Anim::GlitchIn, 0.45, lower_left) }),
        ("rs_digital_glitch_right", "Digital Glitch Right Side", two, TitleLook { sub_size: 0.6, ..look(lemon, 0.05, [80, 245, 255], [200, 20, 140], 0.08, false, Anim::GlitchIn, 0.45, lower_right) }),
        ("rs_draw_on_2_lines_lt", "Draw On 2 Lines Lower Third", two, TitleLook { sub_size: 0.62, ..look(os, 0.05, WHITE, BLACK, 0.06, false, Anim::Typewriter, 0.9, lower_left) }),
        ("rs_draw_on_corners", "Draw On Corners 1 Line", one, look(os, 0.06, WHITE, [255, 122, 26], 0.3, true, Anim::Typewriter, 0.8, centre)),
        ("rs_drop_in", "Drop In", one, TitleLook { impact: Some(Impact { from_above: true, travel: 0.35, secs: 0.65, bounce: 0.6 }), ..with_keys(look(pop, 0.1, WHITE, BLACK, 0.08, false, Anim::None, 0.4, centre), impact_keys(true, 0.35, 0.65, 0.6)) }),
        ("rs_drop_in_lt", "Drop In Lower Third", two, TitleLook { impact: Some(Impact { from_above: true, travel: 0.2, secs: 0.55, bounce: 0.5 }), ..with_keys(lt(WHITE, [42, 114, 224], Anim::None, lower_left), impact_keys(true, 0.2, 0.55, 0.5)) }),
        ("rs_elegant_shadow", "Elegant Shadow", "An evening of\nGood Games", TitleLook { shadow_size: 3.0, shadow_blur: 0.15, shadow_dark: 0.7, sub_size: 0.5, ..look(osc, 0.08, [250, 244, 230], BLACK, 0.0, false, Anim::Fade, 0.9, centre) }),
        ("rs_fade_on", "Fade On", one, look(os, 0.08, WHITE, BLACK, 0.06, false, Anim::Fade, 0.9, centre)),
        ("rs_fade_on_lt", "Fade On Lower Third", two, TitleLook { anim_secs: 0.9, ..plain_lt(lower_left) }),
        ("rs_fade_on_right", "Fade On Right Side", two, TitleLook { anim_secs: 0.9, ..plain_lt(lower_right) }),
        ("rs_flip_over", "Flip Over", one, with_keys(look(lemon, 0.09, WHITE, BLACK, 0.06, false, Anim::None, 0.4, centre), ease_in_keys(from(0.0, -0.06, 1.0), 0.45))),
        ("rs_flip_over_lt", "Flip Over Lower Third", two, with_keys(lt(WHITE, [30, 34, 46], Anim::None, lower_left), ease_in_keys(from(0.0, -0.04, 1.0), 0.45))),
        ("rs_flip_up", "Flip Up", one, with_keys(look(lemon, 0.09, WHITE, BLACK, 0.06, false, Anim::None, 0.4, centre), ease_in_keys(from(0.0, 0.06, 1.0), 0.45))),
        ("rs_flip_up_lt", "Flip Up Lower Third", two, with_keys(lt(WHITE, [30, 34, 46], Anim::None, lower_left), ease_in_keys(from(0.0, 0.04, 1.0), 0.45))),
        // Fusion titles G-L
        ("rs_glass", "Glass", "CRYSTAL\nclear as glass", TitleLook { card: Some(CardStyle { badge: String::new(), card_colour: [230, 240, 255], card_opacity: 0.22, border_opacity: 0.5, ..CardStyle::default() }), ..look(os, 0.05, WHITE, BLACK, 0.0, false, Anim::Fade, 0.5, lower_left) }),
        ("rs_glossy_blue", "Glossy Blue", one, look(pop, 0.1, [130, 205, 255], [10, 40, 120], 0.12, false, Anim::Pop, 0.35, centre)),
        ("rs_gradient_background", "Gradient Background", one, look(pop, 0.07, WHITE, [120, 60, 220], 0.32, true, Anim::Fade, 0.5, centre)),
        ("rs_gradient_outline", "Gradient Outline", one, look(pop, 0.1, WHITE, [255, 80, 160], 0.14, false, Anim::Fade, 0.5, centre)),
        ("rs_headline", "Headline", "BIG NEWS TODAY", look(pop, 0.1, WHITE, BLACK, 0.08, false, Anim::SlideDown, 0.4, top)),
        ("rs_horizontal_line_reveal", "Horizontal Line Reveal", one, with_keys(look(osc, 0.08, WHITE, BLACK, 0.05, false, Anim::None, 0.5, centre), ease_in_keys(from(0.0, 0.03, 1.0), 0.6))),
        ("rs_horizontal_slide", "Horizontal Slide", one, with_keys(look(lemon, 0.08, WHITE, BLACK, 0.06, false, Anim::None, 0.5, centre), ease_in_keys(from(-0.3, 0.0, 1.0), 0.6))),
        ("rs_ink_bleed", "Ink Bleed", "written in ink", TitleLook { shadow_colour: [20, 20, 40], shadow_blur: 0.15, shadow_size: 0.5, ..look(osc, 0.09, [24, 24, 36], [240, 236, 226], 0.0, false, Anim::Fade, 1.4, centre) }),
        ("rs_jitter", "Jitter", "SHAKY!", with_keys(look(pop, 0.11, WHITE, BLACK, 0.1, false, Anim::None, 0.4, centre), jitter_keys(0.8))),
        ("rs_jitter_lt", "Jitter Lower Third", two, with_keys(lt(WHITE, [230, 0, 18], Anim::None, lower_left), jitter_keys(0.6))),
        ("rs_lava_lamp", "Lava Lamp", "GROOVY", look(pop, 0.12, [255, 120, 40], [180, 20, 80], 0.14, false, Anim::Pop, 0.8, centre)),
        ("rs_letterbox_text", "Letterbox Text", "LONDON, 1999", TitleLook { shadow: false, ..look(lemon, 0.035, WHITE, BLACK, 0.0, false, Anim::Fade, 0.8, ([0.5, 0.93], 2)) }),
        ("rs_lift", "Lift", one, with_keys(look(os, 0.08, WHITE, BLACK, 0.06, false, Anim::None, 0.5, centre), ease_in_keys(from(0.0, 0.05, 1.0), 0.6))),
        ("rs_lift_lt", "Lift Lower Third", two, with_keys(plain_lt(lower_left), ease_in_keys(from(0.0, 0.04, 1.0), 0.6))),
        ("rs_long_shadow", "Long Shadow", "LONG SHADOW", TitleLook { shadow_size: 4.0, shadow_blur: 0.0, shadow_dark: 0.9, shadow_angle: 45.0, shadow_colour: [40, 20, 80], ..look(pop, 0.11, [255, 214, 48], BLACK, 0.0, false, Anim::Pop, 0.35, centre) }),
        ("rs_long_title", "Long Title", "A much longer title that runs across the screen", look(os, 0.05, WHITE, BLACK, 0.07, false, Anim::Fade, 0.5, centre)),
        ("rs_long_title_lt", "Long Title Lower Third", "A much longer lower third title\nand its second line", plain_lt(lower_left)),
        // Fusion titles M-R
        ("rs_metallic_steel", "Metallic Steel", "STEEL", TitleLook { shadow_colour: [10, 12, 16], ..look(lemon, 0.13, [205, 210, 220], [60, 64, 72], 0.1, false, Anim::ZoomSlam, 0.35, centre) }),
        ("rs_neon_flicker", "Neon Flicker", "OPEN ALL NIGHT", TitleLook { shadow_colour: [255, 60, 200], shadow_size: 0.0, shadow_blur: 0.15, shadow_dark: 0.9, ..look(lemon, 0.09, [255, 120, 220], WHITE, 0.04, false, Anim::GlitchIn, 0.7, centre) }),
        ("rs_outline_offset", "Outline Offset", "OFFSET", TitleLook { shadow_colour: [40, 220, 255], shadow_blur: 0.0, shadow_dark: 1.0, shadow_size: 1.6, ..look(pop, 0.12, WHITE, [255, 60, 60], 0.08, false, Anim::Pop, 0.35, centre) }),
        ("rs_outline_repeat", "Outline Repeat", "REPEAT", TitleLook { shadow_colour: [255, 214, 48], shadow_blur: 0.0, shadow_dark: 1.0, shadow_size: 3.0, ..look(pop, 0.12, [20, 20, 30], WHITE, 0.1, false, Anim::Pop, 0.35, centre) }),
        ("rs_pow", "Pow!!", "POW!!", look(pop, 0.18, [255, 230, 50], [220, 20, 30], 0.16, false, Anim::ZoomSlam, 0.25, centre)),
        ("rs_rainbow", "Rainbow", "RAINBOW", TitleLook { shadow_colour: [120, 60, 255], shadow_blur: 0.0, shadow_dark: 1.0, shadow_size: 1.4, ..look(pop, 0.12, [255, 90, 90], [255, 214, 48], 0.08, false, Anim::Bounce, 0.5, centre) }),
        ("rs_random_write_on", "Random Write On", one, look(osc, 0.08, WHITE, BLACK, 0.05, false, Anim::Typewriter, 0.9, centre)),
        ("rs_random_write_on_lt", "Random Write On Lower Third", two, TitleLook { anim: Anim::Typewriter, anim_secs: 0.9, ..plain_lt(lower_left) }),
        ("rs_retro_chrome", "Retro Chrome", "RETRO", TitleLook { shadow_colour: [60, 0, 100], shadow_blur: 0.0, shadow_dark: 1.0, shadow_size: 2.0, ..look(lemon_i, 0.14, [230, 236, 255], [255, 60, 180], 0.08, false, Anim::CrashZoom, 0.4, centre) }),
        ("rs_ribbon_text", "Ribbon Text", "AWARD WINNER", look(lemon, 0.06, WHITE, [200, 20, 40], 0.34, true, Anim::SlideLeft, 0.4, centre)),
        ("rs_rise_fade", "Rise Fade", one, with_keys(look(osc, 0.08, WHITE, BLACK, 0.05, false, Anim::None, 0.5, centre), ease_in_keys(from(0.0, 0.08, 1.0), 0.9))),
        ("rs_rolling_text", "Rolling Text", "one word at a time", look(pop, 0.08, WHITE, BLACK, 0.08, false, Anim::Words, 1.0, centre)),
        ("rs_rotate_in_out", "Rotate In and Out", one, look(lemon, 0.09, WHITE, BLACK, 0.06, false, Anim::CrashZoom, 0.4, centre)),
        ("rs_rotating_3d", "Rotating 3D Text", "3D TEXT", with_keys(look(lemon, 0.11, WHITE, [40, 40, 60], 0.1, false, Anim::None, 0.4, centre), ease_in_keys(from(0.0, 0.0, 2.2), 0.6))),
        // Fusion titles S
        ("rs_salmon", "Salmon", one, look(pop, 0.1, [250, 128, 114], WHITE, 0.1, false, Anim::Pop, 0.35, centre)),
        ("rs_scale_up", "Scale Up", one, with_keys(look(pop, 0.1, WHITE, BLACK, 0.08, false, Anim::None, 0.4, centre), ease_in_keys(from(0.0, 0.0, 0.3), 0.5))),
        ("rs_scale_up_lt", "Scale Up Lower Third", two, with_keys(lt(WHITE, [42, 114, 224], Anim::None, lower_left), ease_in_keys(from(0.0, 0.0, 0.85), 0.4))),
        ("rs_sign_off", "Sign Off", "Thanks for watching", look(osc, 0.045, WHITE, BLACK, 0.05, false, Anim::Fade, 0.8, ([0.94, 0.9], 3))),
        ("rs_simple_box_1", "Simple Box 1 Line Lower Third", one, lt(WHITE, [30, 34, 46], Anim::SlideLeft, lower_left)),
        ("rs_simple_box_2", "Simple Box 2 Lines Lower Third", two, lt(WHITE, [30, 34, 46], Anim::SlideLeft, lower_left)),
        ("rs_simple_box_thin", "Simple Box Thin 1 Line Lower Third", one, TitleLook { size: 0.04, outline_size: 0.2, ..lt(WHITE, [30, 34, 46], Anim::SlideLeft, lower_left) }),
        ("rs_simple_two_lines", "Simple Two Lines", two, TitleLook { sub_size: 0.6, ..look(os, 0.08, WHITE, BLACK, 0.06, false, Anim::Fade, 0.5, centre) }),
        ("rs_simple_underline_lt", "Simple Underline Lower Third", two, TitleLook { card: Some(CardStyle { badge: String::new(), card_opacity: 0.0, border_opacity: 0.0, ..CardStyle::default() }), ..plain_lt(lower_left) }),
        ("rs_slide_center_line", "Slide From Center Line", one, with_keys(look(lemon, 0.08, WHITE, BLACK, 0.06, false, Anim::None, 0.5, centre), ease_in_keys(from(0.0, 0.04, 1.0), 0.5))),
        ("rs_slide_in_down", "Slide In and Down", one, with_keys(look(lemon, 0.08, WHITE, BLACK, 0.06, false, Anim::None, 0.5, centre), ease_in_keys(from(0.0, -0.12, 1.0), 0.6))),
        ("rs_slide_in_scroll", "Slide In and Scroll", one, with_keys(look(lemon, 0.08, WHITE, BLACK, 0.06, false, Anim::None, 0.5, centre), {
            let mut k = ease_in_keys(from(-0.4, 0.0, 1.0), 0.5);
            k.push(TitleKey { at: 6.0, shift: [0.08, 0.0], ..TitleKey::default() });
            k
        })),
        ("rs_slide_in_scroll_lt", "Slide In and Scroll Lower Third", two, with_keys(plain_lt(lower_left), {
            let mut k = ease_in_keys(from(-0.3, 0.0, 1.0), 0.5);
            k.push(TitleKey { at: 6.0, shift: [0.05, 0.0], ..TitleKey::default() });
            k
        })),
        ("rs_slime", "Slime", "SLIMED!", look(pop, 0.14, [120, 230, 60], [30, 90, 20], 0.14, false, Anim::Bounce, 0.5, centre)),
        ("rs_space", "Space", "S P A C E", with_keys(TitleLook { shadow: false, ..look(lemon, 0.08, WHITE, BLACK, 0.0, false, Anim::None, 0.4, centre) }, drift_keys(1.15, 6.0))),
        ("rs_speed", "Speed", "FAST!", with_keys(look(lemon_i, 0.12, WHITE, BLACK, 0.08, false, Anim::None, 0.3, centre), ease_in_keys(from(-0.8, 0.0, 1.0), 0.3))),
        ("rs_spin_twist", "Spin Twist Drift", one, with_keys(look(lemon, 0.09, WHITE, BLACK, 0.06, false, Anim::None, 0.4, centre), {
            let mut k = ease_in_keys(from(0.0, 0.0, 0.2), 0.5);
            k.push(TitleKey { at: 6.0, zoom: 1.08, ..TitleKey::default() });
            k
        })),
        ("rs_split_heading", "Split Heading", "SPLIT\nheading", TitleLook { sub_size: 0.5, ..look(lemon, 0.1, WHITE, [255, 122, 26], 0.08, false, Anim::SlideUp, 0.45, centre) }),
        ("rs_square_reveal", "Square Reveal", one, with_keys(look(pop, 0.07, BLACK, WHITE, 0.35, true, Anim::None, 0.4, centre), ease_in_keys(from(0.0, 0.0, 0.5), 0.45))),
        ("rs_statement", "Statement", "THIS CHANGES\nEVERYTHING", TitleLook { sub_size: 1.0, ..look(pop, 0.11, WHITE, BLACK, 0.08, false, Anim::ZoomSlam, 0.3, centre) }),
        ("rs_stretch_zoom", "Stretch Zoom", one, with_keys(look(lemon, 0.09, WHITE, BLACK, 0.06, false, Anim::None, 0.4, centre), ease_in_keys(from(0.0, 0.0, 2.0), 0.35))),
        ("rs_summer", "Summer", "SUMMER", look(pop, 0.13, [255, 200, 60], [255, 100, 40], 0.12, false, Anim::Bounce, 0.5, centre)),
        ("rs_sunrise", "Sunrise", "SUNRISE", TitleLook { shadow_colour: [255, 120, 40], shadow_blur: 0.15, shadow_dark: 0.7, ..with_keys(look(osc, 0.1, [255, 190, 110], BLACK, 0.0, false, Anim::None, 0.4, centre), ease_in_keys(from(0.0, 0.1, 1.0), 1.2)) }),
        ("rs_superhero", "Superhero", "HERO", TitleLook { shadow_size: 3.0, shadow_blur: 0.0, shadow_dark: 0.9, ..look(lemon, 0.16, [210, 30, 30], [255, 214, 48], 0.1, false, Anim::ZoomSlam, 0.3, centre) }),
        ("rs_superhero_movie", "Superhero Movie", "THE RETURN", with_keys(look(lemon, 0.12, [200, 205, 215], [30, 34, 46], 0.08, false, Anim::None, 0.4, centre), drift_keys(0.88, 6.0))),
        // Fusion titles T-Z
        ("rs_tangerine", "Tangerine", one, look(pop, 0.1, [255, 140, 0], WHITE, 0.1, false, Anim::Pop, 0.35, centre)),
        ("rs_tasteful", "Tasteful", "simple and quiet", TitleLook { shadow: false, ..look(osc, 0.055, [240, 236, 228], BLACK, 0.0, false, Anim::Fade, 1.0, centre) }),
        ("rs_text_box", "Text Box", "A note in a box", look(os, 0.05, BLACK, WHITE, 0.35, true, Anim::Fade, 0.4, centre)),
        ("rs_text_box_swipe", "Text Box Swipe In", "A note in a box", look(os, 0.05, BLACK, WHITE, 0.35, true, Anim::SlideLeft, 0.4, centre)),
        ("rs_text_box_swipe_lt", "Text Box Swipe In Lower Third", two, lt(BLACK, WHITE, Anim::SlideLeft, lower_left)),
        ("rs_text_fly_thru", "Text Fly Thru", "FLY THROUGH", with_keys(look(lemon, 0.09, WHITE, BLACK, 0.06, false, Anim::None, 0.4, centre), ease_in_keys(from(0.0, 0.0, 4.0), 0.5))),
        ("rs_text_over_shape", "Text Over Shape", one, look(pop, 0.07, WHITE, [255, 122, 26], 0.4, true, Anim::Pop, 0.3, centre)),
        ("rs_text_over_shape_lt", "Text Over Shape Lower Third", two, lt(WHITE, [255, 122, 26], Anim::Pop, lower_left)),
        ("rs_text_ripple", "Text Ripple", "ripple through the words", look(osc, 0.08, WHITE, BLACK, 0.06, false, Anim::Words, 0.9, centre)),
        ("rs_three_line_drop", "Three Line Drop", "ONE\nTWO\nTHREE", TitleLook { sub_size: 1.0, impact: Some(Impact { from_above: true, travel: 0.3, secs: 0.6, bounce: 0.5 }), ..with_keys(look(pop, 0.08, WHITE, BLACK, 0.08, false, Anim::None, 0.4, centre), impact_keys(true, 0.3, 0.6, 0.5)) }),
        ("rs_title_dramatic_mood", "Title Dramatic Mood", "THE LAST LEVEL", TitleLook { shadow_blur: 0.15, ..with_keys(look(osc, 0.09, [230, 230, 236], BLACK, 0.0, false, Anim::None, 0.4, centre), drift_keys(1.12, 6.0)) }),
        ("rs_two_line_slide", "Two Line Slide", two, TitleLook { sub_size: 0.6, ..look(lemon, 0.08, WHITE, BLACK, 0.06, false, Anim::SlideLeft, 0.45, centre) }),
        ("rs_vertical_reveal", "Vertical Reveal", one, with_keys(look(lemon, 0.08, WHITE, BLACK, 0.06, false, Anim::None, 0.4, centre), ease_in_keys(from(0.0, 0.1, 1.0), 0.55))),
        ("rs_vertical_reveal_lt", "Vertical Reveal Lower Third", two, with_keys(plain_lt(lower_left), ease_in_keys(from(0.0, 0.06, 1.0), 0.5))),
        ("rs_vertical_slide", "Vertical Slide", one, with_keys(look(lemon, 0.08, WHITE, BLACK, 0.06, false, Anim::None, 0.4, centre), ease_in_keys(from(0.0, -0.1, 1.0), 0.55))),
        ("rs_vertical_slide_lt", "Vertical Slide Lower Third", two, with_keys(plain_lt(lower_left), ease_in_keys(from(0.0, -0.06, 1.0), 0.5))),
        ("rs_victory", "Victory", "VICTORY!", look(lemon, 0.14, [255, 215, 0], [120, 60, 0], 0.12, false, Anim::ZoomSlam, 0.3, centre)),
        ("rs_volcano", "Volcano", "ERUPTION", TitleLook { shadow_colour: [255, 90, 0], shadow_blur: 0.15, shadow_dark: 0.8, ..look(pop, 0.13, [255, 80, 0], [80, 0, 0], 0.12, false, Anim::ZoomSlam, 0.3, centre) }),
        ("rs_zipper", "Zipper", "ZIP!", with_keys(look(lemon_i, 0.11, WHITE, BLACK, 0.08, false, Anim::None, 0.3, centre), ease_in_keys(from(0.6, 0.0, 1.0), 0.3))),
        // Animated
        ("rs_lollipop", "Lollipop", "LOLLIPOP", look(pop, 0.12, [255, 90, 160], WHITE, 0.16, false, Anim::Bounce, 0.6, centre)),
        ("rs_anim_rotate", "Rotate", one, look(lemon, 0.09, WHITE, BLACK, 0.06, false, Anim::CrashZoom, 0.45, centre)),
        ("rs_anim_slide_in", "Slide In", one, look(lemon, 0.09, WHITE, BLACK, 0.06, false, Anim::SlideLeft, 0.45, centre)),
        ("rs_anim_statement", "Statement (Animated)", "SAY IT\nLOUD", TitleLook { sub_size: 1.0, ..look(pop, 0.11, WHITE, BLACK, 0.08, false, Anim::Words, 0.8, centre) }),
        ("rs_word_highlight", "Word Highlight", "every word lights up", TitleLook { highlight: Some([255, 214, 48]), word_starts: vec![0.0, 0.5, 1.0, 1.5], ..look(pop, 0.07, WHITE, BLACK, 0.1, false, Anim::Fade, 0.3, ([0.5, 0.8], 5)) }),
    ]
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
        } else if l.anim == Anim::Words {
            // Each word turns visible at its moment.
            let words = word_count(&t.text) as i64;
            for (k, w) in line.split(' ').enumerate() {
                if k > 0 {
                    body.push(' ');
                }
                if w.is_empty() {
                    continue;
                }
                let at = ms * word as i64 / words.max(1) - from_ms;
                if at <= 0 {
                    body += w;
                } else {
                    body += &format!("{{\\alpha&HFF&\\t({at},{},\\alpha&H00&)}}{w}", at + 1);
                }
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

/// One ASS `\\p1` rounded rectangle path from `(0, 0)` to `(w, h)` with per-corner radii.
fn ass_rounded_rect(w: f32, h: f32, rtl: f32, rtr: f32, rbr: f32, rbl: f32) -> String {
    const K: f32 = 0.55228475;
    let wi = w.round().max(1.0) as i32;
    let hi = h.round().max(1.0) as i32;
    let half = (wi.min(hi) as f32) * 0.5;
    let c = |r: f32| {
        let clamped = r.clamp(0.0, half);
        let ri = clamped.round() as i32;
        let ctrl = (clamped * (1.0 - K)).round() as i32;
        (ri, ctrl)
    };
    let (tl, ctl) = c(rtl.min(wi as f32));
    let (tr, ctr) = c(rtr.min(wi as f32));
    let (br, cbr) = c(rbr.min(wi as f32));
    let (bl, cbl) = c(rbl.min(wi as f32));
    let mut s = format!("m {tl} 0 l {} 0", wi - tr);
    if tr > 0 {
        s += &format!(" b {} 0 {wi} {ctr} {wi} {tr}", wi - ctr);
    }
    s += &format!(" l {wi} {}", hi - br);
    if br > 0 {
        s += &format!(" b {wi} {} {} {hi} {} {hi}", hi - cbr, wi - cbr, wi - br);
    }
    s += &format!(" l {bl} {hi}");
    if bl > 0 {
        s += &format!(" b {cbl} {hi} 0 {} 0 {}", hi - cbl, hi - bl);
    }
    s += &format!(" l 0 {tl}");
    if tl > 0 {
        s += &format!(" b 0 {ctl} {ctl} 0 {tl} 0");
    }
    s
}

/// Weighted width estimate for ASS vector card sizing so long titles never clip.
fn ass_est_text_width(s: &str, px: f32, wide: bool) -> f32 {
    let base = if wide { 0.72 } else { 0.56 };
    let ems: f32 = s
        .chars()
        .map(|ch| match ch {
            'W' | 'M' | '@' => base * 1.30,
            'Q' | 'G' | 'O' | 'D' | 'C' | 'H' | 'N' | 'R' | 'U' | 'B' | 'A' | 'K' => base * 1.05,
            'I' | 'i' | 'l' | '1' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' | '·' => base * 0.42,
            ' ' | '-' | '/' | '+' => base * 0.50,
            _ => base,
        })
        .sum();
    ems * px * 1.02
}

/// Formats ASS `\fn` + italic flag so DirectWrite finds `"* Italic"` subfamilies.
fn ass_font_tag(ass_name: &str) -> String {
    if let Some(base) = ass_name.strip_suffix(" Italic") {
        format!("\\fn{base}\\i1")
    } else {
        format!("\\fn{ass_name}\\i0")
    }
}

/// Emits the layered vector card ASS events for a title with [`CardStyle`].
fn ass_card_events(start: Time, t: &Title, card: &CardStyle, size: (u32, u32), font: &dyn Fn(&str) -> (String, f32)) -> String {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let short = w.min(h);
    let l = &t.look;
    let letter = l.size * short;
    let sub_px = letter * l.sub_size;
    let badge_px = letter * 1.22;
    let (title_font, title_scale) = font(&l.font);
    let (sub_font, sub_scale) = font(&card.sub_font);
    let (badge_font, badge_scale) = font(&card.badge_font);
    let (title_fs, sub_fs, badge_fs) = (letter * title_scale, sub_px * sub_scale, badge_px * badge_scale);

    let mut lines_iter = t.text.split('\n');
    let title_line = lines_iter.next().unwrap_or("");
    let sub_lines: Vec<&str> = lines_iter.collect();

    let pad_x = letter * 0.72;
    let pad_y = letter * 0.44;
    let line_gap = letter * 0.22;
    let title_w = ass_est_text_width(title_line, letter, true);
    let sub_w = sub_lines.iter().map(|s| ass_est_text_width(s, sub_px, false)).fold(0.0, f32::max);
    let text_w = title_w.max(sub_w).max(letter * 2.0);
    let text_block_h = letter + if sub_lines.is_empty() { 0.0 } else { (sub_lines.len() as f32) * (sub_px + line_gap) };
    let card_h = (letter * 2.95).max(text_block_h + pad_y * 2.0);
    let badge_trim = card.badge.trim();
    let has_badge = !badge_trim.is_empty();
    let badge_w = if has_badge {
        (card_h * 1.05).max(ass_est_text_width(badge_trim, badge_px, true) + letter * 0.9)
    } else {
        (letter * 0.30).max(4.0)
    };
    let card_w = badge_w + pad_x + text_w + pad_x;
    let r = (letter * card.radius.max(0.0)).min(card_h * 0.5).min(card_w * 0.5);
    let full_path = ass_rounded_rect(card_w, card_h, r, r, r, r);
    let br = r.min(badge_w * 0.98);
    let badge_path = ass_rounded_rect(badge_w, card_h, br, 0.0, 0.0, br);
    // The tab above the card, with its label.
    let kicker = card.kicker.trim();
    let kick_px = letter * 0.62;
    let kick_h = letter * 1.0;
    let kick_pad = letter * 0.4;
    let kick_gap = letter * 0.14;
    let kick_w = ass_est_text_width(kicker, kick_px, true) + kick_pad * 2.0;
    let kr = (kick_h * 0.35).min(r);
    let kick_path = ass_rounded_rect(kick_w, kick_h, kr, kr, kr, kr);
    let kick_fs = kick_px * badge_scale;

    let a_num = l.anchor.clamp(1, 9);
    let (col, row) = ((a_num - 1) % 3, (a_num - 1) / 3);
    let card_xy = |pos: [f32; 2]| {
        let ax = pos[0] * w;
        let ay = pos[1] * h;
        (ax - card_w * [0.0, 0.5, 1.0][col as usize], ay - card_h * [1.0, 0.5, 0.0][row as usize])
    };
    let (raw_sx, raw_sy) = l.shadow_offset();
    let (raw_sx, raw_sy) = (raw_sx * letter, raw_sy * letter);
    let blur = l.shadow_blur.clamp(0.0, SHADOW_BLUR_MAX) * letter;
    let (a, b) = (start.secs(), (start + t.duration).secs());
    let ms = (l.anim_secs.max(0.0) * 1000.0).round() as i64;
    let in_ms = if l.anim == Anim::None { 0 } else { ms };
    let out_ms = if l.fade_out { 300.min((t.duration.secs() * 1000.0 / 3.0) as i64) } else { 0 };

    let mut text_body = format!("{{{}\\fs{title_fs:.1}\\1c{}\\bord0\\shad0}}{}", ass_font_tag(&title_font), colour(l.fill), clean(title_line));
    for sub in &sub_lines {
        text_body += &format!("\\N{{{}\\fs{sub_fs:.1}\\1c{}}}{}", ass_font_tag(&sub_font), colour(card.sub_colour), clean(sub));
    }

    let mut out = String::new();
    let emit_layers = |out: &mut String, t0: f64, t1: f64, place: &dyn Fn(f32, f32) -> String, fade_tag: &str, op0: f32, op1: Option<(i64, f32)>| {
        let (ts, te) = (ass_time(t0), ass_time(t1));
        let step = |base: f32, tag: &str| {
            let mut s = format!("{tag}{}", alpha(base * op0));
            if let Some((len, o1)) = op1 {
                if (o1 - op0).abs() > 0.002 {
                    s += &format!("\\t(0,{len},{tag}{})", alpha(base * o1));
                }
            }
            s
        };
        if l.shadow {
            let p = place(raw_sx, raw_sy);
            let a1 = step(l.shadow_dark, "\\1a");
            out.push_str(&format!(
                "Dialogue: 0,{ts},{te},Title,,0,0,0,,{{\\an7{p}{fade_tag}\\1c{}{a1}\\bord0\\shad0\\blur{blur:.1}\\p1}}{full_path}{{\\p0}}\n",
                colour(l.shadow_colour)
            ));
        }
        let p = place(0.0, 0.0);
        let card_a = step(card.card_opacity, "\\1a");
        out.push_str(&format!(
            "Dialogue: 1,{ts},{te},Title,,0,0,0,,{{\\an7{p}{fade_tag}\\1c{}{card_a}\\bord0\\shad0\\p1}}{full_path}{{\\p0}}\n",
            colour(card.card_colour)
        ));
        let badge_a = step(1.0, "\\1a");
        out.push_str(&format!(
            "Dialogue: 2,{ts},{te},Title,,0,0,0,,{{\\an7{p}{fade_tag}\\1c{}{badge_a}\\bord0\\shad0\\p1}}{badge_path}{{\\p0}}\n",
            colour(card.badge_colour)
        ));
        if card.border_opacity > 0.005 {
            let bord_a = step(card.border_opacity, "\\3a");
            out.push_str(&format!(
                "Dialogue: 3,{ts},{te},Title,,0,0,0,,{{\\an7{p}{fade_tag}\\1a&HFF&\\3c{}{bord_a}\\bord1.5\\shad0\\p1}}{full_path}{{\\p0}}\n",
                colour(card.border_colour)
            ));
        }
        if !kicker.is_empty() {
            let kp = place(0.0, -kick_h - kick_gap);
            let ka = step(1.0, "\\1a");
            out.push_str(&format!(
                "Dialogue: 2,{ts},{te},Title,,0,0,0,,{{\\an7{kp}{fade_tag}\\1c{}{ka}\\bord0\\shad0\\p1}}{kick_path}{{\\p0}}\n",
                colour(card.badge_colour)
            ));
            let tp = place(kick_pad, -kick_h * 0.5 - kick_gap);
            out.push_str(&format!(
                "Dialogue: 4,{ts},{te},Title,,0,0,0,,{{\\an4{tp}{fade_tag}{}\\fs{kick_fs:.1}\\1c{}{ka}\\bord0\\shad0}}{}\n",
                ass_font_tag(&badge_font),
                colour(card.badge_text),
                clean(kicker)
            ));
        }
        if has_badge {
            let bp = place(badge_w * 0.5, card_h * 0.5);
            let txt_a = step(1.0, "\\1a");
            out.push_str(&format!(
                "Dialogue: 4,{ts},{te},Title,,0,0,0,,{{\\an5{bp}{fade_tag}{}\\fs{badge_fs:.1}\\1c{}{txt_a}\\bord0\\shad0}}{}\n",
                ass_font_tag(&badge_font),
                colour(card.badge_text),
                clean(badge_trim)
            ));
        }
        let tp = place(badge_w + pad_x, card_h * 0.5);
        let main_a = step(1.0, "\\1a");
        out.push_str(&format!(
            "Dialogue: 4,{ts},{te},Title,,0,0,0,,{{\\an4{tp}{fade_tag}{main_a}}}{text_body}\n"
        ));
    };

    if l.keys.is_empty() {
        let (x0, y0) = card_xy(l.pos);
        let place = |dx: f32, dy: f32| {
            let (px, py) = (x0 + dx, y0 + dy);
            match l.anim {
                Anim::SlideLeft => format!("\\move({:.1},{py:.1},{px:.1},{py:.1},0,{ms})", px - letter * 2.5),
                Anim::SlideUp => format!("\\move({px:.1},{:.1},{px:.1},{py:.1},0,{ms})", py + letter * 1.2),
                Anim::SlideDown => format!("\\move({px:.1},{:.1},{px:.1},{py:.1},0,{ms})", py - letter * 1.2),
                _ => format!("\\pos({px:.1},{py:.1})"),
            }
        };
        let fad = format!("\\fad({in_ms},{out_ms})");
        emit_layers(&mut out, a, b, &place, &fad, 1.0, None);
        return out;
    }

    let dur = t.duration.secs() as f32;
    let mut cuts: Vec<f32> = std::iter::once(0.0).chain(l.keys.iter().map(|k| k.at.clamp(0.0, dur))).chain(std::iter::once(dur)).collect();
    cuts.sort_by(f32::total_cmp);
    cuts.dedup_by(|p, q| (*p - *q).abs() < 0.005);
    for seg in cuts.windows(2) {
        let (s0, s1) = (seg[0] as f64, seg[1] as f64);
        let len = ((s1 - s0) * 1000.0).round() as i64;
        if len <= 0 {
            continue;
        }
        let (k0, k1) = (key_state(l, s0), key_state(l, s1));
        let ((x0, y0), (x1, y1)) = (card_xy(k0.place(l.pos)), card_xy(k1.place(l.pos)));
        let place = |dx: f32, dy: f32| format!("\\move({:.1},{:.1},{:.1},{:.1},0,{len})", x0 + dx, y0 + dy, x1 + dx, y1 + dy);
        emit_layers(&mut out, a + s0, a + s1, &place, "", k0.opacity, Some((len, k1.opacity)));
    }
    out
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
        if let Some(card) = &l.card {
            out += &ass_card_events(*start, t, card, size, font);
            continue;
        }
        let letter = l.size * short;
        let (font_name, scale) = font(&l.font);
        let fs = letter * scale;
        let (a, b) = (start.secs(), (*start + t.duration).secs());
        let (x, y) = (l.pos[0] * w, l.pos[1] * h);
        let ms = (l.anim_secs.max(0.0) * 1000.0).round() as i64;
        let out_ms = if l.fade_out { 300.min((t.duration.secs() * 1000.0 / 3.0) as i64) } else { 0 };
        let pad = letter * l.outline_size;
        let (sx, sy) = l.shadow_offset();
        let (raw_sx, raw_sy) = (sx * letter, sy * letter);
        // The shadow is its own event under the title. On unboxed text it uses
        // the renderer's shadow of letters that are all but see-through. On
        // boxed titles (BorderStyle=3) a shifted copy of the box with hidden
        // text (\1a&HFF&) avoids the libass quirk where \3a&HFE& hides the box
        // shadow.
        // The renderer draws no shadow at no distance, so it keeps a hair's.
        let soft = l.shadow;
        let (sx, sy) = if raw_sx.abs() < 0.01 && raw_sy.abs() < 0.01 { (0.01, 0.0) } else { (raw_sx, raw_sy) };
        let head = format!("\\an{}\\fn{}\\fs{:.1}", l.anchor.clamp(1, 9), font_name, fs);
        let base = format!("{head}\\c{}\\3c{}\\bord{:.1}\\shad0", colour(l.fill), colour(l.outline), pad);
        let hidden = "&HFE&";
        let blur = l.shadow_blur.clamp(0.0, SHADOW_BLUR_MAX) * letter;
        let shadow_base = if l.boxed {
            format!(
                "{head}\\c{0}\\3c{0}\\bord{pad:.1}\\shad0\\blur{blur:.1}\\1a&HFF&\\3a{1}",
                colour(l.shadow_colour),
                alpha(l.shadow_dark)
            )
        } else {
            format!(
                "{head}\\c{0}\\3c{0}\\bord{pad:.1}\\xshad{sx:.2}\\yshad{sy:.2}\\blur{blur:.1}\\1a{hidden}\\3a{hidden}\\4c{0}\\4a{1}",
                colour(l.shadow_colour),
                alpha(l.shadow_dark)
            )
        };
        let plain = Title { look: TitleLook { highlight: None, ..l.clone() }, ..(*t).clone() };
        let shadow_body = |from: i64, len: i64| {
            let tag = if l.boxed {
                format!("\\1a&HFF&\\3a{}", alpha(l.shadow_dark))
            } else {
                format!("\\1a{hidden}\\3a{hidden}\\4a{}", alpha(l.shadow_dark))
            };
            ass_body(&plain, fs, from, len).replace("\\alpha&H00&", &tag)
        };
        let style = if l.boxed { "TitleBox" } else { "Title" };
        if l.keys.is_empty() {
            let place = |x: f32, y: f32| match l.anim {
                Anim::SlideUp => format!("\\move({x:.0},{:.0},{x:.0},{y:.0},0,{ms})", y + letter * 1.2),
                Anim::SlideDown => format!("\\move({x:.0},{:.0},{x:.0},{y:.0},0,{ms})", y - letter * 1.2),
                Anim::SlideLeft => format!("\\move({:.0},{y:.0},{x:.0},{y:.0},0,{ms})", x - letter * 2.5),
                _ => format!("\\pos({x:.0},{y:.0})"),
            };
            let mut tags = base + &place(x, y);
            let (s_ox, s_oy) = if l.boxed { (raw_sx, raw_sy) } else { (0.0, 0.0) };
            let mut stags = shadow_base.clone() + &place(x + s_ox, y + s_oy);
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
                out += &format!("Dialogue: 0,{},{},{style},,0,0,0,,{{{stags}}}{}\n", ass_time(a), ass_time(b), shadow_body(0, len));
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
                let sfade = |o: f32| {
                    if l.boxed {
                        format!("\\1a&HFF&\\3a{}", alpha(o * l.shadow_dark))
                    } else {
                        format!("\\4a{}", alpha(o * l.shadow_dark))
                    }
                };
                let (s_ox, s_oy) = if l.boxed { (raw_sx, raw_sy) } else { (0.0, 0.0) };
                let mut st = shadow_base.clone();
                st += &format!(
                    "\\move({:.1},{:.1},{:.1},{:.1},0,{len})",
                    p0[0] * w + s_ox,
                    p0[1] * h + s_oy,
                    p1[0] * w + s_ox,
                    p1[1] * h + s_oy
                );
                st += &format!("\\fscx{0:.1}\\fscy{0:.1}{1}", k0.zoom * 100.0, sfade(k0.opacity));
                if k1.zoom != k0.zoom || k1.opacity != k0.opacity {
                    st += &format!("\\t(0,{len},\\fscx{0:.1}\\fscy{0:.1}{1})", k1.zoom * 100.0, sfade(k1.opacity));
                }
                out += &format!("Dialogue: 0,{},{},{style},,0,0,0,,{{{st}}}{}\n", ass_time(a + s0), ass_time(a + s1), shadow_body((s0 * 1000.0).round() as i64, len));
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
/// [`anim_state`] for a title's text: word-by-word shows whole words.
pub fn anim_state_text(look: &TitleLook, local: f64, duration: f64, text: &str) -> (f32, f32, f32, usize) {
    let letters = text.chars().filter(|c| *c != '\n').count();
    let (a, s, l, shown) = anim_state(look, local, duration, letters);
    if look.anim != Anim::Words || shown >= letters {
        return (a, s, l, shown);
    }
    let words = word_count(text);
    let p = (local / look.anim_secs.max(0.001) as f64).clamp(0.0, 1.0);
    let k = ((words as f64 * p).floor() as usize + 1).min(words);
    (a, s, l, letters_through_word(text, k))
}

/// How many words `text` has.
pub fn word_count(text: &str) -> usize {
    text.split(|c: char| c == ' ' || c == '\n').filter(|w| !w.is_empty()).count().max(1)
}

/// How many letters (newlines left out) up to the end of the `k`-th word.
pub fn letters_through_word(text: &str, k: usize) -> usize {
    let mut seen = 0;
    let mut letters = 0;
    let mut end = 0;
    let mut in_word = false;
    for c in text.chars() {
        let gap = c == ' ' || c == '\n';
        if !gap && !in_word {
            if seen == k {
                return end;
            }
            seen += 1;
        }
        in_word = !gap;
        if c != '\n' {
            letters += 1;
        }
        if !gap {
            end = letters;
        }
    }
    letters
}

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
        Anim::Words => {
            // Letters as a share for now; `anim_state_text` rounds up to whole words.
            shown = ((letters as f32) * p).ceil() as usize;
            let k = (p * 8.0).fract();
            scale = if p < 1.0 { 1.0 + 0.04 * (1.0 - k) } else { 1.0 };
        }
    }
    (alpha * fade_out, scale, lift, shown.min(letters))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_titles_are_presets_with_unique_ids_and_settle_in_place() {
        let all = presets();
        for (i, p) in all.iter().enumerate() {
            assert!(all[i + 1..].iter().all(|q| q.0 != p.0), "{} twice", p.0);
        }
        let rs = resolve_presets();
        assert!(rs.len() >= 100, "{}", rs.len());
        for (id, name, text, look) in rs {
            assert!(id.starts_with("rs_") && !name.is_empty() && !text.is_empty());
            assert_eq!(preset(id).map(|p| p.1), Some(look.clone()), "{id} is findable");
            // Moving titles start hidden or away and end at rest, except the
            // ones that keep drifting or scrolling on purpose.
            if let Some(last) = look.keys.last() {
                let drifts = ["rs_scroll", "rs_space", "rs_superhero_movie", "rs_title_dramatic_mood", "rs_slide_in_scroll", "rs_slide_in_scroll_lt", "rs_spin_twist"].contains(&id);
                if !drifts {
                    assert!((last.zoom - 1.0).abs() < 1e-3 && last.shift[0].abs() < 1e-3 && last.shift[1].abs() < 1e-3 && (last.opacity - 1.0).abs() < 1e-3, "{id} ends at {last:?}");
                }
            }
        }
    }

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
        assert!(ev.contains("Dialogue: 1,0:00:02.00,0:00:05.00,TitleBox,"), "{ev}");
        assert!(ev.contains("\\an1"));
        assert!(ev.contains("\\move(115,1000,115,929,0,400)"), "{ev}");
        assert!(ev.contains("\\fs89.1"), "{ev}"); // 5.5% of 1080, times 1.5
        assert!(ev.contains("Anton\\N{\\fs55.2}Retro (gaming)"), "{ev}");
    }

    #[test]
    fn boxed_title_shadow_draws_under_the_box() {
        let mut t = Timeline::default();
        t.append(1, "a", s(0.0), s(10.0), s(10.0)).unwrap();
        let look = TitleLook {
            boxed: true,
            shadow: true,
            shadow_colour: [10, 20, 30],
            shadow_dark: 0.5,
            shadow_size: 1.0,
            shadow_blur: 0.08,
            shadow_angle: 0.0,
            pos: [0.5, 0.5],
            anim: Anim::None,
            fade_out: false,
            ..TitleLook::default()
        };
        let id = t.add_title(s(1.0), s(2.0), "BOXED", look.clone()).unwrap();
        let ev = ass_events(&[(s(1.0), t.title(id).unwrap())], (1000, 1000), &|n| (n.to_string(), 1.0));
        let lines: Vec<&str> = ev.lines().collect();
        assert_eq!(lines.len(), 2, "{ev}");
        assert!(lines[0].starts_with("Dialogue: 0,0:00:01.00,0:00:03.00,TitleBox,"), "{ev}");
        assert!(lines[0].contains("\\1a&HFF&\\3a&H80&"), "{ev}");
        assert!(lines[0].contains("\\3c&H1E140A&"), "{ev}");
        assert!(lines[0].contains("\\blur"), "{ev}");
        assert!(!lines[0].contains("\\pos(500,500)"), "shadow should shift right: {ev}");
        assert!(lines[1].starts_with("Dialogue: 1,0:00:01.00,0:00:03.00,TitleBox,"), "{ev}");
        assert!(lines[1].contains("\\pos(500,500)"), "{ev}");

        let no_shadow = TitleLook { shadow: false, ..look };
        let id2 = t.add_title(s(4.0), s(2.0), "FLAT", no_shadow).unwrap();
        let ev2 = ass_events(&[(s(4.0), t.title(id2).unwrap())], (1000, 1000), &|n| (n.to_string(), 1.0));
        assert!(!ev2.contains("Dialogue: 0,"), "{ev2}");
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

    #[test]
    fn switch_rank_card_exports_vector_layers_and_badge() {
        let mut tl = Timeline::default();
        tl.append(1, "clip", s(0.0), s(10.0), s(10.0)).unwrap();
        let (text, look) = preset("switch_rank_card").unwrap();
        let id = tl.add_title(s(1.0), s(5.0), text, look).unwrap();
        let ev = ass_events(&[(s(1.0), tl.title(id).unwrap())], (1920, 1080), &|n| (n.to_string(), 1.2));
        assert!(ev.lines().any(|l| l.starts_with("Dialogue: 0,") && l.contains("\\p1") && l.contains("\\blur")), "{ev}");
        assert!(ev.lines().any(|l| l.starts_with("Dialogue: 1,") && l.contains("\\p1")), "{ev}");
        assert!(ev.lines().any(|l| l.starts_with("Dialogue: 2,") && l.contains("\\p1") && l.contains("&H1200E6&")), "{ev}");
        assert!(ev.lines().any(|l| l.starts_with("Dialogue: 3,") && l.contains("\\1a&HFF&")), "{ev}");
        assert!(ev.lines().any(|l| l.starts_with("Dialogue: 4,") && l.contains("#10") && l.contains("\\i1")), "{ev}");
        assert!(
            ev.lines().any(|l| l.starts_with("Dialogue: 4,") && l.contains("METROID DREAD") && l.contains("Nintendo / MercurySteam · 2021")),
            "{ev}"
        );
    }

    #[test]
    fn card_style_round_trips_and_defaults_to_none_for_plain_titles() {
        let (_, look) = preset("switch_rank_card").unwrap();
        let json = serde_json::to_string(&look).unwrap();
        let back: TitleLook = serde_json::from_str(&json).unwrap();
        assert_eq!(back, look);

        let plain = TitleLook::default();
        let plain_json = serde_json::to_string(&plain).unwrap();
        assert!(!plain_json.contains("\"card\""), "{plain_json}");
        let old_json = r##"{"font":"Open Sans ExtraBold","size":0.09}"##;
        let parsed: TitleLook = serde_json::from_str(old_json).unwrap();
        assert_eq!(parsed.card, None);
    }
}

#[cfg(test)]
mod word_anim_tests {
    use super::*;

    #[test]
    fn word_by_word_shows_whole_words() {
        assert_eq!(word_count("TOP TEN\nSWITCH GAMES"), 4);
        assert_eq!(letters_through_word("TOP TEN\nSWITCH GAMES", 1), 3);
        assert_eq!(letters_through_word("TOP TEN\nSWITCH GAMES", 2), 7);
        let look = TitleLook { anim: Anim::Words, anim_secs: 1.0, ..TitleLook::default() };
        let (.., shown) = anim_state_text(&look, 0.0, 4.0, "TOP TEN GAMES");
        assert_eq!(shown, 3);
        let (.., shown) = anim_state_text(&look, 0.5, 4.0, "TOP TEN GAMES");
        assert_eq!(shown, 7);
        let (.., shown) = anim_state_text(&look, 2.0, 4.0, "TOP TEN GAMES");
        assert_eq!(shown, 13);
    }
}
