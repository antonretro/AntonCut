//! AI editing made visible: the AI button in the top bar, its panel, and
//! the glow and ghost cursor that replay each AI change in the window.
//!
//! The AI tools (`AntonCut --mcp`, see `mcp.rs`) tell the window which AI
//! is connected, what it is working on and, with each change, a short
//! label. The change itself is already one undo step (`instances.rs`); this
//! only draws it: a ghost cursor glides to where the change is, a title
//! types itself in, a new clip slides into place, a cut flashes where it
//! lands. Each takes under a second and never holds up editing. Preferences:
//! AI edit effects Full, Subtle or Off.

use crate::inspector_ui::Tab;
use crate::tracks::{Spots, Track};
use crate::theme::{BG0, BG1, DIM, LINE, TEXT, WINDOW};
use crate::{App, Page};
use eframe::egui::{self, Align2, Color32, FontId, Id, LayerId, Mesh, Order, Pos2, Rect, Shape, Stroke, Vec2};
use retrocut_core::{ClipId, Effect, Grade, Motion, Project, Sound, Time, TitleId, TransitionId};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long the cursor takes to reach the change, and the change to play.
const TRAVEL: f32 = 0.35;
const ACT: f32 = 0.5;
const SLIDER_STEP: f32 = 0.6;
const SETTLE: f32 = 0.3;
/// An AI not heard from for this long is no longer shown as connected.
const FORGET: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum InspectItem {
    Clip(ClipId),
    Title(TitleId),
    Transition(TransitionId),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SliderMove {
    pub row_label: String,
    pub occurrence: usize,
    pub from_frac: f32,
    pub to_frac: f32,
    pub value_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct InspectorEdit {
    pub item: InspectItem,
    pub tab: Tab,
    pub section: Option<(&'static str, &'static str)>,
    pub track: Option<Track>,
    pub start: Option<Time>,
    pub end: Option<Time>,
    pub sliders: Vec<SliderMove>,
}

#[derive(Clone)]
struct InspectorSpots {
    panel: Rect,
    rows: Vec<(String, Rect, Rect)>,
}

pub(crate) fn begin_inspector_frame(ctx: &egui::Context, panel: Rect) {
    ctx.data_mut(|d| {
        d.insert_temp(Id::new("ai-inspector-spots"), InspectorSpots { panel, rows: Vec::new() });
    });
}

pub(crate) fn record_inspector_row(ctx: &egui::Context, label: &str, row: Rect, track: Rect) {
    ctx.data_mut(|d| {
        let mut spots = d.get_temp::<InspectorSpots>(Id::new("ai-inspector-spots")).unwrap_or(InspectorSpots {
            panel: Rect::NOTHING,
            rows: Vec::new(),
        });
        spots.rows.push((label.to_string(), row, track));
        d.insert_temp(Id::new("ai-inspector-spots"), spots);
    });
}

/// Where on the timeline a change happened.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    /// A new or rewritten title: it types itself in.
    Title { start: Time, end: Time, text: String },
    /// A new clip: it slides into place.
    Clip { track: Track, start: Time, end: Time, name: String },
    /// A cut: it flashes where it lands.
    Cut { at: Time },
    /// A clip or title that was already there and was changed (a fade, its
    /// sound, moved): it lights up where it is. `track` None is the title row.
    Changed { track: Option<Track>, start: Time, end: Time },
    /// Inspector property or slider edits: open Inspector, switch tab/section, animate sliders.
    Inspector(InspectorEdit),
    /// Something without a place of its own (a look, the mix, the script).
    Whole,
}

struct Anim {
    label: String,
    /// Its own glow colours (a script's), else the connected AI's.
    cols: Option<(Color32, Color32)>,
    target: Target,
    start: Option<Instant>,
    /// The timeline glides from one scroll to the other first, when the
    /// change is out of sight, as a person editing would scroll to it.
    scroll: Option<(f32, f32)>,
}

impl Target {
    /// When on the timeline it is, if it has a place.
    fn time(&self) -> Option<Time> {
        match self {
            Target::Title { start, .. } | Target::Clip { start, .. } | Target::Changed { start, .. } => Some(*start),
            Target::Cut { at } => Some(*at),
            Target::Inspector(edit) => edit.start,
            Target::Whole => None,
        }
    }
}

/// The two colours of an AI's glow, by its name.
pub(crate) fn colours(name: &str) -> (Color32, Color32) {
    let n = name.to_lowercase();
    if n.contains("claude") {
        // Warm: amber into coral pink.
        (Color32::from_rgb(255, 176, 72), Color32::from_rgb(236, 72, 118))
    } else if n.contains("chatgpt") || n.contains("openai") || n.contains("codex") || n.contains("gpt") {
        // Fresh: teal into lime.
        (Color32::from_rgb(16, 190, 220), Color32::from_rgb(120, 236, 110))
    } else {
        // The default AI look: blue into violet.
        (Color32::from_rgb(64, 132, 255), Color32::from_rgb(190, 90, 255))
    }
}

/// The glow of a script run from the Scripts tab: the app's accent into white,
/// so it reads as AntonCut's own, not an AI's.
pub(crate) fn script_colours() -> (Color32, Color32) {
    let a = crate::theme::accent();
    (a, mix(a, Color32::WHITE, 0.55, 1.0))
}

/// The name to show for an AI client ("claude-code" -> "Claude").
pub(crate) fn display_name(client: &str) -> String {
    let n = client.to_lowercase();
    if n.contains("claude") {
        "Claude".into()
    } else if n.contains("codex") || n.contains("chatgpt") || n.contains("openai") {
        "ChatGPT".into()
    } else if n.contains("gemini") {
        "Gemini".into()
    } else if client.trim().is_empty() {
        "AI".into()
    } else {
        client.trim().to_string()
    }
}

fn lin_frac(v: f32, min: f32, max: f32) -> f32 {
    ((v - min) / (max - min).max(1e-6)).clamp(0.0, 1.0)
}

fn log_frac(v: f32, min: f32, max: f32) -> f32 {
    let v = v.max(min);
    ((v.ln() - min.ln()) / (max.ln() - min.ln()).max(1e-6)).clamp(0.0, 1.0)
}

fn fx_sliders(old: &[Effect], new: &[Effect]) -> Vec<SliderMove> {
    let mut sliders = Vec::new();
    for (i, nfx) in new.iter().enumerate() {
        let ofx = old.get(i).filter(|o| o.kind == nfx.kind);
        if ofx.is_some_and(|o| o == nfx) {
            continue;
        }
        if retrocut_core::effects::has_amount(&nfx.kind) {
            let label = if nfx.is_shadow() { "Opacity" } else { "Amount" };
            let occurrence = new[..i]
                .iter()
                .filter(|e| retrocut_core::effects::has_amount(&e.kind) && e.is_shadow() == nfx.is_shadow())
                .count();
            if ofx.map(|o| &o.keys) != Some(&nfx.keys) && !nfx.keys.is_empty() {
                let key = ofx
                    .and_then(|o| nfx.keys.iter().find(|k| !o.keys.contains(k)))
                    .or_else(|| nfx.keys.last())
                    .unwrap();
                let from = ofx.map_or(0.0, |o| o.amount_at(key.at)).clamp(0.0, 1.0);
                let to = key.amount.clamp(0.0, 1.0);
                sliders.push(SliderMove {
                    row_label: label.into(),
                    occurrence,
                    from_frac: from,
                    to_frac: to,
                    value_text: format!("{} \u{E1EC} {:.0}%", nfx.name(), to * 100.0),
                });
            } else if ofx.is_none_or(|o| (o.amount - nfx.amount).abs() > 1e-4) {
                let from = ofx.map_or(0.0, |o| o.amount).clamp(0.0, 1.0);
                let to = nfx.amount.clamp(0.0, 1.0);
                sliders.push(SliderMove {
                    row_label: label.into(),
                    occurrence,
                    from_frac: from,
                    to_frac: to,
                    value_text: format!("{} {:.0}% → {:.0}%", nfx.name(), from * 100.0, to * 100.0),
                });
            }
        }
        for d in retrocut_core::effects::dials(&nfx.kind) {
            let old_v = ofx.map_or(d.usual, |o| o.dial(d.key));
            let new_v = nfx.dial(d.key);
            if (old_v - new_v).abs() > 1e-3 {
                let occurrence = new[..i]
                    .iter()
                    .filter(|e| retrocut_core::effects::dials(&e.kind).iter().any(|x| x.label == d.label))
                    .count();
                sliders.push(SliderMove {
                    row_label: d.label.into(),
                    occurrence,
                    from_frac: lin_frac(old_v, d.min, d.max),
                    to_frac: lin_frac(new_v, d.min, d.max),
                    value_text: format!("{} {:.1}{}", d.label, new_v, d.suffix),
                });
            }
        }
        if sliders.len() >= 3 {
            break;
        }
    }
    sliders.truncate(3);
    sliders
}

fn motion_edit(item: InspectItem, track: Track, start: Time, end: Time, old: &Motion, new: &Motion) -> InspectorEdit {
    let (ov, nv) = if new.keys != old.keys && !new.keys.is_empty() {
        let key = new.keys.iter().find(|k| !old.keys.contains(k)).or_else(|| new.keys.last()).unwrap();
        (old.at(key.at.secs()), key.value)
    } else {
        (old.at(0.0), new.at(0.0))
    };
    let mut sliders = Vec::new();
    let transform_changed = (ov.scale - nv.scale).abs() > 1e-4
        || (ov.stretch - nv.stretch).abs() > 1e-4
        || (ov.rotation - nv.rotation).abs() > 1e-3
        || (ov.pos[0] - nv.pos[0]).abs() > 1e-4
        || (ov.pos[1] - nv.pos[1]).abs() > 1e-4;
    let section = if transform_changed {
        if (ov.scale - nv.scale).abs() > 1e-4 {
            sliders.push(SliderMove {
                row_label: "Size".into(),
                occurrence: 0,
                from_frac: log_frac(ov.scale * 100.0, 2.0, 300.0),
                to_frac: log_frac(nv.scale * 100.0, 2.0, 300.0),
                value_text: format!("Size {:.0}% → {:.0}%", ov.scale * 100.0, nv.scale * 100.0),
            });
        }
        if (ov.stretch - nv.stretch).abs() > 1e-4 {
            sliders.push(SliderMove {
                row_label: "Stretch".into(),
                occurrence: 0,
                from_frac: log_frac(ov.stretch * 100.0, 25.0, 400.0),
                to_frac: log_frac(nv.stretch * 100.0, 25.0, 400.0),
                value_text: format!("Stretch {:.0}% → {:.0}%", ov.stretch * 100.0, nv.stretch * 100.0),
            });
        }
        if (ov.rotation - nv.rotation).abs() > 1e-3 {
            sliders.push(SliderMove {
                row_label: "Turn".into(),
                occurrence: 0,
                from_frac: lin_frac(ov.rotation, -180.0, 180.0),
                to_frac: lin_frac(nv.rotation, -180.0, 180.0),
                value_text: format!("Turn {:.0}°", nv.rotation),
            });
        }
        if (ov.pos[0] - nv.pos[0]).abs() > 1e-4 || (ov.pos[1] - nv.pos[1]).abs() > 1e-4 {
            sliders.push(SliderMove {
                row_label: "Position".into(),
                occurrence: 0,
                from_frac: lin_frac(ov.pos[0], -0.5, 0.5),
                to_frac: lin_frac(nv.pos[0], -0.5, 0.5),
                value_text: format!("Position ({:.0}%, {:.0}%)", nv.pos[0] * 100.0, nv.pos[1] * 100.0),
            });
        }
        ("inspector-video", "Transform")
    } else if (ov.opacity - nv.opacity).abs() > 1e-4 {
        sliders.push(SliderMove {
            row_label: "Opacity".into(),
            occurrence: 0,
            from_frac: ov.opacity.clamp(0.0, 1.0),
            to_frac: nv.opacity.clamp(0.0, 1.0),
            value_text: format!("Opacity {:.0}% → {:.0}%", ov.opacity * 100.0, nv.opacity * 100.0),
        });
        ("inspector-video", "Opacity")
    } else if ov.crop != nv.crop {
        for (label, side) in [("Left", 0), ("Right", 2), ("Top", 1), ("Bottom", 3)] {
            if (ov.crop[side] - nv.crop[side]).abs() > 1e-4 {
                sliders.push(SliderMove {
                    row_label: label.into(),
                    occurrence: 0,
                    from_frac: lin_frac(ov.crop[side], 0.0, 0.45),
                    to_frac: lin_frac(nv.crop[side], 0.0, 0.45),
                    value_text: format!("{label} {:.0}%", nv.crop[side] * 100.0),
                });
            }
        }
        ("inspector-video", "Crop")
    } else {
        ("inspector-video", "Transform")
    };
    sliders.truncate(3);
    InspectorEdit { item, tab: Tab::Video, section: Some(section), track: Some(track), start: Some(start), end: Some(end), sliders }
}

fn grade_edit(item: InspectItem, track: Track, start: Time, end: Time, old: &Grade, new: &Grade) -> InspectorEdit {
    let mut light = Vec::new();
    for (label, ov, nv, min, max, pct_mode) in [
        ("Exposure", old.exposure, new.exposure, -2.0f32, 2.0f32, false),
        ("Contrast", old.contrast, new.contrast, -1.0, 1.0, true),
        ("Saturation", old.saturation, new.saturation, -1.0, 1.0, true),
        ("Temperature", old.temperature, new.temperature, -1.0, 1.0, true),
        ("Tint", old.tint, new.tint, -1.0, 1.0, true),
    ] {
        if (ov - nv).abs() > 1e-4 {
            let value_text = if pct_mode {
                format!("{label} {:+.0}%", nv * 100.0)
            } else {
                format!("{label} {nv:+.2}")
            };
            light.push(SliderMove {
                row_label: label.into(),
                occurrence: 0,
                from_frac: lin_frac(ov, min, max),
                to_frac: lin_frac(nv, min, max),
                value_text,
            });
        }
    }
    if !light.is_empty() {
        light.truncate(3);
        return InspectorEdit { item, tab: Tab::Colour, section: Some(("inspector-colour", "Light and colour")), track: Some(track), start: Some(start), end: Some(end), sliders: light };
    }
    let mut retro = Vec::new();
    for (label, ov, nv) in [
        ("Scanlines", old.scanlines, new.scanlines),
        ("Vignette", old.vignette, new.vignette),
        ("Grain", old.grain, new.grain),
    ] {
        if (ov - nv).abs() > 1e-4 {
            retro.push(SliderMove {
                row_label: label.into(),
                occurrence: 0,
                from_frac: ov.clamp(0.0, 1.0),
                to_frac: nv.clamp(0.0, 1.0),
                value_text: format!("{label} {:.0}%", nv * 100.0),
            });
        }
    }
    retro.truncate(3);
    InspectorEdit { item, tab: Tab::Colour, section: Some(("inspector-colour", "Looks and retro")), track: Some(track), start: Some(start), end: Some(end), sliders: retro }
}

fn sound_edit(item: InspectItem, track: Track, start: Time, end: Time, duration: Time, old: &Sound, new: &Sound) -> InspectorEdit {
    if (old.gain_db - new.gain_db).abs() > 1e-3 || old.mute != new.mute {
        let sliders = if (old.gain_db - new.gain_db).abs() > 1e-3 {
            vec![SliderMove {
                row_label: "Volume".into(),
                occurrence: 0,
                from_frac: lin_frac(old.gain_db, -60.0, 12.0),
                to_frac: lin_frac(new.gain_db, -60.0, 12.0),
                value_text: format!("Volume {:+.1} dB", new.gain_db),
            }]
        } else {
            Vec::new()
        };
        return InspectorEdit { item, tab: Tab::Audio, section: Some(("inspector-audio", "Volume")), track: Some(track), start: Some(start), end: Some(end), sliders };
    }
    let half = (duration.secs() as f32 / 2.0).max(0.1);
    let mut fades = Vec::new();
    for (label, ov, nv) in [("Fade in", old.fade_in, new.fade_in), ("Fade out", old.fade_out, new.fade_out)] {
        if (ov - nv).abs() > 1e-3 {
            fades.push(SliderMove {
                row_label: label.into(),
                occurrence: 0,
                from_frac: lin_frac(ov, 0.0, half),
                to_frac: lin_frac(nv, 0.0, half),
                value_text: format!("{label} {nv:.2} s"),
            });
        }
    }
    if !fades.is_empty() {
        return InspectorEdit { item, tab: Tab::Audio, section: Some(("inspector-audio", "Fades")), track: Some(track), start: Some(start), end: Some(end), sliders: fades };
    }
    let mut clean = Vec::new();
    for (label, ov, nv, min, max, pct_mode) in [
        ("Noise removal", old.denoise, new.denoise, 0.0f32, 1.0f32, true),
        ("Bass", old.bass, new.bass, -12.0, 12.0, false),
        ("Treble", old.treble, new.treble, -12.0, 12.0, false),
    ] {
        if (ov - nv).abs() > 1e-3 {
            let value_text = if pct_mode {
                format!("{label} {:.0}%", nv * 100.0)
            } else {
                format!("{label} {nv:+.1} dB")
            };
            clean.push(SliderMove { row_label: label.into(), occurrence: 0, from_frac: lin_frac(ov, min, max), to_frac: lin_frac(nv, min, max), value_text });
        }
    }
    if !clean.is_empty() || old.voice != new.voice {
        clean.truncate(3);
        return InspectorEdit { item, tab: Tab::Audio, section: Some(("inspector-audio", "Voice and clean-up")), track: Some(track), start: Some(start), end: Some(end), sliders: clean };
    }
    let section = if old.duck != new.duck { ("inspector-audio", "Ducking") } else { ("inspector-audio", "Volume") };
    InspectorEdit { item, tab: Tab::Audio, section: Some(section), track: Some(track), start: Some(start), end: Some(end), sliders: Vec::new() }
}

fn clip_inspector_edit(
    after: &Project,
    id: ClipId,
    track: Track,
    start: Time,
    end: Time,
    duration: Time,
    old_media: u64,
    new_media: u64,
    old_fx: &[Effect],
    new_fx: &[Effect],
    old_motion: &Motion,
    new_motion: &Motion,
    old_grade: &Grade,
    new_grade: &Grade,
    old_sound: &Sound,
    new_sound: &Sound,
) -> Option<InspectorEdit> {
    let item = InspectItem::Clip(id);
    if old_fx != new_fx {
        let sliders = fx_sliders(old_fx, new_fx);
        return Some(InspectorEdit { item, tab: Tab::Effects, section: Some(("inspector-fx", "Effects")), track: Some(track), start: Some(start), end: Some(end), sliders });
    }
    if old_motion != new_motion {
        return Some(motion_edit(item, track, start, end, old_motion, new_motion));
    }
    if old_grade != new_grade {
        return Some(grade_edit(item, track, start, end, old_grade, new_grade));
    }
    if old_sound != new_sound {
        return Some(sound_edit(item, track, start, end, duration, old_sound, new_sound));
    }
    if old_media != new_media && after.media(new_media).is_some_and(|m| m.name.contains("— stabilized")) {
        return Some(InspectorEdit { item, tab: Tab::Effects, section: None, track: Some(track), start: Some(start), end: Some(end), sliders: Vec::new() });
    }
    None
}

fn detect_inspector_edits(before: &Project, after: &Project) -> Vec<Target> {
    let (b, a) = (&before.timeline, &after.timeline);
    let mut out = Vec::new();
    for s in &a.spans() {
        let clip = &a.clips[s.index];
        let Some(old) = b.clips.iter().find(|o| o.id == clip.id) else { continue };
        if let Some(edit) = clip_inspector_edit(
            after, clip.id, Track::V1, s.start, s.end, clip.duration,
            old.media, clip.media, &old.effects, &clip.effects,
            &old.motion, &clip.motion, &old.grade, &clip.grade, &old.sound, &clip.sound,
        ) {
            out.push(Target::Inspector(edit));
        }
    }
    for c in &a.connected {
        let Some(old) = b.connected.iter().find(|o| o.id == c.id) else { continue };
        let Some(start) = a.connected_start(c) else { continue };
        if let Some(edit) = clip_inspector_edit(
            after, c.id, Track::from_lane(c.lane), start, start + c.duration, c.duration,
            old.media, c.media, &old.effects, &c.effects,
            &old.motion, &c.motion, &old.grade, &c.grade, &old.sound, &c.sound,
        ) {
            out.push(Target::Inspector(edit));
        }
    }
    for t in &a.titles {
        let Some(old) = b.titles.iter().find(|o| o.id == t.id) else { continue };
        if old.text == t.text && old.look != t.look {
            if let Some(start) = a.title_start(t) {
                let mut sliders = Vec::new();
                if (old.look.size - t.look.size).abs() > 1e-4 {
                    sliders.push(SliderMove {
                        row_label: "Size".into(),
                        occurrence: 0,
                        from_frac: lin_frac(old.look.size, 0.02, 0.30),
                        to_frac: lin_frac(t.look.size, 0.02, 0.30),
                        value_text: format!("Size {:.1}%", t.look.size * 100.0),
                    });
                }
                if (old.look.shadow_dark - t.look.shadow_dark).abs() > 1e-4 {
                    sliders.push(SliderMove {
                        row_label: "Opacity".into(),
                        occurrence: 0,
                        from_frac: old.look.shadow_dark.clamp(0.0, 1.0),
                        to_frac: t.look.shadow_dark.clamp(0.0, 1.0),
                        value_text: format!("Opacity {:.0}%", t.look.shadow_dark * 100.0),
                    });
                }
                if (old.look.shadow_size - t.look.shadow_size).abs() > 1e-4 {
                    sliders.push(SliderMove {
                        row_label: "Distance".into(),
                        occurrence: 0,
                        from_frac: lin_frac(old.look.shadow_size, 0.0, 4.0),
                        to_frac: lin_frac(t.look.shadow_size, 0.0, 4.0),
                        value_text: format!("Distance {:.0}%", t.look.shadow_size * 100.0),
                    });
                }
                sliders.truncate(3);
                out.push(Target::Inspector(InspectorEdit {
                    item: InspectItem::Title(t.id),
                    tab: Tab::Text,
                    section: Some(("inspector-text", "Style")),
                    track: None,
                    start: Some(start),
                    end: Some(start + t.duration),
                    sliders,
                }));
            }
        }
    }
    for tr in &a.transitions {
        let Some(old) = b.transitions.iter().find(|o| o.id == tr.id) else { continue };
        if old != tr {
            let mut sliders = Vec::new();
            if old.duration != tr.duration {
                sliders.push(SliderMove {
                    row_label: "Length".into(),
                    occurrence: 0,
                    from_frac: lin_frac(old.duration.secs() as f32, 0.1, 4.0),
                    to_frac: lin_frac(tr.duration.secs() as f32, 0.1, 4.0),
                    value_text: format!("Length {:.2} s", tr.duration.secs()),
                });
            }
            let section = if old.kind != tr.kind && sliders.is_empty() {
                ("inspector-transition", "Look")
            } else {
                ("inspector-transition", "Length and sound")
            };
            out.push(Target::Inspector(InspectorEdit {
                item: InspectItem::Transition(tr.id),
                tab: Tab::Transition,
                section: Some(section),
                track: None,
                start: None,
                end: None,
                sliders,
            }));
        }
    }
    out
}

/// What changed between two versions of a project, as places to show.
/// The most telling change first: a title, a cut, a new clip.
pub(crate) fn what_changed(before: &Project, after: &Project) -> Vec<Target> {
    let (b, a) = (&before.timeline, &after.timeline);
    let mut out = Vec::new();
    for t in &a.titles {
        let old = b.titles.iter().find(|o| o.id == t.id);
        if old.is_none_or(|o| o.text != t.text) {
            if let Some(start) = a.title_start(t) {
                out.push(Target::Title { start, end: start + t.duration, text: t.text.lines().next().unwrap_or("").to_string() });
            }
        }
    }
    let old_ids: Vec<u64> = b.clips.iter().map(|c| c.id).collect();
    let spans = a.spans();
    for s in &spans {
        if old_ids.contains(&s.id) {
            continue;
        }
        let clip = &a.clips[s.index];
        // A new clip right after one of the same footage that was there
        // before: that is a cut, not a new clip.
        let split = s.index > 0 && {
            let prev = &a.clips[s.index - 1];
            old_ids.contains(&prev.id) && prev.media == clip.media
        };
        out.push(if split { Target::Cut { at: s.start } } else { Target::Clip { track: Track::V1, start: s.start, end: s.end, name: clip.name.clone() } });
    }
    for c in &a.connected {
        if b.connected.iter().any(|o| o.id == c.id) {
            continue;
        }
        if let Some(start) = a.connected_start(c) {
            out.push(Target::Clip { track: Track::from_lane(c.lane), start, end: start + c.duration, name: c.name.clone() });
        }
    }
    if out.is_empty() {
        out.extend(detect_inspector_edits(before, after));
    }
    if out.is_empty() && before != after {
        out.push(Target::Whole);
    }
    out
}

/// Everything a script changed, in timeline order: what [`what_changed`]
/// finds, plus clips and titles that were already there and were changed
/// in place (a fade, their sound, moved or trimmed). A clip that only slid
/// along because something was put in before it doesn't count.
pub(crate) fn script_changes(before: &Project, after: &Project) -> Vec<Target> {
    let (b, a) = (&before.timeline, &after.timeline);
    let mut out: Vec<Target> = what_changed(before, after).into_iter().filter(|t| *t != Target::Whole).collect();
    let has_inspector_for = |list: &[Target], track: Option<Track>, start: Time| {
        list.iter().any(|t| matches!(t, Target::Inspector(e) if e.track == track && e.start == Some(start)))
    };
    let cuts: Vec<Time> = out.iter().filter_map(|t| if let Target::Cut { at } = t { Some(*at) } else { None }).collect();
    for s in &a.spans() {
        let clip = &a.clips[s.index];
        // The piece before a cut is shorter now: the cut already shows it.
        if cuts.contains(&s.end) || has_inspector_for(&out, Some(Track::V1), s.start) {
            continue;
        }
        if b.clips.iter().any(|o| o.id == clip.id && o != clip) {
            out.push(Target::Changed { track: Some(Track::V1), start: s.start, end: s.end });
        }
    }
    for c in &a.connected {
        let Some(old) = b.connected.iter().find(|o| o.id == c.id) else { continue };
        let (Some(start), old_start) = (a.connected_start(c), b.connected_start(old)) else { continue };
        let tr = Track::from_lane(c.lane);
        if (old != c || old_start != Some(start)) && !has_inspector_for(&out, Some(tr), start) {
            out.push(Target::Changed { track: Some(tr), start, end: start + c.duration });
        }
    }
    for t in &a.titles {
        let Some(old) = b.titles.iter().find(|o| o.id == t.id) else { continue };
        let (Some(start), old_start) = (a.title_start(t), b.title_start(old)) else { continue };
        // A new text types itself in already (what_changed).
        if old.text == t.text && (old != t || old_start != Some(start)) && !has_inspector_for(&out, None, start) {
            out.push(Target::Changed { track: None, start, end: start + t.duration });
        }
    }
    out.sort_by_key(|t| t.time().map_or(i64::MAX, |t| t.0));
    out.dedup();
    if out.is_empty() && before != after {
        out.push(Target::Whole);
    }
    out
}

/// The AI side of a window: who is connected, what it is doing, and the
/// changes still to be shown.
#[derive(Default)]
pub(crate) struct AiFx {
    /// The connected AI's name and when it was last heard from.
    pub name: Option<(String, Instant)>,
    /// What it is working on, while a tool runs.
    pub busy: Option<(String, Instant)>,
    /// When "Let me edit" was pressed: a job that started before then no
    /// longer holds the window.
    pub let_me_edit: Option<Instant>,
    queue: VecDeque<Anim>,
    cursor: Option<Pos2>,
    trail: VecDeque<(Pos2, Instant)>,
    pub panel_open: bool,
    /// The AI changes made in this window, newest first: (undo name, label, when).
    pub recent: Vec<(String, String, Instant)>,
    /// What the last Connect button did.
    connect_note: Option<String>,
    connect_rx: Option<std::sync::mpsc::Receiver<String>>,
}

impl AiFx {
    pub fn connected(&self) -> Option<&str> {
        self.name.as_ref().filter(|(_, at)| at.elapsed() < FORGET).map(|(n, _)| n.as_str())
    }

    pub fn heard(&mut self, client: &str) {
        self.name = Some((display_name(client), Instant::now()));
    }

    pub fn gone(&mut self) {
        self.name = None;
        self.busy = None;
    }

    /// A change came in: show it (if effects are on) and list it.
    pub fn changed(&mut self, what: &str, label: &str, targets: Vec<Target>, show: bool) {
        let label = if label.is_empty() { what.to_string() } else { label.to_string() };
        self.recent.insert(0, (what.to_string(), label.clone(), Instant::now()));
        self.recent.truncate(8);
        self.busy = None;
        if show {
            let target = targets.into_iter().next().unwrap_or(Target::Whole);
            // Never more than a few behind: a burst of edits plays quickly.
            while self.queue.len() >= 3 {
                self.queue.pop_front();
            }
            self.queue.push_back(Anim { label, cols: None, target, start: None, scroll: None });
        }
    }

    /// A script ran: replay what it did, change by change, in the script
    /// colours, with the cursor naming the script. Not listed as an AI change.
    pub fn script_ran(&mut self, name: &str, targets: Vec<Target>, show: bool) {
        if !show {
            return;
        }
        let cols = script_colours();
        // A long script shows its first changes; the status line lists the rest.
        const MOST: usize = 6;
        let n = targets.len().min(MOST);
        self.queue.clear();
        for (i, target) in targets.into_iter().take(MOST).enumerate() {
            let label = if n > 1 { format!("{name}  {}/{n}", i + 1) } else { name.to_string() };
            self.queue.push_back(Anim { label, cols: Some(cols), target, start: None, scroll: None });
        }
    }

    fn animating(&self) -> bool {
        !self.queue.is_empty() || !self.trail.is_empty()
    }
}

/// How strong the effects are: 1 full, 0.45 subtle, 0 off.
fn strength(setting: u8) -> f32 {
    match setting {
        0 => 1.0,
        1 => 0.45,
        _ => 0.0,
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn mix(a: Color32, b: Color32, t: f32, alpha: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// Points round a rounded rectangle, close enough together that colour
/// can change along a long straight edge, with their outward directions
/// and distance along the edge.
fn outline(rect: Rect, r: f32) -> Vec<(Pos2, Vec2, f32)> {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let corners = [
        (Pos2::new(rect.right() - r, rect.top() + r), -90.0f32),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), 90.0),
        (Pos2::new(rect.left() + r, rect.top() + r), 180.0),
    ];
    let mut corner_pts = Vec::new();
    for (c, from) in corners {
        for i in 0..=8 {
            let ang = (from + i as f32 * 11.25).to_radians();
            let n = Vec2::new(ang.cos(), ang.sin());
            corner_pts.push((c + n * r, n));
        }
    }
    // Straight edges filled in every few points.
    let mut pts: Vec<(Pos2, Vec2)> = Vec::new();
    for (i, &(p, n)) in corner_pts.iter().enumerate() {
        if let Some(&(q, m)) = pts.last() {
            let gap = (p - q).length();
            let steps = (gap / 6.0) as usize;
            for k in 1..steps {
                let f = k as f32 / steps as f32;
                pts.push((q + (p - q) * f, (m + (n - m) * f).normalized()));
            }
        }
        pts.push((p, n));
        let _ = i;
    }
    let first = pts[0];
    let last = *pts.last().unwrap();
    let steps = ((first.0 - last.0).length() / 6.0) as usize;
    for k in 1..steps {
        let f = k as f32 / steps as f32;
        pts.push((last.0 + (first.0 - last.0) * f, (last.1 + (first.1 - last.1) * f).normalized()));
    }
    let mut out = Vec::with_capacity(pts.len());
    let mut along = 0.0;
    for (i, &(p, n)) in pts.iter().enumerate() {
        if i > 0 {
            along += (p - pts[i - 1].0).length();
        }
        out.push((p, n, along));
    }
    out
}

/// Light added to what is underneath (not painted over it), so the glow
/// brightens the editor like real light.
fn light(c: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied((c.r() as f32 * k) as u8, (c.g() as f32 * k) as u8, (c.b() as f32 * k) as u8, 0)
}

/// A band round the outline from `inner` to `outer` (distances outward),
/// coloured at each point by `inside` and `outside`.
fn band(painter: &egui::Painter, pts: &[(Pos2, Vec2, f32)], inner: f32, outer: f32, inside: impl Fn(f32) -> Color32, outside: impl Fn(f32) -> Color32) {
    let mut mesh = Mesh::default();
    for &(p, n, along) in pts.iter().chain(pts.first()) {
        let i = mesh.vertices.len() as u32;
        mesh.colored_vertex(p + n * inner, inside(along));
        mesh.colored_vertex(p + n * outer, outside(along));
        if i >= 2 {
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// A soft, living glow round `rect`: the two colours flow round it, a
/// bright spark runs along the edge, and the halo breathes in and out.
pub(crate) fn glow(painter: &egui::Painter, rect: Rect, rounding: f32, (a, b): (Color32, Color32), time: f64, power: f32) {
    if power <= 0.0 {
        return;
    }
    let pts = outline(rect, rounding);
    let Some(&(_, _, total)) = pts.last() else { return };
    let total = total.max(1.0);
    let breathe = 0.5 + 0.5 * (time * 2.6).sin() as f32;
    let reach = 10.0 + 9.0 * breathe;
    let head = (time * 0.45).fract() as f32 * total;
    // The colour at a point: the two colours chase each other round, with
    // a white-hot spark where the head is.
    let colour = |along: f32| -> (Color32, f32) {
        let phase = (along / total) as f64 * std::f64::consts::TAU * 1.5 - time * 1.8;
        let t = 0.5 + 0.5 * phase.sin() as f32;
        let mut d = (along - head).abs();
        d = d.min(total - d);
        let spark = (-(d / 38.0).powi(2)).exp();
        (mix(mix(a, b, t, 1.0), Color32::WHITE, spark * 0.65, 1.0), spark)
    };
    // A wide faint bloom, then a breathing halo, both fading to nothing.
    band(painter, &pts, 0.0, reach * 2.2, |s| light(colour(s).0, 0.22 * power), |_| Color32::TRANSPARENT);
    let halo = 0.8 * power * (0.6 + 0.4 * breathe);
    band(painter, &pts, 0.0, reach, |s| { let (c, sp) = colour(s); light(c, halo * (1.0 + 0.6 * sp)) }, |_| Color32::TRANSPARENT);
    // A little light spills inwards.
    band(painter, &pts, -4.0, 0.0, |_| Color32::TRANSPARENT, |s| light(colour(s).0, 0.35 * power));
    // The bright edge itself.
    band(painter, &pts, -0.8, 0.9, |s| { let (c, sp) = colour(s); mix(c, c, 0.0, power * (0.75 + 0.25 * sp)) }, |s| { let (c, sp) = colour(s); mix(c, c, 0.0, power * (0.75 + 0.25 * sp)) });
}

/// A soft round light, brightest in the middle.
fn soft_disc(painter: &egui::Painter, at: Pos2, r: f32, c: Color32, k: f32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(at, light(c, k));
    for i in 0..=24 {
        let ang = i as f32 / 24.0 * std::f32::consts::TAU;
        mesh.colored_vertex(at + Vec2::new(ang.cos(), ang.sin()) * r, Color32::TRANSPARENT);
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// The ghost cursor: a glowing arrow with a label beside it.
fn cursor(painter: &egui::Painter, at: Pos2, label: &str, (a, b): (Color32, Color32), time: f64, power: f32) {
    let pulse = 0.5 + 0.5 * (time * 3.5).sin() as f32;
    let k = power.max(0.35);
    soft_disc(painter, at + Vec2::new(4.0, 7.0), 26.0 + 8.0 * pulse, mix(a, b, pulse, 1.0), 0.55 * k);
    soft_disc(painter, at + Vec2::new(4.0, 7.0), 11.0, Color32::WHITE, 0.25 * k);
    let arrow = [Vec2::new(0.0, 0.0), Vec2::new(0.0, 15.0), Vec2::new(4.0, 11.5), Vec2::new(7.0, 17.5), Vec2::new(9.0, 16.5), Vec2::new(6.2, 10.8), Vec2::new(11.0, 10.8)];
    let pts: Vec<Pos2> = arrow.iter().map(|v| at + *v).collect();
    painter.add(Shape::convex_polygon(pts.clone(), Color32::WHITE, Stroke::NONE));
    painter.add(Shape::closed_line(pts, Stroke::new(1.2_f32, a)));
    if !label.is_empty() {
        let galley = painter.layout_no_wrap(label.to_string(), FontId::proportional(11.5), Color32::WHITE);
        let size = galley.size() + Vec2::new(16.0, 6.0);
        let mut pill = Rect::from_min_size(at + Vec2::new(16.0, 12.0), size);
        let clip = painter.clip_rect().shrink(4.0);
        if pill.right() > clip.right() {
            pill = Rect::from_min_size(Pos2::new((at.x - size.x - 8.0).max(clip.left()), pill.top()), size);
        }
        if pill.bottom() > clip.bottom() {
            pill = pill.translate(Vec2::new(0.0, clip.bottom() - pill.bottom()));
        }
        painter.rect_filled(pill, 6.0, Color32::from_rgb(30, 30, 34));
        painter.rect_stroke(pill, 6.0, Stroke::new(1.0_f32, mix(a, b, 0.5, 0.9)), egui::StrokeKind::Inside);
        painter.galley(pill.min + Vec2::new(8.0, 3.0), galley, Color32::WHITE);
    }
}

/// A four-pointed star: the AI mark.
fn sparkle(painter: &egui::Painter, at: Pos2, r: f32, colour: Color32) {
    let pts: Vec<Pos2> = (0..8)
        .map(|i| {
            let ang = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
            let len = if i % 2 == 0 { r } else { r * 0.3 };
            at + Vec2::new(ang.cos(), ang.sin()) * len
        })
        .collect();
    // Not convex: drawn as four triangles round the middle.
    for i in 0..8 {
        painter.add(Shape::convex_polygon(vec![at, pts[i], pts[(i + 1) % 8]], colour, Stroke::NONE));
    }
}

fn find_slider_spot(spots: Option<&InspectorSpots>, label: &str, occ: usize) -> Option<(Rect, Rect)> {
    let spots = spots?;
    let mut seen = 0usize;
    let mut first = None;
    for (l, row, track) in &spots.rows {
        if l == label {
            if first.is_none() {
                first = Some((*row, *track));
            }
            if seen == occ {
                return Some((*row, *track));
            }
            seen += 1;
        }
    }
    first
}

/// Where a target is on screen, from where the timeline was drawn.
fn place(spots: &Spots, target: &Target) -> Option<Rect> {
    let x = |t: Time| spots.origin_x + t.secs() as f32 * spots.pps;
    let rect = match target {
        Target::Title { start, end, .. } => Rect::from_x_y_ranges(x(*start)..=x(*end).max(x(*start) + 24.0), spots.title_row.y_range()),
        Target::Clip { track, start, end, .. } | Target::Changed { track: Some(track), start, end } => {
            let (top, h) = spots.layout.span(*track, spots.rows_top)?;
            Rect::from_x_y_ranges(x(*start)..=x(*end).max(x(*start) + 24.0), (top + 2.0)..=(top + h - 2.0))
        }
        Target::Changed { track: None, start, end } => Rect::from_x_y_ranges(x(*start)..=x(*end).max(x(*start) + 24.0), spots.title_row.y_range()),
        Target::Cut { at } => Rect::from_x_y_ranges(x(*at) - 1.0..=x(*at) + 1.0, spots.rows_view.y_range()),
        Target::Inspector(edit) => match (edit.track, edit.start, edit.end) {
            (Some(track), Some(start), Some(end)) => {
                let (top, h) = spots.layout.span(track, spots.rows_top)?;
                Rect::from_x_y_ranges(x(start)..=x(end).max(x(start) + 24.0), (top + 2.0)..=(top + h - 2.0))
            }
            (None, Some(start), Some(end)) => Rect::from_x_y_ranges(x(start)..=x(end).max(x(start) + 24.0), spots.title_row.y_range()),
            _ => spots.rows_view,
        },
        Target::Whole => spots.rows_view,
    };
    // Off to the side of what is shown: point at the nearest edge.
    let view = spots.rows_view.union(spots.title_row);
    Some(if rect.intersects(view) { rect.intersect(view.expand(4.0)) } else { Rect::from_center_size(view.clamp(rect.center()), Vec2::splat(20.0)) })
}

impl App {
    /// Every frame: draw the AI's changes over the editor.
    /// While the AI changes the project, a note says what it is doing and holds
    /// off editing, so nothing done by hand at the same moment is lost. Reads
    /// and quick jobs don't show it. "Let me edit" lets go: the AI's change is
    /// then refused (the project changed under it) and nothing is overwritten.
    fn ai_editing_note(&mut self, ctx: &egui::Context) {
        let ai = &self.inst.ai;
        let Some((label, at)) = ai.busy.clone() else { return };
        let reading = ["Reading", "Looking", "Checking"].iter().any(|w| label.starts_with(w));
        let stale = at.elapsed() > Duration::from_secs(120) || ai.let_me_edit.is_some_and(|t| t >= at);
        if reading || stale || at.elapsed() < Duration::from_millis(400) {
            if !stale && !reading {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        }
        let who = ai.connected().unwrap_or("The AI").to_string();
        let modal = egui::Modal::new(egui::Id::new("ai-is-editing")).backdrop_color(Color32::from_black_alpha(90)).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(egui::RichText::new(format!("{who} is editing")).strong().color(Color32::WHITE));
            });
            ui.add_space(4.0);
            ui.label(egui::RichText::new(&label).color(TEXT));
            ui.label(egui::RichText::new(format!("{:.0} s. Editing is paused so nothing you do gets overwritten; it lands as one Undo step.", at.elapsed().as_secs_f32())).small().color(DIM));
            ui.add_space(6.0);
            ui.button("Let me edit").on_hover_text("Stop waiting. If you change something now, the AI's change is refused instead of overwriting yours").clicked()
        });
        if modal.inner {
            self.inst.ai.let_me_edit = Some(Instant::now());
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    pub(crate) fn ai_paint(&mut self, ctx: &egui::Context) {
        self.ai_editing_note(ctx);
        if let Some(rx) = &self.inst.ai.connect_rx {
            if let Ok(note) = rx.try_recv() {
                self.inst.ai.connect_note = Some(note);
                self.inst.ai.connect_rx = None;
            }
        }
        let power = strength(self.x.settings.ai_effects);
        if power == 0.0 {
            self.inst.ai.queue.clear();
            self.inst.ai.trail.clear();
            return;
        }
        if !self.inst.ai.animating() {
            self.inst.ai.cursor = None;
            return;
        }
        if self.page == Page::Edit && !ctx.input(|i| i.pointer.primary_down()) {
            let focus = self.inst.ai.queue.front().and_then(|front| {
                if front.start.is_none() {
                    if let Target::Inspector(ref edit) = front.target {
                        return Some((edit.item.clone(), edit.tab, edit.section));
                    }
                }
                None
            });
            if let Some((item, tab, section)) = focus {
                self.focus_inspector_for(ctx, item, tab, section);
            }
        }
        let ai = &mut self.inst.ai;
        let spots: Option<Spots> = ctx.data(|d| d.get_temp(Id::new("timeline-spots")));
        let insp_spots: Option<InspectorSpots> = ctx.data(|d| d.get_temp(Id::new("ai-inspector-spots")));
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("ai-fx")));
        let time = ctx.input(|i| i.time);
        let now = Instant::now();
        let cols = ai.queue.front().and_then(|a| a.cols).unwrap_or_else(|| colours(ai.connected().unwrap_or("")));
        ai.trail.retain(|(_, at)| at.elapsed() < Duration::from_millis(450));
        for (p, at) in &ai.trail {
            let age = at.elapsed().as_secs_f32() / 0.45;
            soft_disc(&painter, *p + Vec2::new(4.0, 7.0), 14.0 * (1.0 - age) + 3.0, mix(cols.0, cols.1, age, 1.0), 0.6 * (1.0 - age) * power);
        }
        // A burst of changes: play the waiting ones faster.
        let speed = if ai.queue.len() > 1 { 1.8 } else { 1.0 };
        let Some(anim) = ai.queue.front_mut() else {
            ctx.request_repaint();
            return;
        };
        let (Some(spots), false) = (spots, self.page != Page::Edit) else {
            // The timeline isn't on screen: the change is listed, not drawn.
            ai.queue.pop_front();
            ctx.request_repaint();
            return;
        };
        if anim.start.is_none() {
            anim.start = Some(now);
            let width = self.s.view_width;
            if let (Some(t), true) = (anim.target.time(), width > 50.0) {
                let x = t.secs() as f32 * spots.pps - self.tracks.scroll_x;
                if !(width * 0.05..=width * 0.85).contains(&x) {
                    anim.scroll = Some((self.tracks.scroll_x, (t.secs() as f32 * spots.pps - width * 0.3).max(0.0)));
                }
            }
        }
        let start = anim.start.unwrap_or(now);
        if let Some((a, b)) = anim.scroll {
            let k = ease(start.elapsed().as_secs_f32() * speed / TRAVEL);
            if k < 1.0 || self.tracks.scroll_x != b {
                self.s.scroll_to = Some(a + (b - a) * k);
            }
        }
        let Some(rect) = place(&spots, &anim.target) else {
            ai.queue.pop_front();
            return;
        };
        // The change and its glow stay inside the timeline; the cursor and its
        // label may go over the edge.
        let inside = painter.with_clip_rect(spots.rows_view.union(spots.title_row).expand(40.0));
        let t = start.elapsed().as_secs_f32() * speed;
        let act_dur = match &anim.target {
            Target::Inspector(edit) if !edit.sliders.is_empty() => SLIDER_STEP * edit.sliders.len() as f32,
            _ => ACT,
        };
        let act = ((t - TRAVEL) / act_dur).clamp(0.0, 1.0);
        let fade = 1.0 - ((t - TRAVEL - act_dur) / SETTLE).clamp(0.0, 1.0);

        let mut cursor_label = anim.label.clone();
        let (at, active_slider) = if let Target::Inspector(edit) = &anim.target {
            let panel_pos = insp_spots
                .as_ref()
                .filter(|s| s.panel != Rect::NOTHING)
                .map_or(rect.center(), |s| s.panel.center_top() + Vec2::new(0.0, 120.0));
            if edit.sliders.is_empty() {
                let from = ai.cursor.unwrap_or(panel_pos + Vec2::new(-50.0, -35.0));
                let at = from + (panel_pos - from) * ease(t / TRAVEL);
                (at, None)
            } else {
                let elapsed_act = (t - TRAVEL).clamp(0.0, act_dur);
                let idx = ((elapsed_act / SLIDER_STEP).floor() as usize).min(edit.sliders.len() - 1);
                let sub_t = ((elapsed_act - idx as f32 * SLIDER_STEP) / SLIDER_STEP).clamp(0.0, 1.0);
                let slider = &edit.sliders[idx];
                if !slider.value_text.is_empty() && t >= TRAVEL {
                    cursor_label = format!("{} · {}", anim.label, slider.value_text);
                }
                if let Some((row_rect, track_rect)) = find_slider_spot(insp_spots.as_ref(), &slider.row_label, slider.occurrence) {
                    let x0 = track_rect.left() + track_rect.width() * slider.from_frac.clamp(0.0, 1.0);
                    let x1 = track_rect.left() + track_rect.width() * slider.to_frac.clamp(0.0, 1.0);
                    let y = track_rect.center().y;
                    let start_pt = Pos2::new(x0, y);
                    let at = if t < TRAVEL {
                        let from = ai.cursor.unwrap_or(start_pt + Vec2::new(-56.0, -36.0));
                        from + (start_pt - from) * ease(t / TRAVEL)
                    } else {
                        Pos2::new(x0 + (x1 - x0) * ease(sub_t), y)
                    };
                    (at, Some((row_rect, track_rect, at.x)))
                } else {
                    let from = ai.cursor.unwrap_or(panel_pos + Vec2::new(-50.0, -35.0));
                    let at = from + (panel_pos - from) * ease(t / TRAVEL);
                    (at, None)
                }
            }
        } else {
            let from = ai.cursor.unwrap_or(rect.center() + Vec2::new(-60.0, -50.0));
            let goal = match &anim.target {
                Target::Cut { .. } => Pos2::new(rect.center().x, spots.rows_view.top() + 12.0),
                _ => rect.left_center() + Vec2::new(8.0, 0.0),
            };
            let travel = ease(t / TRAVEL);
            (from + (goal - from) * travel, None)
        };

        if t < TRAVEL || active_slider.is_some() {
            ai.trail.push_back((at, now));
        }
        // Until it is done, the finished title or clip isn't shown yet.
        if t < TRAVEL {
            match &anim.target {
                Target::Title { .. } => {
                    inside.rect_filled(rect, 4.0, BG1);
                }
                Target::Clip { .. } => {
                    inside.rect_filled(rect, 4.0, BG0);
                }
                _ => {}
            }
        }
        if t >= TRAVEL {
            match &anim.target {
                Target::Title { text, .. } => {
                    // Covers the title already drawn, then reveals it as it types.
                    let shown = ((text.chars().count() as f32) * ease(act)).round() as usize;
                    if act < 1.0 {
                        inside.rect_filled(rect, 4.0, BG1);
                        let grown = Rect::from_min_size(rect.min, Vec2::new(rect.width() * ease(act).max(0.05), rect.height()));
                        inside.rect_filled(grown, 4.0, Color32::from_rgb(74, 31, 51));
                        let typed: String = text.chars().take(shown).collect();
                        inside.text(grown.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, format!("{typed}|"), FontId::proportional(11.0), Color32::WHITE);
                    }
                    glow(&inside, rect, 4.0, cols, time, power * fade);
                }
                Target::Clip { name, .. } => {
                    if act < 1.0 {
                        // Slides in from the right of the rows.
                        let off = (spots.rows_view.right() - rect.left()).max(80.0) * (1.0 - ease(act));
                        inside.rect_filled(rect, 4.0, BG0);
                        let moving = rect.translate(Vec2::new(off, 0.0));
                        inside.rect_filled(moving, 4.0, Color32::from_rgb(29, 53, 80));
                        inside.text(moving.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(11.0), Color32::from_rgb(181, 212, 244));
                        glow(&inside, moving, 4.0, cols, time, power);
                    } else {
                        glow(&inside, rect, 4.0, cols, time, power * fade);
                    }
                }
                Target::Cut { .. } => {
                    // Two quick flashes, then fades.
                    let flash = if act < 1.0 { (0.5 + 0.5 * (act * std::f32::consts::TAU * 2.0).cos()).max(0.2) } else { fade };
                    let line = Rect::from_center_size(rect.center(), Vec2::new(2.0, rect.height()));
                    inside.rect_filled(line, 1.0, mix(cols.0, Color32::WHITE, 0.4, flash));
                    glow(&inside, line.expand2(Vec2::new(1.0, 0.0)), 1.0, cols, time, power * flash);
                }
                Target::Changed { .. } => {
                    // Lights up in place: a wash of light that fades as the glow settles.
                    let wash = if act < 1.0 { 0.5 * (act * std::f32::consts::PI).sin() } else { 0.0 };
                    inside.rect_filled(rect, 4.0, light(mix(cols.0, cols.1, 0.5, 1.0), wash * power));
                    glow(&inside, rect, 4.0, cols, time, power * fade);
                }
                Target::Inspector(edit) => {
                    if edit.start.is_some() {
                        glow(&inside, rect, 4.0, cols, time, power * fade * 0.45);
                    }
                    if let Some(insp) = insp_spots.as_ref().filter(|s| s.panel != Rect::NOTHING) {
                        glow(&painter, insp.panel.shrink(2.0), 4.0, cols, time, power * fade * 0.55);
                    }
                    if let Some((row_rect, track_rect, cur_x)) = active_slider {
                        let y = track_rect.center().y;
                        glow(&painter, row_rect.expand(2.0), 4.0, cols, time, power * fade * 0.7);
                        let fill_rect = Rect::from_min_max(
                            Pos2::new(track_rect.left(), y - 2.0),
                            Pos2::new(cur_x.max(track_rect.left() + 2.0), y + 2.0),
                        );
                        painter.rect_filled(fill_rect, 2.0, mix(cols.0, cols.1, 0.5, 0.9 * power * fade));
                        let knob = Pos2::new(cur_x, y);
                        soft_disc(&painter, knob, 12.0, cols.0, 0.75 * power * fade);
                        painter.circle_filled(knob, 5.0, Color32::WHITE);
                        painter.circle_stroke(knob, 5.0, Stroke::new(1.5_f32, cols.0));
                    }
                }
                Target::Whole => glow(&inside, rect, 6.0, cols, time, power * fade * act.max(0.3)),
            }
        }
        cursor(&painter, at, &cursor_label, cols, time, power);
        ai.cursor = Some(at);
        if t >= TRAVEL + act_dur + SETTLE {
            ai.queue.pop_front();
        }
        ctx.request_repaint();
    }

    /// The AI button in the top bar: who is connected, glowing while it works.
    pub(crate) fn ai_button(&mut self, ui: &mut egui::Ui) {
        let ai = &self.inst.ai;
        let who = ai.connected().map(str::to_string);
        let busy = ai.busy.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(120)).map(|(l, _)| l.clone());
        let text = format!("     {}", who.clone().unwrap_or_else(|| "AI".into()));
        let colour = if who.is_some() { Color32::WHITE } else { DIM };
        let button = egui::Button::new(egui::RichText::new(text).size(12.0).color(colour)).fill(if who.is_some() { Color32::from_rgb(30, 30, 34) } else { Color32::TRANSPARENT });
        let tip = match (&who, &busy) {
            (Some(w), Some(b)) => format!("{w} is working: {b}"),
            (Some(w), None) => format!("{w} is connected to AntonCut. Click for the AI panel."),
            _ => "No AI connected. Click for the AI panel: AI tools and connecting Claude or ChatGPT.".into(),
        };
        let r = ui.add(button).on_hover_text(tip);
        let tint = who.as_deref().map_or(DIM, |w| colours(w).0);
        sparkle(ui.painter(), r.rect.left_center() + Vec2::new(11.0, 0.0), 5.5, tint);
        if r.clicked() {
            self.inst.ai.panel_open = !self.inst.ai.panel_open;
        }
        let power = strength(self.x.settings.ai_effects).max(if who.is_some() { 0.3 } else { 0.0 });
        if let Some(w) = &who {
            let time = ui.input(|i| i.time);
            // A slow shimmer while connected; it breathes while the AI works.
            let breathe = if busy.is_some() { 0.6 + 0.4 * (time * 4.5).sin() as f32 } else { 0.6 };
            // Drawn above the top bar, so the bar's edge and the buttons
            // beside it don't cut the glow off.
            let above = ui.ctx().layer_painter(LayerId::new(Order::Middle, Id::new("ai-button-glow")));
            glow(&above, r.rect.shrink(1.0), 5.0, colours(w), time, power * breathe);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }
        if self.inst.ai.panel_open {
            self.ai_panel(ui.ctx(), r.rect);
        }
    }

    /// The AI panel: connection, effects, the AI tools and recent AI changes.
    fn ai_panel(&mut self, ctx: &egui::Context, below: Rect) {
        let mut close = false;
        let area = egui::Area::new(Id::new("ai-panel")).order(Order::Foreground).fixed_pos(Pos2::new((below.right() - 340.0).max(4.0), below.bottom() + 6.0)).show(ctx, |ui| {
            egui::Frame::new().fill(WINDOW).stroke(Stroke::new(1.0_f32, LINE)).corner_radius(10.0).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(316.0);
                let head = |ui: &mut egui::Ui, s: &str| {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(s).size(11.0).color(DIM));
                };
                head(ui, "AI connection");
                let who = self.inst.ai.connected().map(str::to_string);
                match &who {
                    Some(w) => {
                        let state = match &self.inst.ai.busy {
                            Some((l, at)) if at.elapsed() < Duration::from_secs(120) => format!("Working: {l}"),
                            _ => "Connected to this window".into(),
                        };
                        ui.horizontal(|ui| {
                            let (spot, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
                            sparkle(ui.painter(), spot.center(), 5.5, colours(w).0);
                            ui.label(egui::RichText::new(w).color(colours(w).0).strong());
                            ui.label(egui::RichText::new(state).size(11.0).color(DIM));
                        });
                    }
                    None => {
                        ui.label(egui::RichText::new("No AI is connected right now.").color(DIM));
                    }
                }
                let exe = std::env::current_exe().unwrap_or_default();
                for (name, app, linked) in [("Claude", "Claude Code", claude_linked()), ("ChatGPT", "Codex app", codex_linked())] {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(name).color(TEXT));
                        ui.label(egui::RichText::new(app).size(11.0).color(DIM));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if linked {
                                ui.label(egui::RichText::new("\u{E182} Linked").size(11.0).color(crate::theme::OK));
                            } else if self.inst.ai.connect_rx.is_none() && ui.button("Connect").on_hover_text(format!("Let {name} use AntonCut's editing tools")).clicked() {
                                let (tx, rx) = std::sync::mpsc::channel();
                                let (exe, which) = (exe.clone(), name);
                                std::thread::spawn(move || {
                                    tx.send(if which == "Claude" { connect_claude(&exe) } else { connect_codex(&exe) }).ok();
                                });
                                self.inst.ai.connect_rx = Some(rx);
                            }
                        });
                    });
                }
                if let Some(note) = &self.inst.ai.connect_note {
                    ui.label(egui::RichText::new(note).size(11.0).color(DIM));
                }
                ui.horizontal(|ui| {
                    ui.label("AI edit effects");
                    let mut v = self.x.settings.ai_effects;
                    for (i, name) in ["Full", "Subtle", "Off"].iter().enumerate() {
                        ui.selectable_value(&mut v, i as u8, *name);
                    }
                    if v != self.x.settings.ai_effects {
                        self.x.settings.ai_effects = v;
                        self.x.settings.save();
                    }
                });
                ui.separator();
                head(ui, "AI tools");
                let tool = |ui: &mut egui::Ui, name: &str, what: &str| -> bool {
                    let r = ui.add(egui::Button::new(egui::RichText::new(name).color(TEXT)).frame(false)).on_hover_text(what);
                    ui.label(egui::RichText::new(what).size(11.0).color(DIM));
                    r.clicked()
                };
                if tool(ui, "Voice Editor and Take Picker", "Pick the best take of each line") {
                    self.open_voice_editor(None);
                    close = true;
                }
                if tool(ui, "Make captions", "Word-timed captions from your voice") {
                    self.page = Page::Captions;
                    close = true;
                }
                if tool(ui, "Prompter recording", "Read your script while you record") {
                    self.open_prompter();
                    close = true;
                }
                if tool(ui, "What's missing", "Script lines not recorded yet") {
                    self.page = Page::Script;
                    close = true;
                }
                ui.separator();
                head(ui, "Recent AI changes");
                if self.inst.ai.recent.is_empty() {
                    ui.label(egui::RichText::new("None yet").size(11.0).color(DIM));
                }
                let newest_undoable = self.history.undo_name().map(str::to_string);
                let mut undo = false;
                for (i, (what, label, at)) in self.inst.ai.recent.iter().take(5).enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(label).color(TEXT));
                        ui.label(egui::RichText::new(ago(*at)).size(11.0).color(DIM));
                        if i == 0 && newest_undoable.as_deref() == Some(what.as_str()) {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                undo = ui.button("Undo").clicked();
                            });
                        }
                    });
                }
                if undo {
                    self.undo();
                    self.inst.ai.recent.remove(0);
                }
            });
        });
        let clicked_away = ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() && !ctx.input(|i| i.pointer.interact_pos().is_some_and(|p| below.contains(p)));
        if close || clicked_away || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.inst.ai.panel_open = false;
        }
    }
}

fn ago(at: Instant) -> String {
    match at.elapsed().as_secs() {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s => format!("{} h ago", s / 3600),
    }
}

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default()
}

fn codex_config() -> PathBuf {
    home().join(".codex").join("config.toml")
}

/// AntonCut is among Claude Code's tools (user-wide).
fn claude_linked() -> bool {
    std::fs::read_to_string(home().join(".claude.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .is_some_and(|v| v["mcpServers"].get("antoncut").is_some())
}

/// AntonCut is among the Codex app's (ChatGPT's) tools.
fn codex_linked() -> bool {
    std::fs::read_to_string(codex_config()).is_ok_and(|t| has_codex_entry(&t))
}

fn has_codex_entry(config: &str) -> bool {
    config.lines().any(|l| l.trim() == "[mcp_servers.antoncut]")
}

/// The lines that give the Codex app AntonCut's tools.
pub(crate) fn codex_entry(exe: &std::path::Path) -> String {
    format!("\n[mcp_servers.antoncut]\ncommand = '{}'\nargs = [\"--mcp\"]\n", exe.display())
}

/// Claude Code adds AntonCut with its own command, so its settings file is
/// never edited behind its back.
fn connect_claude(exe: &std::path::Path) -> String {
    let mut cmd = std::process::Command::new("cmd");
    cmd.args(["/c", "claude", "mcp", "add", "--scope", "user", "antoncut", "--"]).arg(exe).arg("--mcp");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    match cmd.output() {
        Ok(o) if o.status.success() => "Linked. Start a new Claude chat to use AntonCut's tools.".into(),
        Ok(o) => format!("Claude Code said: {}", String::from_utf8_lossy(&o.stderr).trim()),
        Err(_) => "Claude Code isn't installed on this PC.".into(),
    }
}

/// The Codex app keeps its tools in a text file: AntonCut is added at the
/// end, after keeping a copy of the file as it was.
fn connect_codex(exe: &std::path::Path) -> String {
    let path = codex_config();
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    if has_codex_entry(&old) {
        return "Already linked.".into();
    }
    if path.exists() && std::fs::copy(&path, path.with_extension("toml.before-antoncut")).is_err() {
        return "Couldn't keep a copy of the Codex settings, so nothing was changed.".into();
    }
    std::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new("."))).ok();
    let mut text = old;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&codex_entry(exe));
    match std::fs::write(&path, text) {
        Ok(()) => "Linked. Restart the Codex app to use AntonCut's tools.".into(),
        Err(e) => format!("Couldn't write the Codex settings: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrocut_core::project::MediaItem;

    fn media(p: &mut Project, name: &str) -> u64 {
        p.add_media(MediaItem {
            id: 0,
            path: PathBuf::from(format!("C:/v/{name}")),
            name: name.into(),
            duration: Time::from_secs(60.0),
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_video: true,
            has_audio: true,
            vfr: false,
            still: false,
            codec: String::new(),
        })
    }

    #[test]
    fn each_ai_has_its_own_colours_and_name() {
        assert_eq!(display_name("claude-code"), "Claude");
        assert_eq!(display_name("codex-mcp-client"), "ChatGPT");
        assert_eq!(display_name(""), "AI");
        assert_ne!(colours("Claude"), colours("ChatGPT"));
        assert_eq!(colours("Gemini"), colours("something else"), "blue and purple is the default");
    }

    #[test]
    fn a_change_is_found_where_it_happened() {
        let mut before = Project::default();
        let id = media(&mut before, "Dread.mp4");
        before.timeline.append(id, "Dread.mp4", Time::ZERO, Time::from_secs(60.0), Time::from_secs(60.0)).unwrap();
        // A title.
        let mut after = before.clone();
        let look = retrocut_core::titles::presets()[0].3.clone();
        after.timeline.add_title(Time::from_secs(1.0), Time::from_secs(2.0), "TOP 10\nsmall", look).unwrap();
        assert!(matches!(&what_changed(&before, &after)[0], Target::Title { text, .. } if text == "TOP 10"));
        // A cut.
        let mut after = before.clone();
        after.timeline.split_at(Time::from_secs(20.0)).unwrap();
        assert_eq!(what_changed(&before, &after), vec![Target::Cut { at: Time::from_secs(20.0) }]);
        // A new clip.
        let mut after = before.clone();
        let other = media(&mut after, "Wonder.mp4");
        after.timeline.append(other, "Wonder.mp4", Time::ZERO, Time::from_secs(10.0), Time::from_secs(60.0)).unwrap();
        assert!(matches!(&what_changed(&before, &after)[0], Target::Clip { name, track: Track::V1, .. } if name == "Wonder.mp4"));
        // Something with no place.
        let mut after = before.clone();
        after.script = "new words".into();
        assert_eq!(what_changed(&before, &after), vec![Target::Whole]);
        assert!(what_changed(&before, &before).is_empty());
    }

    #[test]
    fn a_burst_of_changes_never_queues_up_far_behind() {
        let mut ai = AiFx::default();
        ai.heard("claude-code");
        for i in 0..10 {
            ai.changed(&format!("AI: {i}"), "", vec![Target::Whole], true);
        }
        assert_eq!(ai.queue.len(), 3);
        assert_eq!(ai.recent.len(), 8);
        assert_eq!(ai.recent[0].0, "AI: 9");
        // Off: listed, not shown.
        let mut ai = AiFx::default();
        ai.changed("AI: x", "Adding title: X", vec![], false);
        assert!(ai.queue.is_empty());
        assert_eq!(ai.recent[0].1, "Adding title: X");
    }

    #[test]
    fn codex_is_linked_once() {
        let entry = codex_entry(std::path::Path::new(r"C:\Users\A\Downloads\AntonCut.exe"));
        assert!(has_codex_entry(&entry));
        assert!(entry.contains(r"command = 'C:\Users\A\Downloads\AntonCut.exe'"));
        assert!(!has_codex_entry("[mcp_servers.node_repl]\n"));
    }

    #[test]
    fn inspector_edits_are_detected_for_fx_motion_look_and_sound() {
        let mut before = Project::default();
        let id = media(&mut before, "Dread.mp4");
        let clip_id = before.timeline.append(id, "Dread.mp4", Time::ZERO, Time::from_secs(10.0), Time::from_secs(60.0)).unwrap();

        // Effect added + keyframed
        let mut after_fx = before.clone();
        let mut blur = Effect::new("blur");
        blur.set_key(Time::from_secs(1.0), 0.53, retrocut_core::Ease::EaseInOut);
        after_fx.timeline.effects_mut(clip_id).unwrap().push(blur);
        let fx_targets = what_changed(&before, &after_fx);
        assert!(matches!(
            &fx_targets[0],
            Target::Inspector(e) if e.tab == Tab::Effects && e.section == Some(("inspector-fx", "Effects")) && e.sliders.len() == 1 && e.sliders[0].row_label == "Amount" && (e.sliders[0].to_frac - 0.53).abs() < 1e-4
        ), "{fx_targets:?}");

        // Motion scale changed
        let mut after_mo = before.clone();
        after_mo.timeline.motion_mut(clip_id).unwrap().base.scale = 2.1;
        let mo_targets = what_changed(&before, &after_mo);
        assert!(matches!(
            &mo_targets[0],
            Target::Inspector(e) if e.tab == Tab::Video && e.section == Some(("inspector-video", "Transform")) && e.sliders.iter().any(|s| s.row_label == "Size" && s.to_frac > s.from_frac)
        ), "{mo_targets:?}");

        // Colour exposure changed
        let mut after_look = before.clone();
        after_look.timeline.grade_mut(clip_id).unwrap().exposure = 0.75;
        let look_targets = what_changed(&before, &after_look);
        assert!(matches!(
            &look_targets[0],
            Target::Inspector(e) if e.tab == Tab::Colour && e.section == Some(("inspector-colour", "Light and colour")) && e.sliders[0].row_label == "Exposure"
        ), "{look_targets:?}");

        // Sound volume changed
        let mut after_snd = before.clone();
        after_snd.timeline.sound_mut(clip_id).unwrap().gain_db = -6.0;
        let snd_targets = what_changed(&before, &after_snd);
        assert!(matches!(
            &snd_targets[0],
            Target::Inspector(e) if e.tab == Tab::Audio && e.section == Some(("inspector-audio", "Volume")) && e.sliders[0].row_label == "Volume"
        ), "{snd_targets:?}");
    }

    #[test]
    fn ai_inspector_animation_opens_panel_switches_tab_and_renders() {
        let mut w = crate::windowless::Windowless::new(1600.0, 1000.0);
        let id = media(&mut w.app.project, "Dread.mp4");
        let clip_id = w.app.project.timeline.append(id, "Dread.mp4", Time::ZERO, Time::from_secs(6.0), Time::from_secs(60.0)).unwrap();
        let mut blur = Effect::new("blur");
        blur.amount = 0.1;
        w.app.project.timeline.effects_mut(clip_id).unwrap().push(blur);
        let mut after = w.app.project.clone();
        after.timeline.effects_mut(clip_id).unwrap()[0].amount = 0.65;
        let targets = what_changed(&w.app.project, &after);
        w.app.project = after;

        w.app.show_inspector = false;
        w.app.right_tab = 1;
        w.app.selected = None;
        w.app.inst.ai.heard("claude-code");
        w.app.inst.ai.changed("AI: edit blur", "Gaussian blur", targets, true);
        w.wait(0.55);

        assert!(w.app.show_inspector, "AI edit should open Inspector");
        assert_eq!(w.app.right_tab, 0, "AI edit should switch to Inspector tab");
        assert_eq!(w.app.selected, Some(clip_id), "AI edit should select the edited clip");
        let spots = w.ctx.data(|d| d.get_temp::<InspectorSpots>(Id::new("ai-inspector-spots")));
        assert!(spots.as_ref().is_some_and(|s| s.rows.iter().any(|(l, _, _)| l == "Amount")), "Amount slider row must be recorded");
        if let Some(out) = std::env::var_os("AI_INSPECTOR_PICTURE") {
            w.picture(std::path::Path::new(&out)).unwrap();
        }
    }
}

#[cfg(test)]
mod picture {
    /// `AI_PANEL_PICTURE=out.png cargo test ai_panel_picture`: the AI panel, to look at.
    #[test]
    fn ai_panel_picture() {
        let Some(out) = std::env::var_os("AI_PANEL_PICTURE") else { return };
        let mut w = crate::windowless::Windowless::new(1500.0, 760.0);
        w.app.inst.ai.heard("claude-code");
        w.app.inst.ai.busy = Some(("Adding title: TOP 10".into(), std::time::Instant::now()));
        w.app.inst.ai.changed("AI: append clip", "Adding clip: Xenoblade.mp4", vec![], false);
        w.app.inst.ai.changed("AI: add title", "Adding title: TOP 10", vec![], false);
        w.app.inst.ai.panel_open = true;
        for _ in 0..30 {
            w.frame();
        }
        w.picture(std::path::Path::new(&out)).unwrap();
    }
}
