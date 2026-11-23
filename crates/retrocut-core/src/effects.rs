//! Effects ("FX"): looks stacked on one clip, like Blur, CRT TV or Glitch.
//!
//! Every effect is AntonCut's own, built from plain ffmpeg filters, with one
//! main slider (the amount, 0 to 1) and, for a couple, a second dial. A
//! clip's effects become one filter chain that runs after its colour grade,
//! in the viewer and in the export alike, so what you see is what you ship.
//!
//! Sizes are worked out from the picture's height, so an effect looks the
//! same at preview size and at full size. Effects that move over time read
//! the clip's own source time, so a glitch lands on the same frame wherever
//! playback starts.

use serde::{Deserialize, Serialize};
use crate::{Time, Ease, Motion, Keyframe, Transform};
use std::collections::BTreeMap;

/// A clip-local strength point. Easing runs from this point to the next.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EffectKey {
    pub at: Time,
    pub amount: f32,
    pub ease: Ease,
}

/// One effect on a clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effect {
    /// Its id in [`EFFECTS`] ("blur", "crt", ...).
    pub kind: String,
    /// How strong, 0 to 1.
    pub amount: f32,
    /// Switched off effects stay in the list but do nothing.
    pub on: bool,
    /// The extra dials of the few effects that have them (see [`dials`]),
    /// by name. A dial missing here is at its usual value.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub dials: BTreeMap<String, f32>,
    /// A colour, for the effects that take one (Drop shadow).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<[u8; 3]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<EffectKey>,
}

impl Default for Effect {
    fn default() -> Effect {
        Effect { kind: String::new(), amount: 0.5, on: true, dials: BTreeMap::new(), colour: None, keys: Vec::new() }
    }
}

/// An extra setting of an effect, shown as a slider under its amount.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dial {
    pub key: &'static str,
    pub label: &'static str,
    pub min: f32,
    pub max: f32,
    pub usual: f32,
    /// After the number ("%", "°"); empty for a plain slider without a number.
    pub suffix: &'static str,
    pub hint: &'static str,
}

const TINT_DIALS: [Dial; 1] = [Dial { key: "hue", label: "Colour", min: 0.0, max: 1.0, usual: 0.07, suffix: "", hint: "Which colour, round the colour wheel" }];
const STOPMOTION_DIALS: [Dial; 1] = [Dial { key: "rate", label: "Rate", min: 4.0, max: 16.0, usual: 8.0, suffix: " fps", hint: "How many pictures a second it steps through" }];
const SHINE_DIALS: [Dial; 4] = [
    Dial { key: "every", label: "Every", min: 0.5, max: 10.0, usual: 2.5, suffix: " s", hint: "How often the shine sweeps across" },
    Dial { key: "sweep", label: "Speed", min: 0.2, max: 3.0, usual: 0.7, suffix: " s", hint: "How long one sweep takes (shorter is faster)" },
    Dial { key: "width", label: "Width", min: 0.02, max: 0.3, usual: 0.07, suffix: "", hint: "How wide the streak of light is" },
    Dial { key: "angle", label: "Angle", min: 0.0, max: 1.0, usual: 0.5, suffix: "", hint: "How slanted the streak is (0 straight up, 1 steep)" },
];
const SWING_DIALS: [Dial; 2] = [
    Dial { key: "angle", label: "Turn", min: 5.0, max: 60.0, usual: 30.0, suffix: "°", hint: "How far it turns each way" },
    Dial { key: "every", label: "Every", min: 1.0, max: 12.0, usual: 4.0, suffix: " s", hint: "How long one swing there and back takes" },
];
const GLASS_DIALS: [Dial; 1] = [
    Dial { key: "speed", label: "Flow", min: 0.0, max: 3.0, usual: 1.0, suffix: "", hint: "How fast the glass ripples (0 = still)" },
];
const REDRAW_DIALS: [Dial; 1] = [
    Dial { key: "rate", label: "Redraws", min: 2.0, max: 15.0, usual: 6.0, suffix: " a second", hint: "How many times a second it is drawn again" },
];
const DIRECTIONAL_BLUR_DIALS: [Dial; 1] = [
    Dial { key: "angle", label: "Angle", min: 0.0, max: 360.0, usual: 0.0, suffix: "°", hint: "Direction of the blur streak in degrees" },
];
const SHADOW_DIALS: [Dial; 3] = [
    Dial { key: "softness", label: "Softness", min: 0.0, max: 1.0, usual: 1.0, suffix: "", hint: "How blurred the shadow's edge is" },
    Dial { key: "distance", label: "Distance", min: 0.0, max: 10.0, usual: 0.0, suffix: "%", hint: "How far the shadow falls, as a share of the frame's shorter side" },
    Dial { key: "angle", label: "Angle", min: 0.0, max: 360.0, usual: 0.0, suffix: "°", hint: "Where the light comes from; 135° is top left, so the shadow falls down and right" },
];

const TEMP_DIALS: [Dial; 1] = [
    Dial { key: "temp", label: "Temperature", min: 1500.0, max: 15000.0, usual: 4500.0, suffix: " K", hint: "The light to balance for: low numbers warm the picture (candle, sunset), high numbers cool it (shade, overcast)" },
];
const SPLIT_TONE_DIALS: [Dial; 2] = [
    Dial { key: "shadows", label: "Shadows", min: 0.0, max: 1.0, usual: 0.55, suffix: "", hint: "Colour pushed into the dark parts, round the colour wheel" },
    Dial { key: "highlights", label: "Highlights", min: 0.0, max: 1.0, usual: 0.08, suffix: "", hint: "Colour pushed into the bright parts, round the colour wheel" },
];
const GRID_DIALS: [Dial; 1] = [
    Dial { key: "size", label: "Columns", min: 2.0, max: 40.0, usual: 12.0, suffix: "", hint: "How many squares across" },
];
const LUMA_KEY_DIALS: [Dial; 1] = [
    Dial { key: "level", label: "Level", min: 0.0, max: 1.0, usual: 0.1, suffix: "", hint: "How bright a part may be and still be keyed out (0 = only pure black)" },
];
const POINT_DIALS: [Dial; 2] = [
    Dial { key: "x", label: "Across", min: 0.0, max: 1.0, usual: 0.22, suffix: "", hint: "Where across the picture (0 left, 1 right)" },
    Dial { key: "y", label: "Down", min: 0.0, max: 1.0, usual: 0.2, suffix: "", hint: "Where down the picture (0 top, 1 bottom)" },
];
const REGION_DIALS: [Dial; 4] = [
    Dial { key: "x", label: "Across", min: 0.0, max: 1.0, usual: 0.5, suffix: "", hint: "Middle of the box, across (0 left, 1 right)" },
    Dial { key: "y", label: "Down", min: 0.0, max: 1.0, usual: 0.5, suffix: "", hint: "Middle of the box, down (0 top, 1 bottom)" },
    Dial { key: "w", label: "Width", min: 0.02, max: 1.0, usual: 0.3, suffix: "", hint: "Box width, as a share of the picture" },
    Dial { key: "h", label: "Height", min: 0.02, max: 1.0, usual: 0.2, suffix: "", hint: "Box height, as a share of the picture" },
];
const VIEW360_DIALS: [Dial; 2] = [
    Dial { key: "yaw", label: "Look round", min: -180.0, max: 180.0, usual: 0.0, suffix: "°", hint: "Turn left and right in the 360° video" },
    Dial { key: "pitch", label: "Look up", min: -90.0, max: 90.0, usual: 0.0, suffix: "°", hint: "Tilt up and down in the 360° video" },
];
const SHIFT_DIALS: [Dial; 1] = [
    Dial { key: "shift", label: "Direction", min: -1.0, max: 1.0, usual: 1.0, suffix: "", hint: "Which way the fringes are pulled back (try -1 if the edges get worse)" },
];
const SLICE_DIALS: [Dial; 1] = [
    Dial { key: "slices", label: "Slices", min: 2.0, max: 40.0, usual: 10.0, suffix: "", hint: "How many strips the picture is cut into" },
];

/// The extra dials of an effect, in the order they are shown.
pub fn dials(kind: &str) -> &'static [Dial] {
    match kind {
        "colour_temp" => &TEMP_DIALS,
        "split_tone" => &SPLIT_TONE_DIALS,
        "tinted_glow" => &TINT_DIALS,
        "grid" => &GRID_DIALS,
        "luma-key" => &LUMA_KEY_DIALS,
        "lens_flare" => &POINT_DIALS,
        "pixelate_region" | "blur_region" => &REGION_DIALS,
        "view360" => &VIEW360_DIALS,
        "fringe_fix" => &SHIFT_DIALS,
        "slice" => &SLICE_DIALS,
        "tint" => &TINT_DIALS,
        "stopmotion" => &STOPMOTION_DIALS,
        "shadow" => &SHADOW_DIALS,
        "shine" => &SHINE_DIALS,
        "swing3d" => &SWING_DIALS,
        "liquid_glass" => &GLASS_DIALS,
        "redraw" => &REDRAW_DIALS,
        "directional_blur" => &DIRECTIONAL_BLUR_DIALS,
        _ => &[],
    }
}

/// Whether an effect has a colour to pick (and its usual colour).
pub fn usual_colour(kind: &str) -> Option<[u8; 3]> {
    match kind {
        "shadow" => Some([0, 0, 0]),
        "sticker_border" => Some([255, 255, 255]),
        "colour_fill" => Some([20, 24, 40]),
        "color-key" => Some([0, 255, 0]),
        "video_call" => Some([70, 205, 120]),
        "grid" => Some([255, 255, 255]),
        _ => None,
    }
}

impl Effect {
    /// Filters with their own compositing, dimensions or timing cannot be wet/dry blended.
    pub fn supports_keys(&self) -> bool {
        has_amount(&self.kind) && !self.is_shadow() && !self.is_chroma_key()
            && !self.moves_overlay() && !matches!(self.kind.as_str(), "blurred_backdrop" | "autocrop" | "speed" | "stopmotion")
    }

    fn curve(&self) -> Motion {
        Motion {
            base: Transform { opacity: self.amount, ..Default::default() },
            keys: self.keys.iter().map(|k| Keyframe {
                at: k.at, ease: k.ease,
                value: Transform { opacity: k.amount, ..Default::default() },
            }).collect(),
        }
    }

    pub fn amount_at(&self, at: Time) -> f32 {
        self.curve().at(at.secs()).opacity.clamp(0.0, 1.0)
    }

    pub fn amount_expr(&self, offset: f64, var: &str) -> String {
        self.curve().expr(offset, var, |v| v.opacity)
    }

    pub fn set_key(&mut self, at: Time, amount: f32, ease: Ease) {
        self.keys.retain(|k| (k.at - at).secs().abs() > 0.001);
        self.keys.push(EffectKey { at, amount: amount.clamp(0.0, 1.0), ease });
        self.keys.sort_by_key(|k| k.at);
    }

    pub fn remove_key(&mut self, at: Time) {
        self.amount = self.amount_at(at);
        self.keys.retain(|k| (k.at - at).secs().abs() > 0.001);
    }

    /// Preserve the full curve across trims and splits, including off-clip handles.
    pub fn shift_keys(&mut self, delta: Time) {
        for key in &mut self.keys { key.at += delta; }
    }

    /// A new effect of `kind` at its usual strength.
    pub fn new(kind: &str) -> Effect {
        let amount = match kind {
            "mirror" | "kaleidoscope" | "invert" | "mono" | "gameboy" | "colour_fill" | "video_call" | "video_camera" => 1.0,
            "shadow" => 0.6,
            _ => 0.5,
        };
        Effect { kind: kind.to_string(), amount, colour: usual_colour(kind), ..Effect::default() }
    }

    /// A dial's value, or its usual one.
    pub fn dial(&self, key: &str) -> f32 {
        let d = dials(&self.kind).iter().find(|d| d.key == key);
        let v = self.dials.get(key).copied().or(d.map(|d| d.usual)).unwrap_or(0.0);
        d.map_or(v, |d| v.clamp(d.min, d.max))
    }

    /// Whether this is a drop shadow, which is drawn after the clip is
    /// moved and sized (see [`shadow_filter`]) rather than with the rest.
    pub fn is_shadow(&self) -> bool {
        self.kind == "shadow"
    }

    pub fn moves_overlay(&self) -> bool {
        matches!(self.kind.as_str(), "float" | "paper-wobble")
    }

    /// Keys that cut out a background, worked into the overlay after its
    /// grade (see `retrocut_playback::decode`), not the effect chain.
    pub fn is_chroma_key(&self) -> bool {
        matches!(self.kind.as_str(), "green-screen" | "blue-screen" | "color-key" | "luma-key")
    }

    /// The ffmpeg filters that key this clip's background out (RGBA in and out).
    pub fn key_filter(&self) -> Option<String> {
        let a = self.amount.clamp(0.0, 1.0);
        Some(match self.kind.as_str() {
            "green-screen" | "blue-screen" => {
                let (color, spill) = if self.kind == "green-screen" { ("0x00ff00", "green") } else { ("0x0000ff", "blue") };
                format!("chromakey={color}:{:.4}:0.04,despill=type={spill}:mix=0.15", 0.10 + 0.22 * a)
            }
            "color-key" => {
                let [r, g, b] = self.colour.unwrap_or([0, 255, 0]);
                format!("colorkey=0x{r:02x}{g:02x}{b:02x}:{:.4}:0.06", 0.05 + 0.35 * a)
            }
            "luma-key" => format!("lumakey=threshold={:.4}:tolerance={:.4}:softness={:.4}", self.dial("level"), 0.02 + 0.2 * a, 0.05 + 0.3 * a),
            _ => return None,
        })
    }

    pub fn name(&self) -> &'static str {
        name(&self.kind)
    }
}

/// Every effect: (id, name, group, hint). Shown in this order in the FX tab.
pub const EFFECTS: &[(&str, &str, &str, &str)] = &[
    ("blur", "Gaussian blur", "Blur & sharpen", "Smooth bell-curve blur across the whole picture"),
    ("box_blur", "Box blur", "Blur & sharpen", "Crisper uniform box blur"),
    ("lens_blur", "Lens / Bokeh blur", "Blur & sharpen", "Soft camera out-of-focus blur"),
    ("directional_blur", "Directional blur", "Blur & sharpen", "Streak blur at any angle"),
    ("surface_blur", "Surface blur", "Blur & sharpen", "Smooths flat areas while keeping sharp edges"),
    ("blurred_backdrop", "Blurred backdrop", "Blur & sharpen", "Fill the canvas behind this clip with a blurred copy"),
    ("zoom_blur", "Zoom / Radial blur", "Blur & sharpen", "Streaks out from the middle, like a fast zoom"),
    ("motion_blur", "Motion blur", "Blur & sharpen", "Smear sideways, like a fast pan"),
    ("sharpen", "Sharpen", "Blur & sharpen", "Crisper edges and detail"),
    ("glow", "Soft glow", "Blur & sharpen", "Bright parts bloom softly"),
    ("bloom", "Bloom", "Blur & sharpen", "The brightest parts glow like a real lens (worked out in linear light)"),
    ("tilt_shift", "Tilt-shift", "Blur & sharpen", "Sharp band across the middle, blurred above and below: a miniature look"),
    ("frosted_glass", "Frosted glass", "Blur & sharpen", "Soft milky blur with a fine texture, for behind cards and text"),
    ("dreamy", "Dreamy bloom", "Blur & sharpen", "Warm soft glow with lifted highlights"),
    ("crt", "CRT TV", "Retro", "Curved glass, scanlines and colour fringes of an old TV"),
    ("scanlines", "Arcade scanlines", "Retro", "Clean 240p horizontal scanlines without curving the screen"),
    ("vhs", "VHS", "Retro", "Smeared colour, tape noise and a rolling tracking line"),
    ("camcorder", "Camcorder tape", "Retro", "Warm handheld camcorder look with subtle colour fringe"),
    ("gameboy", "Game Boy", "Retro", "Four shades of green and big pixels"),
    ("dither_16bit", "16-bit console", "Retro", "Crisp 16-bit colour steps and retro pixel crunch"),
    ("halftone", "Halftone print", "Retro", "Comic-book / magazine print dot grid and punchy contrast"),
    ("pixelate", "Pixelate", "Retro", "Big square pixels, like a mosaic"),
    ("posterize", "Posterize (Flat Colours)", "Retro", "Fewer colour steps across the spectrum, reducing gradients"),
    ("grain", "Film grain", "Retro", "Moving grain like film or tape"),
    ("old_film", "Old film", "Retro", "Sepia, grain, flicker and scratches"),
    ("mono", "Black & white", "Colour", "Take the colour out"),
    ("sepia", "Sepia", "Colour", "Warm brown like an old photo"),
    ("invert", "Invert", "Colour", "Swap light and dark, like a negative"),
    ("tint", "Tint", "Colour", "Wash the picture in one colour"),
    ("vivid", "Vivid", "Colour", "Richer colour and a little more punch"),
    ("auto_color", "Auto colour", "Colour", "Fixes light and contrast by itself, and keeps fixing them as the video changes"),
    ("auto_white", "Auto white balance", "Colour", "Takes out a colour cast by itself (a screen gone blue or orange), following it through the video"),
    ("vignette", "Vignette", "Colour", "Darker corners to draw the eye in"),
    ("spotlight", "Spotlight focus", "Colour", "Dim the outer screen to spotlight the middle"),
    ("night_vision", "Night vision", "Colour", "Green phosphor night-vision look with subtle grain"),
    ("thermal", "Thermal heat", "Colour", "Infrared heat-map colour palette"),
    ("solarize", "Solarize", "Colour", "Surreal bright-tone inversion curve"),
    ("fisheye", "Fisheye", "Distort", "Bulge out, like a wide lens"),
    ("pinch", "Pinch", "Distort", "Pull the middle in"),
    ("wave", "Wave", "Distort", "Rows sway from side to side"),
    ("mirror", "Mirror", "Distort", "Left half mirrored onto the right"),
    ("kaleidoscope", "Kaleidoscope", "Distort", "One corner mirrored four ways"),
    ("edges", "Edge detect", "Distort", "Only the outlines, glowing in the picture's colours"),
    ("neon_edge", "Neon outlines", "Distort", "Glowing high-contrast edge outlines"),
    ("letterbox", "Cinema bars", "Distort", "Widescreen 2.39:1 black bars top and bottom"),
    ("emboss", "Emboss", "Distort", "Raised, stamped-metal look"),
    ("sticker_border", "Sticker border", "Distort", "Crisp white cutout border around an overlay or picture"),
    ("shadow", "Drop shadow", "Distort", "A soft shadow under a logo or picture placed over other clips"),
    ("pulse", "Beat pulse", "Distort", "Rhythmic zoom pulse in time with the beat"),
    ("shine", "Shine", "Light", "A streak of white light sweeps across, like a shiny logo or card. See-through parts stay see-through"),
    ("liquid_glass", "Liquid glass", "Light", "Turns a picture into rippling glass with a bright rim and sheen"),
    ("swing3d", "3D swing", "Distort", "The picture turns in 3D, swinging gently from side to side"),
    ("redraw", "Redrawn (stop motion)", "Distort", "Warps at random points a few times a second, as if drawn again for every frame"),
    ("glitch", "Glitch", "Glitch", "Jumping colour split and torn rows"),
    ("aberration", "Colour fringe", "Glitch", "Red and blue edges, like a cheap lens"),
    ("float", "Gentle float", "Distort", "Make a picture hover gently"),
    ("paper-wobble", "Hand-drawn wobble", "Distort", "Move a picture in short, uneven steps"),
    ("line-boil", "Line boil (Squiggle)", "Distort", "Hand-drawn boiling outline vibration like classic cartoons"),
    ("tile-loop", "Infinite scroll tile", "Distort", "Seamless wraparound tiling loop for stacked images and patterns"),
    ("spin-loop", "Infinite spin loop", "Distort", "Continuous infinite 360° rotation loop"),
    ("stopmotion", "Stop motion", "Distort", "Stepped frame rate and subtle hand-held wiggle, like stop-motion"),
    ("green-screen", "Green screen", "Key", "Remove a green background from an overlay"),
    ("blue-screen", "Blue screen", "Key", "Remove a blue background from an overlay"),
    ("shake", "Camera shake", "Glitch", "Handheld wobble"),
    ("denoise", "Denoise", "Clean-up", "Smooth out grainy, noisy footage"),
    ("deflicker", "Deflicker", "Clean-up", "Even out flickering brightness"),
    ("autocrop", "Auto crop", "Clean-up", "Finds the black border round the picture and zooms it away"),
    // From DaVinci Resolve's effects library (docs/resolve-fx-checklist.md).
    ("pixelate_region", "Pixelate a part", "Blur & sharpen", "Big pixels over one box only: hide a face, a username or a number"),
    ("blur_region", "Blur a part", "Blur & sharpen", "Blur one box only: hide a face, a username or a number"),
    ("sharpen_edges", "Sharpen edges", "Blur & sharpen", "Sharpens the outlines only, leaving flat areas and noise alone"),
    ("ultra_sharpen", "Ultra sharpen", "Blur & sharpen", "Strong, clean sharpening that adapts to the detail (no white halos)"),
    ("soften_sharpen", "Soften and sharpen", "Blur & sharpen", "Smooths tiny grain and noise while sharpening the bigger shapes"),
    ("colour_temp", "Colour temperature", "Colour", "Balance the picture for warmer or cooler light (Resolve's Chromatic Adaptation)"),
    ("contrast_pop", "Contrast pop", "Colour", "More punch in the middle tones without crushing the darks or the brights"),
    ("dehaze", "Dehaze", "Colour", "Cuts through haze and fog: deeper darks, richer colour"),
    ("colour_compress", "Colour compressor", "Colour", "Calms the loudest colours and leaves the gentle ones"),
    ("gamut_limit", "Broadcast safe", "Colour", "Keeps light and colour inside TV-safe levels (Gamut limiter)"),
    ("sd_colour", "Old SD colour fix", "Colour", "Corrects the colours of old standard-definition (DVD, capture card) video shown as HD"),
    ("hdr_to_sdr", "Wide colour to normal", "Colour", "Brings washed-out wide-colour (Rec.2020) footage back to normal colour"),
    ("false_colour", "False colour", "Colour", "Shows exposure as colours: blue too dark, green skin, red too bright"),
    ("despill_green", "Despill (green)", "Colour", "Takes the green glow off edges after a green screen"),
    ("despill_blue", "Despill (blue)", "Colour", "Takes the blue glow off edges after a blue screen"),
    ("colour_fill", "Colour fill", "Colour", "Covers the picture with one colour; less strength lets it show through"),
    ("film_look", "Film look", "Film", "Soft film curve, teal shadows, warm highlights and fine grain"),
    ("split_tone", "Split tone", "Film", "One colour in the shadows and another in the highlights"),
    ("halation", "Halation", "Film", "The red glow film gets round bright lights"),
    ("tinted_glow", "ColorTone glow", "Film", "A soft glow in one colour of your choice"),
    ("flicker", "Flicker", "Film", "Brightness flickers like an old projector"),
    ("light_rays", "Light rays", "Light", "Rays of light stream out from the brightest parts"),
    ("lens_flare", "Lens flare", "Light", "A bright flare and its ghosts, at any place on the picture"),
    ("lens_reflections", "Lens reflections", "Light", "Faint ghosts of the bright parts, reflected across the lens"),
    ("aperture_diffraction", "Star glints", "Light", "Bright points grow star-shaped spikes (Aperture diffraction)"),
    ("haze", "Cinematic haze", "Light", "Soft, warm atmosphere with lifted blacks"),
    ("beauty", "Beauty", "Clean-up", "Smooths skin while keeping eyes and edges sharp"),
    ("dirt_removal", "Dust and dirt removal", "Clean-up", "Takes out specks that last one frame (dust, dirt, sparkles)"),
    ("dead_pixel", "Dead pixel fixer", "Clean-up", "Fixes single stuck or dead pixels"),
    ("deband", "Deband", "Clean-up", "Smooths the steps in skies and dark gradients"),
    ("fringe_fix", "Colour fringe removal", "Clean-up", "Pulls red and blue fringes back into line (Chromatic aberration removal)"),
    ("pencil_sketch", "Pencil sketch", "Stylize", "Grey pencil drawing of the picture"),
    ("watercolour", "Watercolour", "Stylize", "Soft painted look with flat washes of colour"),
    ("abstraction", "Abstraction", "Stylize", "Smooth, simplified shapes and colours, like a cartoon"),
    ("prism_blur", "Prism blur", "Stylize", "Colours split outwards like light through a prism"),
    ("duplicate", "Duplicate", "Stylize", "The picture repeated in a grid of copies"),
    ("motion_trails", "Motion trails", "Stylize", "Bright moving things leave trails behind them"),
    ("smear", "Smear", "Stylize", "Frames blend into each other: a dreamy, ghosted movement"),
    ("fast_noise", "Fast noise", "Stylize", "Moving cloudy texture over the picture"),
    ("jpeg_damage", "JPEG damage", "Glitch", "Blocky, over-compressed picture with smeared colour"),
    ("texture_pop", "Texture pop", "Stylize", "Brings out fine texture: skin, fabric, stone"),
    ("slice", "Slice", "Glitch", "The picture cut into strips pushed left and right"),
    ("stretch_region", "Stretch middle", "Distort", "The middle stretched wide and the sides squeezed"),
    ("view360", "360° video view", "Distort", "Look at part of a 360° video as a normal picture; strength zooms in"),
    ("luma-key", "Luma key", "Key", "Cuts out the dark parts (or up to any brightness) of an overlay"),
    ("color-key", "Colour key", "Key", "Cuts out any colour you pick from an overlay"),
    ("matte_shrink", "Matte shrink", "Key", "Pulls a cut-out's edge in, to lose a fringe"),
    ("matte_grow", "Matte grow", "Key", "Pushes a cut-out's edge out"),
    ("grid", "Grid", "Overlay", "A grid of lines over the picture, for lining things up or a graph-paper look"),
    ("video_call", "Video call", "Overlay", "The picture framed as a video-call window, with a lit border"),
    ("video_camera", "Video camera", "Overlay", "Camcorder viewfinder: corner marks, blinking REC light and battery"),
];

/// The made-up file path of an FX layer: a clip with no picture of its own
/// whose effects change everything on the tracks below it.
pub const LAYER_PATH: &str = "antoncut-fx:layer";
/// How long an FX layer is when it is first put down.
pub const LAYER_SECS: f64 = 5.0;

/// Whether a media path is an FX layer (not a file: nothing to find or read).
pub fn is_layer(path: &std::path::Path) -> bool {
    path.to_str().is_some_and(|s| s.starts_with("antoncut-fx:"))
}

/// The groups, in the order they are shown.
pub const GROUPS: [&str; 11] = ["Blur & sharpen", "Light", "Colour", "Film", "Retro", "Stylize", "Distort", "Glitch", "Key", "Overlay", "Clean-up"];

/// An effect's name, or "" for one this version doesn't know.
pub fn name(kind: &str) -> &'static str {
    EFFECTS.iter().find(|e| e.0 == kind).map_or("", |e| e.1)
}

pub fn hint(kind: &str) -> &'static str {
    EFFECTS.iter().find(|e| e.0 == kind).map_or("", |e| e.3)
}

pub fn is_known(kind: &str) -> bool {
    EFFECTS.iter().any(|e| e.0 == kind)
}

/// Whether the amount slider means anything (Mirror and Kaleidoscope are
/// simply on or off).
pub fn has_amount(kind: &str) -> bool {
    !matches!(kind, "mirror" | "kaleidoscope" | "autocrop")
}


/// A short number for a filter option.
fn n(x: f32) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}

/// Pixels as a whole number, at least `min`.
fn px(v: f32, min: u32) -> u32 {
    (v.round().max(0.0) as u32).max(min)
}

/// A Gaussian blur of `sigma` pixels that looks right, not just fast:
/// - in linear light, so bright things (a visor, an explosion) glow the
///   way a real lens blurs them instead of going muddy grey;
/// - in 32-bit float with error-diffusion dither on the way out, so big
///   blurs over dark, smooth areas have no banding;
/// - premultiplied, so a transparent overlay gets no dark fringe;
/// - with mirrored edges, so the frame border is not darkened or smeared;
/// - three IIR steps (closer to a true Gaussian than two).
/// Big blurs still run at half or quarter size (a blurred picture has no
/// fine detail to lose) and come back up with a smooth bilinear scale, which
/// does not ring like bicubic. About 7 ms a 1080p frame.
fn gaussian_blur(w: u32, h: u32, sigma: f32) -> String {
    let (wf, hf) = (w as f32, h as f32);
    let d = if sigma >= 10.0 && h >= 720 {
        4.0
    } else if sigma >= 3.0 && h >= 360 {
        2.0
    } else {
        1.0
    };
    let (dw, dh) = if d > 1.0 { (even(wf / d).max(4), even(hf / d).max(4)) } else { (w, h) };
    let s = (sigma / d).max(0.5);
    let p = ((3.0 * s).ceil() as u32).clamp(1, (dw.min(dh) / 2).saturating_sub(1).max(1));
    // Down and back up by the same factor of the input's own size, so the
    // blur hands back exactly the size it was given (an animated blur is
    // merged with the sharp copy, which must match).
    let k = d as u32;
    let (down, up) = if d > 1.0 {
        (
            // iw/k, rounded down to an even number.
            format!("scale='max(4,trunc(iw/{m})*2)':'max(4,trunc(ih/{m})*2)':flags=area,", m = k * 2),
            format!(",scale=iw*{k}:ih*{k}:flags=bilinear"),
        )
    } else {
        (String::new(), String::new())
    };
    // Pad and crop follow the input size (an overlay may arrive cropped or
    // scaled to another size than `w`×`h`).
    format!(
        "{down}format=gbrapf32le,zscale=tin=iec61966-2-1:t=linear:npl=100,premultiply=inplace=1,\
         pad=iw+{pp}:ih+{pp}:{p}:{p},fillborders=left={p}:right={p}:top={p}:bottom={p}:mode=mirror,\
         gblur=sigma={}:steps=3,crop=iw-{pp}:ih-{pp}:{p}:{p},unpremultiply=inplace=1,\
         zscale=tin=linear:t=iec61966-2-1:npl=100:dither=error_diffusion,format=gbrap{up}",
        n(s),
        pp = 2 * p
    )
}

fn even(v: f32) -> u32 {
    (px(v, 2)) & !1
}

fn mixer(m: [[f32; 3]; 3]) -> String {
    let c = ["r", "g", "b"];
    let mut parts = Vec::new();
    for (i, row) in m.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            parts.push(format!("{}{}={}", c[i], c[j], n(*v)));
        }
    }
    format!("colorchannelmixer={}", parts.join(":"))
}

const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// How far sepia moves the colour planes (less blue, more red).
const SEPIA_CB_CR: (f32, f32) = (-22.0, 16.0);

/// A colour from a hue (0..1 round the wheel), soft saturation, full brightness.
fn hue_rgb(hue: f32) -> [f32; 3] {
    let h = hue.rem_euclid(1.0) * 6.0;
    let (s, v) = (0.6f32, 1.0f32);
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

/// A repeatable "random" number from 0 to 1 for the whole number `k` (an
/// ffmpeg expression), so a glitch is the same every time it plays.
fn rand(k: &str) -> String {
    format!("mod(abs(sin(({k})*12.9898)*43758.5453),1)")
}

/// The ffmpeg filter chain for `effects` on a picture of `size` pixels, in
/// list order, skipping the ones switched off. `None` when there is nothing
/// to do. `tag` keeps labels unique when several clips share a graph.
pub fn filter(effects: &[Effect], size: (u32, u32), fps: (u32, u32), tag: &str) -> Option<String> {
    filter_at(effects, size, fps, 0.0, tag)
}

/// [`filter`] for frames whose own time `t` starts at `start` seconds into
/// the source, so moving effects follow the source, not the playhead.
pub fn filter_at(effects: &[Effect], size: (u32, u32), fps: (u32, u32), start: f64, tag: &str) -> Option<String> {
    let parts: Vec<String> = effects
        .iter()
        .enumerate()
        .filter(|(_, e)| e.on && !e.is_shadow() && !e.is_chroma_key() && !e.moves_overlay())
        .filter_map(|(i, e)| {
            let tag = format!("{tag}e{i}");
            if e.keys.is_empty() || !e.supports_keys() {
                return one(e, size, fps, start, &tag);
            }
            if let Some(first) = e.keys.first().filter(|first| e.keys.iter().all(|k| (k.amount-first.amount).abs()<1e-5)) {
                return one(&Effect { amount:first.amount, keys:Vec::new(), ..e.clone() }, size, fps, start, &tag);
            }
            let peak = e.keys.iter().map(|k| k.amount).fold(0.0_f32, f32::max).clamp(0.0, 1.0);
            if peak < 0.005 { return None; }
            let wet = Effect { amount: peak, keys: Vec::new(), ..e.clone() };
            let chain = one(&wet, size, fps, start, &tag)?;
            let weight = format!("clip(({})/{},0,1)", e.amount_expr(start, "T"), n(peak));
            Some(format!(
                "split=4[{tag}d][{tag}i][{tag}m][{tag}r];\
                 [{tag}i]{chain},format=gbrap[{tag}w];\
                 [{tag}d]format=gbrap[{tag}b];\
                 [{tag}m]scale=2:2:flags=neighbor,format=gbrap,geq=r='round(255*({weight}))':g='round(255*({weight}))':b='round(255*({weight}))':a='round(255*({weight}))'[{tag}ms];\
                 [{tag}ms][{tag}r]scale=rw:rh:flags=neighbor[{tag}k];\
                 [{tag}b][{tag}w][{tag}k]maskedmerge"
            ))
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(","))
}

/// The blur amount for a clip with a blurred backdrop switched on.
pub fn backdrop_blur(effects: &[Effect]) -> Option<f32> {
    effects.iter().rev().find(|e| e.on && e.kind == "blurred_backdrop")
        .map(|e| e.amount.clamp(0.0, 1.0))
}

/// The drop shadow for a picture with see-through parts, as filters that
/// take RGBA and give RGBA, or `None` when there is no shadow switched on.
/// `frame` is the output frame's size: distance and softness are shares of
/// its shorter side, so the shadow looks the same at preview size.
///
/// The shadow follows the picture's own transparency: a copy is turned into
/// a silhouette from its alpha, blurred and moved. Both sit on a larger
/// clear canvas so nothing is cut off, with the picture still in the middle,
/// so it stays in the same place on screen.
pub fn shadow_filter(effects: &[Effect], frame: (u32, u32), tag: &str) -> Option<String> {
    let e = effects.iter().rev().find(|e| e.on && e.is_shadow() && e.amount > 0.005)?;
    let short = frame.0.min(frame.1).max(2) as f32;
    let dist = e.dial("distance") / 100.0 * short;
    let sigma = e.dial("softness") * short / 40.0;
    let angle = e.dial("angle").to_radians();
    // Light from `angle` (0 = right, 90 = top, as in photo editors), so the
    // shadow falls the other way. Screen y runs down.
    let (dx, dy) = ((-angle.cos() * dist).round() as i32, (angle.sin() * dist).round() as i32);
    let margin = ((dist + sigma * 3.0).ceil() as u32 + 2) & !1;
    let [r, g, b] = e.colour.unwrap_or([0, 0, 0]);
    let l = |k: &str| format!("[{tag}s{k}]");
    // Moving the shadow by padding one side and cutting the other is far
    // cheaper than drawing it onto another canvas; so is blurring it at half
    // size (the canvas is made an even size so halving is exact).
    let (px_, cx) = if dx >= 0 { (dx, 0) } else { (0, -dx) };
    let (py_, cy) = if dy >= 0 { (dy, 0) } else { (0, -dy) };
    let (ax, ay) = (dx.unsigned_abs(), dy.unsigned_abs());
    Some(format!(
        "format=rgba,pad='trunc((iw+{m2}+1)/2)*2':'trunc((ih+{m2}+1)/2)*2':{margin}:{margin}:color=black@0,split{}{};\
         {}lutrgb=r={r}:g={g}:b={b}:a='val*{}',scale=iw/2:ih/2:flags=bilinear,gblur=sigma={},scale=iw*2:ih*2:flags=bilinear,\
         pad=iw+{ax}:ih+{ay}:{px_}:{py_}:color=black@0,crop=iw-{ax}:ih-{ay}:{cx}:{cy}{};{}{}overlay=format=rgb,format=rgba",
        l("a"), l("b"),
        l("b"), n(e.amount.clamp(0.0, 1.0)), n((sigma / 2.0).max(0.01)), l("d"),
        l("d"), l("a"),
        m2 = margin * 2,
    ))
}

/// Formats a filter may pick from when it must work on light and colour
/// separately, with or without see-through parts, so a clip keeps its
/// transparency.
const YUV: &str = "format=yuv420p|yuva420p|yuv444p|yuva444p";
/// For ffmpeg's chromashift, which empties the see-through plane of a
/// picture that has one (every pixel turned clear, so the frame went
/// black): it gets a picture without one. These effects cover the whole
/// frame anyway.
const OPAQUE: &str = "format=yuv420p|yuv444p";

/// Moving grain on the picture's light and colour only. ffmpeg's `alls`
/// would put grain in the see-through plane too, speckling holes in it.
fn noise(strength: u32, flags: &str, seed: u32) -> String {
    format!("noise=c0s={strength}:c0f={flags}:c1s={strength}:c1f={flags}:c2s={strength}:c2f={flags}:all_seed={seed}")
}

/// The same for filters that must work on red, green and blue.
const RGB: &str = "format=gbrp|gbrap";

/// A lutyuv expression that keeps `keep` of a colour plane's own colour and
/// adds `add` (both planes centre on 128).
fn chroma(keep: f32, add: f32) -> String {
    let add = if add < 0.0 { format!("-{}", n(-add)) } else { format!("+{}", n(add)) };
    format!("'clip(128+(val-128)*{}{add},0,255)'", n(keep))
}

/// The colour part (Cb, Cr) of an RGB colour, from -128 to 128.
fn cb_cr(c: [f32; 3]) -> (f32, f32) {
    let cb = -0.1146 * c[0] - 0.3854 * c[1] + 0.5 * c[2];
    let cr = 0.5 * c[0] - 0.4542 * c[1] - 0.0458 * c[2];
    (cb * 224.0, cr * 224.0)
}

/// An ffmpeg colour.
fn hex([r, g, b]: [u8; 3]) -> String {
    format!("0x{r:02x}{g:02x}{b:02x}")
}

/// Blend options that screen the second picture over the first by `k` on
/// red, green and blue, keeping the first picture's see-through plane.
fn screen(k: f32) -> String {
    let k = n(k.clamp(0.0, 1.0));
    format!("c0_mode=screen:c1_mode=screen:c2_mode=screen:c0_opacity={k}:c1_opacity={k}:c2_opacity={k}")
}

/// The filters for one effect, or `None` when it does nothing.
///
/// Most run on light and colour (YUV) like the footage itself, which saves
/// two colour conversions per frame; at 1080p60 that matters.
fn one(e: &Effect, size: (u32, u32), fps: (u32, u32), start: f64, tag: &str) -> Option<String> {
    let (w, h) = (size.0.max(2), size.1.max(2));
    let (wf, hf) = (w as f32, h as f32);
    let a = e.amount.clamp(0.0, 1.0);
    if has_amount(&e.kind) && a < 0.005 {
        return None;
    }
    // Time in the source, for effects that move.
    let time = format!("(t+{})", n(start.max(0.0) as f32));
    let l = |k: &str| format!("[{tag}{k}]");
    // A picture that never changes (scanlines, dark corners), drawn once
    // on white and multiplied into every frame. Drawing it on each frame
    // made CRT TV too slow for 1080p60.
    let shade = |draw: &str| {
        format!(
            "format=yuva420p{};color=c=white:s={w}x{h}:r={}/{},trim=end_frame=1,format=yuva420p,{draw},\
             lutyuv=y='min(val*255/235,255)',loop=loop=-1:size=1{};{}{}blend=c0_mode=multiply:shortest=1",
            l("m"), fps.0.max(1), fps.1.max(1), l("k"), l("m"), l("k")
        )
    };
    // Half and quarter sizes, for soft parts worked out small.
    let (hw, hh) = (even(wf / 2.0).max(4), even(hf / 2.0).max(4));
    let (qw, qh) = (even(wf / 4.0).max(4), even(hf / 4.0).max(4));
    // `chain` mixed over the untouched picture by `k` (0 = untouched).
    let mix_by = |chain: &str, k: f32| {
        format!("split{}{};{}{}{};{}{}blend=all_opacity={}", l("mo"), l("mi"), l("mi"), chain, l("mw"), l("mw"), l("mo"), n(k.clamp(0.0, 1.0)))
    };
    let mix = |chain: &str| mix_by(chain, a);
    // Local contrast: the light pushed away from a wide blur of itself by
    // `k` (an unsharp mask far wider than ffmpeg's own allows), so middle
    // tones get punch without the darks and brights clipping.
    let local_contrast = |k: f32| {
        format!(
            "{YUV},split=3{}{}{};{}scale={qw}:{qh}:flags=area,gblur=sigma={},scale={w}:{h}:flags=bilinear{};\
             {}{}blend=c0_mode=grainextract{};{}{}blend=c0_mode=grainmerge:c0_opacity={}",
            l("la"), l("lb"), l("lc"), l("lb"), n((qh as f32 / 18.0).max(1.0)), l("lbl"),
            l("lc"), l("lbl"), l("ld"), l("la"), l("ld"), n(k.clamp(0.0, 1.0))
        )
    };
    let f = match e.kind.as_str() {
        "blur" => gaussian_blur(w, h, a * hf / 54.0),
        "box_blur" => {
            let r = px(a * hf / 45.0, 1);
            if r >= 4 && h >= 540 {
                let (dw, dh) = (even(wf / 2.0).max(4), even(hf / 2.0).max(4));
                let hr = (r / 2).max(1);
                format!("scale={dw}:{dh}:flags=area,boxblur=lr='max(0,min({hr},min(w,h)/2-1))':lp=2:cr='max(0,min({hr},min(cw,ch)/2-1))':cp=2,scale={w}:{h}:flags=bilinear")
            } else {
                format!("boxblur=lr='max(0,min({r},min(w,h)/2-1))':lp=2:cr='max(0,min({r},min(cw,ch)/2-1))':cp=2")
            }
        }
        // A real lens: copies of the picture shifted round a disc (an outer
        // ring of 12, an inner ring of 6 and the middle) averaged in linear
        // light, so bright points spread into soft round circles; a light
        // blur after smooths the samples together. Worked out at a quarter
        // size and brought back up to the size it came in at.
        "lens_blur" => {
            let r = ((a * hf / 40.0 / 4.0).round() as i32).clamp(2, 40);
            let mut pts = vec![(0, 0)];
            for k in 0..12 {
                let t = std::f32::consts::TAU * k as f32 / 12.0;
                pts.push(((r as f32 * t.cos()).round() as i32, (r as f32 * t.sin()).round() as i32));
            }
            for k in 0..6 {
                let t = std::f32::consts::TAU * k as f32 / 6.0 + 0.5;
                pts.push(((r as f32 / 2.0 * t.cos()).round() as i32, (r as f32 / 2.0 * t.sin()).round() as i32));
            }
            let count = pts.len();
            let mut g = format!(
                "scale='max(4,trunc(iw/8)*2)':'max(4,trunc(ih/8)*2)':flags=area,format=gbrapf32le,zscale=tin=iec61966-2-1:t=linear:npl=100,pad=iw+{d}:ih+{d}:{r}:{r},fillborders=left={r}:right={r}:top={r}:bottom={r}:mode=mirror,split={count}",
                d = 2 * r
            );
            for i in 0..count {
                g += &l(&format!("s{i}"));
            }
            for (i, (dx, dy)) in pts.iter().enumerate() {
                g += &format!(";{}crop=iw-{}:ih-{}:{}:{}{}", l(&format!("s{i}")), 2 * r, 2 * r, r + dx, r + dy, l(&format!("c{i}")));
            }
            g += ";";
            for i in 0..count {
                g += &l(&format!("c{i}"));
            }
            g + &format!(
                "mix=inputs={count},gblur=sigma={}:steps=3,zscale=tin=linear:t=iec61966-2-1:npl=100:dither=error_diffusion,format=gbrap,scale=iw*4:ih*4:flags=bilinear",
                n(r as f32 * 0.37)
            )
        }
        "directional_blur" => {
            let r = px(a * hf / 24.0, 1);
            if r >= 4 && h >= 540 {
                let (dw, dh) = (even(wf / 2.0).max(4), even(hf / 2.0).max(4));
                let hr = (r / 2).max(1);
                format!("scale={dw}:{dh}:flags=area,dblur=angle={}:radius={hr}:planes=15,scale={w}:{h}:flags=bilinear", n(e.dial("angle")))
            } else {
                format!("dblur=angle={}:radius={r}:planes=15", n(e.dial("angle")))
            }
        }
        "surface_blur" => {
            let s = (a * hf / 54.0).max(0.1);
            if s >= 2.0 && h >= 540 {
                let (dw, dh) = (even(wf / 2.0).max(4), even(hf / 2.0).max(4));
                format!("scale={dw}:{dh}:flags=area,bilateral=sigmaS={}:sigmaR=0.18:planes=7,scale={w}:{h}:flags=bilinear", n((s / 2.0).max(0.1)))
            } else {
                format!("bilateral=sigmaS={}:sigmaR=0.18:planes=7", n(s))
            }
        }
        "zoom_blur" => {
            // The picture averaged with two copies zoomed in a little more,
            // worked out at half size (it is a blur, so nothing is lost) as
            // a cheap stand-in for a radial blur.
            let z = 0.16 * a;
            let (qw, qh) = (even(wf / 2.0), even(hf / 2.0));
            let mut g = format!("scale={qw}:{qh}:flags=bilinear,split=3{}{}{}", l("a"), l("b"), l("c"));
            for (k, lab) in ["b", "c"].iter().enumerate() {
                let s = 1.0 + z * (k as f32 + 1.0) / 2.0;
                g += &format!(";{}scale={}:{}:flags=bilinear,crop={qw}:{qh}{}", l(lab), even(qw as f32 * s), even(qh as f32 * s), l(&format!("{lab}z")));
            }
            g + &format!(";{}{}{}mix=inputs=3,scale={w}:{h}:flags=bilinear", l("a"), l("bz"), l("cz"))
        }
        // Sideways only: a box blur one row tall is cheap at any size,
        // where a blur at any angle was too slow for 1080p60.
        "motion_blur" => format!("avgblur=sizeX={}:sizeY=1", px(a * hf / 30.0, 1)),
        // The black border's share of each side is found by looking at the clip once
        // (see `retrocut_media::detect_borders`) and kept in the effect's dials as
        // cl, ct, cr, cb. Until it has been found this does nothing. The picture is
        // cropped to what is inside the border and scaled up to fill the frame.
        "autocrop" => {
            let side = |k: &str| e.dials.get(k).copied().unwrap_or(0.0).clamp(0.0, 0.45);
            let (mut cl, mut ct, mut cr, mut cb) = (side("cl"), side("ct"), side("cr"), side("cb"));
            // "sides": 0 all four, 1 top and bottom only, 2 left and right only.
            match e.dials.get("sides").copied().unwrap_or(0.0).round() as i32 {
                1 => (cl, cr) = (0.0, 0.0),
                2 => (ct, cb) = (0.0, 0.0),
                _ => {}
            }
            if cl + ct + cr + cb < 0.002 {
                "crop=iw:ih:0:0".to_string()
            } else {
                let crop = format!(
                    "crop=w='trunc(iw*{}/2)*2':h='trunc(ih*{}/2)*2':x='trunc(iw*{}/2)*2':y='trunc(ih*{}/2)*2'",
                    n(1.0 - cl - cr), n(1.0 - ct - cb), n(cl), n(ct)
                );
                // "fit": 0 fills the frame, trimming the picture if its shape
                // differs; 1 keeps all of the picture and leaves black beside it.
                if e.dials.get("fit").copied().unwrap_or(0.0) >= 0.5 {
                    format!("{crop},scale={w}:{h}:force_original_aspect_ratio=decrease:flags=bicubic,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:black")
                } else {
                    format!("{crop},scale={w}:{h}:force_original_aspect_ratio=increase:flags=bicubic,crop={w}:{h}")
                }
            }
        }
        "sharpen" => format!("unsharp=5:5:{}:5:5:0", n(a * 2.0)),
        "swing3d" => {
            // Each output point is traced back onto the picture turned round
            // its upright middle line and seen in perspective; the picture is
            // drawn a little smaller so the near side stays on the canvas,
            // and the side turned towards the light is a touch brighter.
            let turn = e.dial("angle").to_radians() * a.max(0.05) * 2.0;
            let p = format!(
                "st(0,{turn}*sin(2*PI*(T+{st})/{ev}));st(1,(X-W/2)/0.82);st(2,(Y-H/2)/0.82);st(3,W*1.6);                 st(4,ld(1)*ld(3)/(ld(3)*cos(ld(0))-ld(1)*sin(ld(0))));st(5,ld(2)*(ld(3)+ld(4)*sin(ld(0)))/ld(3));                 st(6,between(ld(4),-W/2,W/2-1)*between(ld(5),-H/2,H/2-1));st(7,clip(1+0.5*ld(4)/W*sin(ld(0)),0.6,1.3))",
                turn = n(turn.min(1.2)),
                st = n(start.max(0.0) as f32),
                ev = n(e.dial("every").max(0.5))
            );
            let ch = |c: &str| format!("{p};ld(6)*min(255,ld(7)*{c}(ld(4)+W/2,ld(5)+H/2))");
            format!("format=rgba,geq=r='{}':g='{}':b='{}':a='{p};if(ld(6),alpha(ld(4)+W/2,ld(5)+H/2),0)'", ch("r"), ch("g"), ch("b"))
        }
        "liquid_glass" => {
            // Rippled (refracted) colour, lifted and washed paler like glass,
            // a bright rim along the picture's top-left edges and a soft sheen
            // from the top-left corner.
            let k = n(a * wf.min(hf) / 45.0);
            let sp = e.dial("speed");
            let p = format!(
                "st(0,clip(X+{k}*sin(Y/H*11+(T+{st})*{s1}),0,W-1));st(1,clip(Y+{k}*cos(X/W*9+(T+{st})*{s2}),0,H-1));                 st(2,clip(alpha(X,Y)-alpha(clip(X+3,0,W-1),clip(Y+3,0,H-1)),0,255)/255);st(3,clip(1.2-(X/W+Y/H),0,1))",
                st = n(start.max(0.0) as f32),
                s1 = n(2.2 * sp),
                s2 = n(1.7 * sp)
            );
            let ch = |c: &str, lift: u32| format!("{p};min(255,{c}(ld(0),ld(1))*0.8+{lift}+ld(2)*230+ld(3)*70)");
            format!("format=rgba,geq=r='{}':g='{}':b='{}':a='{p};alpha(ld(0),ld(1))*0.92'", ch("r", 45), ch("g", 50), ch("b", 60))
        }
        "redraw" => {
            // A smooth warp made of a few waves whose places are picked at
            // random (from the step number) every redraw, so random parts
            // bulge and shrink in steps, like a picture drawn again each time.
            let amp = n((a * wf.min(hf) * 0.012).max(1.0));
            let rnd = |k: f32| format!("mod(abs(sin(ld(9)*12.9898+{})*43758.5453),1)", n(k));
            let p = format!(
                "st(9,floor((T+{st})*{rate}));                 st(0,clip(X+{amp}*(0.6*sin(Y/H*{f1}+6.28*{r1})+0.4*sin(X/W*{f2}+6.28*{r2})),0,W-1));                 st(1,clip(Y+{amp}*(0.6*cos(X/W*{f3}+6.28*{r3})+0.4*cos(Y/H*{f4}+6.28*{r4})),0,H-1))",
                st = n(start.max(0.0) as f32),
                rate = n(e.dial("rate")),
                f1 = 11.0, f2 = 15.0, f3 = 13.0, f4 = 9.0,
                r1 = rnd(1.0), r2 = rnd(2.7), r3 = rnd(4.1), r4 = rnd(5.3)
            );
            let ch = |c: &str| format!("{p};{c}(ld(0),ld(1))");
            format!("format=rgba,geq=r='{}':g='{}':b='{}':a='{}'", ch("r"), ch("g"), ch("b"), ch("alpha"))
        }
        "shine" => {
            // A soft band of light along a slanted line, moving from off the
            // left to off the right, then waiting until the next sweep. Added
            // to the colour only, so see-through parts stay see-through.
            let every = e.dial("every").max(0.2);
            let sweep = e.dial("sweep").clamp(0.1, every);
            let slant = e.dial("angle").clamp(0.0, 1.0);
            let wd = e.dial("width").max(0.005);
            let along = format!("((X/W+Y/H*{sl})/(1+{sl}))", sl = n(slant));
            let at = format!("(-{wd2}+(1+2*{wd2})*min(1,mod(T+{st},{ev})/{sw}))", wd2 = n(wd * 2.0), st = n(start.max(0.0) as f32), ev = n(every), sw = n(sweep));
            let light = format!("{}*exp(-pow(({along}-{at})/{},2))", n(a * 330.0), n(wd));
            format!("format=rgba,geq=r='min(255,r(X,Y)+{light})':g='min(255,g(X,Y)+{light})':b='min(255,b(X,Y)+{light})':a='alpha(X,Y)'")
        }
        "glow" => {
            // The blurred copy is made at a quarter of the size: much quicker,
            // and a glow is soft anyway.
            let (qw, qh) = (even(wf / 4.0), even(hf / 4.0));
            format!(
                "{RGB},split{}{};{}scale={qw}:{qh}:flags=bilinear,gblur=sigma={},scale={w}:{h}:flags=bilinear{};{}{}blend=all_mode=screen:all_opacity={}",
                l("a"), l("b"), l("b"), n(hf / 120.0), l("c"), l("a"), l("c"), n(a * 0.8)
            )
        }
        "crt" => {
            let mut g = Vec::new();
            let k = px(a * hf / 360.0, 0);
            if k > 0 {
                g.push(format!("{OPAQUE},chromashift=cbh={k}:crh=-{k}"));
            }
            // 270 lines, like an old TV, whatever the size (as the Look page
            // does), and dark corners; then the glass curves them both.
            let gap = ((hf / 270.0).round() as u32).max(2);
            g.push(shade(&format!("drawgrid=w=0:h={gap}:t={}:c=black@{},vignette=angle={}", (gap / 2).max(1), n(0.2 + a * 0.4), n(0.3 + a * 0.4))));
            g.push(format!("lenscorrection=k1={}:k2={}:i=bilinear", n(0.12 * a), n(0.06 * a)));
            g.join(",")
        }
        "vhs" => {
            // Colour smeared sideways, a little soft, tape noise, and a
            // bright, noisy tracking band rolling down the picture.
            let k = px(a * hf / 180.0, 1);
            let band = px(hf / 22.0, 2);
            let roll = format!("mod({time}*{},{})", n(hf * 0.15), h - band);
            let sat = chroma(1.0 + 0.3 * a, 0.0);
            format!(
                "{OPAQUE},chromashift=cbh={k}:crh=-{k},gblur=sigma={}:sigmaV=0.01,lutyuv=u={sat}:v={sat},{},\
                 split{}{};{}crop={w}:{band}:0:'{roll}',lutyuv=y='clip(val+{},0,255)',{}{};\
                 {}{}overlay=x='{}*({}-0.5)':y='{roll}'",
                n(a * hf / 360.0 + 0.3),
                noise(px(a * 25.0, 1), "t+u", 7),
                l("a"), l("b"), l("b"), px(30.0 * a, 1), noise(60, "t", 3), l("c"),
                l("a"), l("c"), n(a * hf / 30.0), rand(&format!("floor({time}*3)"))
            )
        }
        "gameboy" => {
            // 144 rows at full strength, like the real screen, whatever the
            // size. Coloured while small, then blown up with sharp edges.
            let rows = (144.0 / (0.2 + 0.8 * a)).round() as u32;
            let shade = |v: [u8; 4]| format!("'if(lt(val,64),{},if(lt(val,128),{},if(lt(val,192),{},{})))'", v[0], v[1], v[2], v[3]);
            let palette = format!(
                "{},lutrgb=r={}:g={}:b={}",
                mixer([LUMA, LUMA, LUMA]),
                shade([15, 48, 139, 155]),
                shade([56, 98, 172, 188]),
                shade([15, 48, 15, 15])
            );
            if rows < h {
                let cols = ((wf * rows as f32 / hf).round() as u32).max(1);
                format!("scale={cols}:{rows}:flags=area,{palette},scale={w}:{h}:flags=neighbor")
            } else {
                palette
            }
        }
        "pixelate" => {
            let rows = (180.0 * 0.1f32.powf(a)).round().max(4.0) as u32;
            if rows >= h {
                return None;
            }
            let cols = ((wf * rows as f32 / hf).round() as u32).max(1);
            format!("scale={cols}:{rows}:flags=area,scale={w}:{h}:flags=neighbor")
        }
        "posterize" => {
            let levels = (2.0 + 14.0 * (1.0 - a)).round() as u32;
            let e = format!("'floor(val*{levels}/256)*255/{}'", levels - 1);
            format!("lutrgb=r={e}:g={e}:b={e}")
        }
        "grain" => noise(px(a * 45.0, 1), "t+u", 7),
        "old_film" => {
            let mut g = vec![format!("lutyuv=u={}:v={}", chroma(1.0 - a, SEPIA_CB_CR.0 * a), chroma(1.0 - a, SEPIA_CB_CR.1 * a))];
            g.push(noise(px(a * 30.0, 1), "t+u", 11));
            g.push(shade(&format!("vignette=angle={}", n(0.2 + a * 0.5))));
            // Flicker: a quick, uneven wobble in brightness.
            g.push(format!("eq=brightness='{}*sin({time}*31)*sin({time}*17)':eval=frame", n(0.07 * a)));
            // Two scratches that come and go.
            for (x, k) in [(0.31, 7), (0.72, 5)] {
                let on = rand(&format!("floor({time}*12)+{k}"));
                g.push(format!(
                    "drawbox=x={}:y=0:w={}:h={h}:c=white@{}:t=fill:enable='lt({on},{})'",
                    px(wf * x, 0),
                    px(hf / 540.0, 1),
                    n(0.35 * a),
                    n(0.25 * a)
                ));
            }
            g.join(",")
        }
        "mono" => {
            let c = chroma(1.0 - a, 0.0);
            format!("lutyuv=u={c}:v={c}")
        }
        "sepia" => format!("lutyuv=u={}:v={}", chroma(1.0 - a, SEPIA_CB_CR.0 * a), chroma(1.0 - a, SEPIA_CB_CR.1 * a)),
        "invert" => {
            let e = format!("'val+(255-2*val)*{}'", n(a));
            format!("lutyuv=y={e}:u={e}:v={e}")
        }
        "tint" => {
            // Take the colour out and put one colour in, keeping the light.
            let (cb, cr) = cb_cr(hue_rgb(e.dial("hue")));
            format!("lutyuv=u={}:v={}", chroma(1.0 - a, cb * a), chroma(1.0 - a, cr * a))
        }
        "vivid" => format!("eq=saturation={}:contrast={}", n(1.0 + a), n(1.0 + 0.2 * a)),
        "auto_color" => {
            // Levels stretched to full range, all channels together so the
            // colours stay true, eased over about a second so a change in
            // the shot is followed without flicker.
            let second = (fps.0.max(1) as f32 / fps.1.max(1) as f32).round().max(1.0) as u32;
            format!("normalize=blackpt=black:whitept=white:smoothing={second}:independence=0:strength={},eq=saturation={}", n((0.2 + 0.8 * a).min(1.0)), n(1.0 + 0.16 * a))
        }
        "auto_white" => {
            // Grey-world white balance, mixed in by the amount: takes out a
            // colour cast (a screen gone blue) without bleaching game colours.
            // (blend's opacity is the share of its first input.)
            mix("grayworld")
        }
        "vignette" => shade(&format!("vignette=angle={}", n(0.15 + a * 0.75))),
        "fisheye" => format!("lenscorrection=k1={}:k2={}:i=bilinear", n(0.35 * a), n(0.15 * a)),
        "pinch" => format!("lenscorrection=k1={}:k2={}:i=bilinear", n(-0.3 * a), n(0.05 * a)),
        "wave" => {
            // Shift each row sideways by a sine wave. The map only changes
            // down the picture, so it is worked out 8 pixels wide and
            // stretched. (No transparency: the maps would move it too.)
            let amp = (a * hf / 40.0).min(127.0);
            let wave = format!("'128+{}*sin(Y*{}+(T+{})*4)'", n(amp), n(std::f32::consts::TAU * 3.0 / hf), n(start.max(0.0) as f32));
            format!(
                "format=gbrp,split=3{}{}{};{}scale=8:{h},geq=r={wave}:g={wave}:b={wave},scale={w}:{h}:flags=neighbor{};\
                 {}lutrgb=r=128:g=128:b=128{};{}{}{}displace=edge=smear",
                l("a"), l("x"), l("y"),
                l("x"), l("xm"),
                l("y"), l("ym"),
                l("a"), l("xm"), l("ym")
            )
        }
        "mirror" => {
            let half = w / 2;
            format!(
                "{RGB},crop={half}:{h}:0:0,split{}{};{}hflip{};{}{}hstack{}",
                l("a"), l("b"), l("b"), l("c"), l("a"), l("c"),
                if half * 2 != w { format!(",scale={w}:{h}") } else { String::new() }
            )
        }
        "kaleidoscope" => {
            let (hw, hh) = (w / 2, h / 2);
            format!(
                "{RGB},crop={hw}:{hh}:0:0,split=4{}{}{}{};{}hflip{};{}vflip{};{}hflip,vflip{};\
                 {}{}hstack{};{}{}hstack{};{}{}vstack{}",
                l("a"), l("b"), l("c"), l("d"),
                l("b"), l("bf"), l("c"), l("cf"), l("d"), l("df"),
                l("a"), l("bf"), l("top"), l("cf"), l("df"), l("bot"), l("top"), l("bot"),
                if hw * 2 != w || hh * 2 != h { format!(",scale={w}:{h}") } else { String::new() }
            )
        }
        // Outlines from the light only; the colour planes are kept, so the
        // lines come out in the picture's own colours.
        "edges" => format!("{YUV},sobel=planes=1:scale={}", n(1.0 + 3.0 * a)),
        "neon_edge" => format!("{YUV},sobel=planes=1:scale={},eq=saturation={}:contrast={}", n(2.0 + 4.0 * a), n(1.8), n(1.3 + 0.5 * a)),
        "letterbox" => {
            let bar = even((hf * 0.14 * a).max(2.0));
            format!("drawbox=x=0:y=0:w={w}:h={bar}:color=black:t=fill,drawbox=x=0:y={}:w={w}:h={bar}:color=black:t=fill", h.saturating_sub(bar))
        }
        // Only what is brighter than about 60% is blurred (in linear light,
        // see `gaussian_blur`) and added back on top, so highlights glow
        // without washing out the rest.
        "bloom" => {
            let sigma = 6.0 + a * hf / 40.0;
            format!(
                "{RGB},split{}{};{}curves=all='0/0 0.6/0 1/1',{},format=gbrp{};{}format=gbrp{};{}{}blend=all_mode=screen:all_opacity={}",
                l("a"), l("b"), l("b"), gaussian_blur(w, h, sigma), l("g"), l("a"), l("o"), l("o"), l("g"), n(0.35 + a * 0.6)
            )
        }
        // A sharp band through the middle, blur fading in above and below
        // (a still mask, drawn once), and a little more colour: a model
        // village look.
        "tilt_shift" => {
            let sigma = 4.0 + a * hf / 45.0;
            let band = 0.16 + (1.0 - a) * 0.12;
            // The mask is drawn from a small copy of the clip itself (made
            // black, then white above and below the band), so it ends with
            // the clip: a still mask repeated forever kept the graph running.
            let (mw, mh) = (even(wf / 8.0).max(8), even(hf / 8.0).max(8));
            format!(
                "format=gbrp,split=3{}{}{};{}{},format=gbrp{};\
                 {}scale={mw}:{mh}:flags=bilinear,format=gray,lut=c0=0,\
                 drawbox=x=0:y=0:w=iw:h=ih*{}:color=white:t=fill,drawbox=x=0:y=ih*{}:w=iw:h=ih*{}:color=white:t=fill,\
                 gblur=sigma={},scale={w}:{h}:flags=bilinear{};\
                 {}format=gbrap{};{}{}alphamerge{};{}{}overlay=shortest=1:format=gbrp,eq=saturation={}",
                l("a"), l("b"), l("c"), l("b"), gaussian_blur(w, h, sigma), l("g"),
                l("c"), n(0.5 - band), n(0.5 + band), n(0.5 - band),
                n((hf * 0.09 / 8.0).max(0.5)), l("m"),
                l("g"), l("ga"), l("ga"), l("m"), l("gm"), l("a"), l("gm"), n(1.0 + 0.3 * a)
            )
        }
        "frosted_glass" => format!(
            "{},eq=brightness={}:saturation={},{}",
            gaussian_blur(w, h, 8.0 + a * hf / 30.0),
            n(0.03 + 0.05 * a),
            n(1.0 - 0.15 * a),
            noise(px(4.0 + a * 8.0, 1), "t+u", 9)
        ),
        "dreamy" => {
            let r = px(6.0 + a * 18.0, 2);
            let k = n(0.25 + a * 0.5);
            format!(
                "split{}{};{}gblur=sigma={r},eq=brightness=0.06:saturation=1.25{};{}{}blend=all_mode=screen:all_opacity={k}",
                l("a"), l("b"), l("b"), l("g"), l("a"), l("g")
            )
        }
        "night_vision" => {
            let g = px(4.0 + a * 14.0, 2);
            format!("lutyuv=u=96:v=82,eq=contrast={}:brightness={},noise=alls={g}:allf=t", n(1.1 + 0.35 * a), n(0.05 * a))
        }
        "thermal" => {
            format!("format=yuv420p,pseudocolor=preset=heat:opacity={}", n(0.45 + 0.55 * a))
        }
        "solarize" => {
            let thr = (255.0 - a * 128.0).round().clamp(64.0, 250.0) as u32;
            format!("lutrgb=r='if(gt(val,{thr}),255-val,val)':g='if(gt(val,{thr}),255-val,val)':b='if(gt(val,{thr}),255-val,val)'")
        }
        "emboss" => {
            // An emboss kernel on the light, mixed with "no change" by the
            // amount, in tenths because ffmpeg only takes whole numbers.
            let emboss = [-2, -1, 0, -1, 1, 1, 0, 1, 2];
            let k = (a * 10.0).round() as i32;
            let m: Vec<String> = (0..9).map(|i| (if i == 4 { 10 - k } else { 0 } + k * emboss[i]).to_string()).collect();
            format!("{YUV},convolution=0m='{}':0rdiv=0.1", m.join(" "))
        }
        "glitch" => {
            // Eight times a second it may burst: a big colour split and a
            // torn strip of rows pushed sideways.
            let k = px(a * hf / 270.0, 1);
            let step = format!("floor({time}*8)");
            let burst = format!("lt({},{})", rand(&step), n(0.15 + 0.35 * a));
            let band = px(hf / 9.0, 2);
            let y = format!("{}*{}", h - band, rand(&format!("{step}+3")));
            let x = format!("{}*({}-0.5)", n(wf * a / 4.0), rand(&format!("{step}+7")));
            format!(
                "{OPAQUE},chromashift=cbh=-{k}:crh={k},chromashift=cbh=-{}:cbv={k}:crh={}:enable='{burst}',split{}{};\
                 {}crop={w}:{band}:0:'{y}'{};{}{}overlay=x='{x}':y='{y}':enable='{burst}'",
                k * 4, k * 4,
                l("a"), l("b"), l("b"), l("c"), l("a"), l("c")
            )
        }
        "aberration" => {
            let k = px(a * hf / 120.0, 1);
            format!("rgbashift=rh=-{k}:bh={k}:rv=-{}:bv={}", k / 2, k / 2)
        }
        "shake" => {
            // Zoom in a touch so the wobble never shows an edge.
            let z = 1.0 + 0.08 * a;
            let (zw, zh) = (even(wf * z), even(hf * z));
            let (mx, my) = ((zw - w) as f32 / 2.0, (zh - h) as f32 / 2.0);
            format!(
                "scale={zw}:{zh}:flags=bilinear,crop={w}:{h}:x='{}*(1+0.9*sin({time}*13.1)*sin({time}*7.3+1))':y='{}*(1+0.9*sin({time}*11.7+2)*sin({time}*5.9))'",
                n(mx), n(my)
            )
        }
        "line-boil" => {
            let amp = (a * (wf.min(hf) * 0.0055).max(2.0)).clamp(1.0, 14.0);
            let step = "floor(T*8)";
            let freq = n(0.045 * (720.0 / hf.max(1.0)));
            let dx = format!("{}*sin(Y*{freq}+{step}*2.3)", n(amp));
            let dy = format!("{}*cos(X*{freq}+{step}*3.1)", n(amp));
            format!(
                "geq=r='r(clip(X+{dx},0,W-1),clip(Y+{dy},0,H-1))':g='g(clip(X+{dx},0,W-1),clip(Y+{dy},0,H-1))':b='b(clip(X+{dx},0,W-1),clip(Y+{dy},0,H-1))'"
            )
        }
        "tile-loop" => {
            let sx = n(180.0 * a);
            let sy = n(95.0 * a);
            let tx = format!("mod(X+T*{sx},W)");
            let ty = format!("mod(Y+T*{sy},H)");
            format!(
                "geq=r='r({tx},{ty})':g='g({tx},{ty})':b='b({tx},{ty})'"
            )
        }
        "spin-loop" => {
            let rps = n(0.35 * a);
            format!("rotate=2*PI*{rps}*{time}:ow=iw:oh=ih:fillcolor=black@0")
        }
        "stopmotion" => {
            let rate = e.dial("rate").round().clamp(4.0, 16.0);
            let z = 1.0 + 0.03 * a;
            let (zw, zh) = (even(wf * z), even(hf * z));
            let (mx, my) = ((zw - w) as f32 / 2.0, (zh - h) as f32 / 2.0);
            let step = format!("floor({time}*{rate})");
            format!(
                "fps=fps={rate}:round=near,fps=fps={}/{},scale={zw}:{zh}:flags=bilinear,crop={w}:{h}:x='{}*(1+0.9*sin({step}*12.7))':y='{}*(1+0.9*cos({step}*17.3))'",
                fps.0.max(1), fps.1.max(1), n(mx), n(my)
            )
        }
        "denoise" => {
            let s = a * 2.0;
            format!("hqdn3d={}:{}:{}:{}", n(4.0 * s), n(3.0 * s), n(6.0 * s), n(4.5 * s))
        }
        "deflicker" => format!("deflicker=size={}", px(3.0 + a * 20.0, 2)),
        "scanlines" => {
            let step = px(hf / 180.0, 2);
            let thick = (step / 2).max(1);
            format!("drawgrid=w=0:h={step}:t={thick}:c=black@{}", n(0.15 + 0.55 * a))
        }
        "dither_16bit" => {
            let rows = (360.0 - 180.0 * a).round().max(120.0) as u32;
            let cols = ((wf * rows as f32 / hf).round() as u32).max(2);
            let steps = (32.0 - 16.0 * a).round().max(8.0) as u32;
            let q = format!("'floor(val*{steps}/256)*255/{}'", steps - 1);
            format!("scale={cols}:{rows}:flags=area,lutrgb=r={q}:g={q}:b={q},scale={w}:{h}:flags=neighbor")
        }
        "halftone" => {
            let cell = px(hf / (140.0 - 70.0 * a), 3);
            format!(
                "eq=contrast={}:saturation={},drawgrid=w={cell}:h={cell}:t=1:c=black@{}",
                n(1.0 + 0.35 * a),
                n(1.0 + 0.25 * a),
                n(0.12 + 0.30 * a)
            )
        }
        "spotlight" => shade(&format!("vignette=angle={}", n(0.45 + a * 0.95))),
        "camcorder" => {
            let k = px(a * hf / 240.0, 1);
            format!(
                "eq=saturation={}:contrast={},rgbashift=rh=-{k}:bh={k},{}",
                n(1.0 + 0.18 * a),
                n(1.0 + 0.12 * a),
                noise(px(a * 16.0, 1), "t+u", 5)
            )
        }
        "sticker_border" => {
            let b = even(hf * (0.006 + 0.024 * a));
            let iw = w.saturating_sub(b * 2).max(2);
            let ih = h.saturating_sub(b * 2).max(2);
            let c = match e.colour {
                Some([255, 255, 255]) | None => "white".to_string(),
                Some([r, g, b_col]) => format!("0x{r:02x}{g:02x}{b_col:02x}"),
            };
            format!("scale={iw}:{ih}:flags=lanczos,pad={w}:{h}:{b}:{b}:color={c}")
        }
        "pulse" => {
            let z = 1.0 + 0.06 * a;
            let (zw, zh) = (even(wf * z), even(hf * z));
            let (mx, my) = ((zw - w) as f32 / 2.0, (zh - h) as f32 / 2.0);
            format!(
                "scale={zw}:{zh}:flags=bilinear,crop={w}:{h}:x='{}*(1+0.85*sin({time}*6.283))':y='{}*(1+0.85*sin({time}*6.283))'",
                n(mx),
                n(my)
            )
        }
        // ---- From DaVinci Resolve's library (docs/resolve-fx-checklist.md) ----
        "pixelate_region" | "blur_region" => {
            let bw = even(wf * e.dial("w")).clamp(2, (w & !1).max(2));
            let bh = even(hf * e.dial("h")).clamp(2, (h & !1).max(2));
            let x = ((wf * e.dial("x") - bw as f32 / 2.0).max(0.0) as u32).min(w.saturating_sub(bw)) & !1;
            let y = ((hf * e.dial("y") - bh as f32 / 2.0).max(0.0) as u32).min(h.saturating_sub(bh)) & !1;
            let inner = if e.kind == "pixelate_region" {
                let block = (hf * (0.012 + 0.04 * a)).max(2.0);
                let cols = ((bw as f32 / block).round() as u32).max(1);
                let rows = ((bh as f32 / block).round() as u32).max(1);
                format!("scale={cols}:{rows}:flags=area,scale={bw}:{bh}:flags=neighbor")
            } else {
                format!("gblur=sigma={}:steps=3", n((a * hf / 40.0).max(0.5)))
            };
            format!("split{}{};{}crop={bw}:{bh}:{x}:{y},{inner}{};{}{}overlay={x}:{y}", l("a"), l("b"), l("b"), l("c"), l("a"), l("c"))
        }
        // Negative strength on the edges only: smartblur sharpens there.
        "sharpen_edges" => format!("{YUV},smartblur=lr=1.5:ls=-{}:lt=-6", n(a.max(0.01))),
        "ultra_sharpen" => format!("cas=strength={}", n(a)),
        "soften_sharpen" => format!("{YUV},smartblur=lr=1.2:ls={}:lt=8,unsharp=9:9:{}:9:9:0", n(0.7 * a), n(1.3 * a)),
        "colour_temp" => format!("colortemperature=temperature={}:mix={}:pl=0.6", n(e.dial("temp")), n(a)),
        // Local contrast: a sharpen so wide it lifts the middle tones.
        "contrast_pop" => local_contrast(0.9 * a),
        "texture_pop" => format!("{YUV},unsharp=lx=7:ly=7:la={}:cx=3:cy=3:ca=0", n(2.2 * a)),
        "dehaze" => format!(
            "eq=contrast={}:brightness={}:saturation={},{}",
            n(1.0 + 0.25 * a), n(-0.06 * a), n(1.0 + 0.35 * a), local_contrast(0.6 * a)
        ),
        "colour_compress" => format!("vibrance=intensity={}", n(-a)),
        "gamut_limit" => {
            let (lo, hi) = (n(16.0 + 24.0 * a), n(240.0 - 24.0 * a));
            format!("lutyuv=y='clip(val,16,235)':u='clip(val,{lo},{hi})':v='clip(val,{lo},{hi})'")
        }
        "sd_colour" | "hdr_to_sdr" => {
            let from = if e.kind == "sd_colour" { "bt601-6-625" } else { "bt2020" };
            mix(&format!("colorspace=all=bt709:iall={from}:fast=1"))
        }
        // Exposure bands as colours (in video levels): crushed blacks purple,
        // dark blue, skin (about 45 to 55%) green, near white yellow, clipped
        // red; everything else grey.
        "false_colour" => {
            let band = |c: [u32; 6]| format!(
                "'if(lt(val,24),{},if(lt(val,60),{},if(between(val,118,140),{},if(between(val,205,229),{},if(gte(val,230),{},{})))))'",
                c[0], c[1], c[2], c[3], c[4], c[5]
            );
            format!(
                "format=yuv444p,pseudocolor=c0={}:c1={}:c2={}:index=0:opacity={}",
                band([60, 41, 145, 210, 81, 999]).replace(",999)", ",val)"),
                band([200, 240, 54, 16, 90, 128]),
                band([200, 110, 34, 146, 240, 128]),
                n(0.4 + 0.6 * a)
            )
        }
        "despill_green" | "despill_blue" => {
            let which = if e.kind == "despill_green" { "green" } else { "blue" };
            format!("despill=type={which}:mix={}:expand=0", n(0.2 + 0.6 * a))
        }
        "colour_fill" => format!("drawbox=x=0:y=0:w=iw:h=ih:color={}@{}:t=fill", hex(e.colour.unwrap_or([20, 24, 40])), n(a)),
        "film_look" => {
            let k = |x: f32, y: f32| n(x + (y - x) * a);
            format!(
                "curves=all='0/{} 0.25/{} 0.5/0.5 0.75/{} 1/{}',colorbalance=rs={}:bs={}:rh={}:bh={},eq=saturation={},{}",
                k(0.0, 0.05), k(0.25, 0.21), k(0.75, 0.79), k(1.0, 0.95),
                n(-0.05 * a), n(0.06 * a), n(0.05 * a), n(-0.05 * a), n(1.0 - 0.1 * a),
                noise(px(a * 10.0, 1), "t+u", 13)
            )
        }
        "split_tone" => {
            let off = |c: [f32; 3]| {
                let m = (c[0] + c[1] + c[2]) / 3.0;
                [(c[0] - m) * a * 0.6, (c[1] - m) * a * 0.6, (c[2] - m) * a * 0.6]
            };
            let (s, hi) = (off(hue_rgb(e.dial("shadows"))), off(hue_rgb(e.dial("highlights"))));
            format!(
                "colorbalance=rs={}:gs={}:bs={}:rh={}:gh={}:bh={}",
                n(s[0]), n(s[1]), n(s[2]), n(hi[0]), n(hi[1]), n(hi[2])
            )
        }
        "halation" => format!(
            "{RGB},split{}{};{}curves=all='0/0 0.72/0 1/1',scale={qw}:{qh}:flags=area,colorchannelmixer=rr=1:gg=0.28:bb=0.08,gblur=sigma={},scale={w}:{h}:flags=bilinear{};{}{}blend={}",
            l("a"), l("b"), l("b"), n((hf / 4.0 / 45.0).max(1.0)), l("g"), l("a"), l("g"), screen(0.35 + 0.65 * a)
        ),
        "tinted_glow" => {
            let c = hue_rgb(e.dial("hue"));
            let m = [[c[0] * LUMA[0], c[0] * LUMA[1], c[0] * LUMA[2]], [c[1] * LUMA[0], c[1] * LUMA[1], c[1] * LUMA[2]], [c[2] * LUMA[0], c[2] * LUMA[1], c[2] * LUMA[2]]];
            format!(
                "{RGB},split{}{};{}curves=all='0/0 0.45/0 1/1',scale={qw}:{qh}:flags=area,{},gblur=sigma={},scale={w}:{h}:flags=bilinear{};{}{}blend={}",
                l("a"), l("b"), l("b"), mixer(m), n((hf / 4.0 / 30.0).max(1.0)), l("g"), l("a"), l("g"), screen(0.3 + 0.7 * a)
            )
        }
        "flicker" => format!("eq=brightness='{}*({}-0.5)':eval=frame", n(0.22 * a), rand(&format!("floor({time}*24)"))),
        "light_rays" => {
            let copies = 7;
            let mut g = format!("{RGB},split{}{};{}curves=all='0/0 0.68/0 1/1',scale={qw}:{qh}:flags=area,split={copies}", l("a"), l("b"), l("b"));
            for k in 0..copies {
                g += &l(&format!("r{k}"));
            }
            for k in 0..copies {
                let s = 1.0 + (0.15 + 0.45 * a) * k as f32 / (copies - 1) as f32;
                g += &format!(";{}scale={}:{}:flags=bilinear,crop={qw}:{qh}{}", l(&format!("r{k}")), even(qw as f32 * s), even(qh as f32 * s), l(&format!("z{k}")));
            }
            g += ";";
            for k in 0..copies {
                g += &l(&format!("z{k}"));
            }
            g + &format!(
                "mix=inputs={copies},curves=all='0/0 0.6/1 1/1',scale={w}:{h}:flags=bilinear{};{}{}blend={}",
                l("g"), l("a"), l("g"), screen(0.25 + 0.5 * a)
            )
        }
        "lens_flare" => {
            // Drawn once on black and screened over every frame: a bright
            // core with a halo where the light is, and coloured ghosts along
            // the line through the middle of the picture.
            let (cx, cy) = (e.dial("x") * wf, e.dial("y") * hf);
            let (mx, my) = (wf / 2.0, hf / 2.0);
            let d = |x: f32, y: f32| format!("hypot(X-{},Y-{})/{}", n(x), n(y), n(hf));
            let core = format!("exp(-pow({}/0.04,2))", d(cx, cy));
            let halo = format!("0.3*exp(-pow(({}-0.17)/0.012,2))", d(cx, cy));
            let ghosts = [(0.55, 0.035, 0.22, [0.6, 0.8, 1.0]), (1.35, 0.07, 0.12, [1.0, 0.6, 0.3]), (1.75, 0.025, 0.3, [0.5, 1.0, 0.6]), (2.3, 0.11, 0.1, [0.7, 0.5, 1.0])];
            let ch = |i: usize| {
                let halo_c = [1.0, 0.8, 0.5][i];
                let mut s = format!("{core}+{halo}*{}", n(halo_c));
                for (t, r, k, c) in ghosts {
                    let (gx, gy) = (cx + (mx - cx) * t, cy + (my - cy) * t);
                    s += &format!("+{}*clip(({}-{})/0.006,0,1)", n(k * c[i]), n(r), d(gx, gy));
                }
                format!("'255*min(1,{s})'")
            };
            format!(
                "{RGB}{};color=c=black:s={w}x{h}:r={}/{},trim=end_frame=1,format=gbrp,geq=g={}:b={}:r={},loop=loop=-1:size=1,format=gbrap{};{}{}blend={}:shortest=1",
                l("m"), fps.0.max(1), fps.1.max(1), ch(1), ch(2), ch(0), l("k"), l("m"), l("k"), screen(a)
            )
        }
        "lens_reflections" => format!(
            "{RGB},split{}{};{}curves=all='0/0 0.7/0 1/1',scale={qw}:{qh}:flags=area,hflip,vflip,gblur=sigma={},colorchannelmixer=rr=0.9:gg=0.75:bb=1,split{}{};\
             {}scale={}:{}:flags=bilinear,pad={qw}:{qh}:(ow-iw)/2:(oh-ih)/2{};{}{}blend=all_mode=screen,scale={w}:{h}:flags=bilinear{};{}{}blend={}",
            l("a"), l("b"), l("b"), n((qh as f32 / 60.0).max(0.5)), l("r1"), l("r2"),
            l("r2"), even(qw as f32 * 0.55), even(qh as f32 * 0.55), l("r3"), l("r1"), l("r3"), l("g"), l("a"), l("g"), screen(0.3 + 0.6 * a)
        ),
        "aperture_diffraction" => {
            let r = px(qh as f32 * (0.04 + 0.08 * a), 2);
            format!(
                "{RGB},split{}{};{}curves=all='0/0 0.8/0 1/1',scale={qw}:{qh}:flags=area,split{}{};{}dblur=angle=45:radius={r}{};{}dblur=angle=135:radius={r}{};\
                 {}{}blend=all_mode=addition,curves=all='0/0 0.2/1 1/1',scale={w}:{h}:flags=bilinear{};{}{}blend={}",
                l("a"), l("b"), l("b"), l("s1"), l("s2"), l("s1"), l("d1"), l("s2"), l("d2"),
                l("d1"), l("d2"), l("g"), l("a"), l("g"), screen(0.4 + 0.6 * a)
            )
        }
        "haze" => format!(
            "eq=contrast={}:brightness={}:saturation={},colorbalance=rm={}:bm={},{RGB},split{}{};{}scale={qw}:{qh}:flags=area,gblur=sigma={},scale={w}:{h}:flags=bilinear{};{}{}blend={}",
            n(1.0 - 0.25 * a), n(0.05 * a), n(1.0 - 0.15 * a), n(0.04 * a), n(-0.03 * a),
            l("a"), l("b"), l("b"), n((qh as f32 / 25.0).max(1.0)), l("g"), l("a"), l("g"), screen(0.3 * a)
        ),
        "beauty" => mix_by(
            &format!("{YUV},bilateral=sigmaS={}:sigmaR=0.06:planes=7", n((hf / 180.0).max(1.0))),
            0.85 * a,
        ),
        "dirt_removal" => mix("tmedian=radius=1"),
        "dead_pixel" => mix(&format!("{YUV},removegrain=m0=1:m1=1:m2=1")),
        "deband" => {
            let t = n(0.01 + 0.03 * a);
            format!("deband=1thr={t}:2thr={t}:3thr={t}:range={}:blur=1", px(8.0 + 24.0 * a, 1))
        }
        "fringe_fix" => {
            let k = (e.dial("shift") * a * hf / 360.0).round() as i32;
            if k == 0 { "null".to_string() } else { format!("rgbashift=rh={k}:bh={}", -k) }
        }
        "pencil_sketch" => format!(
            "{RGB},{},split{}{};{}negate,gblur=sigma={}{};{}{}blend=all_mode=dodge,eq=contrast={}",
            mixer([LUMA, LUMA, LUMA]), l("a"), l("b"), l("b"), n((hf / 180.0 * (0.5 + a)).max(0.5)), l("c"), l("c"), l("a"), n(1.0 + 0.6 * a)
        ),
        "watercolour" => {
            let levels = (24.0 - 14.0 * a).round() as u32;
            let q = format!("'floor(val*{levels}/256)*255/{}'", levels - 1);
            format!(
                "scale={hw}:{hh}:flags=area,bilateral=sigmaS={s}:sigmaR=0.15:planes=7,bilateral=sigmaS={s}:sigmaR=0.15:planes=7,scale={w}:{h}:flags=bicubic,lutrgb=r={q}:g={q}:b={q},gblur=sigma=1,eq=saturation={},{}",
                n(1.0 + 0.2 * a), noise(px(3.0 + 4.0 * a, 1), "u", 21),
                s = n((hh as f32 / 90.0).max(1.0))
            )
        }
        "abstraction" => {
            let levels = (14.0 - 8.0 * a).round() as u32;
            let q = format!("'floor(val*{levels}/256)*255/{}'", levels - 1);
            format!(
                "scale={qw}:{qh}:flags=area,bilateral=sigmaS={s}:sigmaR=0.25:planes=7,bilateral=sigmaS={s}:sigmaR=0.25:planes=7,lutrgb=r={q}:g={q}:b={q},scale={w}:{h}:flags=bicubic",
                s = n((qh as f32 / 40.0).max(1.0))
            )
        }
        "prism_blur" => {
            let z = 0.01 + 0.035 * a;
            let big = |s: f32| format!("scale={}:{}:flags=bilinear,crop={w}:{h},setsar=1", even(wf * s).max(w), even(hf * s).max(h));
            format!(
                "format=gbrp,split=3{}{}{};{}{}{};{}{}{};{}{}{}mergeplanes=format=gbrp:map0s=0:map0p=0:map1s=2:map1p=1:map2s=1:map2p=2,gblur=sigma={}",
                l("a"), l("b"), l("c"), l("b"), big(1.0 + z), l("bz"), l("c"), big(1.0 + 2.0 * z), l("cz"),
                l("a"), l("bz"), l("cz"), n(0.5 + a * hf / 600.0)
            )
        }
        "duplicate" => {
            let k = (2.0 + (a * 2.0).round()) as usize;
            let (cw, ch) = (even(wf / k as f32).max(2), even(hf / k as f32).max(2));
            let mut g = format!("scale={cw}:{ch}:flags=area,split={k}");
            (0..k).for_each(|i| g += &l(&format!("d{i}")));
            g += ";";
            (0..k).for_each(|i| g += &l(&format!("d{i}")));
            g += &format!("hstack=inputs={k},split={k}");
            (0..k).for_each(|i| g += &l(&format!("r{i}")));
            g += ";";
            (0..k).for_each(|i| g += &l(&format!("r{i}")));
            g + &format!("vstack=inputs={k},scale={w}:{h}:flags=bilinear")
        }
        "motion_trails" => format!("{RGB},lagfun=decay={}", n(0.85 + 0.13 * a)),
        "smear" => format!("tmix=frames={}", 2 + (6.0 * a).round() as u32),
        "fast_noise" => format!(
            "{YUV},split{}{};{}scale=32:18:flags=area,lutyuv=y=128:u=128:v=128,noise=c0s=100:c0f=t,tmix=frames=5,scale={w}:{h}:flags=bicubic{};{}{}blend=c0_mode=overlay:c0_opacity={}",
            l("a"), l("b"), l("b"), l("n"), l("a"), l("n"), n(0.7 * a)
        ),
        "jpeg_damage" => {
            let q = 2 + (14.0 * a).round() as u32;
            let (bw, bh) = (even(wf / 8.0).max(2), even(hf / 8.0).max(2));
            format!(
                "format=yuv420p,split{}{};{}scale={bw}:{bh}:flags=area,scale={w}:{h}:flags=neighbor{};{}{}blend=c0_opacity={}:c1_opacity={}:c2_opacity={},lutyuv=y='{r}':u='{r}':v='{r}'",
                l("a"), l("b"), l("b"), l("p"), l("p"), l("a"), n(0.3 * a), n(0.4 + 0.6 * a), n(0.4 + 0.6 * a),
                r = format!("clip(floor(val/{q})*{q}+{},0,255)", q / 2)
            )
        }
        "slice" => {
            // Each strip pushed sideways by its own repeatable amount, done
            // with a displacement map one column wide (it only changes down
            // the picture).
            let band = n((hf / e.dial("slices").round().max(2.0)).max(1.0));
            let amp = n((a * wf * 0.1).min(127.0));
            let xm = format!("'128+{amp}*(2*{}-1)'", rand(&format!("floor(Y/{band})")));
            format!(
                "format=gbrp,split=3{}{}{};{}scale=8:{h},geq=r={xm}:g={xm}:b={xm},scale={w}:{h}:flags=neighbor{};\
                 {}lutrgb=r=128:g=128:b=128{};{}{}{}displace=edge=wrap",
                l("a"), l("x"), l("y"), l("x"), l("xm"), l("y"), l("ym"), l("a"), l("xm"), l("ym")
            )
        }
        "stretch_region" => {
            let side = even(wf * 0.3).max(2);
            let mid = w.saturating_sub(side * 2).max(2);
            let new_side = even(side as f32 * (1.0 - 0.45 * a)).max(2);
            let new_mid = (w.saturating_sub(new_side * 2)).max(2);
            format!(
                "split=3{}{}{};{}crop={side}:{h}:0:0,scale={new_side}:{h}{};{}crop={mid}:{h}:{side}:0,scale={new_mid}:{h}{};{}crop={side}:{h}:{}:0,scale={new_side}:{h}{};{}{}{}hstack=inputs=3,scale={w}:{h}",
                l("l"), l("m"), l("r"), l("l"), l("l2"), l("m"), l("m2"), l("r"), w.saturating_sub(side), l("r2"), l("l2"), l("m2"), l("r2")
            )
        }
        "view360" => {
            let hfov = 120.0 - 80.0 * a;
            let vfov = 2.0 * ((hfov.to_radians() / 2.0).tan() * hf / wf).atan().to_degrees();
            format!(
                "v360=input=e:output=flat:yaw={}:pitch={}:h_fov={}:v_fov={}:w={w}:h={h}:interp=linear",
                n(e.dial("yaw")), n(e.dial("pitch")), n(hfov), n(vfov)
            )
        }
        "matte_shrink" | "matte_grow" => {
            let op = if e.kind == "matte_shrink" { "erosion" } else { "dilation" };
            let steps = vec![op; 1 + (4.0 * a).round() as usize].join(",");
            format!("format=rgba,split{}{};{}alphaextract,{steps}{};{}{}alphamerge", l("a"), l("b"), l("b"), l("m"), l("a"), l("m"))
        }
        "grid" => {
            let cell = px(wf / e.dial("size").round().max(2.0), 2);
            format!("drawgrid=w={cell}:h={cell}:t={}:c={}@{}", px(hf / 540.0, 1), hex(e.colour.unwrap_or([255, 255, 255])), n(0.15 + 0.6 * a))
        }
        "video_call" => {
            let m = even(hf * 0.05).max(2);
            let b = px(hf / 200.0, 2);
            let (iw, ih) = (w.saturating_sub(m * 2).max(2) & !1, h.saturating_sub(m * 2).max(2) & !1);
            let (ph, pw) = (px(hf * 0.06, 6), px(wf * 0.16, 12));
            let (pxl, pyl) = (m + px(hf * 0.03, 2), (m + ih).saturating_sub(ph + px(hf * 0.03, 2)));
            let dot = px(ph as f32 * 0.4, 2);
            format!(
                "scale={iw}:{ih}:flags=bicubic,pad={w}:{h}:{m}:{m}:color=0x1b1e25,\
                 drawbox=x={}:y={}:w={}:h={}:color={}@{}:t={b},\
                 drawbox=x={pxl}:y={pyl}:w={pw}:h={ph}:color=black@0.55:t=fill,\
                 drawbox=x={}:y={}:w={dot}:h={dot}:color=white@0.9:t=fill",
                m.saturating_sub(b), m.saturating_sub(b), iw + 2 * b, ih + 2 * b, hex(e.colour.unwrap_or([70, 205, 120])), n(0.35 + 0.65 * a),
                pxl + (ph - dot) / 2, pyl + (ph - dot) / 2
            )
        }
        "video_camera" => {
            let o = n(0.45 + 0.55 * a);
            let (m, len, t) = (px(hf * 0.07, 4), px(hf * 0.08, 6), px(hf / 270.0, 2));
            let mut g = Vec::new();
            for (cx, cy, sx, sy) in [(m, m, 0, 0), (w - m, m, 1, 0), (m, h - m, 0, 1), (w - m, h - m, 1, 1)] {
                let x0 = if sx == 1 { cx - len } else { cx };
                let y0 = if sy == 1 { cy - len } else { cy };
                let xv = if sx == 1 { cx - t } else { cx };
                let yh = if sy == 1 { cy - t } else { cy };
                g.push(format!("drawbox=x={x0}:y={yh}:w={len}:h={t}:color=white@{o}:t=fill"));
                g.push(format!("drawbox=x={xv}:y={y0}:w={t}:h={len}:color=white@{o}:t=fill"));
            }
            let dot = px(hf * 0.035, 4);
            g.push(format!("drawbox=x={}:y={}:w={dot}:h={dot}:color=0xff2a2a@0.95:t=fill:enable='lt(mod({time},1),0.6)'", m + len / 2, m + len / 2));
            let (bw, bh) = (px(hf * 0.07, 6), px(hf * 0.035, 4));
            let (bx, by) = (w - m - len / 2 - bw, m + len / 2);
            g.push(format!("drawbox=x={bx}:y={by}:w={bw}:h={bh}:color=white@{o}:t={t}"));
            g.push(format!("drawbox=x={}:y={}:w={}:h={}:color=white@{o}:t=fill", bx + t * 2, by + t * 2, (bw * 2 / 3).saturating_sub(t * 2).max(1), bh.saturating_sub(t * 4).max(1)));
            let c = px(hf * 0.03, 4);
            g.push(format!("drawbox=x={}:y={}:w={}:h={t}:color=white@{o}:t=fill", w / 2 - c, h / 2, c * 2));
            g.push(format!("drawbox=x={}:y={}:w={t}:h={}:color=white@{o}:t=fill", w / 2, h / 2 - c, c * 2));
            g.join(",")
        }
        _ => return None,
    };
    Some(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(kind: &str, amount: f32) -> Effect {
        Effect { amount, ..Effect::new(kind) }
    }

    #[test]
    fn no_effects_add_nothing() {
        assert_eq!(filter(&[], (1920, 1080), (30, 1), "a"), None);
    }

    #[test]
    fn switched_off_and_zero_strength_effects_add_nothing() {
        let off = Effect { on: false, ..fx("blur", 1.0) };
        assert_eq!(filter(&[off, fx("blur", 0.0)], (1920, 1080), (30, 1), "a"), None);
    }

    #[test]
    fn unknown_effects_from_a_newer_version_are_skipped() {
        assert_eq!(filter(&[fx("laser_eyes", 1.0)], (1920, 1080), (30, 1), "a"), None);
        assert_eq!(name("laser_eyes"), "");
    }

    #[test]
    fn effects_run_in_list_order() {
        let b = gaussian_blur(1920, 1080, 20.0);
        let f = filter(&[fx("grain", 1.0), fx("blur", 1.0)], (1920, 1080), (30, 1), "a").unwrap();
        assert_eq!(f, format!("{},{b}", noise(45, "t+u", 7)));
        let f = filter(&[fx("blur", 1.0), fx("grain", 1.0)], (1920, 1080), (30, 1), "a").unwrap();
        assert_eq!(f, format!("{b},{}", noise(45, "t+u", 7)));
    }

    #[test]
    fn still_parts_are_drawn_once_at_the_frame_rate_and_multiplied_in() {
        let f = filter(&[fx("vignette", 1.0)], (1920, 1080), (25, 1), "v2").unwrap();
        assert!(f.starts_with("format=yuva420p[v2e0m];color=c=white:s=1920x1080:r=25/1,trim=end_frame=1,"), "{f}");
        assert!(f.ends_with("[v2e0m][v2e0k]blend=c0_mode=multiply:shortest=1"), "{f}");
    }

    #[test]
    fn every_effect_in_the_catalogue_makes_a_filter() {
        for (id, name, group, hint) in EFFECTS {
            assert!(!name.is_empty() && !hint.is_empty());
            assert!(GROUPS.contains(group), "{id} is in an unknown group");
            let list = [fx(id, 1.0)];
            // These three are not drawn by a filter of their own: motion and
            // chroma key are worked into the overlay, and the blurred backdrop
            // is drawn behind the clip (see `backdrop_blur`).
            if list[0].moves_overlay() || list[0].is_chroma_key() || *id == "blurred_backdrop" {
                continue;
            }
            let made = if *id == "shadow" { shadow_filter(&list, (1920, 1080), "a") } else { filter(&list, (1920, 1080), (60, 1), "a") };
            assert!(made.is_some(), "{id} made nothing");
        }
    }

    /// Every effect's graph is run by the real ffmpeg (when it is on the
    /// PATH) on a moving test picture, opaque and with see-through parts,
    /// and must hand back whole frames of the same size.
    #[test]
    fn every_effect_runs_in_ffmpeg() {
        use std::process::{Command, Stdio};
        if Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() {
            eprintln!("ffmpeg not found: skipped");
            return;
        }
        let (w, h) = (384u32, 216u32);
        let mut failed = Vec::new();
        for (id, ..) in EFFECTS {
            let mut e = fx(id, 0.8);
            if e.kind == "fringe_fix" { e.amount = 1.0; }
            let chain = if e.is_shadow() {
                shadow_filter(std::slice::from_ref(&e), (w, h), "a").map(|s| format!("{s},scale={w}:{h}"))
            } else if e.is_chroma_key() {
                e.key_filter()
            } else {
                filter_at(std::slice::from_ref(&e), (w, h), (10, 1), 0.0, "a")
            };
            let Some(chain) = chain else { continue };
            for alpha in [false, true] {
                let src = if alpha { "format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lt(X,W/3),0,255)'," } else { "" };
                let graph = format!("[0:v]setsar=1,{src}{chain},format=rgba[out]");
                let out = Command::new("ffmpeg")
                    .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", &format!("testsrc2=s={w}x{h}:r=10:d=0.5"), "-filter_complex", &graph,
                        "-map", "[out]", "-frames:v", "3", "-f", "rawvideo", "-"])
                    .stdin(Stdio::null()).output().expect("ffmpeg runs");
                let want = (w * h * 4 * 3) as usize;
                if out.stdout.len() != want {
                    failed.push(format!("{id} (alpha {alpha}): {} of {want} bytes: {}", out.stdout.len(), String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")));
                }
                // RC_FX_SHEET=<folder> [RC_FX_SOURCE=<video>]: also save one
                // picture of each effect there, to look at.
                if let (false, Ok(dir)) = (alpha, std::env::var("RC_FX_SHEET")) {
                    let src = std::env::var("RC_FX_SOURCE").ok();
                    let input: Vec<String> = match &src {
                        Some(p) => vec!["-i".into(), p.clone()],
                        None => vec!["-f".into(), "lavfi".into(), "-i".into(), format!("testsrc2=s={w}x{h}:r=10:d=1")],
                    };
                    let graph = format!("[0:v]scale={w}:{h},setsar=1,{chain},format=rgb24[out]");
                    Command::new("ffmpeg").args(["-v", "error", "-y", "-nostdin"]).args(&input)
                        .args(["-filter_complex", &graph, "-map", "[out]", "-ss", "0.5", "-frames:v", "1", &format!("{dir}/{id}.png")])
                        .stdin(Stdio::null()).status().ok();
                }
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn ids_are_unique() {
        for (i, a) in EFFECTS.iter().enumerate() {
            assert!(EFFECTS[i + 1..].iter().all(|b| b.0 != a.0), "{} twice", a.0);
        }
    }

    #[test]
    fn labels_carry_the_tag_and_the_place_in_the_list() {
        let f = filter(&[fx("blur", 1.0), fx("glow", 1.0)], (1920, 1080), (30, 1), "v3").unwrap();
        assert!(f.contains("[v3e1a]") && !f.contains("[v3e0a]"), "{f}");
    }

    #[test]
    fn sizes_follow_the_picture_height() {
        // Blur keeps the same proportional radius at preview size and full size
        // while downsampling proportionally for real-time 1080p60 playback.
        assert_eq!(
            filter(&[fx("blur", 1.0)], (1920, 1080), (30, 1), "a").unwrap(),
            gaussian_blur(1920, 1080, 20.0)
        );
        let full = gaussian_blur(1920, 1080, 20.0);
        // 1080p: a quarter size (iw/4), sigma 5 there, back up by 4.
        assert!(full.starts_with("scale='max(4,trunc(iw/8)*2)'") && full.contains("gblur=sigma=5:steps=3") && full.ends_with("scale=iw*4:ih*4:flags=bilinear"), "{full}");
        // 540p preview: half size, the same sigma 5 there, so it looks the same.
        let half = filter(&[fx("blur", 1.0)], (960, 540), (30, 1), "a").unwrap();
        assert!(half.starts_with("scale='max(4,trunc(iw/4)*2)'") && half.contains("gblur=sigma=5:steps=3") && half.ends_with("scale=iw*2:ih*2:flags=bilinear"), "{half}");
        // The Game Boy screen is 144 rows at any size.
        for (w, h) in [(1920, 1080), (960, 540)] {
            let f = filter(&[fx("gameboy", 1.0)], (w, h), (30, 1), "a").unwrap();
            assert!(f.starts_with("scale=256:144:flags=area,") && f.ends_with(&format!("scale={w}:{h}:flags=neighbor")), "{f}");
        }
    }

    #[test]
    fn moving_effects_follow_the_source_time() {
        let at = |start| filter_at(&[fx("shake", 1.0)], (1920, 1080), (30, 1), start, "a").unwrap();
        assert!(at(0.0).contains("(t+0)"));
        assert!(at(2.5).contains("(t+2.5)"));
    }

    #[test]
    fn a_new_effect_starts_switched_on_with_its_usual_settings() {
        let t = Effect::new("tint");
        assert!(t.on && t.amount == 0.5 && t.dial("hue") == 0.07 && t.dials.is_empty());
        assert_eq!(Effect::new("mirror").amount, 1.0);
        assert_eq!(Effect::new("glow").name(), "Soft glow");
    }

    #[test]
    fn invert_at_full_strength_is_a_plain_negative() {
        let e = "'val+(255-2*val)*1'";
        assert_eq!(filter(&[fx("invert", 1.0)], (64, 64), (30, 1), "a").unwrap(), format!("lutyuv=y={e}:u={e}:v={e}"));
    }

    #[test]
    fn black_and_white_takes_out_only_the_colour() {
        let c = "'clip(128+(val-128)*0+0,0,255)'";
        assert_eq!(filter(&[fx("mono", 1.0)], (64, 64), (30, 1), "a").unwrap(), format!("lutyuv=u={c}:v={c}"));
        // Halfway keeps half the colour.
        assert!(filter(&[fx("mono", 0.5)], (64, 64), (30, 1), "a").unwrap().contains("*0.5+0,"));
    }

    #[test]
    fn tint_pushes_the_colour_planes_towards_its_hue() {
        // Orange: less blue (Cb down), more red (Cr up).
        let f = filter(&[fx("tint", 1.0)], (64, 64), (30, 1), "a").unwrap();
        assert!(f.starts_with("lutyuv=u='clip(128+(val-128)*0-") && f.contains(":v='clip(128+(val-128)*0+"), "{f}");
    }

    #[test]
    fn emboss_fades_in_from_no_change() {
        let f = filter(&[fx("emboss", 0.3)], (64, 64), (30, 1), "a").unwrap();
        assert!(f.contains("'-6 -3 0 -3 10 3 0 3 6'"), "{f}");
    }

    #[test]
    fn mirror_keeps_an_odd_width() {
        assert!(filter(&[fx("mirror", 1.0)], (401, 240), (30, 1), "a").unwrap().ends_with("hstack,scale=401:240"));
    }

    #[test]
    fn a_drop_shadow_is_left_out_of_the_main_chain_and_follows_the_picture() {
        let list = [Effect::new("shadow"), fx("blur", 1.0)];
        assert_eq!(
            filter(&list, (1920, 1080), (30, 1), "a").unwrap(),
            gaussian_blur(1920, 1080, 20.0)
        );
        let f = shadow_filter(&list, (1920, 1080), "o3").unwrap();
        // 0% distance (ambient centred shadow), 60% dark, from the alpha.
        assert!(f.contains("lutrgb=r=0:g=0:b=0:a='val*0.6'"), "{f}");
        assert!(f.contains("pad=iw+0:ih+0:0:0:color=black@0,crop=iw-0:ih-0:0:0"), "{f}");
        // Padded the same on every side, so the picture keeps its centre.
        assert!(f.starts_with("format=rgba,pad='trunc((iw+164+1)/2)*2':'trunc((ih+164+1)/2)*2':82:82:"), "{f}");
        assert_eq!(shadow_filter(&[Effect { on: false, ..Effect::new("shadow") }], (1920, 1080), "o"), None);
        assert_eq!(shadow_filter(&[fx("blur", 1.0)], (1920, 1080), "o"), None);
    }

    #[test]
    fn dials_fall_back_to_their_usual_values_and_stay_in_range() {
        let mut s = Effect::new("shadow");
        assert_eq!((s.dial("softness"), s.dial("distance"), s.dial("angle")), (1.0, 0.0, 0.0));
        assert_eq!(s.colour, Some([0, 0, 0]));
        s.dials.insert("distance".into(), 99.0);
        assert_eq!(s.dial("distance"), 10.0);
        assert!(dials("blur").is_empty());
    }

    #[test]
    fn old_projects_without_effects_still_load() {
        let e: Effect = serde_json::from_str(r#"{"kind":"blur"}"#).unwrap();
        assert_eq!(e, Effect { kind: "blur".into(), ..Effect::default() });
    }

    #[test]
    fn blur_family_has_gaussian_box_lens_directional_and_surface_blurs() {
        assert_eq!(name("blur"), "Gaussian blur");
        assert_eq!(name("box_blur"), "Box blur");
        assert_eq!(name("lens_blur"), "Lens / Bokeh blur");
        assert_eq!(name("directional_blur"), "Directional blur");
        assert_eq!(name("surface_blur"), "Surface blur");
        assert_eq!(dials("directional_blur").len(), 1);
        assert_eq!(dials("directional_blur")[0].key, "angle");

        let g = filter(&[Effect::new("blur")], (1920, 1080), (30, 1), "x").unwrap();
        let b = filter(&[Effect::new("box_blur")], (1920, 1080), (30, 1), "x").unwrap();
        let l = filter(&[Effect::new("lens_blur")], (1920, 1080), (30, 1), "x").unwrap();
        let d = filter(&[Effect::new("directional_blur")], (1920, 1080), (30, 1), "x").unwrap();
        let s = filter(&[Effect::new("surface_blur")], (1920, 1080), (30, 1), "x").unwrap();
        assert!(g.contains("gblur=sigma="), "{g}");
        assert!(b.contains("boxblur="), "{b}");
        assert!(l.contains("mix=inputs=19") && l.contains("zscale=tin=iec61966-2-1:t=linear"), "{l}");
        assert!(d.contains("dblur=angle=0:radius="), "{d}");
        assert!(s.contains("bilateral=sigmaS="), "{s}");
    }
}

#[cfg(test)]
mod animation_tests {
    use super::*;
    fn s(t: f64) -> Time { Time::from_secs(t) }
    #[test]
    fn old_projects_and_four_point_strength_curves_round_trip() {
        let mut e: Effect = serde_json::from_str(r#"{"kind":"blur","amount":0.22}"#).unwrap();
        assert!(e.keys.is_empty());
        for (at, amount) in [(0.0,0.0), (1.0,0.0), (2.0,0.22), (3.0,0.22)] { e.set_key(s(at), amount, Ease::Linear); }
        for (at, expected) in [(-1.0,0.0), (0.5,0.0), (1.5,0.11), (2.5,0.22), (8.0,0.22)] { assert!((e.amount_at(s(at))-expected).abs()<1e-5); }
        assert_eq!(e, serde_json::from_str::<Effect>(&serde_json::to_string(&e).unwrap()).unwrap());
        e.set_key(s(1.0),0.0,Ease::Hold);
        assert_eq!(e.amount_at(s(1.9)),0.0);
        assert!((e.amount_at(s(2.0))-0.22).abs()<1e-5);
    }
    #[test]
    fn split_and_trim_keep_strength_on_the_same_source_frames() {
        let mut t = crate::Timeline::default();
        let id = t.append(1,"clip",s(4.0),s(6.0),s(20.0)).unwrap();
        let mut e = Effect::new("blur");
        e.set_key(s(0.0),0.0,Ease::EaseInOut);
        e.set_key(s(6.0),1.0,Ease::Linear);
        t.effects_mut(id).unwrap().push(e.clone());
        let (_, right) = t.split_at(s(2.0)).unwrap();
        for at in [0.0,0.2,1.1,3.0] { assert!((t.effects(right).unwrap()[0].amount_at(s(at))-e.amount_at(s(at+2.0))).abs()<1e-5); }
        t.trim_start(right,s(0.5)).unwrap();
        assert!((t.effects(right).unwrap()[0].amount_at(s(1.0))-e.amount_at(s(3.5))).abs()<1e-5);
        let connected = t.connect(id,s(0.0),1,"overlay",s(4.0),s(4.0),1).unwrap();
        t.effects_mut(connected).unwrap().push(e.clone());
        t.trim_connected_start(connected,s(0.5)).unwrap();
        assert!((t.effects(connected).unwrap()[0].amount_at(s(1.0))-e.amount_at(s(1.5))).abs()<1e-5);
    }
}
