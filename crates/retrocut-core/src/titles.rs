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
    /// Letters appear one by one.
    Typewriter,
}

impl Anim {
    pub const ALL: [Anim; 5] = [Anim::None, Anim::Fade, Anim::Pop, Anim::SlideUp, Anim::Typewriter];
    pub fn name(self) -> &'static str {
        match self {
            Anim::None => "None",
            Anim::Fade => "Fade",
            Anim::Pop => "Pop",
            Anim::SlideUp => "Slide up",
            Anim::Typewriter => "Typewriter",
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
            boxed: false,
            pos: [0.5, 0.5],
            anchor: 5,
            anim: Anim::Fade,
            fade_out: true,
            anim_secs: 0.4,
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
}

/// Ready-made looks: (id, name, default text, look).
pub fn presets() -> Vec<(&'static str, &'static str, &'static str, TitleLook)> {
    let base = TitleLook::default();
    let accent = [255, 122, 26];
    vec![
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
            TitleLook { font: "Open Sans ExtraBold".into(), size: 0.05, outline_size: 0.1, pos: [0.5, 0.88], anchor: 2, anim: Anim::Typewriter, anim_secs: 1.0, ..base },
        ),
    ]
}

pub fn preset(id: &str) -> Option<(&'static str, TitleLook)> {
    presets().into_iter().find(|p| p.0 == id).map(|p| (p.2, p.3))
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
        self.titles.push(Title { id, anchor: span.id, offset, duration, text: text.into(), look });
        Ok(id)
    }

    pub fn remove_title(&mut self, id: TitleId) -> Result<Title, crate::EditError> {
        let i = self.titles.iter().position(|t| t.id == id).ok_or(crate::EditError::NoSuchClip(id))?;
        Ok(self.titles.remove(i))
    }

    /// Move a title so it starts at timeline time `at` (re-attaching it to
    /// the clip there).
    pub fn move_title(&mut self, id: TitleId, at: Time) -> Result<(), crate::EditError> {
        let span = self.span_at(at).or_else(|| self.spans().last().copied()).ok_or(crate::EditError::NothingThere)?;
        let t = self.titles.iter_mut().find(|t| t.id == id).ok_or(crate::EditError::NoSuchClip(id))?;
        t.anchor = span.id;
        t.offset = (at - span.start).max(Time::ZERO);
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

/// One ASS event per title, in timeline time. `font(name)` gives the name
/// the font file uses and its line height / letter size, so the export
/// matches the viewer.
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
        let mut tags = format!(
            "\\an{}\\fn{}\\fs{:.1}\\c{}\\3c{}\\bord{:.1}\\shad{:.1}",
            l.anchor.clamp(1, 9),
            font_name,
            fs,
            colour(l.fill),
            colour(l.outline),
            pad,
            if l.shadow && !l.boxed { letter * 0.05 } else { 0.0 },
        );
        match l.anim {
            Anim::SlideUp => tags += &format!("\\move({x:.0},{:.0},{x:.0},{y:.0},0,{ms})", y + letter * 1.2),
            _ => tags += &format!("\\pos({x:.0},{y:.0})"),
        }
        match l.anim {
            Anim::Fade | Anim::SlideUp => tags += &format!("\\fad({ms},{out_ms})"),
            Anim::Pop => {
                let mid = ms * 6 / 10;
                tags += &format!("\\fscx30\\fscy30\\t(0,{mid},\\fscx112\\fscy112)\\t({mid},{ms},\\fscx100\\fscy100)\\fad({},{out_ms})", ms / 3);
            }
            _ => tags += &format!("\\fad(0,{out_ms})"),
        }
        // Lines: the first at full size, the rest at `sub_size`.
        let total_chars: usize = t.text.chars().filter(|c| *c != '\n').count().max(1);
        let mut shown = 0usize;
        let mut body = String::new();
        for (i, line) in t.text.split('\n').enumerate() {
            if i > 0 {
                body += &format!("\\N{{\\fs{:.1}}}", fs * l.sub_size);
            }
            let line = clean(line);
            if l.anim == Anim::Typewriter {
                // Each letter turns visible at its moment.
                for ch in line.chars() {
                    let at = (ms as usize * shown / total_chars) as i64;
                    if at == 0 {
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
        let style = if l.boxed { "TitleBox" } else { "Title" };
        out += &format!("Dialogue: 1,{},{},{style},,0,0,0,,{{{tags}}}{body}\n", ass_time(a), ass_time(b));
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
        Anim::Pop => {
            alpha = (p * 3.0).min(1.0);
            scale = if p < 0.6 { 0.3 + (1.12 - 0.3) * p / 0.6 } else { 1.12 - 0.12 * (p - 0.6) / 0.4 };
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
    }
}
