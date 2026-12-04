//! Captions in the Anton Captions style.
//!
//! Speech is stored per media file, as words with source times. The caption
//! lines are worked out from the timeline every time, so they always follow
//! the edit: cut a clip and its captions are cut with it.
//!
//! The line rules are a port of `anton_captions.lua` (the DaVinci Resolve
//! plugin), with the same settings and defaults.

use crate::project::Project;
use crate::time::Time;
use crate::timeline::MediaId;
use serde::{Deserialize, Serialize};

/// One spoken word in a media file. Times are source times.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: Time,
    pub end: Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CaptionStyle {
    /// White bold text, black outline, soft shadow, spoken word yellow.
    Outline,
    /// Black text on a white box, spoken word deep pink.
    Box,
    /// Rounded font, white with a pink outline, spoken word yellow.
    Rounded,
    /// Bold white text on an Anton Retro red (#E60012) pill box, spoken word yellow.
    AntonRed,
    /// Extra-heavy creator impact text with thick black outline and neon green active word.
    Hormozi,
    /// 8-bit pixel font inside a dark RPG dialogue box with gold spoken word.
    PixelRPG,
    /// Classic documentary / cinema warm yellow subtitles with black outline.
    CinemaYellow,
    /// Electric cyan/magenta neon outline with hot-pink spoken word.
    NeonCyber,
    /// Clean white text inside a dark charcoal pill box with orange spoken word.
    DarkPill,
    /// White heavy text with an orange outline, spoken word yellow.
    Sunset,
    /// Rounded white text with a teal outline, spoken word mint.
    MintPop,
    /// White text on a blue box, spoken word yellow.
    SkyBox,
    /// Black text on a gold box, spoken word red.
    GoldBar,
    /// Small clean white text with a thin outline, spoken word light blue.
    Minimal,
    /// White heavy text with a purple outline, spoken word yellow.
    RoyalPurple,
    /// Pixel font on a pea-green box in four-shade handheld greens.
    GameBoy,
    /// Pixel font, white with a navy outline, spoken word red.
    Arcade,
    /// Rounded white text with a navy outline, spoken word cyan.
    Ice,
    /// Rounded white text on a pink box, spoken word yellow.
    Bubblegum,
    /// Impact, white with a black outline, spoken word yellow.
    ImpactClassic,
    /// Heavy white text with a black outline, spoken word Anton Retro red.
    BoldRed,
    /// Heavy yellow text with a thick black outline, spoken word white.
    ComicYellow,
    /// Plain white text with a soft shadow, spoken word sky blue.
    CleanShadow,
    /// White text on a purple box, spoken word yellow.
    PurpleBox,
    /// Impact in gold with a deep red outline, spoken word white.
    Fire,
    /// Black text on a mint box, spoken word deep pink.
    MintBox,
    /// Pixel font, white with a hot pink outline, spoken word pale yellow.
    RetroPink,
    /// White text on a navy box, spoken word gold.
    Newsroom,
    /// Heavy lime text with a black outline, spoken word white.
    LimePunch,
    #[default]
    ThreeDsPhone,
    /// Your own: font, colours, size, outline and box, set in the Captions
    /// tab and kept with the project (`CaptionOptions::custom`).
    Custom,
}

impl CaptionStyle {
    pub const ALL: [CaptionStyle; 30] = [
        CaptionStyle::Outline,
        CaptionStyle::Box,
        CaptionStyle::Rounded,
        CaptionStyle::AntonRed,
        CaptionStyle::Hormozi,
        CaptionStyle::PixelRPG,
        CaptionStyle::CinemaYellow,
        CaptionStyle::NeonCyber,
        CaptionStyle::DarkPill,
        CaptionStyle::Sunset,
        CaptionStyle::MintPop,
        CaptionStyle::SkyBox,
        CaptionStyle::GoldBar,
        CaptionStyle::Minimal,
        CaptionStyle::RoyalPurple,
        CaptionStyle::GameBoy,
        CaptionStyle::Arcade,
        CaptionStyle::Ice,
        CaptionStyle::Bubblegum,
        CaptionStyle::ThreeDsPhone,
        CaptionStyle::ImpactClassic,
        CaptionStyle::BoldRed,
        CaptionStyle::ComicYellow,
        CaptionStyle::CleanShadow,
        CaptionStyle::PurpleBox,
        CaptionStyle::Fire,
        CaptionStyle::MintBox,
        CaptionStyle::RetroPink,
        CaptionStyle::Newsroom,
        CaptionStyle::LimePunch,
    ];

    pub fn name(self) -> &'static str {
        match self {
            CaptionStyle::Outline => "Outline",
            CaptionStyle::Box => "Box",
            CaptionStyle::Rounded => "Rounded",
            CaptionStyle::AntonRed => "Anton Red",
            CaptionStyle::Hormozi => "Impact Green",
            CaptionStyle::PixelRPG => "8-Bit RPG",
            CaptionStyle::CinemaYellow => "Cinema Yellow",
            CaptionStyle::NeonCyber => "Neon Glow",
            CaptionStyle::DarkPill => "Dark Pill",
            CaptionStyle::Sunset => "Sunset",
            CaptionStyle::MintPop => "Mint Pop",
            CaptionStyle::SkyBox => "Sky Box",
            CaptionStyle::GoldBar => "Gold Bar",
            CaptionStyle::Minimal => "Minimal",
            CaptionStyle::RoyalPurple => "Royal Purple",
            CaptionStyle::GameBoy => "Handheld Green",
            CaptionStyle::Arcade => "Arcade",
            CaptionStyle::Ice => "Ice",
            CaptionStyle::Bubblegum => "Bubblegum",
            CaptionStyle::ThreeDsPhone => "3DS Phone",
            CaptionStyle::ImpactClassic => "Impact Classic",
            CaptionStyle::BoldRed => "Bold Red",
            CaptionStyle::ComicYellow => "Comic Yellow",
            CaptionStyle::CleanShadow => "Clean Shadow",
            CaptionStyle::PurpleBox => "Purple Box",
            CaptionStyle::Fire => "Fire",
            CaptionStyle::MintBox => "Mint Box",
            CaptionStyle::RetroPink => "Retro Pink",
            CaptionStyle::Newsroom => "Newsroom",
            CaptionStyle::LimePunch => "Lime Punch",
            CaptionStyle::Custom => "Custom",
        }
    }

    pub fn height_from_bottom(self) -> f32 {
        if self == Self::ThreeDsPhone { 0.2351042 } else { CAPTION_HEIGHT }
    }

    /// The look: sizes are fractions of the frame width, colours are RGB.
    pub fn look(self) -> Look {
        match self {
            CaptionStyle::Outline => Look {
                font: "Open Sans",
                size: 0.07,
                fill: [255, 255, 255],
                outline: [0, 0, 0],
                outline_size: 0.07,
                highlight: [255, 225, 74],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::Box => Look {
                font: "Open Sans",
                size: 0.0472,
                fill: [0, 0, 0],
                outline: [255, 255, 255],
                outline_size: 0.3,
                highlight: [224, 33, 138],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
            CaptionStyle::Rounded => Look {
                font: "Arial Rounded MT Bold",
                size: 0.075,
                fill: [255, 255, 255],
                outline: [255, 99, 237],
                outline_size: 0.08,
                highlight: [255, 225, 74],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::AntonRed => Look {
                font: "Poppins Black",
                size: 0.056,
                fill: [255, 255, 255],
                outline: [230, 0, 18],
                outline_size: 0.28,
                highlight: [255, 225, 74],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
            CaptionStyle::Hormozi => Look {
                font: "Poppins Black",
                size: 0.078,
                fill: [255, 255, 255],
                outline: [0, 0, 0],
                outline_size: 0.10,
                highlight: [34, 255, 102],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::PixelRPG => Look {
                font: "Press Start 2P",
                size: 0.038,
                fill: [245, 245, 245],
                outline: [20, 24, 42],
                outline_size: 0.34,
                highlight: [255, 215, 64],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
            CaptionStyle::CinemaYellow => Look {
                font: "Open Sans",
                size: 0.062,
                fill: [255, 216, 77],
                outline: [0, 0, 0],
                outline_size: 0.065,
                highlight: [255, 255, 255],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::NeonCyber => Look {
                font: "Poppins Black",
                size: 0.072,
                fill: [255, 255, 255],
                outline: [0, 216, 255],
                outline_size: 0.09,
                highlight: [255, 46, 178],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::Sunset => Look {
                font: "Poppins Black",
                size: 0.074,
                fill: [255, 255, 255],
                outline: [255, 106, 0],
                outline_size: 0.09,
                highlight: [255, 225, 74],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::MintPop => Look {
                font: "Arial Rounded MT Bold",
                size: 0.074,
                fill: [255, 255, 255],
                outline: [0, 150, 136],
                outline_size: 0.08,
                highlight: [180, 255, 220],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::SkyBox => Look {
                font: "Open Sans",
                size: 0.05,
                fill: [255, 255, 255],
                outline: [30, 110, 255],
                outline_size: 0.3,
                highlight: [255, 225, 74],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
            CaptionStyle::GoldBar => Look {
                font: "Poppins Black",
                size: 0.052,
                fill: [0, 0, 0],
                outline: [255, 200, 40],
                outline_size: 0.28,
                highlight: [200, 0, 20],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
            CaptionStyle::Minimal => Look {
                font: "Open Sans",
                size: 0.05,
                fill: [255, 255, 255],
                outline: [0, 0, 0],
                outline_size: 0.04,
                highlight: [120, 200, 255],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::RoyalPurple => Look {
                font: "Poppins Black",
                size: 0.074,
                fill: [255, 255, 255],
                outline: [90, 40, 200],
                outline_size: 0.09,
                highlight: [255, 225, 74],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::GameBoy => Look {
                font: "Press Start 2P",
                size: 0.036,
                fill: [15, 56, 15],
                outline: [155, 188, 15],
                outline_size: 0.34,
                highlight: [48, 98, 48],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
            CaptionStyle::Arcade => Look {
                font: "Press Start 2P",
                size: 0.04,
                fill: [255, 255, 255],
                outline: [20, 20, 120],
                outline_size: 0.12,
                highlight: [255, 60, 60],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::Ice => Look {
                font: "Arial Rounded MT Bold",
                size: 0.074,
                fill: [255, 255, 255],
                outline: [10, 60, 130],
                outline_size: 0.08,
                highlight: [90, 220, 255],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::Bubblegum => Look {
                font: "Arial Rounded MT Bold",
                size: 0.052,
                fill: [255, 255, 255],
                outline: [255, 92, 170],
                outline_size: 0.3,
                highlight: [255, 225, 74],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
            CaptionStyle::ImpactClassic => Look {
                font: "Impact",
                size: 0.074,
                fill: [255, 255, 255],
                outline: [0, 0, 0],
                outline_size: 0.08,
                highlight: [255, 225, 74],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::BoldRed => Look {
                font: "Arial Black",
                size: 0.066,
                fill: [255, 255, 255],
                outline: [0, 0, 0],
                outline_size: 0.09,
                highlight: [230, 0, 18],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::ComicYellow => Look {
                font: "Arial Black",
                size: 0.066,
                fill: [255, 225, 74],
                outline: [0, 0, 0],
                outline_size: 0.1,
                highlight: [255, 255, 255],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::CleanShadow => Look {
                font: "Open Sans",
                size: 0.058,
                fill: [255, 255, 255],
                outline: [20, 20, 30],
                outline_size: 0.02,
                highlight: [90, 200, 255],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::PurpleBox => Look {
                font: "Poppins Black",
                size: 0.05,
                fill: [255, 255, 255],
                outline: [124, 58, 237],
                outline_size: 0.28,
                highlight: [255, 225, 74],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
            CaptionStyle::Fire => Look {
                font: "Impact",
                size: 0.074,
                fill: [255, 200, 40],
                outline: [170, 20, 0],
                outline_size: 0.09,
                highlight: [255, 255, 255],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::MintBox => Look {
                font: "Poppins Black",
                size: 0.05,
                fill: [0, 0, 0],
                outline: [110, 231, 183],
                outline_size: 0.28,
                highlight: [200, 0, 90],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
            CaptionStyle::RetroPink => Look {
                font: "Press Start 2P",
                size: 0.038,
                fill: [255, 255, 255],
                outline: [230, 40, 140],
                outline_size: 0.14,
                highlight: [255, 240, 120],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::Newsroom => Look {
                font: "Open Sans",
                size: 0.05,
                fill: [255, 255, 255],
                outline: [16, 40, 90],
                outline_size: 0.3,
                highlight: [255, 200, 40],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
            CaptionStyle::LimePunch => Look {
                font: "Arial Black",
                size: 0.066,
                fill: [190, 255, 60],
                outline: [0, 0, 0],
                outline_size: 0.1,
                highlight: [255, 255, 255],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            // Set per project; this is only what a new custom style starts as.
            CaptionStyle::Custom => CustomLook::default().look(),
            CaptionStyle::ThreeDsPhone => Look {
                font: "Open Sans SemiCondensed ExtraBold",
                size: 0.04861112,
                fill: [255, 255, 255],
                outline: [0, 0, 0],
                outline_size: 0.036,
                highlight: [255, 255, 255],
                shadow: true,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: false,
            },
            CaptionStyle::DarkPill => Look {
                font: "Open Sans",
                size: 0.052,
                fill: [255, 255, 255],
                outline: [22, 24, 34],
                outline_size: 0.28,
                highlight: [255, 138, 42],
                shadow: false,
                shadow_depth: 0.04,
                shadow_dark: 0.5,
                shadow_colour: [0, 0, 0],
                shadow_angle: 45.0,
                shadow_soft: 0.0,
                gradient: None,
                boxed: true,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub font: &'static str,
    /// Text size as a fraction of the frame width.
    pub size: f32,
    pub fill: [u8; 3],
    pub outline: [u8; 3],
    /// Outline (or box padding) as a fraction of the text size.
    pub outline_size: f32,
    /// Colour of the word being spoken.
    pub highlight: [u8; 3],
    pub shadow: bool,
    /// How far the shadow falls, as a share of the letter size.
    pub shadow_depth: f32,
    /// How dark the shadow is, 0 (none) to 1 (solid).
    pub shadow_dark: f32,
    pub shadow_colour: [u8; 3],
    /// Which way the shadow falls, degrees: 0 right, 90 down.
    pub shadow_angle: f32,
    /// How blurred the shadow is, 0 (a sharp copy) to 1 (soft, like the
    /// Drop shadow effect). Only the shadow blurs; the text stays sharp.
    pub shadow_soft: f32,
    /// Top and bottom colour of a vertical gradient fill, if any.
    pub gradient: Option<([u8; 3], [u8; 3])>,
    pub boxed: bool,
}

/// How blurred a caption shadow is, in pixels of a `w`×`h` frame: at full
/// softness exactly the Drop shadow effect's blur (the frame's shorter side
/// over 40, see `effects::shadow_filter`), so captions and pictures match.
pub fn shadow_blur_px(soft: f32, w: f32, h: f32) -> f32 {
    soft.clamp(0.0, 1.0) * w.min(h) / 40.0
}

impl Look {
    /// Text renderers size a font by its full line height; this turns the
    /// letter size (`size`) into that.
    pub fn line_height(&self) -> f32 {
        match self.font {
            "Open Sans" => 1.362,
            "Arial Black" => 1.41,
            "Impact" => 1.22,
            _ => 1.16,
        }
    }
}

/// Fonts a custom caption style can use: ones the export can find by name on
/// any Windows PC, or that ship with AntonCut's caption styles.
pub const CUSTOM_FONTS: [&str; 6] = ["Poppins Black", "Open Sans", "Arial Rounded MT Bold", "Impact", "Arial Black", "Press Start 2P"];

/// A caption style of your own (see [`CaptionStyle::Custom`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomLook {
    /// Index into [`CUSTOM_FONTS`].
    pub font: usize,
    /// Letter size as a share of the frame width.
    pub size: f32,
    pub fill: [u8; 3],
    /// The outline colour, or the box colour when `boxed`.
    pub outline: [u8; 3],
    /// Outline thickness (or box padding) as a share of the letter size.
    pub outline_size: f32,
    pub highlight: [u8; 3],
    pub shadow: bool,
    pub boxed: bool,
}

impl Default for CustomLook {
    fn default() -> Self {
        CustomLook { font: 0, size: 0.07, fill: [255, 255, 255], outline: [0, 0, 0], outline_size: 0.09, highlight: [255, 225, 74], shadow: true, boxed: false }
    }
}

impl CustomLook {
    pub fn look(&self) -> Look {
        Look {
            font: CUSTOM_FONTS[self.font.min(CUSTOM_FONTS.len() - 1)],
            size: self.size.clamp(0.02, 0.14),
            fill: self.fill,
            outline: self.outline,
            outline_size: self.outline_size.clamp(0.0, 0.4),
            highlight: self.highlight,
            shadow: self.shadow,
            shadow_depth: 0.04,
            shadow_dark: 0.5,
            shadow_colour: [0, 0, 0],
            shadow_angle: 45.0,
            shadow_soft: 0.0,
            gradient: None,
            boxed: self.boxed,
        }
    }
}

/// Captions sit centred, this far up from the bottom of the frame.
pub const CAPTION_HEIGHT: f32 = 0.15;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionRules {
    /// Try not to make lines shorter than this.
    pub min_words: usize,
    /// Never more words than this on one line.
    pub max_words: usize,
    /// About one screen width.
    pub max_chars: usize,
    /// Seconds of silence that start a new line.
    pub break_pause: f64,
    /// Pauses up to this long keep the caption on screen.
    pub hold_gap: f64,
    /// After a longer pause, the caption stays this long after the last word.
    pub tail: f64,
    /// The first line after a cut may appear this early, so it starts on the cut.
    pub cut_lead: f64,
}

impl Default for CaptionRules {
    fn default() -> Self {
        CaptionRules { min_words: 3, max_words: 6, max_chars: 22, break_pause: 0.7, hold_gap: 1.5, tail: 0.5, cut_lead: 0.6 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionOptions {
    /// Draw captions in the viewer and burn them into exports.
    pub show: bool,
    pub style: CaptionStyle,
    pub rules: CaptionRules,
    /// How the words move as they are spoken.
    #[serde(default)]
    pub anim: CaptionAnim,
    /// The look used when `style` is [`CaptionStyle::Custom`].
    #[serde(default)]
    pub custom: CustomLook,
    /// Every caption's size, times the style's own (1 = as designed).
    #[serde(default = "one")]
    pub scale: f32,
    /// How far the captions sit above (+) or below (-) the style's place,
    /// as a share of the frame height.
    #[serde(default)]
    pub raise: f32,
    /// Shadow distance, times the usual (0 = no shadow). `None` keeps the
    /// style's own (its shadow on or off at the usual distance).
    #[serde(default)]
    pub shadow_size: Option<f32>,
    /// How dark the shadow is, 0 to 1.
    #[serde(default = "half")]
    pub shadow_dark: f32,
    /// The shadow's colour, if not black.
    #[serde(default)]
    pub shadow_colour: Option<[u8; 3]>,
    /// Which way the shadow falls, degrees (45 = down and right).
    #[serde(default = "down_right")]
    pub shadow_angle: f32,
    /// How blurred the shadow is, 0 (sharp) to 1 (soft, like the Drop shadow
    /// effect).
    #[serde(default)]
    pub shadow_soft: f32,
    /// Outline colour (box colour for boxed styles), if not the style's.
    #[serde(default)]
    pub outline_colour: Option<[u8; 3]>,
    /// Outline thickness (box padding for boxed styles) as a share of the
    /// letter size, if not the style's.
    #[serde(default)]
    pub outline_size: Option<f32>,
    /// Size the captions to the frame by themselves: a full line fills
    /// most of the width, in any format and style.
    #[serde(default)]
    pub auto_size: bool,
    /// Fill the letters with a top-to-bottom gradient instead of one colour.
    #[serde(default)]
    pub gradient: bool,
    #[serde(default = "gradient_top")]
    pub gradient_top: [u8; 3],
    #[serde(default = "gradient_bottom")]
    pub gradient_bottom: [u8; 3],
    /// How a caption leaves when nothing follows it straight away.
    #[serde(default)]
    pub exit: CaptionExit,
}

/// How a caption leaves the screen when it ends and no caption follows
/// straight away (a pause, or the end). Back-to-back lines just swap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptionExit {
    /// Disappears at once.
    #[default]
    Cut,
    Fade,
    /// Shrinks away while fading.
    Pop,
    /// Sinks down while fading.
    Drop,
}

impl CaptionExit {
    pub const ALL: [CaptionExit; 4] = [CaptionExit::Cut, CaptionExit::Fade, CaptionExit::Pop, CaptionExit::Drop];

    pub fn name(self) -> &'static str {
        match self {
            CaptionExit::Cut => "Cut",
            CaptionExit::Fade => "Fade out",
            CaptionExit::Pop => "Pop out",
            CaptionExit::Drop => "Drop out",
        }
    }

    pub fn from_word(s: &str) -> Option<CaptionExit> {
        match s.trim().to_ascii_lowercase().as_str() {
            "cut" | "none" => Some(CaptionExit::Cut),
            "fade" => Some(CaptionExit::Fade),
            "pop" => Some(CaptionExit::Pop),
            "drop" => Some(CaptionExit::Drop),
            _ => None,
        }
    }
}

/// How long an exit animation takes, seconds.
pub const EXIT_SECS: f64 = 0.2;

/// A caption that ends before a gap longer than this leaves with its exit
/// animation; one followed sooner by another just swaps.
pub const EXIT_GAP: f64 = 0.1;

fn gradient_top() -> [u8; 3] {
    [255, 240, 120]
}

fn gradient_bottom() -> [u8; 3] {
    [255, 110, 40]
}

/// For each line: does it leave into a gap (so its exit animation plays)?
pub fn leaves_into_gap(lines: &[Line], i: usize) -> bool {
    lines.get(i + 1).is_none_or(|n| n.start.secs() > lines[i].end.secs() + EXIT_GAP)
}

fn down_right() -> f32 {
    45.0
}

fn half() -> f32 {
    0.5
}

fn one() -> f32 {
    1.0
}

impl CaptionOptions {
    /// The look the captions are drawn with: the style's, or your own.
    pub fn look(&self) -> Look {
        let mut look = if self.style == CaptionStyle::Custom { self.custom.look() } else { self.style.look() };
        if let Some(c) = self.outline_colour {
            look.outline = c;
        }
        if let Some(s) = self.outline_size {
            look.outline_size = s.clamp(0.0, 0.5);
        }
        look.shadow_colour = self.shadow_colour.unwrap_or([0, 0, 0]);
        look.shadow_angle = self.shadow_angle;
        look.shadow_soft = self.shadow_soft.clamp(0.0, 1.0);
        look.gradient = self.gradient.then_some((self.gradient_top, self.gradient_bottom));
        if self.auto_size {
            look.size *= self.auto_scale(&look);
        } else {
            look.size *= self.scale.clamp(0.4, 2.0);
        }
        if let Some(s) = self.shadow_size {
            // Distance 0 with some softness is a soft shadow right under the
            // words (like the Drop shadow effect's own default); without
            // softness it means no shadow.
            look.shadow = s > 0.01 || look.shadow_soft > 0.005;
            look.shadow_depth = 0.04 * s.clamp(0.0, 4.0);
        }
        look.shadow_dark = self.shadow_dark.clamp(0.0, 1.0);
        look
    }

    /// The size that makes a full line (the rules' longest) fill about 82 %
    /// of the frame's width in this look, times the style's own size.
    pub fn auto_scale(&self, look: &Look) -> f32 {
        let letters = self.rules.max_chars.clamp(8, 60) as f32;
        let ends = 2.0 * look.outline_size * if look.boxed { 1.4 } else { 1.0 };
        let want = 0.82 / (letters * width_per_letter(look.font) + ends);
        (want / look.size.max(0.001)).clamp(0.5, 1.8)
    }

    /// How far up the frame the captions sit, with your raise.
    pub fn height_from_bottom(&self) -> f32 {
        (self.style.height_from_bottom() + self.raise).clamp(0.04, 0.92)
    }
}

/// How the words of a caption move as they are spoken. The viewer and the
/// export both follow [`CaptionAnim::spoken_word`], so they move alike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptionAnim {
    #[default]
    None,
    /// The spoken word grows a little, then settles slightly bigger.
    Pop,
    /// The spoken word hops up and lands.
    Bounce,
    /// Each word fades in as it is said.
    Appear,
    /// Each word grows in from small as it is said.
    PopIn,
    /// The spoken word grows big, then settles a little.
    Zoom,
    /// Each word slides up into place as it is said.
    Rise,
    /// Each word drops into place from above as it is said.
    DropIn,
    /// The spoken word flashes white, then turns its colour.
    Flash,
}

/// How far a rising or dropping word starts from its place, as a share of
/// the letter size, and how long it takes to get there.
pub const MOVE_IN_LIFT: f32 = 0.35;
pub const MOVE_IN_SECS: f64 = 0.18;

/// The spoken word at one moment of its animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpokenWord {
    /// 1 = normal size.
    pub size: f32,
    /// How far above its place, as a share of the letter size (below if negative).
    pub lift: f32,
    /// How solid, 0 to 1.
    pub solid: f32,
    /// How white instead of its spoken colour, 0 to 1.
    pub white: f32,
}

/// How high a bouncing word hops, as a share of the letter size.
pub const BOUNCE_LIFT: f32 = 0.18;
/// How long a bounce takes, up and down, in seconds (shorter for short words).
pub const BOUNCE_SECS: f64 = 0.24;

impl CaptionAnim {
    pub const ALL: [CaptionAnim; 9] = [
        CaptionAnim::None,
        CaptionAnim::Pop,
        CaptionAnim::Bounce,
        CaptionAnim::Appear,
        CaptionAnim::PopIn,
        CaptionAnim::Zoom,
        CaptionAnim::Rise,
        CaptionAnim::DropIn,
        CaptionAnim::Flash,
    ];

    pub fn name(self) -> &'static str {
        match self {
            CaptionAnim::None => "None",
            CaptionAnim::Pop => "Pop",
            CaptionAnim::Bounce => "Bounce",
            CaptionAnim::Appear => "Appear",
            CaptionAnim::PopIn => "Pop in",
            CaptionAnim::Zoom => "Zoom",
            CaptionAnim::Rise => "Rise",
            CaptionAnim::DropIn => "Drop in",
            CaptionAnim::Flash => "Flash",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            CaptionAnim::None => "Words stay still; the spoken one changes colour",
            CaptionAnim::Pop => "The spoken word grows a little, then settles",
            CaptionAnim::Bounce => "The spoken word hops up and lands",
            CaptionAnim::Appear => "Each word fades in as it is said",
            CaptionAnim::PopIn => "Each word grows in from small as it is said",
            CaptionAnim::Zoom => "The spoken word grows big, then settles a little",
            CaptionAnim::Rise => "Each word slides up into place as it is said",
            CaptionAnim::DropIn => "Each word drops into place from above as it is said",
            CaptionAnim::Flash => "The spoken word flashes white, then turns its colour",
        }
    }

    /// Whether words not spoken yet are hidden.
    pub fn hides_unspoken(self) -> bool {
        matches!(self, CaptionAnim::Appear | CaptionAnim::PopIn | CaptionAnim::Rise | CaptionAnim::DropIn)
    }

    /// The spoken word, `since` seconds after it started and `len` seconds
    /// long. The export writes the same moves (see `animated_events`).
    pub fn spoken_word(self, since: f64, len: f64) -> SpokenWord {
        let s = since.max(0.0) as f32;
        let ramp = |from: f32, to: f32, a: f32, b: f32| {
            if s <= from {
                a
            } else if s >= to {
                b
            } else {
                a + (b - a) * (s - from) / (to - from)
            }
        };
        let still = SpokenWord { size: 1.0, lift: 0.0, solid: 1.0, white: 0.0 };
        match self {
            CaptionAnim::None => still,
            CaptionAnim::Pop => SpokenWord { size: if s < 0.08 { ramp(0.0, 0.08, 1.0, 1.18) } else { ramp(0.08, 0.2, 1.18, 1.08) }, ..still },
            CaptionAnim::Zoom => SpokenWord { size: if s < 0.1 { ramp(0.0, 0.1, 1.0, 1.4) } else { ramp(0.1, 0.25, 1.4, 1.32) }, ..still },
            CaptionAnim::Bounce => {
                let half = (BOUNCE_SECS.min(len.max(0.0)) / 2.0) as f32;
                if half <= 0.0 {
                    return still;
                }
                let lift = if s < half { ramp(0.0, half, 0.0, BOUNCE_LIFT) } else { ramp(half, 2.0 * half, BOUNCE_LIFT, 0.0) };
                SpokenWord { lift, ..still }
            }
            CaptionAnim::Rise | CaptionAnim::DropIn => {
                let d = MOVE_IN_SECS.min(len.max(0.0)) as f32;
                if d <= 0.0 {
                    return still;
                }
                let from = if self == CaptionAnim::Rise { -MOVE_IN_LIFT } else { MOVE_IN_LIFT };
                SpokenWord { lift: ramp(0.0, d, from, 0.0), solid: ramp(0.0, d, 0.0, 1.0), ..still }
            }
            CaptionAnim::Appear => SpokenWord { solid: ramp(0.0, 0.12, 0.0, 1.0), ..still },
            CaptionAnim::PopIn => SpokenWord { size: if s < 0.09 { ramp(0.0, 0.09, 0.6, 1.1) } else { ramp(0.09, 0.18, 1.1, 1.0) }, solid: ramp(0.0, 0.09, 0.0, 1.0), ..still },
            CaptionAnim::Flash => SpokenWord { white: ramp(0.0, 0.2, 1.0, 0.0), ..still },
        }
    }
}

impl Default for CaptionOptions {
    fn default() -> Self {
        CaptionOptions { show: true, style: CaptionStyle::default(), rules: CaptionRules::default(), anim: CaptionAnim::None, custom: CustomLook::default(), scale: 1.0, raise: 0.0, shadow_size: None, shadow_dark: 0.5, shadow_colour: None, shadow_angle: 45.0, shadow_soft: 0.0, outline_colour: None, outline_size: None, auto_size: false, gradient: false, gradient_top: gradient_top(), gradient_bottom: gradient_bottom(), exit: CaptionExit::Cut }
    }
}

/// A word placed on the timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Spoken {
    pub text: String,
    /// Timeline seconds.
    pub start: f64,
    pub end: f64,
    /// Which stretch between cuts it falls in.
    cut: Option<usize>,
    /// Which stretch of picture it is heard over (by the middle of the
    /// word): the picture changes at every cut between video clips, on the
    /// main track or a video row above it. A voiceover laid over many cuts
    /// is one sound clip, so `cut` alone never changes; this makes the
    /// caption change with the picture.
    pic: Option<usize>,
    /// When that stretch of picture starts (timeline seconds).
    pic_from: f64,
    /// Where it came from: the media file and the word's place in its transcript.
    pub media: MediaId,
    pub index: usize,
}

/// A caption line's start or end moved by hand, by `secs`, from where the
/// rules put it. It belongs to the word the line starts with (for a start)
/// or ends with (for an end), so it follows that word through later cuts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptionNudge {
    pub media: MediaId,
    pub index: usize,
    /// The line's start (true) or its end (false).
    pub start: bool,
    pub secs: f64,
}

/// The nudge for this word and edge, if any.
pub fn nudge_of(nudges: &[CaptionNudge], w: &Spoken, start: bool) -> f64 {
    nudges.iter().find(|n| n.media == w.media && n.index == w.index && n.start == start).map_or(0.0, |n| n.secs)
}

/// Set (or with 0, clear) the nudge for this word and edge.
pub fn set_nudge(nudges: &mut Vec<CaptionNudge>, w: &Spoken, start: bool, secs: f64) {
    nudges.retain(|n| !(n.media == w.media && n.index == w.index && n.start == start));
    if secs.abs() > 1e-4 {
        nudges.push(CaptionNudge { media: w.media, index: w.index, start, secs });
    }
}

/// One caption on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub start: Time,
    pub end: Time,
    pub words: Vec<Spoken>,
}

/// A hyphenated word ("3DS-style") is shown as one word but lights up part
/// by part as it is said: it is split into "3DS-" and "style". A part that
/// ends in a hyphen joins the next part with no space.
pub fn glued(part: &str) -> bool {
    part.chars().count() > 1 && part.ends_with('-')
}

/// Words joined into the text shown: a space between words, none after a
/// hyphenated word's first part.
pub fn join_words<'a>(words: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for w in words {
        if !out.is_empty() && !glued(&out) {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// "3DS-style" as ("3DS-", "style") with the time split by letters; other
/// words (and "-", "--", "well-") as they are.
fn hyphen_parts(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        cur.push(c);
        let inside = i > 0 && i + 1 < chars.len() && chars[i - 1].is_alphanumeric() && chars[i + 1].is_alphanumeric();
        if c == '-' && inside {
            parts.push(std::mem::take(&mut cur));
        }
    }
    parts.push(cur);
    parts
}

impl Line {
    pub fn text(&self) -> String {
        join_words(self.words.iter().map(|w| w.text.as_str()))
    }

    /// The word being spoken at `t` (the latest one that has started).
    pub fn spoken_at(&self, t: Time) -> Option<usize> {
        self.words.iter().rposition(|w| w.start <= t.secs() + 1e-6)
    }
}

/// Every transcribed word that is heard on the timeline, in order, and the
/// storyline's cuts as (start, end) seconds.
pub fn spoken(project: &Project) -> (Vec<Spoken>, Vec<(f64, f64)>) {
    let tl = &project.timeline;
    let total = tl.duration().secs();
    let mut out = Vec::new();
    let mut place = |media: MediaId, source_in: Time, start: Time, end: Time, clip_cut: usize| {
        let Some(words) = project.transcripts.get(&media) else { return };
        let (a, b) = (start.secs().max(0.0), end.secs().min(total));
        for (index, w) in words.iter().enumerate() {
            let at = start.secs() + (w.start - source_in).secs();
            let to = at + (w.end - w.start).secs().max(0.0);
            // Speech-to-text times are rough: a word heard at the start of a
            // clip is often said to begin a little before it ("and" just
            // before the cut), and a word before a pause is often stretched
            // over the silence ("runs" lasting 1.8 s). So a word shows when
            // a real part of it is inside the clip, not only when its start is.
            let overlap = to.min(b) - at.max(a);
            let enough = (0.6 * (to - at).min(0.3)).max(0.02);
            // A word wholly inside the clip always shows, however quickly it
            // was said ("has a Mii", "but I don't"): the overlap test is only
            // for words cut at a clip's edge.
            let whole = at >= a - 1e-6 && to <= b + 1e-6;
            let inside = if to - at < 1e-6 { at >= a - 1e-6 && at < b } else { whole || overlap >= enough };
            if inside {
                let shown = at.max(a);
                let end = to.min(b).max(shown);
                let parts = hyphen_parts(&w.text);
                let letters = parts.iter().map(|p| p.chars().count()).sum::<usize>().max(1) as f64;
                let mut from = shown;
                for (k, part) in parts.iter().enumerate() {
                    let till = if k + 1 == parts.len() { end } else { from + (end - shown) * part.chars().count() as f64 / letters };
                    out.push(Spoken { text: part.clone(), start: from, end: till, cut: Some(clip_cut), pic: None, pic_from: 0.0, media, index });
                    from = till;
                }
            }
        }
    };
    // Every clip gets a stretch of its own, numbered as in the list that is
    // returned: main-track clips first, then every connected clip in order,
    // so each word's `cut` always points at its own clip's stretch.
    let spans = tl.spans();
    let mut stretches: Vec<(f64, f64)> = spans.iter().map(|s| (s.start.secs(), s.end.secs())).collect();
    for (idx, s) in spans.iter().enumerate() {
        let c = &tl.clips[s.index];
        // Sound that is muted, or detached onto a sound row of its own, is
        // heard (and captioned) from there, not twice.
        // Nor sound that can't be heard: a muted row (or one left out by Solo).
        if c.sound.mute || c.audio_detached || tl.mix.track_gain(0) == 0.0 {
            continue;
        }
        place(c.media, c.source_in, s.start, s.end, idx);
    }
    for c in &tl.connected {
        let idx = stretches.len();
        match tl.connected_start(c) {
            Some(start) => {
                stretches.push((start.secs(), (start + c.duration).secs()));
                if !c.sound.mute && tl.mix.track_gain(c.lane) > 0.0 {
                    place(c.media, c.source_in, start, start + c.duration, idx);
                }
            }
            // Keeps the numbering in step; no word points here.
            None => stretches.push((0.0, 0.0)),
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    // Where the picture changes: every cut on the main track, and where a
    // video clip on a row above starts or ends (stills such as a logo don't
    // count, so a logo popping in doesn't split a caption).
    let mut edges: Vec<f64> = spans.iter().flat_map(|s| [s.start.secs(), s.end.secs()]).collect();
    for c in tl.connected.iter().filter(|c| c.lane > 0) {
        let moving = project.media(c.media).is_some_and(|m| m.has_video && !m.still);
        if let (true, Some(start)) = (moving, tl.connected_start(c)) {
            edges.extend([start.secs(), (start + c.duration).secs()]);
        }
    }
    edges.sort_by(f64::total_cmp);
    edges.dedup_by(|b, a| (*b - *a).abs() < 1e-3);
    for w in &mut out {
        let mid = (w.start + w.end) / 2.0;
        if let Some(k) = edges.windows(2).position(|e| mid >= e[0] - 1e-6 && mid < e[1]) {
            w.pic = Some(k);
            w.pic_from = edges[k];
        }
    }
    sentence_case(&mut out);
    (out, stretches)
}

/// Cuts move words next to new neighbours, so a word said mid-sentence can
/// end up starting one ("…in the future. so download"). The first word of the
/// video and every word after a full stop, question or exclamation mark
/// starts with a capital.
fn sentence_case(words: &mut [Spoken]) {
    let mut starts = true;
    for w in words.iter_mut() {
        if starts {
            let mut chars = w.text.chars();
            if let Some(first) = chars.next() {
                if first.is_lowercase() {
                    w.text = first.to_uppercase().chain(chars).collect();
                }
            }
        }
        let t = w.text.trim_end_matches(['"', '\'', ')', '\u{201d}', '\u{2019}']);
        if !t.is_empty() {
            starts = t.ends_with(['.', '!', '?']);
        }
    }
}

/// The caption lines for the project as it is now.
pub fn lines(project: &Project) -> Vec<Line> {
    let (words, cuts) = spoken(project);
    let f = project.format();
    // A line never holds more letters than fit across the frame in this style.
    let mut rules = project.captions.rules.clone();
    rules.max_chars = rules.max_chars.min(chars_that_fit(&project.captions.look(), project.captions.anim));
    let nudges = &project.timeline.caption_nudges;
    let mut out = build_with(words, &cuts, (f.fps_num.max(1), f.fps_den.max(1)), &rules, nudges);
    // The last line stays up to the video's last frame when the talking ends
    // near it, so a looping Short never shows a blank moment before it
    // starts again ("try it?" up to the end, then "I got the"). Not when its
    // end was moved by hand.
    let total = project.timeline.duration();
    if let Some(last) = out.last_mut() {
        let gap = (total - last.end).secs();
        let moved = last.words.last().is_some_and(|w| nudge_of(nudges, w, false) != 0.0);
        if gap > 0.0 && gap <= rules.hold_gap && !moved {
            last.end = total;
        }
    }
    out
}

/// How many letters of a caption line fit across the frame in this look,
/// roughly: letter size and the font's width (a pixel font's letters are as
/// wide as they are tall; Impact's are narrow), less the box or outline at
/// both ends and room for an animation that grows the spoken word. Lines are
/// drawn on one row, so a line wider than this ran off both sides.
/// About how wide one letter of a font is, as a share of the letter size.
pub fn width_per_letter(font: &str) -> f32 {
    match font {
        "Press Start 2P" => 1.0,
        "Arial Black" => 0.68,
        "Poppins Black" => 0.64,
        "Arial Rounded MT Bold" => 0.58,
        "Open Sans" | "Open Sans SemiCondensed ExtraBold" => 0.55,
        "Impact" => 0.46,
        _ => 0.62,
    }
}

pub fn chars_that_fit(look: &Look, anim: CaptionAnim) -> usize {
    let width_per_letter = width_per_letter(look.font);
    let ends = 2.0 * look.size * look.outline_size * if look.boxed { 1.4 } else { 1.0 };
    let room = (0.9 - ends).max(0.2);
    // A grown word takes the space of a few more letters.
    let grow = match anim {
        CaptionAnim::Zoom => 1.4,
        CaptionAnim::Pop => 1.18,
        CaptionAnim::PopIn => 1.1,
        _ => 1.0,
    };
    let fit = room / (look.size * width_per_letter) - 6.0 * (grow - 1.0);
    (fit.floor() as usize).max(8)
}

fn ends_with(text: &str, set: &str) -> bool {
    text.chars().last().is_some_and(|c| set.contains(c))
}

fn chars(group: &[Spoken], extra: Option<&Spoken>) -> usize {
    let n: usize = group.iter().chain(extra).map(|w| w.text.chars().count() + 1).sum();
    n.saturating_sub(1)
}

fn group_words(words: Vec<Spoken>, cuts: &[(f64, f64)], s: &CaptionRules) -> Vec<Vec<Spoken>> {
    let mut groups: Vec<Vec<Spoken>> = Vec::new();
    let mut cur: Vec<Spoken> = Vec::new();
    for mut w in words {
        if w.cut.is_none() {
            w.cut = cuts.iter().position(|c| w.start >= c.0 - 1e-6 && w.start < c.1);
        }
        if let Some(prev) = cur.last().filter(|p| !glued(&p.text)) {
            let brk = w.cut != prev.cut
                || w.pic != prev.pic
                || w.start - prev.end >= s.break_pause
                || cur.len() >= s.max_words
                || chars(&cur, Some(&w)) > s.max_chars
                || (ends_with(&prev.text, ".?!") && cur.len() >= 2)
                || (ends_with(&prev.text, ",;:") && cur.len() >= s.min_words);
            if brk {
                groups.push(std::mem::take(&mut cur));
            }
        }
        cur.push(w);
    }
    if !cur.is_empty() {
        groups.push(cur);
    }

    // Even out a short line that follows a long one ("to look at something /
    // really cool." becomes "to look at / something really cool.").
    for k in 1..groups.len() {
        let (left, right) = groups.split_at_mut(k);
        let (a, b) = (&mut left[k - 1], &mut right[0]);
        while b.len() < s.min_words && a.len() > s.min_words {
            let (wa, wb) = (&a[a.len() - 1], &b[0]);
            if wa.cut != wb.cut || wa.pic != wb.pic || (a.len() >= 2 && glued(&a[a.len() - 2].text)) || wb.start - wa.end >= s.break_pause || ends_with(&wa.text, ".?!,;:") || chars(b, Some(wa)) > s.max_chars {
                break;
            }
            let w = a.pop().unwrap();
            b.insert(0, w);
        }
    }

    // Fold a lone word into a neighbour on the same line of speech when it fits.
    let joinable = |a: &[Spoken], b: &[Spoken]| {
        let (wa, wb) = (&a[a.len() - 1], &b[0]);
        wa.cut == wb.cut
            && wa.pic == wb.pic
            && wb.start - wa.end < s.break_pause
            && a.len() + b.len() <= s.max_words
            && chars(a, None) + 1 + chars(b, None) <= s.max_chars + 4
            && !ends_with(&wa.text, ".?!")
    };
    let mut i = 0;
    while i < groups.len() {
        if groups[i].len() == 1 && groups.len() > 1 {
            if i > 0 && joinable(&groups[i - 1], &groups[i]) {
                let g = groups.remove(i);
                groups[i - 1].extend(g);
                continue;
            }
            if i + 1 < groups.len() && joinable(&groups[i], &groups[i + 1]) {
                let g = groups.remove(i);
                groups[i].splice(0..0, g);
                continue;
            }
        }
        i += 1;
    }
    groups
}

/// How far ahead of a picture cut a line's first word may start and still
/// have the line wait for the cut (a voiceover often runs a little ahead).
const PIC_EARLY: f64 = 0.4;

/// Turn words into caption lines. `cuts` are the footage clips as (start,
/// end) seconds; a new line starts at every cut. Edges are snapped to frames.
pub fn build(words: Vec<Spoken>, cuts: &[(f64, f64)], fps: (u32, u32), s: &CaptionRules) -> Vec<Line> {
    build_with(words, cuts, fps, s, &[])
}

/// [`build`] with the edges moved by hand applied on top of the rules.
pub fn build_with(words: Vec<Spoken>, cuts: &[(f64, f64)], fps: (u32, u32), s: &CaptionRules, nudges: &[CaptionNudge]) -> Vec<Line> {
    struct Cap {
        words: Vec<Spoken>,
        start: f64,
        speech_end: f64,
        finish: f64,
        cut: Option<usize>,
        pic: Option<usize>,
    }
    let mut caps: Vec<Cap> = group_words(words, cuts, s)
        .into_iter()
        .map(|g| Cap { start: g[0].start, speech_end: g[g.len() - 1].end, finish: 0.0, cut: g[0].cut, pic: g[0].pic, words: g })
        .collect();
    for i in 0..caps.len() {
        let clip = caps[i].cut.map(|k| cuts[k]);
        // The first line of a clip starts with the clip when speech is close to the cut.
        if let Some(clip) = clip {
            if (i == 0 || caps[i - 1].cut != caps[i].cut) && caps[i].start - clip.0 <= s.cut_lead {
                caps[i].start = clip.0;
            }
        }
        // The first line over a new picture clip changes with the picture:
        // speech that starts a moment after the cut, or a voiceover word that
        // runs a moment ahead of it, still shows its line from the cut itself.
        if caps[i].pic.is_some() {
            let cut_at = caps[i].words[0].pic_from;
            let first_over_it = i == 0 || caps[i - 1].pic != caps[i].pic;
            if first_over_it && caps[i].start >= cut_at - PIC_EARLY && caps[i].start - cut_at <= s.cut_lead {
                caps[i].start = cut_at;
            }
        }
    }
    // Starts moved by hand, never before the line before starts.
    for i in 0..caps.len() {
        let n = nudge_of(nudges, &caps[i].words[0], true);
        if n != 0.0 {
            let floor = if i == 0 { 0.0 } else { caps[i - 1].start + 0.05 };
            caps[i].start = (caps[i].start + n).max(floor).max(0.0);
        }
    }
    // Ends after every start is settled, so a line held to the next one's
    // start holds right up to the cut it now waits for.
    for i in 0..caps.len() {
        let clip = caps[i].cut.map(|k| cuts[k]);
        let limit = clip.map_or(f64::INFINITY, |c| c.1);
        // A line stays up until the next one starts, even across a cut or the
        // gap between two voice pieces, so the screen never blinks empty in a
        // short pause. Only a long silence clears it.
        let next = caps.get(i + 1).map(|n| n.start);
        let end = caps[i].speech_end;
        caps[i].finish = match next {
            Some(n) if n - end <= s.hold_gap => n,
            Some(_) => (end + s.tail).min(limit.max(end)),
            None if limit - end <= s.hold_gap => limit,
            None => (end + s.tail).min(limit),
        };
    }
    // Ends moved by hand, never before the line's own start.
    for c in caps.iter_mut() {
        let n = nudge_of(nudges, &c.words[c.words.len() - 1], false);
        if n != 0.0 {
            c.finish = (c.finish + n).max(c.start + 0.05);
        }
    }

    // A video whose voice starts in its first moments has its first caption
    // up from the very first frame, as in Anthony's Shorts made in Resolve
    // (music, picture and caption at 0:00, the voice by about 0.1 s). After
    // the rule above, which starts a line with its own clip.
    if let Some(first) = caps.first_mut() {
        if first.start > 0.0 && first.start <= s.cut_lead && nudge_of(nudges, &first.words[0], true) == 0.0 {
            first.start = 0.0;
        }
    }
    let frame = |t: f64| (t * fps.0 as f64 / fps.1 as f64).round() as i64;
    let at = |frames: i64| Time::from_frames(frames, fps.0 as i64, fps.1 as i64);
    let mut out: Vec<Line> = Vec::new();
    let mut last_end = i64::MIN;
    for c in caps {
        let a = frame(c.start).max(last_end);
        let b = frame(c.finish).max(a + 1);
        last_end = b;
        out.push(Line { start: at(a), end: at(b), words: c.words });
    }
    out
}

// ---- editing ---------------------------------------------------------------

/// Change what a caption line says. The same number of words keeps every
/// word's timing; a different number spreads the new words evenly over the
/// line. Empty text removes the words (the sound stays).
pub fn retext(project: &mut Project, line: &Line, text: &str) -> Result<(), String> {
    let (Some(first), Some(last)) = (line.words.first(), line.words.last()) else { return Err("that line is empty".into()) };
    let (lo, hi) = (first.index, last.index);
    // One recording, in order. Words hidden inside the line (too short to
    // show at a cut) are part of what is being retyped.
    let one_run = line.words.iter().all(|w| w.media == first.media) && line.words.windows(2).all(|p| p[0].index < p[1].index || (p[0].index == p[1].index && glued(&p[0].text)));
    let words = project.transcripts.get_mut(&first.media).filter(|w| one_run && hi < w.len()).ok_or("that line can't be edited in one go")?;
    let new: Vec<&str> = text.split_whitespace().collect();
    if new.len() == hi - lo + 1 {
        for (w, t) in words[lo..=hi].iter_mut().zip(new) {
            w.text = t.to_string();
        }
    } else {
        let (start, end) = (words[lo].start, words[hi].end);
        let step = (end - start).0 / new.len().max(1) as i64;
        let spread = new.iter().enumerate().map(|(i, t)| Word { text: t.to_string(), start: Time(start.0 + step * i as i64), end: Time(start.0 + step * (i as i64 + 1)) });
        words.splice(lo..=hi, spread);
    }
    Ok(())
}

// ---- speaking pace -----------------------------------------------------------

/// Pauses longer than this are thinking time, not talking, and don't count.
const PACE_PAUSE_SECS: f64 = 1.0;
/// Fewer words than this say too little about how fast someone talks.
pub const PACE_MIN_WORDS: usize = 40;

/// How fast someone talks, from transcribed recordings: words a minute while
/// talking, and how many words that was measured on. Pauses longer than a
/// second are left out. `None` until there are [`PACE_MIN_WORDS`] words.
pub fn speaking_pace<'a>(takes: impl IntoIterator<Item = &'a [Word]>) -> Option<(f32, usize)> {
    let (mut words, mut secs) = (0_usize, 0.0_f64);
    for take in takes {
        let mut last_end: Option<f64> = None;
        for w in take {
            let (start, end) = (w.start.secs(), w.end.secs());
            if end <= start {
                continue;
            }
            words += 1;
            secs += end - start;
            if let Some(gap) = last_end.map(|e| start - e).filter(|g| *g > 0.0 && *g <= PACE_PAUSE_SECS) {
                secs += gap;
            }
            last_end = Some(end);
        }
    }
    (words >= PACE_MIN_WORDS && secs > 1.0).then(|| ((words as f64 / (secs / 60.0)) as f32, words))
}

// ---- burned-in captions (ASS) ----------------------------------------------

fn ass_colour(c: [u8; 3]) -> String {
    format!("&H{:02X}{:02X}{:02X}&", c[2], c[1], c[0])
}

fn ass_time(t: f64) -> String {
    let cs = (t.max(0.0) * 100.0).round() as u64;
    format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
}

/// The captions as an ASS subtitle script for a frame of `size`, which ffmpeg
/// burns into the export. Each word gets its own event so the spoken word
/// can change colour. Times are shifted back by `from` (for rendering one
/// frame or a part of the timeline).
pub fn ass(lines: &[Line], style: CaptionStyle, anim: CaptionAnim, size: (u32, u32), from: Time) -> String {
    ass_look(lines, style.look(), style.height_from_bottom(), anim, size, from)
}

/// [`ass`] for any look (a custom one too), `height` up from the bottom.
pub fn ass_look(lines: &[Line], look: Look, height: f32, anim: CaptionAnim, size: (u32, u32), from: Time) -> String {
    ass_look_exit(lines, look, height, anim, CaptionExit::Cut, size, from)
}

/// [`ass_look`] with an exit animation for lines that end before a gap.
pub fn ass_look_exit(lines: &[Line], look: Look, height: f32, anim: CaptionAnim, exit: CaptionExit, size: (u32, u32), from: Time) -> String {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let letter = look.size * w;
    let (border, outline, shadow) = if look.boxed {
        (3, letter * look.outline_size, 0.0)
    } else {
        // A soft shadow right under the words still needs a shadow for
        // libass to draw, so it gets a sliver of distance.
        let soft = look.shadow_soft > 0.005;
        (1, letter * look.outline_size, if look.shadow { (letter * look.shadow_depth).max(if soft { 0.05 } else { 0.0 }) } else { 0.0 })
    };
    let back = ((1.0 - look.shadow_dark.clamp(0.0, 1.0)) * 255.0).round() as u8;
    let [sr, sg, sb] = look.shadow_colour;
    let mut out = format!(
        "[Script Info]
ScriptType: v4.00+
PlayResX: {}
PlayResY: {}
ScaledBorderAndShadow: yes
WrapStyle: 2

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Cap,{},{:.1},{fill},{fill},{},&H{back:02X}{sb:02X}{sg:02X}{sr:02X}&,-1,0,0,0,100,100,0,0,{border},{outline:.1},{shadow:.1},5,0,0,0,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
",
        size.0,
        size.1,
        look.font,
        letter * look.line_height(),
        ass_colour(look.outline),
        fill = ass_colour(look.fill).replace("&H", "&H00"),
    );
    let (cx, cy) = (w / 2.0, h * (1.0 - height));
    let pos = format!("{{\\pos({cx:.0},{cy:.0})}}");
    let shift = from.secs();
    let (hl, fill) = (ass_colour(look.highlight), ass_colour(look.fill));
    for (li, line) in lines.iter().enumerate() {
        let mark = out.len();
        // The moments the highlight moves: the line's start, then each word.
        let mut edges = vec![line.start.secs()];
        edges.extend(line.words.iter().map(|w| w.start).filter(|t| *t > line.start.secs() + 1e-6 && *t < line.end.secs()));
        edges.push(line.end.secs());
        for pair in edges.windows(2) {
            let (a, b) = (pair[0] - shift, pair[1] - shift);
            if b <= 0.0 {
                continue;
            }
            let on = line.words.iter().rposition(|w| w.start <= pair[0] + 1e-6);
            if anim != CaptionAnim::None {
                out += &animated_events(line, on, (a, b), anim, look.boxed, (&hl, &fill), (cx, cy, letter));
                continue;
            }
            let text: Vec<String> = line
                .words
                .iter()
                .enumerate()
                .map(|(i, w)| {
                    let word = w.text.replace('{', "(").replace('}', ")");
                    if Some(i) == on {
                        format!("{{\\c{}}}{word}{{\\c{}}}", ass_colour(look.highlight), ass_colour(look.fill))
                    } else {
                        word
                    }
                })
                .collect();
            out += &format!("Dialogue: 0,{},{},Cap,,0,0,0,,{pos}{}
", ass_time(a), ass_time(b), join_tagged(line, text));
        }
        if exit != CaptionExit::Cut && leaves_into_gap(lines, li) {
            let tail = out.split_off(mark);
            out += &with_exit(&tail, exit, line.end.secs() - shift, letter);
        }
    }
    // The shadow falls the chosen way: the same distance, turned.
    if shadow > 0.0 && (look.shadow_angle - 45.0).abs() > 0.01 {
        let (sa, ca) = look.shadow_angle.to_radians().sin_cos();
        let d = shadow * std::f32::consts::SQRT_2;
        out = out.replace(",Cap,,0,0,0,,", &format!(",Cap,,0,0,0,,{{\\xshad{:.1}\\yshad{:.1}}}", d * ca, d * sa));
    }
    if shadow > 0.0 && look.shadow_soft > 0.005 {
        out = soft_shadow(&out, shadow_blur_px(look.shadow_soft, w, h), back);
    }
    if let Some((top, bottom)) = look.gradient {
        out = gradient_bands(&out, top, bottom, &ass_colour(look.fill), &ass_colour(look.outline), (cy, letter, h));
    }
    out
}

fn parse_ass_time(t: &str) -> f64 {
    let mut it = t.trim().split(':');
    let (h, m, s) = (it.next(), it.next(), it.next());
    let num = |x: Option<&str>| x.and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
    num(h) * 3600.0 + num(m) * 60.0 + num(s)
}

/// The Dialogue lines of a caption that ends at `end` seconds, with their
/// last [`EXIT_SECS`] split off into a copy that plays the exit animation.
fn with_exit(events: &str, exit: CaptionExit, end: f64, letter: f32) -> String {
    let d = EXIT_SECS;
    let ms = (d * 1000.0).round() as i64;
    let end_cs = (end * 100.0).round() as i64;
    let mut out = String::new();
    for line in events.lines() {
        let parts: Vec<&str> = line.splitn(10, ',').collect();
        let ends_here = parts.len() == 10 && (parse_ass_time(parts[2]) * 100.0).round() as i64 == end_cs;
        if !ends_here {
            out += line;
            out.push('\n');
            continue;
        }
        let start = parse_ass_time(parts[1]);
        let cut = (end - d).max(start);
        let head = |from: f64, to: f64| format!("{},{},{},{}", parts[0], ass_time(from), ass_time(to), parts[3..9].join(","));
        if cut > start + 0.005 {
            out += &format!("{},{}\n", head(start, cut), parts[9]);
        }
        let mut text = parts[9].to_string();
        let tags = match exit {
            CaptionExit::Cut => String::new(),
            CaptionExit::Fade | CaptionExit::Drop => format!(r"{{\fad(0,{ms})}}"),
            CaptionExit::Pop => format!(r"{{\fad(0,{ms})\t(0,{ms},\fscx60\fscy60)}}"),
        };
        if exit == CaptionExit::Pop {
            // The words' own size resets would undo the shrink.
            text = text.replace(r"\fscx100\fscy100", "");
        }
        if exit == CaptionExit::Drop {
            if let Some(i) = text.find(r"\pos(") {
                if let Some(j) = text[i..].find(')') {
                    if let Some((x, y)) = text[i + 5..i + j].split_once(',') {
                        if let Ok(yv) = y.trim().parse::<f32>() {
                            let mv = format!(r"\move({},{},{},{:.0},0,{ms})", x.trim(), y.trim(), x.trim(), yv + 0.6 * letter);
                            text = format!("{}{}{}", &text[..i], mv, &text[i + j + 1..]);
                        }
                    }
                }
            }
        }
        out += &format!("{},{tags}{text}\n", head(cut, end));
    }
    out
}

/// How many horizontal bands a gradient fill is written as.
const GRADIENT_BANDS: usize = 8;

/// Gradient text. libass fills with one colour, so every caption event is
/// kept (it draws the outline, the shadow and a base fill in the outline
/// colour) and [`GRADIENT_BANDS`] copies are laid over it, each clipped to a
/// horizontal slice of the letters and filled with that slice's colour, with
/// no outline or shadow of their own. The word being spoken keeps its own
/// highlight colour. `(cy, letter, h)` are the captions' middle, letter size
/// and the frame height in pixels.
fn gradient_bands(script: &str, top: [u8; 3], bottom: [u8; 3], fill: &str, outline: &str, (cy, letter, h): (f32, f32, f32)) -> String {
    const AT: &str = ",Cap,,0,0,0,,";
    let (y0, y1) = (cy - 0.5 * letter, cy + 0.5 * letter);
    let mut out = String::with_capacity(script.len() * 4);
    for line in script.lines() {
        let parsed = line.find(AT).filter(|_| line.starts_with("Dialogue: ")).map(|at| (&line[..at + AT.len()], &line[at + AT.len()..]));
        // The soft shadow's blurred copy is only a shadow: leave it alone.
        let Some((head, text)) = parsed.filter(|(_, t)| !t.starts_with(r"{\blur")) else {
            out += line;
            out.push('\n');
            continue;
        };
        out += &format!("{head}{{\\c{outline}}}{}\n", text.replace(fill, outline));
        for i in 0..GRADIENT_BANDS {
            let t = (i as f32 + 0.5) / GRADIENT_BANDS as f32;
            let c = ass_colour([0, 1, 2].map(|k| (top[k] as f32 + (bottom[k] as f32 - top[k] as f32) * t).round() as u8));
            let a = if i == 0 { 0.0 } else { y0 + (y1 - y0) * i as f32 / GRADIENT_BANDS as f32 };
            let b = if i + 1 == GRADIENT_BANDS { h } else { y0 + (y1 - y0) * (i + 1) as f32 / GRADIENT_BANDS as f32 };
            let body = text.replace(fill, &c).replace(r"\alpha&H00&", r"\alpha&H00&\3a&HFF&\4a&HFF&").replace(r"\1a&H00&\3a&H00&", r"\1a&H00&\3a&HFF&");
            out += &format!("{head}{{\\c{c}\\3a&HFF&\\4a&HFF&\\clip(0,{a:.0},99999,{b:.0})}}{body}\n");
        }
    }
    out
}

/// A soft shadow under sharp text. Blurring a whole caption would smear its
/// outline too, so every caption event is written twice: a copy that shows
/// only its shadow, blurred `blur` pixels (`back` is the shadow's alpha), on
/// the layers below; and the text itself, with its shadow hidden, ten layers
/// up. The words' own alpha tags are split the same way, so fades and hidden
/// words still work in both.
fn soft_shadow(script: &str, blur: f32, back: u8) -> String {
    const AT: &str = ",Cap,,0,0,0,,";
    let mut out = String::with_capacity(script.len() * 2);
    for line in script.lines() {
        let parsed = line.strip_prefix("Dialogue: ").and_then(|rest| {
            let (layer, rest) = rest.split_once(',')?;
            let layer: u32 = layer.trim().parse().ok()?;
            let at = rest.find(AT)? + AT.len();
            Some((layer, &rest[..at], &rest[at..]))
        });
        let Some((layer, head, text)) = parsed else {
            out += line;
            out.push('\n');
            continue;
        };
        let shown = format!(r"\1a&HFF&\3a&HFF&\4a&H{back:02X}&");
        let shadow = text.replace(r"\alpha&H00&", &shown);
        let solid = text.replace(r"\alpha&H00&", r"\1a&H00&\3a&H00&");
        out += &format!("Dialogue: {layer},{head}{{\\blur{blur:.1}\\1a&HFF&\\3a&HFF&}}{shadow}\n");
        out += &format!("Dialogue: {},{head}{{\\4a&HFF&}}{solid}\n", layer + 10);
    }
    out
}

/// One stretch of an animated caption, from `a` to `b` seconds, with word
/// `on` being spoken: its Dialogue lines. Every word carries its own tags so
/// it can be sized, faded or hidden. A bouncing word is drawn by a second,
/// moving copy of the whole line in which only that word shows, so it lands
/// exactly where it sits in the line.
/// A line's words, already tagged for the subtitle file, joined like
/// [`join_words`]: no space after a hyphenated word's first part.
fn join_tagged(line: &Line, tagged: Vec<String>) -> String {
    let mut out = String::new();
    for (i, t) in tagged.into_iter().enumerate() {
        if i > 0 && !line.words.get(i - 1).is_some_and(|w| glued(&w.text)) {
            out.push(' ');
        }
        out += &t;
    }
    out
}

fn animated_events(line: &Line, on: Option<usize>, (a, b): (f64, f64), anim: CaptionAnim, boxed: bool, (hl, fill): (&str, &str), (cx, cy, letter): (f32, f32, f32)) -> String {
    let words = |extra: &dyn Fn(usize) -> String| -> String {
        let parts = line.words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let word = w.text.replace('{', "(").replace('}', ")");
                let colour = if Some(i) == on { hl } else { fill };
                format!("{{\\c{colour}{}}}{word}{{\\c{fill}\\fscx100\\fscy100\\alpha&H00&}}", extra(i))
            })
            .collect::<Vec<_>>();
        join_tagged(line, parts)
    };
    let unspoken = |i: usize| anim.hides_unspoken() && on.is_none_or(|on| i > on);
    let hide_unspoken = |i: usize| if unspoken(i) { r"\alpha&HFF&".to_string() } else { String::new() };
    let event = |layer: u8, from: f64, to: f64, tags: &str, text: &str| {
        if to <= 0.0 || to <= from {
            return String::new();
        }
        format!("Dialogue: {layer},{},{},Cap,,0,0,0,,{tags}{text}\n", ass_time(from), ass_time(to))
    };
    let pos = format!("{{\\pos({cx:.0},{cy:.0})}}");
    let spoken = |i: usize, tags: &str| if Some(i) == on { tags.to_string() } else { hide_unspoken(i) };
    let ms = |t: f64| (t * 1000.0).round() as i64;
    match anim {
        CaptionAnim::None => event(0, a, b, &pos, &words(&|_| String::new())),
        CaptionAnim::Pop => event(0, a, b, &pos, &words(&|i| spoken(i, r"\t(0,80,\fscx118\fscy118)\t(80,200,\fscx108\fscy108)"))),
        CaptionAnim::Zoom => event(0, a, b, &pos, &words(&|i| spoken(i, r"\t(0,100,\fscx140\fscy140)\t(100,250,\fscx132\fscy132)"))),
        CaptionAnim::Appear => event(0, a, b, &pos, &words(&|i| spoken(i, r"\alpha&HFF&\t(0,120,\alpha&H00&)"))),
        CaptionAnim::PopIn => event(0, a, b, &pos, &words(&|i| spoken(i, r"\alpha&HFF&\fscx60\fscy60\t(0,90,\alpha&H00&\fscx110\fscy110)\t(90,180,\fscx100\fscy100)"))),
        CaptionAnim::Flash => event(0, a, b, &pos, &words(&|i| spoken(i, &format!(r"\c&HFFFFFF&\t(0,200,\c{hl})")))),
        CaptionAnim::Bounce | CaptionAnim::Rise | CaptionAnim::DropIn => {
            let Some(on) = on else { return event(0, a, b, &pos, &words(&hide_unspoken)) };
            // The moves, as (from, to, seconds), measured upwards from the
            // word's place in pixels; whether it fades in on the first one.
            let (legs, fades): (Vec<(f32, f32, f64)>, bool) = match anim {
                CaptionAnim::Bounce => {
                    let half = BOUNCE_SECS.min(b - a) / 2.0;
                    let up = BOUNCE_LIFT * letter;
                    (vec![(0.0, up, half), (up, 0.0, half)], false)
                }
                _ => {
                    let d = MOVE_IN_SECS.min(b - a);
                    let from = MOVE_IN_LIFT * letter * if anim == CaptionAnim::Rise { -1.0 } else { 1.0 };
                    (vec![(from, 0.0, d)], true)
                }
            };
            let landed = a + legs.iter().map(|l| l.2).sum::<f64>();
            // While it moves, the line holds its place for the word: hidden
            // text, but a box stays put under it.
            let hole = if boxed { r"\1a&HFF&" } else { r"\alpha&HFF&" };
            let still = words(&|i| if i == on { hole.into() } else { hide_unspoken(i) });
            let only = |first: bool, secs: f64| {
                words(&|i| {
                    if i != on {
                        r"\alpha&HFF&".into()
                    } else {
                        let box_off = if boxed { r"\3a&HFF&" } else { "" };
                        let fade = if fades && first { format!(r"\alpha&HFF&\t(0,{},\alpha&H00&)", ms(secs)) } else { String::new() };
                        format!("{fade}{box_off}")
                    }
                })
            };
            let mut out = event(0, a, landed, &pos, &still);
            let mut t = a;
            for (k, &(from, to, secs)) in legs.iter().enumerate() {
                let tags = format!(r"{{\move({cx:.0},{:.0},{cx:.0},{:.0},0,{})}}", cy - from, cy - to, ms(secs));
                out += &event(1, t, t + secs, &tags, &only(k == 0, secs));
                t += secs;
            }
            out + &event(0, landed, b, &pos, &words(&hide_unspoken))
        }
    }
}

/// The script to burn into a render of this project: captions (when shown)
/// and titles, in timeline time. `None` when there is nothing to draw.
/// `font(name)` gives a title font's file name and line height / letter size.
pub fn script(project: &Project, size: (u32, u32), font: &dyn Fn(&str) -> (String, f32)) -> Option<String> {
    let lines = lines(project);
    let (look, height, anim) = (project.captions.look(), project.captions.height_from_bottom(), project.captions.anim);
    let caps = ass_look_exit(if project.captions.show { &lines } else { &[] }, look, height, anim, project.captions.exit, size, Time::ZERO);
    let tl = &project.timeline;
    let titles: Vec<(Time, &crate::titles::Title)> = tl.titles.iter().filter(|t| !t.is_caption || project.captions.show).filter_map(|t| Some((tl.title_start(t)?, t))).collect();
    if !caps.contains("Dialogue:") && titles.is_empty() {
        return None;
    }
    // Title styles go with the caption style; their events go at the end.
    let caps = caps.replacen("\n\n[Events]", &format!("\n{}\n[Events]", crate::titles::ASS_STYLES.trim_end()), 1);
    Some(caps + &crate::titles::ass_events(&titles, size, font))
}

// ---- subtitle files --------------------------------------------------------

const LINE_CHARS: usize = 42;
const MIN_SECS: f64 = 0.833;
const MAX_SECS: f64 = 7.0;

/// One block of a subtitle file: up to two lines of up to 42 characters.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Split a block's words over two lines near the middle, after punctuation
/// when there is some, and never leaving one word alone.
fn two_lines(words: &[&str]) -> String {
    let all = words.join(" ");
    if all.chars().count() <= LINE_CHARS || words.len() < 2 {
        return all;
    }
    let len = |w: &[&str]| w.join(" ").chars().count();
    let best = (1..words.len())
        .filter(|&k| len(&words[..k]) <= LINE_CHARS && len(&words[k..]) <= LINE_CHARS)
        .min_by_key(|&k| {
            let uneven = len(&words[..k]).abs_diff(len(&words[k..]));
            let orphan = if k == 1 || k == words.len() - 1 { 20 } else { 0 };
            let clause = if ends_with(words[k - 1], ".?!,;:") { 0 } else { 6 };
            uneven + orphan + clause
        });
    match best {
        Some(k) => format!("{}\n{}", words[..k].join(" "), words[k..].join(" ")),
        None => all,
    }
}

/// Subtitle blocks under the broadcast rules: 42 characters a line, two
/// lines, 0.833 s to 7 s on screen, a two-frame space between blocks, and
/// breaks at sentence ends, then clauses, then pauses.
pub fn blocks(words: &[Spoken], fps: (u32, u32)) -> Vec<Block> {
    // A subtitle file shows whole words: put hyphenated parts back together.
    let mut whole: Vec<Spoken> = Vec::with_capacity(words.len());
    for w in words {
        match whole.last_mut() {
            Some(prev) if glued(&prev.text) => {
                prev.text.push_str(&w.text);
                prev.end = w.end;
            }
            _ => whole.push(w.clone()),
        }
    }
    let words = &whole[..];
    let gap = 2.0 * fps.1 as f64 / fps.0.max(1) as f64;
    let mut groups: Vec<Vec<&Spoken>> = Vec::new();
    let mut cur: Vec<&Spoken> = Vec::new();
    let len = |g: &[&Spoken], extra: usize| g.iter().map(|w| w.text.chars().count() + 1).sum::<usize>() + extra;
    for w in words {
        if let Some(prev) = cur.last().copied() {
            let too_long = len(&cur, w.text.chars().count()) > LINE_CHARS * 2 || w.end - cur[0].start > MAX_SECS;
            if too_long {
                // Break at the last clause in the second half when there is one.
                let split = (cur.len() / 2..cur.len()).rev().find(|&k| ends_with(&cur[k - 1].text, ",;:")).unwrap_or(cur.len());
                let rest = cur.split_off(split);
                groups.push(std::mem::replace(&mut cur, rest));
            } else if ends_with(&prev.text, ".?!") || w.start - prev.end >= 1.0 {
                groups.push(std::mem::take(&mut cur));
            }
        }
        cur.push(w);
    }
    if !cur.is_empty() {
        groups.push(cur);
    }
    let mut out: Vec<Block> = Vec::new();
    for (i, g) in groups.iter().enumerate() {
        let start = g[0].start.max(out.last().map_or(0.0, |b: &Block| b.end + gap));
        let next = groups.get(i + 1).map_or(f64::INFINITY, |n| n[0].start - gap);
        // Long enough to read, but never into the next block.
        let end = g[g.len() - 1].end.max(start + MIN_SECS).min(start + MAX_SECS).min(next.max(start + 0.1));
        let texts: Vec<&str> = g.iter().map(|w| w.text.as_str()).collect();
        out.push(Block { start, end, text: two_lines(&texts) });
    }
    out
}

fn stamp(t: f64, sep: char) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

pub fn srt(blocks: &[Block]) -> String {
    blocks.iter().enumerate().map(|(i, b)| format!("{}\n{} --> {}\n{}\n\n", i + 1, stamp(b.start, ','), stamp(b.end, ','), b.text)).collect()
}

pub fn vtt(blocks: &[Block]) -> String {
    let body: String = blocks.iter().map(|b| format!("{} --> {}\n{}\n\n", stamp(b.start, '.'), stamp(b.end, '.'), b.text)).collect();
    format!("WEBVTT\n\n{body}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::MediaItem;

    /// Words spoken back to back, 0.3 s each, with `|` marking a 1 s pause.
    fn say(text: &str) -> Vec<Spoken> {
        let mut t = 0.0;
        let mut out = Vec::new();
        for (index, word) in text.split_whitespace().enumerate() {
            if word == "|" {
                t += 1.0;
                continue;
            }
            out.push(Spoken { text: word.into(), start: t, end: t + 0.25, cut: None, pic: None, pic_from: 0.0, media: 1, index });
            t += 0.3;
        }
        out
    }

    fn texts(lines: &[Line]) -> Vec<String> {
        lines.iter().map(Line::text).collect()
    }

    #[test]
    fn lines_follow_the_word_and_width_limits() {
        let rules = CaptionRules::default();
        let lines = build(say("welcome back to another video about the decomp project today"), &[], (60, 1), &rules);
        for l in &lines {
            assert!(l.words.len() <= rules.max_words, "{:?}", l.text());
            assert!(l.text().chars().count() <= rules.max_chars + 4, "{:?}", l.text());
        }
        assert_eq!(texts(&lines).join(" "), "welcome back to another video about the decomp project today");
    }

    #[test]
    fn sentences_and_pauses_start_new_lines() {
        let lines = build(say("this is it. now we go | after a pause"), &[], (60, 1), &CaptionRules::default());
        assert_eq!(texts(&lines), ["this is it.", "now we go", "after a pause"]);
    }

    #[test]
    fn a_short_last_line_borrows_from_the_long_one_before() {
        let lines = build(say("to look at something really cool."), &[], (60, 1), &CaptionRules::default());
        assert_eq!(texts(&lines), ["to look at", "something really cool."]);
    }

    #[test]
    fn captions_hold_through_short_pauses_and_clear_after_long_ones() {
        let mut words = say("one two three");
        words.extend(say("four five six").into_iter().map(|mut w| {
            w.start += 2.0; // 1.15 s after "three" ends
            w.end += 2.0;
            w
        }));
        words.extend(say("seven eight nine").into_iter().map(|mut w| {
            w.start += 10.0; // a long silence
            w.end += 10.0;
            w
        }));
        let lines = build(words, &[], (60, 1), &CaptionRules::default());
        assert_eq!(lines.len(), 3);
        // No flicker: the first line stays until the second starts.
        assert_eq!(lines[0].end, lines[1].start);
        // After the long silence the caption clears half a second after the last word.
        assert_eq!(lines[1].end, Time::from_secs(2.85 + 0.5));
        assert_eq!(lines[2].start, Time::from_secs(10.0));
    }

    #[test]
    fn a_cut_starts_a_new_line_and_the_line_starts_on_the_cut() {
        let mut words = say("one two three four");
        for w in &mut words {
            w.start += 0.4;
            w.end += 0.4;
        }
        // The cut falls between "two" and "three".
        let cuts = [(0.0, 1.0), (1.0, 5.0)];
        let lines = build(words, &cuts, (60, 1), &CaptionRules::default());
        assert_eq!(texts(&lines), ["one two", "three four"]);
        assert_eq!(lines[0].start, Time::ZERO); // speech began 0.4 s in, close to the cut
        assert_eq!(lines[0].end, Time::from_secs(1.0));
        // Nothing more is said in the second clip, so its line clears after the tail.
        assert_eq!(lines[1].end, Time::from_secs(2.05));
    }

    /// When the voice starts in the first moments of the video, the first
    /// caption is up from frame one; a later start keeps its own time.
    #[test]
    fn the_first_caption_starts_with_the_video() {
        let mut words = say("i got the three ds phone");
        for w in &mut words {
            w.start += 0.1;
            w.end += 0.1;
        }
        let lines = build(words.clone(), &[], (60, 1), &CaptionRules::default());
        assert_eq!(lines[0].start, Time::ZERO);
        for w in &mut words {
            w.start += 2.0;
            w.end += 2.0;
        }
        let late = build(words.clone(), &[], (60, 1), &CaptionRules::default());
        assert_eq!(late[0].start, Time::from_secs(2.1));
        // Also when the voice is its own clip starting at 0.1 s (a voice row).
        for (i, w) in words.iter_mut().enumerate() {
            w.start -= 2.0;
            w.end -= 2.0;
            w.cut = Some(if i < 6 { 0 } else { 1 });
        }
        let cut = build(words, &[(0.1, 5.0)], (60, 1), &CaptionRules::default());
        assert_eq!(cut[0].start, Time::ZERO);
    }

    /// A voice cut into takes (one clip per take, small gaps between) must
    /// not blink empty between takes: each line holds until the next starts.
    #[test]
    fn a_line_holds_across_the_gap_between_two_voice_pieces() {
        let mut words = say("into a three ds. well sort of");
        // "well sort of" is said in a second voice piece, after a 0.5 s gap.
        for w in words.iter_mut().skip(4) {
            w.start += 0.5;
            w.end += 0.5;
        }
        let first_end = words[3].end;
        let second_start = words[4].start;
        for (i, w) in words.iter_mut().enumerate() {
            w.cut = Some(if i < 4 { 0 } else { 1 });
        }
        let cuts = [(0.0, first_end), (second_start, 10.0)];
        let lines = build(words, &cuts, (60, 1), &CaptionRules::default());
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].end, lines[1].start, "no empty frames between the two lines");
    }

    /// A voiceover on its own sound row (A2) used to crash the app: its words
    /// pointed past the end of the list of clip stretches.
    #[test]
    fn a_voiceover_on_a_sound_row_gets_captions_without_crashing() {
        let mut p = Project::default();
        let media = |p: &mut Project, name: &str, video: bool| {
            p.add_media(MediaItem {
                id: 0,
                path: name.into(),
                name: name.into(),
                duration: Time::from_secs(10.0),
                width: if video { 1920 } else { 0 },
                height: if video { 1080 } else { 0 },
                fps: if video { 30.0 } else { 0.0 },
                has_video: video,
                has_audio: !video,
                vfr: false,
                still: false,
                codec: String::new(),
            })
        };
        let (picture, vo) = (media(&mut p, "a.mp4", true), media(&mut p, "vo.wav", false));
        let word = |t: &str, s: f64| Word { text: t.into(), start: Time::from_secs(s), end: Time::from_secs(s + 0.3) };
        p.transcripts.insert(vo, vec![word("one", 0.5), word("two", 1.0), word("three", 1.5)]);
        let a = p.timeline.append(picture, "a", Time::ZERO, Time::from_secs(2.0), Time::from_secs(10.0)).unwrap();
        p.timeline.append(picture, "b", Time::from_secs(2.0), Time::from_secs(2.0), Time::from_secs(10.0)).unwrap();
        // The voiceover sits on A2, starting 1 s in, across the cut at 2 s.
        p.timeline.connect(a, Time::from_secs(1.0), vo, "vo", Time::ZERO, Time::from_secs(3.0), -1).unwrap();
        let lines = lines(&p);
        let said: Vec<&str> = lines.iter().flat_map(|l| l.words.iter().map(|w| w.text.as_str())).collect();
        assert_eq!(said, ["One", "two", "three"]);
        // The caption changes with the picture: the cut at 2 s under the
        // voiceover starts a new line, right on the cut.
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[1].start, Time::from_secs(2.0));
        assert_eq!(lines[0].end, lines[1].start, "the first line holds up to the cut");

        // A voiceover word that starts a moment before the cut (mostly said
        // over the new clip) still has its line wait for the cut.
        p.transcripts.insert(vo, vec![word("one", 0.3), word("two", 0.85)]);
        let ahead = super::lines(&p);
        assert_eq!(ahead.len(), 2, "{ahead:?}");
        assert_eq!(ahead[1].start, Time::from_secs(2.0), "{ahead:?}");
    }

    #[test]
    fn captions_follow_cuts_on_a_video_row_above_the_main_track() {
        // Like the 3DS Phone Short: the main track is one long clip, the
        // shots sit on V2, the voiceover on a sound row; a still logo on V3.
        let mut p = Project::default();
        let item = |p: &mut Project, name: &str, video: bool, still: bool| {
            p.add_media(MediaItem {
                id: 0, path: name.into(), name: name.into(), duration: Time::from_secs(10.0),
                width: if video { 1080 } else { 0 }, height: if video { 1920 } else { 0 }, fps: if video { 30.0 } else { 0.0 },
                has_video: video, has_audio: !video, vfr: false, still, codec: String::new(),
            })
        };
        let (gap, shot, logo, vo) = (item(&mut p, "gap.png", true, true), item(&mut p, "a.mp4", true, false), item(&mut p, "logo.png", true, true), item(&mut p, "vo.wav", false, false));
        let word = |t: &str, s: f64| Word { text: t.into(), start: Time::from_secs(s), end: Time::from_secs(s + 0.3) };
        p.transcripts.insert(vo, vec![word("one", 0.2), word("two", 0.7), word("three", 1.85), word("four", 2.4)]);
        let main = p.timeline.append(gap, "gap", Time::ZERO, Time::from_secs(4.0), Time::from_secs(10.0)).unwrap();
        p.timeline.connect(main, Time::ZERO, shot, "a", Time::ZERO, Time::from_secs(2.0), 1).unwrap();
        p.timeline.connect(main, Time::from_secs(2.0), shot, "b", Time::from_secs(5.0), Time::from_secs(2.0), 1).unwrap();
        p.timeline.connect(main, Time::from_secs(1.0), logo, "logo", Time::ZERO, Time::from_secs(0.5), 2).unwrap();
        p.timeline.connect(main, Time::ZERO, vo, "vo", Time::ZERO, Time::from_secs(4.0), -1).unwrap();
        let lines = lines(&p);
        let texts: Vec<String> = lines.iter().map(|l| l.text()).collect();
        assert_eq!(texts, ["One two", "three four"], "{lines:?}");
        assert_eq!(lines[1].start, Time::from_secs(2.0), "the line changes on the V2 cut, not at 1.85 s");
    }

    #[test]
    fn a_muted_row_says_nothing_in_the_captions() {
        // The 3DS Phone Short: phone footage with room talk on V2, its row
        // muted, the voiceover on A2. Only the voiceover is captioned.
        let mut p = Project::default();
        let item = |p: &mut Project, name: &str, video: bool| {
            p.add_media(MediaItem {
                id: 0, path: name.into(), name: name.into(), duration: Time::from_secs(10.0),
                width: if video { 1080 } else { 0 }, height: if video { 1920 } else { 0 }, fps: if video { 30.0 } else { 0.0 },
                has_video: video, has_audio: true, vfr: false, still: false, codec: String::new(),
            })
        };
        let (gap, shot, vo) = (item(&mut p, "gap.mp4", true), item(&mut p, "phone.mov", true), item(&mut p, "vo.wav", false));
        let word = |t: &str, s: f64| Word { text: t.into(), start: Time::from_secs(s), end: Time::from_secs(s + 0.3) };
        p.transcripts.insert(shot, vec![word("yeah", 0.5), word("showcase", 1.0)]);
        p.transcripts.insert(vo, vec![word("Would", 0.5), word("you", 0.9), word("try", 1.3), word("it?", 1.7)]);
        let main = p.timeline.append(gap, "gap", Time::ZERO, Time::from_secs(3.0), Time::from_secs(10.0)).unwrap();
        p.timeline.connect(main, Time::ZERO, shot, "phone", Time::ZERO, Time::from_secs(3.0), 1).unwrap();
        p.timeline.connect(main, Time::ZERO, vo, "vo", Time::ZERO, Time::from_secs(3.0), -1).unwrap();
        let said = |p: &Project| lines(p).iter().map(|l| l.text()).collect::<Vec<_>>().join(" ");
        assert!(said(&p).contains("showcase"), "heard while the row plays");
        p.timeline.mix.muted.push(1);
        assert_eq!(said(&p), "Would you try it?");
    }

    #[test]
    fn the_last_line_stays_up_to_the_last_frame_of_a_loop() {
        // A Short that loops: the picture runs on 0.3 s after "try it?", and
        // the caption must not leave the screen blank before it starts again.
        let mut p = Project::default();
        let m = p.add_media(MediaItem {
            id: 0, path: "a.mp4".into(), name: "a.mp4".into(), duration: Time::from_secs(10.0),
            width: 1080, height: 1920, fps: 30.0, has_video: true, has_audio: true, vfr: false, still: false, codec: String::new(),
        });
        let word = |t: &str, s: f64| Word { text: t.into(), start: Time::from_secs(s), end: Time::from_secs(s + 0.3) };
        p.transcripts.insert(m, vec![word("Would", 3.0), word("you", 3.4), word("try", 3.8), word("it?", 4.2)]);
        p.timeline.append(m, "a", Time::ZERO, Time::from_secs(4.8), Time::from_secs(10.0)).unwrap();
        let l = lines(&p);
        assert_eq!(l.last().unwrap().end, Time::from_secs(4.8), "{l:?}");
        // A long silence at the end still clears it.
        p.timeline.trim_end(p.timeline.clips[0].id, Time::from_secs(3.0)).unwrap();
        let l = lines(&p);
        assert!(l.last().unwrap().end < Time::from_secs(6.0), "{l:?}");
    }

    #[test]
    fn a_caption_edge_moved_by_hand_stays_moved() {
        let mut p = Project::default();
        let m = p.add_media(MediaItem {
            id: 0, path: "a.mp4".into(), name: "a.mp4".into(), duration: Time::from_secs(10.0),
            width: 1920, height: 1080, fps: 30.0, has_video: true, has_audio: true, vfr: false, still: false, codec: String::new(),
        });
        let word = |t: &str, s: f64| Word { text: t.into(), start: Time::from_secs(s), end: Time::from_secs(s + 0.3) };
        p.transcripts.insert(m, vec![word("one.", 1.0), word("two", 2.0), word("three.", 2.4)]);
        p.timeline.append(m, "a", Time::ZERO, Time::from_secs(5.0), Time::from_secs(10.0)).unwrap();
        let before = lines(&p);
        assert_eq!(before.len(), 2, "{before:?}");
        // Bring the second line in half a second early: the first gives way.
        set_nudge(&mut p.timeline.caption_nudges, &before[1].words[0], true, -0.5);
        let after = lines(&p);
        assert!((after[1].start.secs() - (before[1].start.secs() - 0.5)).abs() < 0.04, "{after:?}");
        assert_eq!(after[0].end, after[1].start);
        // Keep the last line up a second longer.
        let last = after[1].words.last().unwrap().clone();
        set_nudge(&mut p.timeline.caption_nudges, &last, false, 1.0);
        let longer = lines(&p);
        assert!((longer[1].end.secs() - (after[1].end.secs() + 1.0)).abs() < 0.04, "{longer:?}");
        // Back to 0 clears it.
        set_nudge(&mut p.timeline.caption_nudges, &last, false, 0.0);
        set_nudge(&mut p.timeline.caption_nudges, &before[1].words[0], true, 0.0);
        assert!(p.timeline.caption_nudges.is_empty());
        assert_eq!(lines(&p), before);
    }

    #[test]
    fn a_hyphenated_word_lights_up_part_by_part_but_reads_as_one() {
        assert_eq!(hyphen_parts("3DS-style"), ["3DS-", "style"]);
        assert_eq!(hyphen_parts("well-"), ["well-"]);
        assert_eq!(hyphen_parts("-"), ["-"]);
        assert_eq!(hyphen_parts("phone."), ["phone."]);
        let mut p = Project::default();
        let m = p.add_media(MediaItem {
            id: 0, path: "a.mp4".into(), name: "a.mp4".into(), duration: Time::from_secs(10.0),
            width: 1920, height: 1080, fps: 30.0, has_video: true, has_audio: true, vfr: false, still: false, codec: String::new(),
        });
        let word = |t: &str, s: f64, e: f64| Word { text: t.into(), start: Time::from_secs(s), end: Time::from_secs(e) };
        p.transcripts.insert(m, vec![word("a", 0.0, 0.2), word("3DS-style", 0.2, 1.1), word("launcher", 1.1, 1.6)]);
        p.timeline.append(m, "a", Time::ZERO, Time::from_secs(3.0), Time::from_secs(10.0)).unwrap();
        let lines = lines(&p);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0].text(), "A 3DS-style launcher");
        let w = &lines[0].words;
        assert_eq!((w[1].text.as_str(), w[2].text.as_str()), ("3DS-", "style"));
        assert!(w[1].start < w[2].start && (w[2].end - 1.1).abs() < 1e-9, "{w:?}");
        // The subtitle file has the whole word.
        let (spoken, _) = spoken(&p);
        assert_eq!(blocks(&spoken, (30, 1))[0].text, "A 3DS-style launcher");
    }

    #[test]
    fn captions_follow_the_edit() {
        let mut p = Project::default();
        let id = p.add_media(MediaItem {
            id: 0,
            path: "vo.wav".into(),
            name: "vo.wav".into(),
            duration: Time::from_secs(10.0),
            width: 0,
            height: 0,
            fps: 0.0,
            has_video: false,
            has_audio: true,
            vfr: false,
            still: false,
            codec: String::new(),
        });
        let word = |t: &str, s: f64| Word { text: t.into(), start: Time::from_secs(s), end: Time::from_secs(s + 0.3) };
        p.transcripts.insert(id, vec![word("zero", 0.5), word("two", 2.0), word("four", 4.0), word("six", 6.0)]);
        // Use only 3.5 s to 7 s of the file.
        p.timeline.append(id, "vo", Time::from_secs(3.5), Time::from_secs(3.5), Time::from_secs(10.0)).unwrap();
        let (words, cuts) = spoken(&p);
        assert_eq!(words.iter().map(|w| (w.text.as_str(), w.start)).collect::<Vec<_>>(), [("Four", 0.5), ("six", 2.5)]);
        assert_eq!(cuts, [(0.0, 3.5)]);
        assert_eq!(words[0].index, 2);
        // 1.7 s apart, so each word is its own line.
        assert_eq!(lines(&p).len(), 2);
    }

    #[test]
    fn a_word_after_a_full_stop_starts_with_a_capital() {
        let mut w = say("in the future. so download it! and try");
        sentence_case(&mut w);
        let t: Vec<&str> = w.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(t, ["In", "the", "future.", "So", "download", "it!", "And", "try"]);
    }

    #[test]
    fn words_at_the_edge_of_a_cut_still_show() {
        // Whisper says "and" starts 0.24 s before the clip does, and stretches
        // "runs" over the silence before the next clip; both are heard.
        let mut p = Project::default();
        let id = p.add_media(MediaItem {
            id: 0,
            path: "vo.wav".into(),
            name: "vo.wav".into(),
            duration: Time::from_secs(60.0),
            width: 0,
            height: 0,
            fps: 0.0,
            has_video: false,
            has_audio: true,
            vfr: false,
            still: false,
            codec: String::new(),
        });
        let w = |t: &str, s: f64, e: f64| Word { text: t.into(), start: Time::from_secs(s), end: Time::from_secs(e) };
        p.transcripts.insert(id, vec![w("and", 46.28, 46.78), w("not", 46.78, 47.0), w("that", 47.2, 47.48), w("it", 47.62, 48.12), w("runs", 48.12, 49.88), w("in", 49.88, 50.06), w("rust", 50.06, 50.4)]);
        p.timeline.append(id, "vo", Time::from_secs(46.52), Time::from_secs(47.55 - 46.52), Time::from_secs(60.0)).unwrap();
        p.timeline.append(id, "vo", Time::from_secs(49.49), Time::from_secs(50.5 - 49.49), Time::from_secs(60.0)).unwrap();
        let (words, _) = spoken(&p);
        let said: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(said, ["And", "not", "that", "runs", "in", "rust"]);
        // A word is never shown before the clip it is heard in starts.
        assert!(words.iter().all(|w| w.start >= 0.0 && w.end >= w.start));
    }

    /// "It even has a Mii Maker": the "a" was said in 0.02 s and used to be
    /// dropped as if it were a scrap at a cut. A word wholly inside its clip
    /// always shows.
    #[test]
    fn a_quickly_said_word_inside_the_clip_still_shows() {
        let mut p = Project::default();
        let id = p.add_media(MediaItem {
            id: 0,
            path: "vo.wav".into(),
            name: "vo.wav".into(),
            duration: Time::from_secs(60.0),
            width: 0,
            height: 0,
            fps: 0.0,
            has_video: false,
            has_audio: true,
            vfr: false,
            still: false,
            codec: String::new(),
        });
        let w = |t: &str, s: f64, e: f64| Word { text: t.into(), start: Time::from_secs(s), end: Time::from_secs(e) };
        p.transcripts.insert(id, vec![w("It", 83.284, 83.324), w("even", 83.425, 83.566), w("has", 83.626, 83.787), w("a", 83.887, 83.907), w("Mii", 84.008, 84.108), w("Maker", 84.189, 84.51)]);
        p.timeline.append(id, "vo", Time::from_secs(83.12), Time::from_secs(3.0), Time::from_secs(60.0)).unwrap();
        let (words, _) = spoken(&p);
        let said: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(said, ["It", "even", "has", "a", "Mii", "Maker"]);
    }

    #[test]
    fn subtitle_files_keep_to_the_broadcast_rules() {
        let words = say("this is a much longer sentence that keeps going for quite a while, and then it carries on with even more words until it finally stops. short one.");
        let blocks = blocks(&words, (30, 1));
        assert!(blocks.len() >= 3);
        for (i, b) in blocks.iter().enumerate() {
            assert!(b.text.lines().count() <= 2, "{:?}", b.text);
            assert!(b.text.lines().all(|l| l.chars().count() <= 42), "{:?}", b.text);
            assert!(b.end - b.start <= 7.0 + 1e-9);
            if let Some(n) = blocks.get(i + 1) {
                assert!(n.start - b.end >= 2.0 / 30.0 - 1e-9, "blocks touch");
            }
        }
        assert_eq!(blocks.last().unwrap().text, "short one.");
        let file = srt(&blocks);
        assert!(file.starts_with("1\n00:00:00,000 --> "));
        assert!(vtt(&blocks).starts_with("WEBVTT\n\n00:00:00.000 --> "));
    }

    #[test]
    fn editing_a_line_keeps_or_spreads_the_timing() {
        let mut p = Project::default();
        let word = |t: &str, s: f64| Word { text: t.into(), start: Time::from_secs(s), end: Time::from_secs(s + 0.3) };
        p.transcripts.insert(1, vec![word("teh", 0.0), word("decomp", 0.3), word("project", 0.6)]);
        let spoken = |i: usize, t: &str| Spoken { text: t.into(), start: 0.0, end: 0.0, cut: None, pic: None, pic_from: 0.0, media: 1, index: i };
        let line = Line { start: Time::ZERO, end: Time::from_secs(1.0), words: vec![spoken(0, "teh"), spoken(1, "decomp")] };
        // Same number of words: only the text changes.
        retext(&mut p, &line, "the decomp").unwrap();
        assert_eq!(p.transcripts[&1][0], word("the", 0.0));
        // Three words where there were two: spread over the same 0.6 s.
        retext(&mut p, &line, "the big decomp").unwrap();
        let words = &p.transcripts[&1];
        assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["the", "big", "decomp", "project"]);
        assert_eq!((words[1].start, words[2].end), (Time::from_secs(0.2), Time::from_secs(0.6)));
    }

    /// A soft shadow is its own blurred, text-less copy below the sharp text,
    /// which hides its own shadow; hidden words stay hidden in both.
    #[test]
    fn a_soft_shadow_blurs_under_sharp_text() {
        let lines = build(say("one two three"), &[], (60, 1), &CaptionRules::default());
        let mut look = CaptionStyle::Outline.look();
        let hard = ass_look(&lines, look, 0.2, CaptionAnim::Appear, (1080, 1920), Time::ZERO);
        look.shadow_soft = 1.0;
        let soft = ass_look(&lines, look, 0.2, CaptionAnim::Appear, (1080, 1920), Time::ZERO);
        let count = |s: &str| s.lines().filter(|l| l.starts_with("Dialogue")).count();
        assert_eq!(count(&soft), 2 * count(&hard));
        let shadows: Vec<&str> = soft.lines().filter(|l| l.contains(r"\blur")).collect();
        let texts: Vec<&str> = soft.lines().filter(|l| l.contains(r"{\4a&HFF&}")).collect();
        assert_eq!((shadows.len(), texts.len()), (count(&hard), count(&hard)));
        // Shadows on the low layers, text ten up; no fill or outline in a shadow,
        // and a word's own "show" tag never brings them back.
        assert!(shadows.iter().all(|l| l.starts_with("Dialogue: 0,") || l.starts_with("Dialogue: 1,")));
        assert!(texts.iter().all(|l| l.starts_with("Dialogue: 10,") || l.starts_with("Dialogue: 11,")));
        assert!(shadows.iter().all(|l| l.contains(r"\1a&HFF&\3a&HFF&") && !l.contains(r"\alpha&H00&")));
        assert!(texts.iter().all(|l| !l.contains(r"\alpha&H00&")));
        // Unspoken words stay hidden in both copies.
        assert!(soft.matches(r"\alpha&HFF&").count() >= 2 * hard.matches(r"\alpha&HFF&").count());
        // Sharp by default: nothing changes.
        look.shadow_soft = 0.0;
        assert_eq!(ass_look(&lines, look, 0.2, CaptionAnim::Appear, (1080, 1920), Time::ZERO), hard);
    }

    fn two_lines(gap: f64) -> Vec<Line> {
        let one = build(say("one two three"), &[], (60, 1), &CaptionRules::default()).remove(0);
        let shift = one.end.secs() + gap;
        let mut two = one.clone();
        two.start = Time::from_secs(one.start.secs() + shift);
        two.end = Time::from_secs(one.end.secs() + shift);
        for w in &mut two.words {
            w.start += shift;
            w.end += shift;
        }
        vec![one, two]
    }

    #[test]
    fn a_gradient_is_written_as_clipped_bands() {
        let lines = build(say("one two three"), &[], (60, 1), &CaptionRules::default());
        let mut look = CaptionStyle::Outline.look();
        let plain = ass_look(&lines, look, 0.2, CaptionAnim::None, (1080, 1920), Time::ZERO);
        assert!(!plain.contains(r"\clip"));
        look.gradient = Some(([255, 0, 0], [0, 0, 255]));
        let g = ass_look(&lines, look, 0.2, CaptionAnim::None, (1080, 1920), Time::ZERO);
        let count = |s: &str| s.lines().filter(|l| l.starts_with("Dialogue")).count();
        // Per event: one base copy (outline and shadow, drawn once) plus the bands.
        assert_eq!(count(&g), count(&plain) * (1 + GRADIENT_BANDS));
        let bands: Vec<&str> = g.lines().filter(|l| l.contains(r"\clip(")).collect();
        assert_eq!(bands.len(), count(&plain) * GRADIENT_BANDS);
        assert!(bands.iter().all(|l| l.contains(r"\3a&HFF&\4a&HFF&")));
        // Top band is reddish, bottom bluish.
        assert!(bands[0].contains(r"\c&H1000EF&"));
        assert!(bands[GRADIENT_BANDS - 1].contains(r"\c&HEF0010&"));
    }

    #[test]
    fn gradient_defaults_leave_old_projects_unchanged() {
        let o: CaptionOptions = serde_json::from_str("{}").unwrap();
        assert!(!o.gradient && o.exit == CaptionExit::Cut && o.look().gradient.is_none());
    }

    #[test]
    fn exit_animation_plays_only_before_a_gap() {
        let look = CaptionStyle::Outline.look();
        let run = |gap: f64, exit| ass_look_exit(&two_lines(gap), look, 0.2, CaptionAnim::None, exit, (1080, 1920), Time::ZERO);
        // Back to back: the first line swaps with no exit, only the last one (its final word's event) leaves.
        let swap = run(0.0, CaptionExit::Fade);
        assert_eq!(swap.matches(r"\fad(0,200)").count(), 1);
        // With a pause both leave.
        let pause = run(2.0, CaptionExit::Fade);
        assert_eq!(pause.matches(r"\fad(0,200)").count(), 2);
        // Cut is today's output.
        assert_eq!(run(2.0, CaptionExit::Cut), ass_look(&two_lines(2.0), look, 0.2, CaptionAnim::None, (1080, 1920), Time::ZERO));
        // The exit part ends exactly where the caption ended, 0.2 s long.
        let l = two_lines(2.0);
        let end = ass_time(l[0].end.secs());
        let start = ass_time(l[0].end.secs() - 0.2);
        assert!(pause.lines().any(|x| x.contains(&format!("{start},{end},Cap")) && x.contains(r"\fad")));
        // Pop shrinks, Drop moves down.
        assert!(run(2.0, CaptionExit::Pop).contains(r"\fscx60"));
        assert!(run(2.0, CaptionExit::Drop).contains(r"\move("));
    }

    #[test]
    fn burned_in_captions_highlight_one_word_at_a_time() {
        let lines = build(say("one two three"), &[], (60, 1), &CaptionRules::default());
        let script = ass(&lines, CaptionStyle::Outline, CaptionAnim::None, (1920, 1080), Time::ZERO);
        assert!(script.contains("PlayResX: 1920"));
        // Section headers and styles must start their line, or libass skips them.
        for head in ["[V4+ Styles]", "[Events]", "Style: Cap,"] {
            assert!(script.lines().any(|l| l.starts_with(head)), "{head}");
        }
        assert!(script.contains("Style: Cap,Open Sans,183.1,")); // 7% of the width, as a line height
        let events: Vec<&str> = script.lines().filter(|l| l.starts_with("Dialogue")).collect();
        assert_eq!(events.len(), 3);
        // Yellow (#FFE14A) on the second word from 0.3 s.
        assert!(events[1].starts_with("Dialogue: 0,0:00:00.30,0:00:00.60,Cap"));
        assert!(events[1].ends_with(r"{\pos(960,918)}one {\c&H4AE1FF&}two{\c&HFFFFFF&} three"));
        // Rendering from 0.5 s on drops what is already over.
        let later = ass(&lines, CaptionStyle::Outline, CaptionAnim::None, (1920, 1080), Time::from_secs(0.5));
        assert_eq!(later.lines().filter(|l| l.starts_with("Dialogue")).count(), 2);
    }

    #[test]
    fn speaking_pace_counts_talking_time_and_leaves_long_pauses_out() {
        // 60 words of 0.3 s with 0.1 s between them: 23.9 s of talking.
        let take = |pause_after: usize| -> Vec<Word> {
            let mut t = 0.0;
            (0..60)
                .map(|i| {
                    let w = Word { text: "w".into(), start: Time::from_secs(t), end: Time::from_secs(t + 0.3) };
                    t += if i == pause_after { 3.3 } else { 0.4 };
                    w
                })
                .collect()
        };
        let (wpm, words) = speaking_pace([take(usize::MAX).as_slice()]).unwrap();
        assert_eq!(words, 60);
        assert!((wpm - 150.6).abs() < 0.2, "{wpm}");
        // A three-second pause to think doesn't make you slower (its usual
        // short gap goes with it, so the pace is a touch higher).
        let (with_pause, _) = speaking_pace([take(30).as_slice()]).unwrap();
        assert!((with_pause - wpm).abs() < 1.0, "{with_pause} vs {wpm}");
        // Too few words to say anything.
        assert_eq!(speaking_pace([&take(0)[..20]]), None);
    }

    #[test]
    fn animations_shape_the_spoken_word_and_end_where_they_started() {
        // Every animation ends with the word normal size, on the line, solid.
        for anim in CaptionAnim::ALL {
            let w = anim.spoken_word(1.0, 2.0);
            let settled = match anim {
                CaptionAnim::Pop => 1.08,
                CaptionAnim::Zoom => 1.32,
                _ => 1.0,
            };
            assert!((w.size - settled).abs() < 1e-4 && w.lift.abs() < 1e-4 && (w.solid - 1.0).abs() < 1e-4 && w.white.abs() < 1e-4, "{anim:?}");
        }
        // A bounce is highest halfway and lands; a short word bounces quicker.
        assert!((CaptionAnim::Bounce.spoken_word(0.12, 1.0).lift - BOUNCE_LIFT).abs() < 1e-4);
        assert!(CaptionAnim::Bounce.spoken_word(0.24, 1.0).lift.abs() < 1e-4);
        assert!((CaptionAnim::Bounce.spoken_word(0.05, 0.1).lift - BOUNCE_LIFT).abs() < 1e-4);
        // Pop is biggest just after the word starts; Appear starts unseen.
        assert!((CaptionAnim::Pop.spoken_word(0.08, 1.0).size - 1.18).abs() < 1e-4);
        assert_eq!(CaptionAnim::Appear.spoken_word(0.0, 1.0).solid, 0.0);
        // Rise starts below its place, Drop in above; Flash starts white.
        assert!(CaptionAnim::Rise.spoken_word(0.0, 1.0).lift < 0.0);
        assert!(CaptionAnim::DropIn.spoken_word(0.0, 1.0).lift > 0.0);
        assert_eq!(CaptionAnim::Flash.spoken_word(0.0, 1.0).white, 1.0);
    }

    #[test]
    fn burned_in_animations_write_their_moves() {
        let lines = build(say("one two three"), &[], (60, 1), &CaptionRules::default());
        let events = |anim| {
            ass(&lines, CaptionStyle::Outline, anim, (1920, 1080), Time::ZERO)
                .lines()
                .filter(|l| l.starts_with("Dialogue"))
                .map(String::from)
                .collect::<Vec<_>>()
        };
        // Pop grows the spoken word.
        assert!(events(CaptionAnim::Pop)[1].contains(r"{\c&H4AE1FF&\t(0,80,\fscx118\fscy118)"));
        // Appear hides the words not spoken yet.
        let appear = events(CaptionAnim::Appear);
        assert!(appear[0].ends_with(r"{\c&HFFFFFF&\alpha&HFF&}three{\c&HFFFFFF&\fscx100\fscy100\alpha&H00&}"));
        // Bounce: each word holds still, hops up on a second layer, lands.
        let bounce = events(CaptionAnim::Bounce);
        assert!(bounce.iter().any(|e| e.starts_with("Dialogue: 1,") && e.contains(r"\move(960,918,960,894,0,120)")));
        assert!(bounce.iter().any(|e| e.starts_with("Dialogue: 1,") && e.contains(r"\move(960,894,960,918,0,120)")));
        // Rise comes up from below and fades in; the words after it wait.
        let rise = events(CaptionAnim::Rise);
        assert!(rise.iter().any(|e| e.starts_with("Dialogue: 1,") && e.contains(r"\move(960,965,960,918,0,180)") && e.contains(r"\alpha&HFF&\t(0,180,\alpha&H00&)")));
        // Flash starts the spoken word white.
        assert!(events(CaptionAnim::Flash)[1].contains(r"\c&HFFFFFF&\t(0,200,\c&H4AE1FF&)"));
    }

    #[test]
    fn big_styles_get_shorter_lines_so_they_stay_on_the_frame() {
        // Big and heavy: fewer letters than the usual 22.
        let heavy = chars_that_fit(&CaptionStyle::Hormozi.look(), CaptionAnim::None);
        assert!(heavy < 22, "{heavy}");
        // Growing the spoken word takes a little more room still.
        assert!(chars_that_fit(&CaptionStyle::Hormozi.look(), CaptionAnim::Zoom) < heavy);
        // A small plain style keeps the usual limit.
        assert!(chars_that_fit(&CaptionStyle::Box.look(), CaptionAnim::None) >= 22);
        // Lines built for the heavy style hold no more letters than fit.
        let mut p = Project::default();
        p.captions.style = CaptionStyle::Hormozi;
        let cap = chars_that_fit(&p.captions.look(), p.captions.anim);
        let lines = build(say("today we're making sorry about that one quick thing for you all"), &[], (60, 1), &CaptionRules { max_chars: cap, ..CaptionRules::default() });
        assert!(lines.iter().all(|l| l.text().chars().count() <= cap + 2), "{lines:?}");
    }

    #[test]
    fn a_custom_style_is_used_when_picked_and_kept_in_range() {
        let mut opts = CaptionOptions { style: CaptionStyle::Custom, ..Default::default() };
        opts.custom = CustomLook { font: 3, size: 1.0, fill: [1, 2, 3], ..Default::default() };
        let look = opts.look();
        assert_eq!((look.font, look.fill, look.size), ("Impact", [1, 2, 3], 0.14));
        // Any other style ignores it.
        opts.style = CaptionStyle::Box;
        assert_eq!(opts.look(), CaptionStyle::Box.look());
        // Every preset has its own name.
        let mut names: Vec<&str> = CaptionStyle::ALL.iter().map(|s| s.name()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), CaptionStyle::ALL.len());
    }
}

/// One title on its own, starting at 0:00: the subtitle script that draws
/// just it (for rendering a title to a see-through clip, e.g. for Resolve).
pub fn title_script(project: &Project, title: &crate::titles::Title, size: (u32, u32), font: &dyn Fn(&str) -> (String, f32)) -> String {
    let head = ass_look(&[], project.captions.look(), project.captions.height_from_bottom(), project.captions.anim, size, Time::ZERO);
    let head = head.replacen("\n\n[Events]", &format!("\n{}\n[Events]", crate::titles::ASS_STYLES.trim_end()), 1);
    head + &crate::titles::ass_events(&[(Time::ZERO, title)], size, font)
}
