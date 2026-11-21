//! Multicam in the editor (see `retrocut_core::multicam`).
//!
//! - **Line up by sound**: right-click a clip on an overlay row (a face cam
//!   over the game) > Speed & Footage > Line up by sound. It slides along
//!   until its sound matches the main track clip under it. With several
//!   clips selected, the main track one (or else the first) stays put and
//!   the others line up to it. Reads the clips' waveforms in the background.
//! - **Cams** (toolbar toggle): while on, keys 1-9 switch angle at the
//!   playhead, playing or not: 1 is the main track, 2 the lowest overlay
//!   on screen there, and so on. Each switch is a hold opacity keyframe.

use crate::App;
use retrocut_core::{ClipId, MediaId, Project, Time};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// How far either way to look for the match, seconds.
const SEARCH: f32 = 300.0;
/// How much of a clip's sound is matched (from its start), seconds.
const PIECE: f64 = 60.0;

#[derive(Default)]
pub(crate) struct State {
    /// Keys 1-9 switch angle.
    pub on: bool,
    rx: Option<Receiver<Vec<Moved>>>,
}

/// One clip to line up: its id and where its sound is.
#[derive(Clone)]
struct Part {
    id: ClipId,
    path: PathBuf,
    start: Time,
    source_in: Time,
    len: Time,
}

/// Where a clip should go, or why not.
type Moved = (ClipId, Result<(Time, f32), String>);

fn part(project: &Project, id: ClipId) -> Option<Part> {
    let tl = &project.timeline;
    let (media, source_in): (MediaId, Time) = tl.clip(id).map(|c| (c.media, c.source_in)).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| (c.media, c.source_in)))?;
    let m = project.media(media)?;
    let (start, len) = crate::tracking_ui::span(project, id)?;
    (m.has_audio && m.path.is_file()).then(|| Part { id, path: m.path.clone(), start, source_in, len })
}

/// Line `other` up with `reference`: where `other` should start.
fn line_up(reference: &Part, ra: &[f32], other: &Part) -> Result<(Time, f32), String> {
    let rate = retrocut_media::thumbs::WAVE_RATE as f32;
    let ob = retrocut_media::thumbs::cached_waveform(&other.path).ok_or("its sound couldn't be read")?;
    let from = (other.source_in.secs() * rate as f64) as usize;
    let to = ((other.source_in.secs() + other.len.secs().min(PIECE)) * rate as f64) as usize;
    let piece = ob.get(from.min(ob.len())..to.min(ob.len())).unwrap_or(&[]);
    if piece.len() < (6.0 * rate) as usize {
        return Err("it is too short to match (needs 6 s of sound)".into());
    }
    // Where it sits now, as an offset: other's media time u <-> reference
    // media time u + offset. The piece starts at the other's source_in.
    let now = (other.start - reference.start).secs() + reference.source_in.secs() - other.source_in.secs();
    let (off, sure) = retrocut_core::multicam::sound_offset_near(ra, piece, rate, now + other.source_in.secs(), SEARCH).ok_or("no matching sound found within 5 minutes of where it is")?;
    let offset = off - other.source_in.secs();
    let start = reference.start.secs() + offset - reference.source_in.secs() + other.source_in.secs();
    if start < 0.0 {
        return Err(format!("it would start {:.1} s before the video begins: trim its start first", -start));
    }
    Ok((Time::from_secs(start), sure))
}

/// Check that lining up can be done, and read what it needs.
fn sync_parts(project: &Project, reference: ClipId, others: &[ClipId]) -> Result<(Part, Vec<Part>), String> {
    if others.iter().chain([&reference]).any(|id| (crate::stabilization_ui::clip_speed(project, *id) - 1.0).abs() > 1e-3) {
        return Err("lining up by sound needs the clips at normal speed (1x)".into());
    }
    let r = part(project, reference).ok_or("the clip to line up with has no sound")?;
    let others: Vec<Part> = others.iter().filter_map(|id| part(project, *id)).collect();
    if others.is_empty() {
        return Err("those clips have no sound to line up by".into());
    }
    Ok((r, others))
}

fn work_out(r: &Part, others: &[Part]) -> Vec<Moved> {
    match retrocut_media::thumbs::cached_waveform(&r.path) {
        Some(ra) => others.iter().map(|o| (o.id, line_up(r, &ra, o))).collect(),
        None => others.iter().map(|o| (o.id, Err("the main clip's sound couldn't be read".to_string()))).collect(),
    }
}

/// Line up and wait (the AI tools): where each clip should start.
pub(crate) fn sync_blocking(project: &Project, reference: ClipId, others: &[ClipId]) -> Result<Vec<(ClipId, Result<(Time, f32), String>)>, String> {
    let (r, others) = sync_parts(project, reference, others)?;
    Ok(work_out(&r, &others))
}

/// The overlay angles on screen at `at`, lowest row first: (clip, start, length, name).
pub(crate) fn angles_at(project: &Project, at: Time) -> Vec<(ClipId, Time, Time, String)> {
    let tl = &project.timeline;
    let mut v: Vec<(i32, ClipId, Time, Time, String)> = tl
        .connected
        .iter()
        .filter(|c| retrocut_core::timeline::is_picture_lane(c.lane) && project.media(c.media).is_some_and(|m| m.has_video))
        .filter_map(|c| {
            let (s, len) = crate::tracking_ui::span(project, c.id)?;
            (s <= at && at < s + len).then(|| (c.lane, c.id, s, len, c.name.clone()))
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|(_, id, s, len, name)| (id, s, len, name)).collect()
}

impl App {
    /// The clips "Line up by sound" works on: (the one that stays, the ones that move).
    fn sync_targets(&self, clicked: ClipId) -> Option<(ClipId, Vec<ClipId>)> {
        let tl = &self.project.timeline;
        let picked: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&clicked) { self.tracks.multi.clone() } else { vec![clicked] };
        let on_main = |id: &ClipId| tl.clip(*id).is_some();
        if picked.len() == 1 {
            // One overlay clip: line it up with the main track clip it hangs on.
            let c = tl.connected.iter().find(|c| c.id == clicked)?;
            return Some((c.anchor, vec![clicked]));
        }
        let reference = picked.iter().copied().find(on_main).unwrap_or(picked[0]);
        let others: Vec<ClipId> = picked.into_iter().filter(|id| *id != reference && !on_main(id)).collect();
        (!others.is_empty()).then_some((reference, others))
    }

    /// Whether "Line up by sound" makes sense for this clip.
    pub(crate) fn can_sync_by_sound(&self, clicked: ClipId) -> bool {
        self.sync_targets(clicked).is_some()
    }

    /// Start lining up by sound (in the background).
    pub(crate) fn sync_by_sound(&mut self, clicked: ClipId) {
        let Some((reference, others)) = self.sync_targets(clicked) else {
            self.status = "Pick a clip on an overlay row (or several clips) to line up by sound.".into();
            return;
        };
        let (r, others) = match sync_parts(&self.project, reference, &others) {
            Ok(x) => x,
            Err(e) => {
                self.status = format!("Can't line up: {e}.");
                return;
            }
        };
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(work_out(&r, &others));
        });
        self.cams.rx = Some(rx);
        self.status = "Listening to both recordings to line them up…".into();
    }

    /// Once a frame: move the clips once their places are known (one undo step).
    pub(crate) fn collect_sync(&mut self) {
        let Some(done) = self.cams.rx.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.cams.rx = None;
        let moves: Vec<(ClipId, Time)> = done.iter().filter_map(|(id, r)| r.as_ref().ok().map(|(at, _)| (*id, *at))).collect();
        let fails: Vec<String> = done.iter().filter_map(|(id, r)| r.as_ref().err().map(|e| format!("{}: {e}", self.clip_name(*id)))).collect();
        if !moves.is_empty() {
            let shift: Vec<String> = moves
                .iter()
                .filter_map(|(id, at)| crate::tracking_ui::span(&self.project, *id).map(|(s, _)| format!("{} {:+.2} s", self.clip_name(*id), (*at - s).secs())))
                .collect();
            self.edit("Lined up by sound", |t| {
                for (id, at) in &moves {
                    t.move_connected(*id, *at, None)?;
                }
                Ok(())
            });
            self.status = format!("Lined up by sound: {}.", shift.join(", "));
        }
        if !fails.is_empty() {
            self.status = format!("{} Couldn't line up {}", if moves.is_empty() { "" } else { &self.status }, fails.join("; "));
        }
    }

    /// The overlay angles on screen at the playhead, lowest row first:
    /// (clip, start, length, name).
    fn angles_here(&self) -> Vec<(ClipId, Time, Time, String)> {
        angles_at(&self.project, self.playhead)
    }

    /// The Cams toggle.
    pub(crate) fn toggle_cams(&mut self) {
        self.cams.on = !self.cams.on;
        self.status = if self.cams.on {
            let angles = self.angles_here();
            let main = self.project.timeline.clips.iter().find(|c| {
                self.project.timeline.span_of(c.id).is_ok_and(|s| s.start <= self.playhead && self.playhead < s.end)
            });
            let mut names = vec![format!("1 {}", main.map_or("main track".to_string(), |c| c.name.clone()))];
            names.extend(angles.iter().enumerate().map(|(i, a)| format!("{} {}", i + 2, a.3)));
            format!("Cams on: press a number to switch angle at the playhead (playing or not). Here: {}.", names.join(" · "))
        } else {
            "Cams off".into()
        };
    }

    /// Keys 1-9 while Cams is on.
    pub(crate) fn cam_keys(&mut self, ctx: &eframe::egui::Context) {
        use eframe::egui::Key;
        if !self.cams.on || ctx.wants_keyboard_input() {
            return;
        }
        const KEYS: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        let Some(n) = ctx.input(|i| KEYS.iter().position(|k| i.key_pressed(*k) && i.modifiers.is_none())) else { return };
        self.switch_angle(n + 1);
    }

    /// Show angle `n` (1 = main track) from the playhead on.
    pub(crate) fn switch_angle(&mut self, n: usize) {
        let angles = self.angles_here();
        if angles.is_empty() {
            self.status = "No other angle here: put the other recordings on overlay rows above the main track, lined up.".into();
            return;
        }
        if n > angles.len() + 1 {
            self.status = format!("There are {} angles here (1 to {}).", angles.len() + 1, angles.len() + 1);
            return;
        }
        let list: Vec<(ClipId, Time, Time)> = angles.iter().map(|a| (a.0, a.1, a.2)).collect();
        let at = self.playhead;
        if self.edit(&format!("Cut to angle {n}"), |t| t.switch_angle(&list, at, n)).is_some() {
            let name = if n == 1 { "the main track".to_string() } else { angles[n - 2].3.clone() };
            self.status = format!("Angle {n}: {name} from {}.", at.timecode());
        }
    }
}
