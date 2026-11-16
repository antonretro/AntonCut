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
    #[default]
    ThreeDsPhone,
}

impl CaptionStyle {
    pub const ALL: [CaptionStyle; 20] = [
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
                boxed: true,
            },
            CaptionStyle::ThreeDsPhone => Look {
                font: "Open Sans SemiCondensed ExtraBold",
                size: 0.04861112,
                fill: [255, 255, 255],
                outline: [0, 0, 0],
                outline_size: 0.036,
                highlight: [255, 255, 255],
                shadow: true,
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
    pub boxed: bool,
}

impl Look {
    /// Text renderers size a font by its full line height; this turns the
    /// letter size (`size`) into that.
    pub fn line_height(&self) -> f32 {
        if self.font == "Open Sans" { 1.362 } else { 1.16 }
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
        CaptionRules { min_words: 3, max_words: 6, max_chars: 22, break_pause: 0.7, hold_gap: 3.0, tail: 0.5, cut_lead: 0.6 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionOptions {
    /// Draw captions in the viewer and burn them into exports.
    pub show: bool,
    pub style: CaptionStyle,
    pub rules: CaptionRules,
}

impl Default for CaptionOptions {
    fn default() -> Self {
        CaptionOptions { show: true, style: CaptionStyle::default(), rules: CaptionRules::default() }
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
    /// Where it came from: the media file and the word's place in its transcript.
    pub media: MediaId,
    pub index: usize,
}

/// One caption on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub start: Time,
    pub end: Time,
    pub words: Vec<Spoken>,
}

impl Line {
    pub fn text(&self) -> String {
        self.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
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
    let mut place = |media: MediaId, source_in: Time, start: Time, end: Time| {
        let Some(words) = project.transcripts.get(&media) else { return };
        let (a, b) = (start.secs().max(0.0), end.secs().min(total));
        for (index, w) in words.iter().enumerate() {
            let at = start.secs() + (w.start - source_in).secs();
            if at >= a - 1e-6 && at < b {
                let end = (at + (w.end - w.start).secs().max(0.0)).min(b);
                out.push(Spoken { text: w.text.clone(), start: at, end, cut: None, media, index });
            }
        }
    };
    let spans = tl.spans();
    for s in &spans {
        let c = &tl.clips[s.index];
        place(c.media, c.source_in, s.start, s.end);
    }
    for c in &tl.connected {
        if let Some(start) = tl.connected_start(c) {
            place(c.media, c.source_in, start, start + c.duration);
        }
    }
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    (out, spans.iter().map(|s| (s.start.secs(), s.end.secs())).collect())
}

/// The caption lines for the project as it is now.
pub fn lines(project: &Project) -> Vec<Line> {
    let (words, cuts) = spoken(project);
    let f = project.format();
    build(words, &cuts, (f.fps_num.max(1), f.fps_den.max(1)), &project.captions.rules)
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
        w.cut = cuts.iter().position(|c| w.start >= c.0 - 1e-6 && w.start < c.1);
        if let Some(prev) = cur.last() {
            let brk = w.cut != prev.cut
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
            if wa.cut != wb.cut || wb.start - wa.end >= s.break_pause || ends_with(&wa.text, ".?!,;:") || chars(b, Some(wa)) > s.max_chars {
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

/// Turn words into caption lines. `cuts` are the footage clips as (start,
/// end) seconds; a new line starts at every cut. Edges are snapped to frames.
pub fn build(words: Vec<Spoken>, cuts: &[(f64, f64)], fps: (u32, u32), s: &CaptionRules) -> Vec<Line> {
    struct Cap {
        words: Vec<Spoken>,
        start: f64,
        speech_end: f64,
        finish: f64,
        cut: Option<usize>,
    }
    let mut caps: Vec<Cap> = group_words(words, cuts, s)
        .into_iter()
        .map(|g| Cap { start: g[0].start, speech_end: g[g.len() - 1].end, finish: 0.0, cut: g[0].cut, words: g })
        .collect();
    for i in 0..caps.len() {
        let clip = caps[i].cut.map(|k| cuts[k]);
        // The first line of a clip starts with the clip when speech is close to the cut.
        if let Some(clip) = clip {
            if (i == 0 || caps[i - 1].cut != caps[i].cut) && caps[i].start - clip.0 <= s.cut_lead {
                caps[i].start = clip.0;
            }
        }
        let limit = clip.map_or(f64::INFINITY, |c| c.1);
        let next = caps.get(i + 1).map(|n| n.start).filter(|n| *n < limit);
        let end = caps[i].speech_end;
        caps[i].finish = match next {
            Some(n) if n - end <= s.hold_gap => n,
            Some(_) => end + s.tail,
            None if limit - end <= s.hold_gap => limit,
            None => (end + s.tail).min(limit),
        };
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
    let one_run = line.words.iter().enumerate().all(|(i, w)| w.media == first.media && w.index == lo + i);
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
pub fn ass(lines: &[Line], style: CaptionStyle, size: (u32, u32), from: Time) -> String {
    let look = style.look();
    let (w, h) = (size.0 as f32, size.1 as f32);
    let letter = look.size * w;
    let (border, outline, shadow) = if look.boxed {
        (3, letter * look.outline_size, 0.0)
    } else {
        (1, letter * look.outline_size, if look.shadow { letter * 0.04 } else { 0.0 })
    };
    let mut out = format!(
        "[Script Info]
ScriptType: v4.00+
PlayResX: {}
PlayResY: {}
ScaledBorderAndShadow: yes
WrapStyle: 2

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Cap,{},{:.1},{fill},{fill},{},&H80000000&,-1,0,0,0,100,100,0,0,{border},{outline:.1},{shadow:.1},5,0,0,0,1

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
    let pos = format!("{{\\pos({:.0},{:.0})}}", w / 2.0, h * (1.0 - style.height_from_bottom()));
    let shift = from.secs();
    for line in lines {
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
", ass_time(a), ass_time(b), text.join(" "));
        }
    }
    out
}

/// The script to burn into a render of this project: captions (when shown)
/// and titles, in timeline time. `None` when there is nothing to draw.
/// `font(name)` gives a title font's file name and line height / letter size.
pub fn script(project: &Project, size: (u32, u32), font: &dyn Fn(&str) -> (String, f32)) -> Option<String> {
    let lines = lines(project);
    let caps = if project.captions.show && !lines.is_empty() { ass(&lines, project.captions.style, size, Time::ZERO) } else { ass(&[], project.captions.style, size, Time::ZERO) };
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
            out.push(Spoken { text: word.into(), start: t, end: t + 0.25, cut: None, media: 1, index });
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
        assert_eq!(words.iter().map(|w| (w.text.as_str(), w.start)).collect::<Vec<_>>(), [("four", 0.5), ("six", 2.5)]);
        assert_eq!(cuts, [(0.0, 3.5)]);
        assert_eq!(words[0].index, 2);
        // 1.7 s apart, so each word is its own line.
        assert_eq!(lines(&p).len(), 2);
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
        let spoken = |i: usize, t: &str| Spoken { text: t.into(), start: 0.0, end: 0.0, cut: None, media: 1, index: i };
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

    #[test]
    fn burned_in_captions_highlight_one_word_at_a_time() {
        let lines = build(say("one two three"), &[], (60, 1), &CaptionRules::default());
        let script = ass(&lines, CaptionStyle::Outline, (1920, 1080), Time::ZERO);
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
        let later = ass(&lines, CaptionStyle::Outline, (1920, 1080), Time::from_secs(0.5));
        assert_eq!(later.lines().filter(|l| l.starts_with("Dialogue")).count(), 2);
    }
}
