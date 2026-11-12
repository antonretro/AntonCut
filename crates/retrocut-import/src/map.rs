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
use retrocut_core::motion::{Keyframe, Motion, Transform};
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

/// A Fusion title: every Text+ tool with text in it.
fn fusion_title(item: &Item, frame: (u32, u32)) -> Option<TitleOut> {
    let (header, lua) = blob::composition(item.comp.as_deref()?)?;
    let tools = blob::tools(&lua);
    let texts: Vec<&blob::Tool> = tools.iter().filter(|t| t.kind == "TextPlus" && t.text("StyledText").is_some_and(|s| !s.trim().is_empty())).collect();
    let first = *texts.first()?;
    let mut close = Vec::new();
    let template = header.find("TEMPLATE_ID = \"").map(|i| header[i + 15..].chars().take_while(|c| *c != '"').collect::<String>()).unwrap_or_default();
    let tname = template.rsplit('/').next().unwrap_or("Fusion title").to_string();
    let mut look = TitleLook::default();
    let font = first.text("Font").unwrap_or_else(|| "Open Sans".into());
    look.font = font_name(&font, &first.text("Style").unwrap_or_default());
    // Text+ Size: letter size as a share of the frame height (worked out
    // from how wide his lower thirds must be to fit the frame).
    let (w, h) = (frame.0 as f32, frame.1 as f32);
    let size = first.num("Size").unwrap_or(0.08) as f32;
    look.size = size * h / w.min(h);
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
    for p in placed.iter().filter(|p| p.track != 1 && matches!(p.item.kind, Kind::Video | Kind::Audio) && p.item.path.is_some()) {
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
            if let (Kind::Video, Some(motion)) = (p.item.kind, motion_of(&p.insp, p.source_in, &ctx)) {
                if let Some(m) = project.timeline.motion_mut(id) {
                    *m = motion;
                }
                ctx.report.moved += 1;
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
    for p in placed.iter() {
        let frame = (seq.width, seq.height);
        let out = match p.item.kind {
            Kind::Generator => text_generator(&p.item, frame),
            Kind::Video if p.item.path.is_none() && p.item.comp.is_some() => fusion_title(&p.item, frame),
            _ => continue,
        };
        let at = Some(ctx.secs(p.start));
        let Some(mut out) = out else {
            let what = if p.item.kind == Kind::Generator { format!("generator \"{}\" ({}) has no text AntonCut can draw", p.item.name, p.item.pretty) } else { format!("Fusion clip \"{}\" with no Text+ in it (render it from Resolve to keep it)", p.item.name) };
            ctx.report.note(Level::Skipped, at, what);
            continue;
        };
        // The Inspector zooms the rendered title around the frame's middle.
        let t = &p.insp.t;
        out.look.size *= t.scale;
        out.look.pos = [0.5 + (out.look.pos[0] - 0.5) * t.scale + t.pos[0], 0.5 + (out.look.pos[1] - 0.5) * t.scale + t.pos[1]];
        let d = ctx.t(p.end()) - ctx.t(p.start);
        if project.timeline.add_title(ctx.t(p.start), d, &out.text, out.look).is_ok() {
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
