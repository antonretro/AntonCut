//! Turns a Resolve timeline into a AntonCut project.
//!
//! - Video track 1 becomes the magnetic storyline. Empty stretches become
//!   black "gap" clips so every cut lands on the same frame as in Resolve.
//! - Clips on higher video tracks and on audio tracks become connected
//!   clips on the storyline clip they start over (lane = track number).
//! - Audio that sits exactly under its own video (same file, same place)
//!   is the clip's linked sound, so it is not added twice.
//! - Compound clips are opened up; on track 1 they become sections.
//! - Text titles and Fusion titles become AntonCut titles.
//!
//! Anything that can't be drawn the same is written to the [`Report`].

use crate::blob;
use crate::inspector;
use crate::{autosubs, edges, resolvefx, text};
use retrocut_core::motion::{Ease, Keyframe, Motion, Transform};
use crate::db::{Item, Kind, Sequence};
use retrocut_core::titles::{Anim, TitleLook};
use retrocut_core::{ClipId, Format, MediaItem, Project, Time};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Brought in as it is in Resolve.
    Same,
    /// Brought in, but drawn a bit differently.
    Close,
    /// Not brought in.
    Skipped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub level: Level,
    /// Timeline time in seconds, when the note is about one place.
    pub at: Option<f64>,
    pub what: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub notes: Vec<Note>,
    pub storyline_clips: usize,
    pub gaps: usize,
    pub connected: usize,
    pub linked_audio: usize,
    pub transitions: usize,
    pub titles: usize,
    pub sections: usize,
    /// Clips with a Resolve Inspector move (size, position, crop).
    pub moved: usize,
    pub offline: Vec<String>,
}

impl Report {
    fn note(&mut self, level: Level, at: Option<f64>, what: impl Into<String>) {
        self.notes.push(Note { level, at, what: what.into() });
    }

    /// Plain-text summary, with repeated notes counted once.
    pub fn text(&self) -> String {
        let mut s = format!(
            "{} storyline clips ({} black gaps), {} connected clips, {} linked sounds, {} transitions, {} titles, {} sections, {} clips moved, sized or cropped.\n",
            self.storyline_clips, self.gaps, self.connected, self.linked_audio, self.transitions, self.titles, self.sections, self.moved
        );
        if !self.offline.is_empty() {
            s += &format!("{} media files are not on this PC (relink them): e.g. {}\n", self.offline.len(), self.offline[0]);
        }
        for (level, head) in [(Level::Close, "Drawn differently"), (Level::Skipped, "Not brought in")] {
            let mut counts: BTreeMap<&str, (usize, Vec<f64>)> = BTreeMap::new();
            for n in self.notes.iter().filter(|n| n.level == level) {
                let e = counts.entry(&n.what).or_default();
                e.0 += 1;
                e.1.extend(n.at);
            }
            if counts.is_empty() {
                continue;
            }
            s += &format!("{head}:\n");
            for (what, (n, at)) in counts {
                let when: Vec<String> = at.iter().take(4).map(|t| Time::from_secs(*t).timecode()).collect();
                let more = if at.len() > 4 { ", ..." } else { "" };
                let place = if when.is_empty() { String::new() } else { format!(" (at {}{more})", when.join(", ")) };
                s += &format!("  - {what}{}{place}\n", if n > 1 { format!(" ×{n}") } else { String::new() });
            }
        }
        s
    }
}

/// Media details from the caller (usually ffprobe). `None` = offline file.
pub type Probe<'a> = &'a (dyn Fn(&Path) -> Option<MediaItem> + Sync);

/// An item placed on the flattened timeline (compound clips opened).
#[derive(Clone, Debug)]
struct Placed {
    item: Item,
    /// 1, 2, ... video tracks; -1, -2, ... audio tracks.
    track: i32,
    /// Frames from the timeline's start.
    start: f64,
    duration: f64,
    source_in: f64,
    /// Index of the compound clip it came from, when it was on track 1.
    section: Option<usize>,
    /// Inspector move (with any compound clip's around it), and notes.
    insp: inspector::Inspector,
}

impl Placed {
    fn end(&self) -> f64 {
        self.start + self.duration
    }
}

struct Ctx<'a> {
    fps: (u32, u32),
    report: Report,
    probe: Probe<'a>,
    sections: Vec<String>,
}

impl Ctx<'_> {
    /// Frames from the timeline start -> AntonCut time, exact for whole frames.
    fn t(&self, frames: f64) -> Time {
        let whole = frames.floor();
        let (num, den) = (self.fps.0 as i128, self.fps.1 as i128);
        let w = (whole as i128) * Time::PER_SEC as i128 * den / num;
        let f = ((frames - whole) * Time::PER_SEC as f64 * den as f64 / num as f64).round() as i128;
        Time((w + f) as i64)
    }
    fn secs(&self, frames: f64) -> f64 {
        self.t(frames).secs()
    }
}

/// Opens compound clips: their insides are put on the outer timeline,
/// trimmed to the part the compound clip shows.
#[allow(clippy::too_many_arguments)]
fn flatten(seq: &Sequence, out: &mut Vec<Placed>, sections: &mut Vec<String>, report: &mut Report, offset: f64, window: Option<(f64, f64)>, base_video: i32, base_audio: i32, section: Option<usize>, fps_secs: impl Fn(f64) -> f64 + Copy, frame: (u32, u32), outer: Transform) {
    let tracks = seq.video.iter().enumerate().map(|(k, t)| (base_video + k as i32, t)).chain(seq.audio.iter().enumerate().map(|(k, t)| (base_audio - k as i32, t)));
    for (track, t) in tracks {
        for item in &t.items {
            let rel = item.start - seq.start;
            let (mut s, mut e) = (rel, rel + item.duration);
            if let Some((a, b)) = window {
                s = s.max(a);
                e = e.min(b);
            }
            if e - s <= 0.0001 {
                continue;
            }
            let trim = s - rel;
            let start = offset + s - window.map_or(0.0, |w| w.0);
            let in_section = if track == 1 && base_video == 1 { section } else { None };
            let mut insp = if item.kind == Kind::Audio { inspector::Inspector::default() } else { inspector::read(&blob::effects(&item.effects), (item.media.width, item.media.height), frame) };
            insp.t = inspector::compose(&outer, &insp.t);
            for k in &mut insp.keys {
                k.1 = inspector::compose(&outer, &k.1);
            }
            if let (Some(inner), false) = (&item.compound, item.kind == Kind::Transition) {
                if inner.fps.round() != seq.fps.round() {
                    report.note(Level::Close, Some(fps_secs(start)), format!("compound clip \"{}\" has another frame rate; its inside may be off by a frame", item.name));
                }
                let w = (item.source_in + trim, item.source_in + trim + (e - s));
                let sec = if track == 1 && section.is_none() {
                    sections.push(item.name.clone());
                    Some(sections.len() - 1)
                } else {
                    in_section
                };
                // Video compound clips bring their pictures, audio ones their sound.
                if item.kind == Kind::Audio {
                    let inner_audio = Sequence { video: Vec::new(), ..(**inner).clone() };
                    flatten(&inner_audio, out, sections, report, start, Some(w), track, track, sec, fps_secs, frame, outer);
                } else {
                    let inner_video = Sequence { audio: Vec::new(), ..(**inner).clone() };
                    if insp.t.crop.iter().any(|c| *c > 0.0) {
                        report.note(Level::Close, Some(fps_secs(start)), format!("crop on compound clip \"{}\" is not drawn (only its move and size)", item.name));
                    }
                    for n in insp.skipped.iter().chain(&insp.close) {
                        report.note(Level::Skipped, Some(fps_secs(start)), format!("on compound clip \"{}\": {n}", item.name));
                    }
                    let around = Transform { crop: [0.0; 4], ..insp.t };
                    flatten(&inner_video, out, sections, report, start, Some(w), track, -1, sec, fps_secs, frame, around);
                }
                continue;
            }
            out.push(Placed { item: item.clone(), track, start, duration: e - s, source_in: item.source_in + trim, section: in_section, insp });
        }
    }
}

/// AntonCut's look for a Resolve transition name (from `PrettyType` or the
/// Fusion template), and whether it is a close match.
pub fn transition_kind(name: &str) -> (&'static str, bool) {
    let n = name.to_ascii_lowercase();
    let n = n.rsplit('/').next().unwrap_or(&n);
    let exact = |k| (k, true);
    let close = |k| (k, false);
    match n {
        "cross dissolve" | "additive dissolve" | "non-additive dissolve" | "dissolve" => exact("fade"),
        "dip to color dissolve" | "dip to black" => exact("fadeblack"),
        "dip to white" => exact("fadewhite"),
        "blur dissolve" => exact("hblur"),
        "smooth cut" => close("distance"),
        "slide" | "slide left" => close("coverleft"),
        "slide right" => close("coverright"),
        "slide up" => close("coverup"),
        "slide down" => close("coverdown"),
        "push" | "push left" => close("slideleft"),
        "push right" => close("slideright"),
        "edge wipe" | "wipe" | "band wipe" | "center wipe" => close("wipeleft"),
        "clock wipe" | "radial wipe" => close("radial"),
        "iris" | "oval iris" | "circle iris" => close("circleopen"),
        "box iris" | "square iris" => close("rectcrop"),
        "barn door" => close("horzopen"),
        "venetian blind" => close("hlslice"),
        "zoom in" | "zoom" | "crash zoom" => close("zoomin"),
        "spin" | "rotate" | "spin 3d" => close("circleopen"),
        _ if n.contains("dissolve") => close("fade"),
        _ if n.contains("slide") => close("coverleft"),
        _ if n.contains("wipe") => close("wipeleft"),
        _ if n.contains("zoom") => close("zoomin"),
        _ => close("fade"),
    }
}

/// The Fusion template a transition or title came from (`Templates/...`).
fn template(item: &Item) -> Option<String> {
    let from_fields = blob::fields(&item.fields).and_then(|f| {
        let s = String::from_utf8_lossy(&f).into_owned();
        let i = s.find("Templates/")?;
        Some(s[i..].chars().take_while(|c| !c.is_control() && *c != '"').collect::<String>())
    });
    from_fields.or_else(|| {
        let (header, _) = blob::composition(item.comp.as_deref()?)?;
        let i = header.find("TEMPLATE_ID = \"")? + "TEMPLATE_ID = \"".len();
        Some(header[i..].chars().take_while(|c| *c != '"').collect())
    })
}

fn transition_name(item: &Item) -> String {
    match template(item) {
        Some(t) => t.rsplit('/').next().unwrap_or(&t).to_string(),
        None if !item.pretty.is_empty() => item.pretty.clone(),
        None => item.name.clone(),
    }
}

/// A title worked out from a Resolve item.
struct TitleOut {
    text: String,
    look: TitleLook,
    close: Vec<String>,
}

fn font_name(font: &str, style: &str) -> String {
    let style = style.trim();
    if style.is_empty() {
        font.to_string()
    } else {
        format!("{font} {style}")
    }
}

/// A Fusion title: every Text+ tool with text in it. `fps` is the
/// timeline's rate and `first` the comp frame shown at the title's start.
fn fusion_title(item: &Item, frame: (u32, u32), fps: f64, first_frame: f64) -> Option<TitleOut> {
    let (header, lua) = blob::composition(item.comp.as_deref()?)?;
    let tools = blob::tools(&lua);
    if autosubs::is_caption(&lua) {
        return autosubs_title(&lua, &tools, frame, fps, first_frame);
    }
    let texts: Vec<&blob::Tool> = tools.iter().filter(|t| t.kind == "TextPlus" && t.text("StyledText").is_some_and(|s| !s.trim().is_empty())).collect();
    let first = *texts.first()?;
    let mut close = Vec::new();
    let template = header.find("TEMPLATE_ID = \"").map(|i| header[i + 15..].chars().take_while(|c| *c != '"').collect::<String>()).unwrap_or_default();
    let tname = template.rsplit('/').next().unwrap_or("Fusion title").to_string();
    let mut look = TitleLook::default();
    let font = first.text("Font").unwrap_or_else(|| "Open Sans".into());
    look.font = font_name(&font, &first.text("Style").unwrap_or_default());
    // Text+ Size: letter size as a share of the frame width (Fusion
    // measures sizes on the width; AntonCut on the shorter side).
    let (w, h) = (frame.0 as f32, frame.1 as f32);
    let size = first.num("Size").unwrap_or(0.08) as f32;
    look.size = size * w / w.min(h);
    if texts.len() > 1 {
        let s2 = texts[1].num("Size").unwrap_or(size as f64) as f32;
        look.sub_size = (s2 / size).clamp(0.1, 4.0);
        if texts.len() > 2 {
            close.push(format!("{tname}: more than two text lines are drawn in one size"));
        }
    }
    // Colours: element 1 is the letters, element 2 the outline/box.
    // Unset channels are Text+'s default of 1.
    let col = |t: &blob::Tool, n: u8| -> [u8; 3] {
        let c = |k: &str| (t.num(&format!("{k}{n}")).unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
        [c("Red"), c("Green"), c("Blue")]
    };
    look.fill = col(first, 1);
    if first.num("Enabled2") == Some(1.0) {
        look.outline = col(first, 2);
        // ElementShape 2 = a box behind the text (as in the lower thirds).
        if first.num("ElementShape2").is_some_and(|s| s >= 1.0) {
            look.boxed = true;
            look.outline_size = (first.num("ExtendVertical2").unwrap_or(0.1) as f32 * 2.5).clamp(0.1, 0.6);
            if first.num("Alpha2").is_some_and(|a| a < 0.99) || first.num("Round2").is_some_and(|r| r > 0.01) {
                close.push(format!("{tname}: the box behind the text is drawn square and solid"));
            }
        } else {
            look.outline_size = (first.num("Thickness2").unwrap_or(0.05) as f32 * 2.0).clamp(0.02, 0.4);
        }
    } else {
        look.outline_size = 0.0;
    }
    look.shadow = first.num("Enabled3") == Some(1.0);
    // Position: Fusion's Center is 0..1 from the bottom-left.
    let c = first.point("Center").unwrap_or([0.5, 0.5]);
    look.pos = [c[0] as f32, 1.0 - c[1] as f32];
    let hj = first.num("HorizontalLeftCenterRight").unwrap_or(0.0);
    let vj = first.num("VerticalTopCenterBottom").unwrap_or(0.0);
    let col_i = if hj < -0.5 { 0 } else if hj > 0.5 { 2 } else { 1 };
    let row = if vj < -0.5 { [7, 8, 9] } else if vj > 0.5 { [1, 2, 3] } else { [4, 5, 6] };
    look.anchor = row[col_i];
    if texts.len() > 1 {
        // Several text tools become one block, centred where they sit together.
        let ys: Vec<f64> = texts.iter().map(|t| t.point("Center").map_or(0.5, |c| c[1])).collect();
        look.pos[1] = 1.0 - (ys.iter().sum::<f64>() / ys.len() as f64) as f32;
        look.anchor = [4, 5, 6][col_i];
    }
    // A plain (not animated) Transform after the text moves and scales it.
    for t in tools.iter().filter(|t| t.kind == "Transform") {
        if let Some(c) = t.point("Center") {
            look.pos[0] += (c[0] - 0.5) as f32;
            look.pos[1] -= (c[1] - 0.5) as f32;
        }
        if let Some(s) = t.num("Size") {
            look.size *= s as f32;
        }
    }
    if tools.iter().any(|t| matches!(t.kind.as_str(), "Transform" | "Merge" | "Background" | "Rectangle" | "sRectangle" | "Shape" | "Loader" | "MediaIn" | "Text3D")) {
        close.push(format!("{tname}: shapes, moves and extra layers in the template are not drawn, only its text"));
    }
    let t = tname.to_ascii_lowercase();
    look.anim = if t.contains("slide") || t.contains("lower third") || t.contains("scroll") { Anim::SlideUp } else if t.contains("pop") || t.contains("zoom") { Anim::Pop } else if t.contains("type") { Anim::Typewriter } else { Anim::Fade };
    look.fade_out = true;
    close.push(format!("{tname}: animation is AntonCut's \"{}\", not the template's own", look.anim.name()));
    let text = texts.iter().filter_map(|t| t.text("StyledText")).map(|s| s.trim().to_string()).collect::<Vec<_>>().join("\n");
    Some(TitleOut { text, look, close })
}

/// An AutoSubs caption: its Text+ ("Template") settings, the spoken-word
/// colour and timing, and Anthony's "outline" preset for anything unset.
fn autosubs_title(lua: &str, tools: &[blob::Tool], frame: (u32, u32), fps: f64, first: f64) -> Option<TitleOut> {
    use autosubs::preset;
    let tp = autosubs::template(tools);
    let num = |k: &str| tp.and_then(|t| t.num(k));
    let text = tp.and_then(|t| t.text("Text")).or_else(|| tools.iter().find_map(|t| t.text("Text"))).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())?;
    let mut close = Vec::new();
    let mut look = TitleLook { anchor: 5, sub_size: 1.0, ..TitleLook::default() };
    look.font = match tp.and_then(|t| t.text("Font")) {
        Some(f) => font_name(&f, &tp.and_then(|t| t.text("Style")).unwrap_or_default()),
        None => preset::FONT.into(),
    };
    let (w, h) = (frame.0 as f32, frame.1 as f32);
    look.size = num("Size").unwrap_or(preset::SIZE) as f32 * w / w.min(h);
    // Unset colour channels are Text+'s default of 1.
    let col = |n: u8| -> [u8; 3] { ["Red", "Green", "Blue"].map(|k| (num(&format!("{k}{n}")).unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8) };
    look.fill = if ["Red1", "Green1", "Blue1"].iter().any(|k| num(k).is_some()) { col(1) } else { preset::FILL };
    match num("Enabled2") {
        Some(e) if e < 0.5 => look.outline_size = 0.0,
        Some(_) => {
            look.outline = col(2);
            look.outline_size = (num("Thickness2").unwrap_or(preset::THICKNESS) as f32 * 2.0).clamp(0.02, 0.4);
        }
        None => {
            look.outline = preset::OUTLINE;
            look.outline_size = (preset::THICKNESS as f32 * 2.0).clamp(0.02, 0.4);
        }
    }
    look.shadow = num("Enabled3").is_none_or(|e| e >= 0.5);
    let c = tp.and_then(|t| t.point("Center")).unwrap_or(preset::CENTER);
    look.pos = [c[0] as f32, 1.0 - c[1] as f32];
    match autosubs::highlight(lua, fps, first) {
        Some((colour, starts)) if starts.len() == text.split_whitespace().count() => {
            look.highlight = Some(colour);
            look.word_starts = starts;
        }
        _ => close.push("AutoSubs caption: the spoken-word timing isn't stored in a way AntonCut reads; drawn without the highlight".to_string()),
    }
    match autosubs::fade(lua, fps) {
        Some((secs, out)) if secs > 0.0 => {
            (look.anim, look.anim_secs, look.fade_out) = (Anim::Fade, secs, out);
        }
        Some((_, out)) => (look.anim, look.fade_out) = (Anim::None, out),
        None => (look.anim, look.anim_secs, look.fade_out) = (Anim::Fade, preset::ANIM_SECS, false),
    }
    if lua.contains("PopIn") && lua.contains("LineSizeX = Input { SourceOp") {
        close.push("AutoSubs caption: its pop-in is drawn as a fade".into());
    }
    close.push("AutoSubs caption: soft shadow drawn as AntonCut's title shadow (not compared with a Resolve render)".into());
    Some(TitleOut { text, look, close })
}

/// The Edit page's Text title ("Rich"), read exactly (see `text`).
fn text_title(item: &Item, frame: (u32, u32)) -> Option<TitleOut> {
    let t = text::read(&blob::effects(&item.effects), frame)?;
    let short = frame.0.min(frame.1).max(1) as f32;
    let mut look = TitleLook { anim: Anim::None, fade_out: false, anchor: 5, ..TitleLook::default() };
    look.font = t.font.clone();
    look.size = t.size * t.zoom / short;
    look.sub_size = t.sub_size;
    look.fill = t.fill;
    look.pos = t.pos;
    match t.stroke {
        // The stroke's width in pixels, as a share of the letter size.
        Some((c, width)) => (look.outline, look.outline_size) = (c, (width / t.size.max(1.0)).clamp(0.0, 1.0)),
        None => look.outline_size = 0.0,
    }
    look.shadow = t.shadow.is_some_and(|s| s.2 > 0.01);
    let mut close = Vec::new();
    if let Some((off, blur, strength)) = t.shadow {
        close.push(format!("Text title: drop shadow (offset {:.0}, {:.0} px, blur {blur:.0}, strength {:.0}%) drawn as AntonCut's title shadow", off[0], off[1], strength * 100.0));
    }
    if !t.other_fonts.is_empty() {
        close.push("Text title: text with several fonts is drawn in its first font".into());
    }
    if t.mixed_colours {
        close.push("Text title: words in other colours are drawn in the first colour".into());
    }
    Some(TitleOut { text: t.text, look, close })
}

/// The Edit page's Text title ("Rich"): text, font and colour from its effect.
fn text_generator(item: &Item, frame: (u32, u32)) -> Option<TitleOut> {
    let effects = blob::effects(&item.effects);
    let mut runs = Vec::new();
    let mut fonts = Vec::new();
    let mut colour = None;
    for e in &effects {
        for raw in e.raw.values() {
            let strings = blob::utf16le_strings(raw);
            // The rich text starts with a run descriptor ("baaa```"), then
            // the text runs, then the fonts used ("LEMON MILK Medium", or
            // "Open Sans Semibold" followed by its style "Regular").
            if let Some(d) = strings.iter().position(|s| s.starts_with('b') && s.len() > 1 && s.chars().skip(1).all(|c| matches!(c, 'a' | '`'))) {
                if runs.is_empty() {
                    let rest = &strings[d + 1..];
                    let n = rest.iter().enumerate().position(|(k, s)| looks_like_font(s, rest.get(k + 1))).unwrap_or(rest.len());
                    runs = rest[..n].to_vec();
                    fonts = rest[n..].to_vec();
                }
            }
            if colour.is_none() {
                colour = strings.iter().find_map(|s| {
                    let h: String = s.strip_prefix('#')?.chars().take(6).collect();
                    let v = u32::from_str_radix(&h, 16).ok().filter(|_| h.len() == 6)?;
                    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
                });
            }
        }
    }
    let text: String = runs.iter().map(|r| r.replace('\u{2028}', "\n")).collect::<Vec<_>>().join("\n").replace("\n\n", "\n").trim().to_string();
    if text.is_empty() {
        return None;
    }
    let mut look = TitleLook::default();
    if let Some(f) = fonts.first() {
        // "LEMON MILK Medium" or "Open Sans Semibold" + "Regular".
        look.font = match fonts.get(1).map(String::as_str) {
            Some("Regular") | None => f.clone(),
            Some(style) if STYLES.contains(&style) => font_name(f, style),
            _ => f.clone(),
        };
    }
    look.fill = colour.unwrap_or([255, 255, 255]);
    let (w, h) = (frame.0 as f32, frame.1 as f32);
    // The Inspector's zoom and position are put on afterwards (see `build`).
    look.size = 0.08 * h.max(w) / w.max(h);
    look.pos = [0.5, 0.5];
    look.anchor = 5;
    look.shadow = false;
    look.outline_size = 0.0;
    look.anim = Anim::None;
    look.fade_out = false;
    let mut close = vec!["Text title: size and position worked out from the Inspector; check them".to_string()];
    if fonts.iter().filter(|f| f.as_str() != "Regular").collect::<HashSet<_>>().len() > 1 {
        close.push("Text title: text with several fonts is drawn in its first font".into());
    }
    Some(TitleOut { text, look, close })
}

const STYLES: [&str; 12] = ["Regular", "Bold", "Italic", "Bold Italic", "Medium", "Light", "Black", "Semibold", "SemiBold", "ExtraBold", "Thin", "Heavy"];

/// A font name inside rich text: followed by a style word, or ending in one
/// with no sentence punctuation.
fn looks_like_font(s: &str, next: Option<&String>) -> bool {
    if next.is_some_and(|n| STYLES.contains(&n.as_str())) || STYLES.contains(&s) {
        return true;
    }
    let last = s.rsplit(' ').next().unwrap_or("");
    STYLES.contains(&last) && s.contains(' ') && !s.chars().any(|c| matches!(c, ':' | '.' | '/' | '!' | '?' | ',' | '+'))
}

/// The import result.
pub struct Imported {
    pub project: Project,
    pub report: Report,
}

/// Black picture used for empty stretches of track 1.
pub const GAP_NAME: &str = "Gap (black)";

pub fn build(name: &str, seq: &Sequence, probe: Probe, gap_still: &Path) -> Imported {
    let (_, num, den) = Format::nearest_rate(seq.fps);
    let mut ctx = Ctx { fps: (num, den), report: Report::default(), probe, sections: Vec::new() };
    let mut project = Project::default();
    project.name = name.to_string();
    project.set_fps(num, den);
    // Make the timeline's own size the first format.
    if let Some(i) = project.formats.iter().position(|f| f.width == seq.width && f.height == seq.height) {
        project.formats.swap(0, i);
    } else {
        project.formats.insert(0, Format { name: format!("Resolve {}×{}", seq.width, seq.height), width: seq.width, height: seq.height, fps_num: num, fps_den: den });
    }
    project.active_format = 0;

    let mut placed = Vec::new();
    {
        let secs = |f: f64| f / seq.fps;
        flatten(seq, &mut placed, &mut ctx.sections, &mut ctx.report, 0.0, None, 1, -1, None, secs, (seq.width, seq.height), Transform::default());
    }
    placed.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.track.cmp(&b.track)));
    let end = placed.iter().filter(|p| p.item.kind != Kind::Transition).map(|p| p.end()).fold(0.0, f64::max);

    // ---- transitions above the storyline --------------------------------
    // AntonCut has transitions only on storyline cuts, so these become the
    // same movement (zoom, fade, slide keyframes) on the items either side.
    let mut touches: HashMap<usize, Vec<edges::Touch>> = HashMap::new();
    for p in placed.iter().filter(|p| p.item.kind == Kind::Transition && p.track >= 2) {
        let name = transition_name(&p.item);
        let (edge, exact) = edges::edge_for(&name);
        let name = name.trim_end_matches(|c: char| !c.is_ascii_graphic()).to_string();
        let (s, e) = (p.start, p.end());
        let near = |f: f64| f >= s - 0.6 && f <= e + 0.6;
        let layer = |q: &Placed| q.track == p.track && matches!(q.item.kind, Kind::Video | Kind::Generator);
        let closest = |pick: &dyn Fn(&Placed) -> Option<f64>| placed.iter().enumerate().filter_map(|(i, q)| pick(q).map(|d| (i, d))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
        let out = closest(&|q| (layer(q) && near(q.end()) && q.start < s - 0.01).then(|| (q.end() - (s + e) / 2.0).abs()));
        let inc = closest(&|q| (layer(q) && near(q.start) && q.end() > e + 0.01).then(|| (q.start - (s + e) / 2.0).abs()));
        let at = Some(ctx.secs(s));
        if out.is_none() && inc.is_none() {
            ctx.report.note(Level::Skipped, at, format!("\"{name}\" on track {} with nothing next to it", p.track));
            continue;
        }
        let paired = out.is_some() && inc.is_some();
        for (i, incoming) in [(out, false), (inc, true)].into_iter().filter_map(|(i, b)| i.map(|i| (i, b))) {
            touches.entry(i).or_default().push(edges::Touch { edge, incoming, from: s, to: e, paired });
        }
        let how = if exact { "curves from its template" } else { "nearest movement AntonCut has" };
        ctx.report.note(Level::Close, at, format!("\"{name}\" on track {}: drawn as zoom / fade / move keyframes on the clips or titles either side ({how})", p.track));
    }

    // ---- media ----------------------------------------------------------
    // Sound is only played for files whose sound is on the timeline.
    let audio_paths: HashSet<String> = placed.iter().filter(|p| p.item.kind == Kind::Audio).filter_map(|p| p.item.path.clone()).collect();
    let mut paths: Vec<String> = placed.iter().filter(|p| matches!(p.item.kind, Kind::Video | Kind::Audio)).filter_map(|p| p.item.path.clone()).collect();
    paths.sort();
    paths.dedup();
    let probed: Vec<Option<MediaItem>> = probe_all(&paths, ctx.probe);
    let mut media_ids: HashMap<String, u64> = HashMap::new();
    for (path, probed) in paths.iter().zip(probed) {
        let p = PathBuf::from(path);
        let info = placed.iter().find(|x| x.item.path.as_deref() == Some(path.as_str())).map(|x| x.item.media.clone()).unwrap_or_default();
        let uses_end = placed.iter().filter(|x| x.item.path.as_deref() == Some(path.as_str())).map(|x| x.source_in + x.duration).fold(0.0, f64::max);
        let mut m = match probed {
            Some(m) => m,
            None => {
                ctx.report.offline.push(path.clone());
                let still = matches!(p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(), Some("png" | "jpg" | "jpeg" | "bmp" | "tif" | "tiff" | "webp"));
                let src_secs = match (info.frames, info.fps) {
                    (Some(n), Some(f)) if f > 0.0 => n / f,
                    _ => 0.0,
                };
                let secs = src_secs.max(ctx.secs(uses_end));
                MediaItem {
                    id: 0,
                    path: p.clone(),
                    name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    duration: if still { Time::from_secs(86_400.0) } else { Time::from_secs(secs) },
                    width: if info.width > 0 { info.width } else { seq.width },
                    height: if info.height > 0 { info.height } else { seq.height },
                    fps: info.fps.filter(|f| *f > 1.0).unwrap_or(seq.fps),
                    has_video: info.has_video || still,
                    has_audio: info.has_audio,
                    vfr: false,
                    still,
                    codec: String::new(),
                }
            }
        };
        m.has_audio = m.has_audio && audio_paths.contains(path);
        let id = project.add_media(m);
        media_ids.insert(path.clone(), id);
    }
    let gap_media = project.add_media(MediaItem {
        id: 0,
        path: gap_still.to_path_buf(),
        name: GAP_NAME.into(),
        duration: Time::from_secs(86_400.0),
        width: 16,
        height: 9,
        fps: seq.fps,
        has_video: true,
        has_audio: false,
        vfr: false,
        still: true,
        codec: "png".into(),
    });
    let lens: HashMap<u64, Time> = project.media.iter().map(|m| (m.id, m.duration)).collect();

    // ---- storyline (video track 1) --------------------------------------
    let is_picture = |p: &Placed| p.item.kind == Kind::Video && p.item.path.is_some();
    let mut story: Vec<(ClipId, f64, f64, Option<usize>)> = Vec::new(); // id, start, end, section
    let mut cursor = 0.0f64;
    let mut gaps = Vec::new();
    let v1: Vec<&Placed> = placed.iter().filter(|p| p.track == 1 && is_picture(p)).collect();
    let tl = &mut project.timeline;
    let add_gap = |tl: &mut retrocut_core::Timeline, from: f64, to: f64, ctx: &Ctx, story: &mut Vec<(ClipId, f64, f64, Option<usize>)>, gaps: &mut Vec<ClipId>| {
        let d = ctx.t(to) - ctx.t(from);
        if d > Time::ZERO {
            let id = tl.append(gap_media, GAP_NAME, Time::ZERO, d, Time::from_secs(86_400.0)).expect("gap");
            story.push((id, from, to, None));
            gaps.push(id);
        }
    };
    for p in &v1 {
        let start = p.start.round();
        let stop = p.end().round();
        if start > cursor {
            add_gap(tl, cursor, start, &ctx, &mut story, &mut gaps);
        }
        let s = start.max(cursor);
        if stop <= s {
            continue;
        }
        let id_media = media_ids[p.item.path.as_ref().unwrap()];
        let d = ctx.t(stop) - ctx.t(s);
        let src_in = ctx.t(p.source_in + (s - p.start)) - ctx.t(0.0);
        let len = lens.get(&id_media).copied().unwrap_or(Time::ZERO);
        let id = tl.append(id_media, &p.item.name, src_in.max(Time::ZERO), d, len.max(src_in + d)).expect("clip");
        if let Some(motion) = motion_of(&p.insp, p.source_in + (s - p.start), &ctx) {
            if let Some(m) = tl.motion_mut(id) {
                *m = motion;
            }
            ctx.report.moved += 1;
        }
        let (fx, notes) = resolvefx::read(&blob::effects(&p.item.effects), (seq.width, seq.height));
        if !fx.is_empty() {
            if let Some(list) = tl.effects_mut(id) {
                list.extend(fx);
            }
            for n in notes {
                ctx.report.note(Level::Close, Some(ctx.secs(p.start)), n);
            }
        }
        story.push((id, s, stop, p.section));
        cursor = stop;
    }
    if end.ceil() > cursor {
        add_gap(tl, cursor, end.ceil(), &ctx, &mut story, &mut gaps);
    }
    ctx.report.storyline_clips = story.len() - gaps.len();
    ctx.report.gaps = gaps.len();

    // Sections from compound clips on track 1.
    for (k, name) in ctx.sections.iter().enumerate() {
        let ids: Vec<ClipId> = story.iter().filter(|s| s.3 == Some(k)).map(|s| s.0).collect();
        if !ids.is_empty() && project.timeline.make_group(name, &ids).is_ok() {
            ctx.report.sections += 1;
        }
    }

    let anchor_at = |story: &[(ClipId, f64, f64, Option<usize>)], f: f64| -> (ClipId, f64) {
        let s = story.iter().find(|s| f >= s.1 && f < s.2).or(story.last()).copied().unwrap_or((0, 0.0, 0.0, None));
        (s.0, s.1)
    };

    // ---- linked sound ---------------------------------------------------
    // Audio exactly under a picture of the same file is that clip's own sound.
    let key = |p: &Placed| (p.item.path.clone().unwrap_or_default(), (p.start * 4.0).round() as i64, (p.source_in * 4.0).round() as i64);
    let pictures: HashSet<_> = placed.iter().filter(|p| is_picture(p)).map(key).collect();
    let audio_under: HashSet<_> = placed.iter().filter(|p| p.item.kind == Kind::Audio).map(key).collect();
    for p in placed.iter().filter(|p| is_picture(p)) {
        let m = project.media(media_ids[p.item.path.as_ref().unwrap()]);
        if m.is_some_and(|m| m.has_audio) && !audio_under.contains(&key(p)) {
            ctx.report.note(Level::Close, Some(ctx.secs(p.start)), "a clip's own sound plays here; in Resolve it was unlinked or muted");
        }
    }

    // ---- connected clips --------------------------------------------------
    let has_story = !story.is_empty();
    for (pi, p) in placed.iter().enumerate().filter(|(_, p)| p.track != 1 && matches!(p.item.kind, Kind::Video | Kind::Audio) && p.item.path.is_some()) {
        if p.item.kind == Kind::Audio && pictures.contains(&key(p)) {
            ctx.report.linked_audio += 1;
            continue;
        }
        if !has_story {
            break;
        }
        let (anchor, astart) = anchor_at(&story, p.start);
        let offset = ctx.t(p.start) - ctx.t(astart);
        let lane = p.track;
        let id_media = media_ids[p.item.path.as_ref().unwrap()];
        let src_in = ctx.t(p.source_in) - ctx.t(0.0);
        let d = ctx.t(p.end()) - ctx.t(p.start);
        if d <= Time::ZERO {
            continue;
        }
        if let Ok(id) = project.timeline.connect(anchor, offset, id_media, &p.item.name, src_in.max(Time::ZERO), d, lane) {
            ctx.report.connected += 1;
            if p.item.kind == Kind::Video {
                let motion = motion_of(&p.insp, p.source_in, &ctx);
                let moved = motion.is_some();
                let motion = with_edges(motion, touches.get(&pi).map_or(&[][..], |v| v.as_slice()), p.start, p.end(), &ctx);
                if let (Some(motion), Some(m)) = (motion, project.timeline.motion_mut(id)) {
                    *m = motion;
                }
                if moved {
                    ctx.report.moved += 1;
                }
                let (fx, notes) = resolvefx::read(&blob::effects(&p.item.effects), (seq.width, seq.height));
                if !fx.is_empty() {
                    if let Some(list) = project.timeline.effects_mut(id) {
                        list.extend(fx);
                    }
                    for n in notes {
                        ctx.report.note(Level::Close, Some(ctx.secs(p.start)), n);
                    }
                }
            }
        }
    }

    // ---- transitions ------------------------------------------------------
    let spans = project.timeline.spans();
    for p in placed.iter().filter(|p| p.item.kind == Kind::Transition) {
        let name = transition_name(&p.item);
        // A Fusion transition AntonCut has rebuilt from its template's nodes
        // (`fusion_fx`), or else the nearest look.
        let rebuilt = template(&p.item).filter(|t| t.contains("/Transitions/")).and_then(|t| retrocut_core::fusion_fx::kind_for_template(&t));
        let (kind, exact) = rebuilt.map_or_else(|| transition_kind(&name), |k| (k, false));
        let at = Some(ctx.secs(p.start));
        if p.track >= 2 {
            // Already turned into keyframes (see above).
            continue;
        }
        if p.track != 1 {
            // On a title's start or end it is the title's in/out animation.
            let on_title = placed.iter().any(|q| q.track == p.track && q.item.kind != Kind::Transition && ((q.start - p.start).abs() < 1.5 || (q.end() - p.end()).abs() < 1.5));
            let what = if on_title { format!("\"{name}\" on a title or clip on track {}: drawn as the title's own animation (or a cut)", p.track) } else { format!("\"{name}\" on track {} (only storyline cuts have transitions)", p.track) };
            ctx.report.note(if on_title { Level::Close } else { Level::Skipped }, at, what);
            continue;
        }
        // The cut it belongs to: a storyline edge inside the transition.
        let cut = match p.item.alignment {
            1 => p.start,
            0 => p.end(),
            _ => p.start + p.duration / 2.0,
        };
        let edge = spans.iter().zip(spans.iter().skip(1)).map(|(a, b)| (a, b, story.iter().find(|s| s.0 == a.id).map(|s| s.2).unwrap_or(0.0))).filter(|(_, _, e)| *e >= p.start - 0.5 && *e <= p.end() + 0.5).min_by(|x, y| (x.2 - cut).abs().total_cmp(&(y.2 - cut).abs()));
        let Some((a, b, e)) = edge else {
            ctx.report.note(Level::Skipped, at, format!("\"{name}\" at the very start or end of the timeline (a fade from or to black there needs a clip on the other side)"));
            continue;
        };
        let d = ctx.t(p.end()) - ctx.t(p.start);
        if project.timeline.set_transition(a.id, kind, d).is_ok() {
            ctx.report.transitions += 1;
            let gapside = gaps.contains(&a.id) || gaps.contains(&b.id);
            let centred = ((e - p.start) - (p.end() - e)).abs() <= 1.0;
            if rebuilt.is_some() {
                ctx.report.note(Level::Close, at, format!("\"{name}\" rebuilt from its Fusion template's own curves (not yet compared with a Resolve render)"));
            } else if !exact {
                ctx.report.note(Level::Close, at, format!("\"{name}\" drawn as AntonCut's \"{}\"", retrocut_core::transitions::name_of(kind)));
            } else {
                ctx.report.note(Level::Same, at, format!("\"{name}\""));
            }
            if !centred {
                ctx.report.note(Level::Close, at, "transition was not centred on its cut in Resolve; AntonCut centres it (same length)");
            }
            if gapside {
                ctx.report.note(Level::Close, at, "transition into or out of an empty stretch: blends with black");
            }
        }
    }

    // ---- titles -----------------------------------------------------------
    for (pi, p) in placed.iter().enumerate() {
        let frame = (seq.width, seq.height);
        let out = match p.item.kind {
            Kind::Generator => text_title(&p.item, frame).or_else(|| text_generator(&p.item, frame)),
            Kind::Video if p.item.path.is_none() && p.item.comp.is_some() => fusion_title(&p.item, frame, seq.fps, p.source_in),
            _ => continue,
        };
        let at = Some(ctx.secs(p.start));
        let Some(mut out) = out else {
            let what = if p.item.kind == Kind::Generator { format!("generator \"{}\" ({}) has no text AntonCut can draw", p.item.name, p.item.pretty) } else { format!("Fusion clip \"{}\" with no Text+ in it (render it from Resolve to keep it)", p.item.name) };
            ctx.report.note(Level::Skipped, at, what);
            continue;
        };
        inspect_title(&mut out.look, &p.insp.t);
        // A transition on its edge: the title is shown through it (Resolve
        // borrows frames past the cut) and moves with keyframes.
        let (mut from, mut to) = (p.start, p.end());
        if let Some(ts) = touches.get(&pi) {
            for t in ts {
                if t.incoming {
                    from = from.min(t.from);
                } else {
                    to = to.max(t.to);
                }
            }
            out.look.keys = edges::key_frames(ts)
                .into_iter()
                .map(|f| {
                    let l = edges::combined(ts, f);
                    retrocut_core::titles::TitleKey { at: (ctx.secs(f) - ctx.secs(from)) as f32, zoom: l.zoom, opacity: l.opacity, shift: l.shift }
                })
                .collect();
        }
        let d = ctx.t(to) - ctx.t(from);
        if project.timeline.add_title(ctx.t(from), d, &out.text, out.look).is_ok() {
            ctx.report.titles += 1;
            for c in out.close {
                ctx.report.note(Level::Close, at, c);
            }
        }
    }

    // ---- everything else that can't be drawn -----------------------------
    for p in &placed {
        let at = Some(ctx.secs(p.start));
        if matches!(p.item.kind, Kind::Video) && p.item.path.is_some() {
            if p.item.comp.is_some() {
                ctx.report.note(Level::Skipped, at, "Fusion effect on a clip (render it from Resolve to keep it)");
            }
            for n in &p.insp.close {
                ctx.report.note(Level::Close, at, n.clone());
            }
            for n in &p.insp.skipped {
                ctx.report.note(Level::Skipped, at, n.clone());
            }
            if p.item.graded {
                ctx.report.note(Level::Skipped, at, "may have a Color page grade (grades are not read yet)");
            }
        }
        if p.item.kind == Kind::Video && p.item.path.is_none() && p.item.comp.is_none() && p.item.compound.is_none() {
            ctx.report.note(Level::Skipped, at, format!("\"{}\" (no file and no title)", p.item.name));
        }
    }
    for (k, t) in seq.video.iter().enumerate().chain(seq.audio.iter().enumerate()) {
        if t.flags != 0 {
            ctx.report.note(Level::Close, None, format!("track {} has Resolve flags {} (it may be switched off or locked in Resolve); it is shown here", k + 1, t.flags));
        }
    }
    if let Err(e) = project.timeline.check() {
        ctx.report.note(Level::Skipped, None, format!("timeline check failed: {e}"));
    }
    Imported { project, report: ctx.report }
}



/// The Motion for a clip whose first frame shows source frame `first`
/// (keyframes are stored by source frame). `None` when nothing is moved.
fn motion_of(insp: &inspector::Inspector, first: f64, ctx: &Ctx) -> Option<Motion> {
    if insp.t.is_identity() && insp.keys.is_empty() {
        return None;
    }
    let keys = insp.keys.iter().map(|(f, t, ease)| Keyframe { at: ctx.t(f - first) - ctx.t(0.0), value: *t, ease: *ease }).collect();
    Some(Motion { base: insp.t, keys })
}

/// The Inspector's zoom and position on a title: Resolve renders the title
/// as a whole frame and zooms that around the frame's middle, then moves it.
fn inspect_title(look: &mut TitleLook, t: &Transform) {
    look.size *= t.scale;
    look.pos = [0.5 + (look.pos[0] - 0.5) * t.scale + t.pos[0], 0.5 + (look.pos[1] - 0.5) * t.scale + t.pos[1]];
}

/// A connected clip's motion with the transitions on its edges put on top:
/// a key on every frame of each transition, the clip's own move kept.
/// Between two clips on one track the fade is left out (the clip doesn't
/// run on past its cut here, so a fade would dip at the cut); the zoom or
/// slide is kept.
fn with_edges(motion: Option<Motion>, touches: &[edges::Touch], start: f64, end: f64, ctx: &Ctx) -> Option<Motion> {
    if touches.is_empty() {
        return motion;
    }
    let base = motion.unwrap_or_default();
    let mut frames: Vec<(f64, bool)> = edges::key_frames(touches).into_iter().map(|f| (f.clamp(start, end), true)).collect();
    // The clip's own keys, as timeline frames.
    let fps = ctx.fps.0 as f64 / ctx.fps.1.max(1) as f64;
    frames.extend(base.keys.iter().map(|k| (start + k.at.secs() * fps, false)));
    frames.sort_by(|a, b| a.0.total_cmp(&b.0));
    frames.dedup_by(|a, b| {
        let same = (a.0 - b.0).abs() < 1e-4;
        if same {
            b.1 |= a.1;
        }
        same
    });
    let keys: Vec<Keyframe> = frames
        .iter()
        .enumerate()
        .map(|(i, &(f, sample))| {
            let at = ctx.t(f) - ctx.t(start);
            let mut look = edges::Look::default();
            for t in touches {
                let l = t.look(f);
                look.zoom *= l.zoom;
                look.opacity *= if t.paired { 1.0 } else { l.opacity };
                look.shift = [look.shift[0] + l.shift[0], look.shift[1] + l.shift[1]];
            }
            let mut v = base.at(at.secs());
            v.scale *= look.zoom;
            v.pos = [v.pos[0] * look.zoom + look.shift[0], v.pos[1] * look.zoom + look.shift[1]];
            v.opacity *= look.opacity;
            // Between frame samples the line is straight; elsewhere the
            // clip's own curve stays.
            let next_sample = frames.get(i + 1).is_some_and(|n| n.1);
            let own = base.keys.iter().find(|k| (k.at - at).secs().abs() < 1e-3).map(|k| k.ease);
            let ease = if sample || next_sample { Ease::Linear } else { own.unwrap_or(Ease::Linear) };
            Keyframe { at, value: v, ease }
        })
        .collect();
    Some(Motion { base: base.base, keys })
}

/// Probes files in parallel (ffprobe is slow per file).
fn probe_all(paths: &[String], probe: Probe) -> Vec<Option<MediaItem>> {
    let mut out = vec![None; paths.len()];
    let workers = 8.min(paths.len().max(1));
    let chunk = paths.len().div_ceil(workers).max(1);
    std::thread::scope(|s| {
        for (slot, ps) in out.chunks_mut(chunk).zip(paths.chunks(chunk)) {
            s.spawn(move || {
                for (o, p) in slot.iter_mut().zip(ps) {
                    let path = Path::new(p);
                    *o = if path.exists() { probe(path) } else { None };
                }
            });
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shorts_caption_lands_where_resolve_puts_it() {
        // "Switch 2 Features" captions: 77 px LEMON MILK Bold, Position
        // (0.5, 0.61875 up), Inspector zoom 1.05 and Y -0.3896 of 1920.
        let mut look = TitleLook { size: 77.0 / 1080.0, pos: [0.5, 1.0 - 0.61875], ..TitleLook::default() };
        let insp = Transform { scale: 1.05, pos: [0.0, 0.3895833], ..Transform::default() };
        inspect_title(&mut look, &insp);
        assert!((look.size * 1080.0 - 80.85).abs() < 0.01, "{}", look.size * 1080.0);
        // 0.5 + (0.38125 - 0.5) × 1.05 + 0.38958 = 0.76490: about 23% up from the bottom.
        assert!((look.pos[1] - 0.764896).abs() < 1e-4, "{:?}", look.pos);
        assert_eq!(look.pos[0], 0.5);
    }

    #[test]
    fn an_autosubs_caption_keeps_its_style() {
        let lua = r#"{ Template = TextPlus { Inputs = { Center = Input { Value = { 0.5, 0.15 }, }, Text = Input { Value = "Here are three", }, Font = Input { Value = "Open Sans", }, Style = Input { Value = "Bold", }, Size = Input { Value = 0.07, }, }, }, AutoSubs = MacroOperator { } }"#;
        let out = autosubs_title(lua, &blob::tools(lua), (1080, 1920), 60.0, 0.0).unwrap();
        assert_eq!(out.text, "Here are three");
        assert_eq!(out.look.font, "Open Sans Bold");
        // Text+ Size is a share of the frame width: 0.07 of 1080 px.
        assert!((out.look.size - 0.07).abs() < 1e-6);
        assert!((out.look.pos[1] - 0.85).abs() < 1e-6);
        // Unset outline and shadow: Anthony's "outline" preset.
        assert_eq!((out.look.outline, out.look.shadow), ([0, 0, 0], true));
        assert!(out.look.highlight.is_none());
    }
}
