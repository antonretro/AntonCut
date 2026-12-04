//! The magnetic timeline.
//!
//! The main storyline is an ordered list of clips with no stored positions: a
//! clip starts where the one before it ends. That makes a gap impossible to
//! represent, so no edit can ever leave one. Removing or trimming a clip
//! ripples everything after it for free.
//!
//! Connected clips (B-roll, titles, music, captions) hang off a storyline clip
//! at an offset and travel with it.

use crate::effects::Effect;
use crate::grade::Grade;
use crate::motion::Motion;
use crate::sound::{Mix, Sound};
use crate::time::Time;
use serde::{Deserialize, Serialize};

pub type ClipId = u64;
pub type MediaId = u64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub id: ClipId,
    pub media: MediaId,
    pub name: String,
    /// Where in the source file this clip starts.
    pub source_in: Time,
    pub duration: Time,
    /// Length of the source file, the limit for trimming out.
    pub media_duration: Time,
    /// Colour grade and retro look (the Look page).
    #[serde(default, skip_serializing_if = "Grade::is_neutral")]
    pub grade: Grade,
    /// Volume, fades and effects (the Sound page).
    #[serde(default, skip_serializing_if = "Sound::is_neutral")]
    pub sound: Sound,
    /// Position, size, rotation, opacity, crop and keyframes (the Motion page).
    #[serde(default, skip_serializing_if = "Motion::is_identity")]
    pub motion: Motion,
    /// Effects (the FX tab), run in this order after the grade.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// True once this clip's embedded audio has been detached or deleted from A1.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub audio_detached: bool,
}

/// Tighten to sound: where the sound really starts and stops between `from` and `to`
/// seconds of a file, from its waveform `peaks` (`rate` per second), with
/// `pad` seconds of room kept at each end. Quiet is measured against the
/// loudest moment in that stretch, so a soft voice and loud music both work.
/// `None` when the stretch is silent.
pub fn sound_span(peaks: &[f32], rate: f64, from: f64, to: f64, pad: f64) -> Option<(f64, f64)> {
    let i0 = ((from * rate).floor().max(0.0) as usize).min(peaks.len());
    let i1 = ((to * rate).ceil().max(0.0) as usize).min(peaks.len());
    let part = peaks.get(i0..i1)?;
    let loudest = part.iter().copied().fold(0.0f32, f32::max);
    if loudest < 0.01 {
        return None;
    }
    let quiet = (loudest * 0.08).max(0.012);
    let first = part.iter().position(|&p| p >= quiet)?;
    let last = part.iter().rposition(|&p| p >= quiet)?;
    let start = ((i0 + first) as f64 / rate - pad).max(from);
    let end = ((i0 + last + 1) as f64 / rate + pad).min(to);
    (end > start).then_some((start, end))
}

/// Background rows sit under V1. Their clips keep a lane below this number
/// (BG1 = -101, BG2 = -102, ...), well clear of the sound lanes (-1, -2, ...).
pub const BG_LANE_BASE: i32 = -100;

/// The lane of background row `n` (1 = BG1, the one right under V1).
pub fn bg_lane(n: i32) -> i32 {
    BG_LANE_BASE - n.max(1)
}

/// Which background row (1 = BG1) a lane is, if it is one.
pub fn bg_row(lane: i32) -> Option<i32> {
    (lane < BG_LANE_BASE).then(|| BG_LANE_BASE - lane)
}

/// Whether a clip on this lane shows a picture: V1, V2+ and the background rows.
pub fn lane_is_picture(lane: i32) -> bool {
    lane >= 0 || lane < BG_LANE_BASE
}

/// Whether a clip on this lane is a picture above the storyline's own row:
/// V2+ or a background row (not V1, not sound).
pub fn is_picture_lane(lane: i32) -> bool {
    lane > 0 || lane < BG_LANE_BASE
}

/// Whether this lane is a sound row (A2, A3...), not a background row.
pub fn lane_is_sound(lane: i32) -> bool {
    lane < 0 && lane >= BG_LANE_BASE
}

impl Clip {
    pub fn source_out(&self) -> Time {
        self.source_in + self.duration
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Connected {
    pub id: ClipId,
    pub media: MediaId,
    pub name: String,
    /// Storyline clip this one is attached to.
    pub anchor: ClipId,
    /// Start, measured from the anchor clip's start.
    pub offset: Time,
    pub source_in: Time,
    pub duration: Time,
    /// 1, 2, ... sit above the storyline; -1, -2, ... below (audio).
    pub lane: i32,
    /// Linked to its clip's picture, like a voice recorded with it:
    /// trimming or splitting the clip trims or splits this too.
    #[serde(default)]
    pub linked: bool,
    /// A background copy that leaves the storyline's unused frame area visible.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blurred_background: bool,
    #[serde(default, skip_serializing_if = "Grade::is_neutral")]
    pub grade: Grade,
    #[serde(default, skip_serializing_if = "Sound::is_neutral")]
    pub sound: Sound,
    #[serde(default, skip_serializing_if = "Motion::is_identity")]
    pub motion: Motion,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
}

pub type GroupId = u64;

/// A timeline marker (also exports as a YouTube chapter).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub id: ClipId,
    pub at: Time,
    pub name: String,
    #[serde(default)]
    pub color: u8,
}

/// A named section of the storyline ("Intro", "Top 10 #3"). It never has
/// to be opened to edit what's inside; it only labels a run of clips and
/// lets them be found and moved together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    /// Index into the app's section colours.
    pub colour: u8,
    /// Storyline clips in the group.
    pub clips: Vec<ClipId>,
    /// Collapsed into a Compound Clip (FCPX Alt+G): drawn and moved as one
    /// block on the timeline. Opening it turns it back into a plain section.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compound: bool,
}

/// Where a group sits on the storyline now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroupSpan {
    pub start: Time,
    pub end: Time,
    /// Storyline indexes of its first and last clip.
    pub first: usize,
    pub last: usize,
}

/// A storyline clip's place on the timeline, worked out from the clip order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub id: ClipId,
    pub index: usize,
    pub start: Time,
    pub end: Time,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum EditError {
    #[error("no clip with id {0}")]
    NoSuchClip(ClipId),
    #[error("nothing at that time")]
    NothingThere,
    #[error("cut is on a clip edge, nothing to split")]
    OnEdge,
    #[error("trim would leave the clip with no length")]
    TooShort,
    #[error("no more source media to trim into")]
    OutOfMedia,
    #[error("clip length must be more than zero")]
    ZeroLength,
    #[error("lane 0 is the main storyline, a connected clip needs another lane")]
    StorylineLane,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Timeline {
    pub clips: Vec<Clip>,
    pub connected: Vec<Connected>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub transitions: Vec<crate::transitions::Transition>,
    #[serde(default)]
    pub titles: Vec<crate::titles::Title>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub avatars: Vec<crate::avatars::AvatarClip>,
    /// Track faders, ducking depth, master and loudness (the Sound page).
    #[serde(default, skip_serializing_if = "Mix::is_default")]
    pub mix: Mix,
    #[serde(default)]
    pub markers: Vec<Marker>,
    /// Optional export out-point ("End Line"): clips past this time stay on
    /// the timeline as scratchpad/boneyard but are omitted from export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_end: Option<Time>,
    /// User-linked / glued clip groups (can mix storyline, connected, and titles).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub link_groups: Vec<Vec<u64>>,
    /// Maps clip IDs to the Element Preset ID they came from (for syncing preset edits).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub preset_links: std::collections::BTreeMap<ClipId, String>,
    /// Caption lines moved by hand (an edge dragged on the Captions row).
    /// Kept with the timeline so Undo takes them back like any edit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caption_nudges: Vec<crate::captions::CaptionNudge>,
    next_id: ClipId,
}

impl Timeline {
    fn new_id(&mut self) -> ClipId {
        self.next_id += 1;
        self.next_id
    }

    /// A new id for anything on the timeline (clips, groups, transitions).
    pub(crate) fn fresh_id(&mut self) -> u64 {
        self.new_id()
    }

    pub fn storyline_duration(&self) -> Time {
        self.clips.iter().map(|c| c.duration).sum()
    }

    pub fn duration(&self) -> Time {
        let story = self.storyline_duration();
        let conn = self
            .connected
            .iter()
            .filter_map(|c| self.connected_start(c).map(|s| s + c.duration))
            .max()
            .unwrap_or(Time::ZERO);
        let avatars = self.avatars.iter().filter_map(|a| self.avatar_start(a).map(|start| start + a.duration)).max().unwrap_or(Time::ZERO);
        story.max(conn).max(avatars)
    }

    /// Length that will actually be exported (`export_end` if set and shorter).
    pub fn effective_duration(&self) -> Time {
        let full = self.duration();
        match self.export_end {
            Some(end) if end > Time::ZERO && end < full => end,
            _ => full,
        }
    }

    /// Trim a cloned timeline to `export_end` so scratch clips past the End Line
    /// are excluded from render/export.
    pub fn trim_to_export_end(&mut self) {
        let Some(end) = self.export_end else { return };
        if end <= Time::ZERO || end >= self.duration() {
            return;
        }
        let mut t = Time::ZERO;
        let mut keep_clips = Vec::new();
        for mut c in std::mem::take(&mut self.clips) {
            if t >= end {
                break;
            }
            if t + c.duration > end {
                c.duration = (end - t).max(Time::ZERO);
            }
            t = t + c.duration;
            if c.duration > Time::ZERO {
                keep_clips.push(c);
            }
        }
        self.clips = keep_clips;
        let mut keep_conn = Vec::new();
        for mut c in std::mem::take(&mut self.connected) {
            let Some(start) = self.connected_start(&c) else { continue };
            if start >= end {
                continue;
            }
            if start + c.duration > end {
                c.duration = (end - start).max(Time::ZERO);
            }
            if c.duration > Time::ZERO {
                keep_conn.push(c);
            }
        }
        self.connected = keep_conn;
        let mut keep_titles = Vec::new();
        for mut ti in std::mem::take(&mut self.titles) {
            let mut anchor_start = Time::ZERO;
            let mut found = false;
            for c in &self.clips {
                if c.id == ti.anchor {
                    found = true;
                    break;
                }
                anchor_start = anchor_start + c.duration;
            }
            if !found {
                continue;
            }
            let start = anchor_start + ti.offset;
            if start >= end {
                continue;
            }
            if start + ti.duration > end {
                ti.duration = (end - start).max(Time::ZERO);
            }
            if ti.duration > Time::ZERO {
                keep_titles.push(ti);
            }
        }
        self.titles = keep_titles;
        let avatars = std::mem::take(&mut self.avatars);
        self.avatars = avatars.into_iter().filter_map(|mut avatar| {
            let start = self.avatar_start(&avatar)?;
            avatar.duration = avatar.duration.min(end - start);
            (avatar.duration > Time::ZERO).then_some(avatar)
        }).collect();
    }

    /// If the opening storyline clip has at least `loop_secs` of unused
    /// pre-roll footage before `source_in`, append that pre-roll slice to the
    /// end of the storyline so a looping Short flows seamlessly into frame 1.
    pub fn apply_preroll_loop(&mut self, loop_secs: f64) -> Result<(), String> {
        let loop_t = Time::from_secs(loop_secs.max(0.2));
        let Some(first) = self.clips.first().cloned() else {
            return Err("Add a clip to the timeline first".into());
        };
        if first.source_in < loop_t {
            return Err(format!(
                "Need {:.1}s of unused footage before the start of \"{}\" (currently {:.1}s available — trim the start forward)",
                loop_secs,
                first.name,
                first.source_in.secs()
            ));
        }
        let mut tail = first;
        tail.id = self.new_id();
        tail.name = format!("{} (Loop Pre-Roll)", tail.name);
        tail.source_in = tail.source_in - loop_t;
        tail.duration = loop_t;
        self.clips.push(tail);
        Ok(())
    }

    /// Link / glue any mix of clips (V1, V2+, A2+, Titles) so moving one moves
    /// all of them together.
    pub fn link_selection(&mut self, ids: &[u64]) {
        if ids.len() < 2 {
            return;
        }
        // Remove these ids from any older groups first, then form one group.
        for g in &mut self.link_groups {
            g.retain(|x| !ids.contains(x));
        }
        self.link_groups.retain(|g| g.len() >= 2);
        let mut group = Vec::new();
        for &id in ids {
            if !group.contains(&id) {
                group.push(id);
            }
            if let Some(c) = self.connected.iter_mut().find(|c| c.id == id) {
                c.linked = true;
            }
        }
        if group.len() >= 2 {
            self.link_groups.push(group);
        }
    }

    /// Glue clips together so moving one moves them all, like
    /// [`Timeline::link_selection`], but without tying connected ones to the
    /// picture they sit on: a voiceover cut into pieces stays a voiceover.
    pub fn glue(&mut self, ids: &[u64]) {
        if ids.len() < 2 {
            return;
        }
        for g in &mut self.link_groups {
            g.retain(|x| !ids.contains(x));
        }
        self.link_groups.retain(|g| g.len() >= 2);
        let mut group: Vec<u64> = Vec::new();
        for &id in ids {
            if !group.contains(&id) {
                group.push(id);
            }
        }
        self.link_groups.push(group);
    }

    /// Unlink / unglue the given clips from their link group.
    pub fn unlink_selection(&mut self, ids: &[u64]) {
        for g in &mut self.link_groups {
            g.retain(|x| !ids.contains(x));
        }
        self.link_groups.retain(|g| g.len() >= 2);
        for &id in ids {
            if let Some(c) = self.connected.iter_mut().find(|c| c.id == id) {
                c.linked = false;
            }
        }
    }

    /// All clip/title IDs glued together with `id` (excluding `id` itself).
    pub fn link_peers(&self, id: u64) -> Vec<u64> {
        let mut peers = Vec::new();
        for g in &self.link_groups {
            if g.contains(&id) {
                for &x in g {
                    if x != id && !peers.contains(&x) {
                        peers.push(x);
                    }
                }
            }
        }
        peers
    }

    pub fn index_of(&self, id: ClipId) -> Result<usize, EditError> {
        self.clips.iter().position(|c| c.id == id).ok_or(EditError::NoSuchClip(id))
    }

    /// The grade of a storyline or connected clip.
    pub fn grade(&self, id: ClipId) -> Option<&Grade> {
        self.clips.iter().find(|c| c.id == id).map(|c| &c.grade).or_else(|| self.connected.iter().find(|c| c.id == id).map(|c| &c.grade))
    }

    /// The motion of a storyline or connected clip.
    pub fn motion(&self, id: ClipId) -> Option<&Motion> {
        self.clips.iter().find(|c| c.id == id).map(|c| &c.motion).or_else(|| self.connected.iter().find(|c| c.id == id).map(|c| &c.motion))
    }

    pub fn motion_mut(&mut self, id: ClipId) -> Option<&mut Motion> {
        if let Some(c) = self.clips.iter_mut().find(|c| c.id == id) {
            return Some(&mut c.motion);
        }
        self.connected.iter_mut().find(|c| c.id == id).map(|c| &mut c.motion)
    }

    /// The sound settings of a storyline or connected clip.
    pub fn sound(&self, id: ClipId) -> Option<&Sound> {
        self.clips.iter().find(|c| c.id == id).map(|c| &c.sound).or_else(|| self.connected.iter().find(|c| c.id == id).map(|c| &c.sound))
    }

    pub fn sound_mut(&mut self, id: ClipId) -> Option<&mut Sound> {
        if let Some(c) = self.clips.iter_mut().find(|c| c.id == id) {
            return Some(&mut c.sound);
        }
        self.connected.iter_mut().find(|c| c.id == id).map(|c| &mut c.sound)
    }

    /// The effects of a storyline or connected clip.
    pub fn effects(&self, id: ClipId) -> Option<&Vec<Effect>> {
        self.clips.iter().find(|c| c.id == id).map(|c| &c.effects).or_else(|| self.connected.iter().find(|c| c.id == id).map(|c| &c.effects))
    }

    pub fn effects_mut(&mut self, id: ClipId) -> Option<&mut Vec<Effect>> {
        if let Some(c) = self.clips.iter_mut().find(|c| c.id == id) {
            return Some(&mut c.effects);
        }
        self.connected.iter_mut().find(|c| c.id == id).map(|c| &mut c.effects)
    }

    pub fn grade_mut(&mut self, id: ClipId) -> Option<&mut Grade> {
        if let Some(c) = self.clips.iter_mut().find(|c| c.id == id) {
            return Some(&mut c.grade);
        }
        self.connected.iter_mut().find(|c| c.id == id).map(|c| &mut c.grade)
    }

    pub fn clip(&self, id: ClipId) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == id)
    }

    /// Every storyline clip with its start and end time, in order.
    pub fn spans(&self) -> Vec<Span> {
        let mut t = Time::ZERO;
        self.clips
            .iter()
            .enumerate()
            .map(|(index, c)| {
                let s = Span { id: c.id, index, start: t, end: t + c.duration };
                t = s.end;
                s
            })
            .collect()
    }

    pub fn span_of(&self, id: ClipId) -> Result<Span, EditError> {
        self.spans().into_iter().find(|s| s.id == id).ok_or(EditError::NoSuchClip(id))
    }

    /// The storyline clip under `t` (start inclusive, end exclusive).
    pub fn span_at(&self, t: Time) -> Option<Span> {
        self.spans().into_iter().find(|s| t >= s.start && t < s.end)
    }

    /// Timeline start time of a connected clip.
    pub fn connected_start(&self, c: &Connected) -> Option<Time> {
        self.span_of(c.anchor).ok().map(|s| s.start + c.offset)
    }

    // ---- edits -----------------------------------------------------------

    /// Insert a clip at `index` in the storyline (clamped to the end).
    /// Everything from `index` on moves later by the clip's length.
    pub fn insert(
        &mut self,
        index: usize,
        media: MediaId,
        name: &str,
        source_in: Time,
        duration: Time,
        media_duration: Time,
    ) -> Result<ClipId, EditError> {
        if duration <= Time::ZERO {
            return Err(EditError::ZeroLength);
        }
        let id = self.new_id();
        let index = index.min(self.clips.len());
        self.clips.insert(
            index,
            Clip { id, media, name: name.into(), source_in, duration, media_duration, grade: Grade::default(), sound: Sound::default(), motion: Motion::default(), effects: Vec::new(), audio_detached: false },
        );
        Ok(id)
    }

    pub fn append(
        &mut self,
        media: MediaId,
        name: &str,
        source_in: Time,
        duration: Time,
        media_duration: Time,
    ) -> Result<ClipId, EditError> {
        self.insert(usize::MAX, media, name, source_in, duration, media_duration)
    }

    /// Delete a storyline clip. Later clips close the space. Clips connected
    /// to it are deleted too, and it leaves its group.
    pub fn remove(&mut self, id: ClipId) -> Result<Clip, EditError> {
        let i = self.index_of(id)?;
        self.connected.retain(|c| c.anchor != id);
        self.finish_remove(id, i)
    }

    /// Delete a storyline clip while preserving unlinked connected clips
    /// (such as music or voiceover beneath it) by re-anchoring them to a
    /// surviving storyline clip at the same timeline time. Linked clips are
    /// still removed with their anchor.
    pub fn remove_keep_unlinked(&mut self, id: ClipId) -> Result<Clip, EditError> {
        let i = self.index_of(id)?;
        let spans = self.spans();
        let removed_start = spans[i].start;
        let removed_dur = self.clips[i].duration;

        // Find a surviving storyline clip to re-anchor unlinked clips onto.
        let survivor = if i + 1 < spans.len() {
            Some((self.clips[i + 1].id, spans[i + 1].start - removed_dur))
        } else if i > 0 {
            Some((self.clips[i - 1].id, spans[i - 1].start))
        } else {
            None
        };

        if let Some((new_anchor, new_anchor_start)) = survivor {
            for c in &mut self.connected {
                if c.anchor == id && !c.linked {
                    let abs_start = removed_start + c.offset;
                    c.anchor = new_anchor;
                    c.offset = if abs_start >= new_anchor_start {
                        abs_start - new_anchor_start
                    } else {
                        Time::ZERO
                    };
                }
            }
            // Titles on it stay too, where they were (they used to vanish).
            for avatar in self.avatars.iter_mut().filter(|a| a.anchor == id) {
                avatar.offset = (removed_start + avatar.offset - new_anchor_start).max(Time::ZERO);
                avatar.anchor = new_anchor;
            }
            for t in &mut self.titles {
                if t.anchor == id {
                    let abs_start = removed_start + t.offset;
                    t.anchor = new_anchor;
                    t.offset = if abs_start >= new_anchor_start { abs_start - new_anchor_start } else { Time::ZERO };
                }
            }
            self.connected.retain(|c| c.anchor != id);
        } else {
            // Last storyline clip deleted: promote the earliest unlinked connected
            // clip to the storyline so music/voiceover/images underneath survive.
            self.connected.retain(|c| c.anchor != id || !c.linked);
            if let Some(pos) = self.connected.iter().position(|c| c.anchor == id && !c.linked) {
                let first = self.connected.remove(pos);
                let first_abs = removed_start + first.offset;
                let new_anchor = first.id;
                let promoted = Clip {
                    id: new_anchor,
                    media: first.media,
                    name: first.name,
                    source_in: first.source_in,
                    duration: first.duration,
                    media_duration: first.source_in + first.duration,
                    grade: first.grade,
                    sound: first.sound,
                    motion: first.motion,
                    effects: first.effects,
                    audio_detached: false,
                };
                for c in &mut self.connected {
                    if c.anchor == id {
                        let abs_start = removed_start + c.offset;
                        c.anchor = new_anchor;
                        c.offset = if abs_start >= first_abs { abs_start - first_abs } else { Time::ZERO };
                    }
                }
                let removed = self.finish_remove(id, i)?;
                self.clips.push(promoted);
                return Ok(removed);
            }
            self.connected.retain(|c| c.anchor != id);
        }

        self.finish_remove(id, i)
    }

    fn finish_remove(&mut self, id: ClipId, index: usize) -> Result<Clip, EditError> {
        for g in &mut self.groups {
            g.clips.retain(|c| *c != id);
        }
        self.groups.retain(|g| !g.clips.is_empty());
        self.transitions.retain(|t| t.after != id);
        self.titles.retain(|t| t.anchor != id);
        self.avatars.retain(|avatar| avatar.anchor != id);
        Ok(self.clips.remove(index))
    }

    /// Delete a connected clip.
    pub fn remove_connected(&mut self, id: ClipId) -> Result<Connected, EditError> {
        let i = self.connected.iter().position(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
        self.transitions.retain(|t| t.after != id);
        Ok(self.connected.remove(i))
    }

    /// Cut the storyline at time `t`. Returns the ids of the left and right
    /// halves. Connected clips that start after the cut move to the right half.
    pub fn split_at(&mut self, t: Time) -> Result<(ClipId, ClipId), EditError> {
        let span = self.span_at(t).ok_or(EditError::NothingThere)?;
        let at = t - span.start;
        if at <= Time::ZERO {
            return Err(EditError::OnEdge);
        }
        let right_id = self.new_id();
        let left = &mut self.clips[span.index];
        let mut right = left.clone();
        right.id = right_id;
        right.source_in = left.source_in + at;
        for fx in &mut right.effects { fx.shift_keys(Time::ZERO - at); }
        right.duration = left.duration - at;
        left.duration = at;
        let left_id = left.id;
        self.clips.insert(span.index + 1, right);
        // The transition on the clip's end now sits on the right half's end.
        for tr in self.transitions.iter_mut().filter(|tr| tr.after == left_id && tr.edge == crate::transitions::TransitionEdge::End) {
            tr.after = right_id;
        }
        // The right half stays in the left half's group.
        for g in self.groups.iter_mut().filter(|g| g.clips.contains(&left_id)) {
            g.clips.push(right_id);
        }
        // Titles after the cut move onto the right half, keeping their place.
        for avatar in self.avatars.iter_mut().filter(|a| a.anchor == left_id && a.offset >= at) {
            avatar.anchor = right_id;
            avatar.offset -= at;
        }
        for t in self.titles.iter_mut().filter(|t| t.anchor == left_id && t.offset >= at) {
            t.anchor = right_id;
            t.offset -= at;
        }
        let mut halves = Vec::new();
        for c in self.connected.iter_mut().filter(|c| c.anchor == left_id) {
            if c.offset >= at {
                c.anchor = right_id;
                c.offset -= at;
            } else if c.linked && c.offset + c.duration > at {
                // A linked clip across the cut is cut with it.
                let cut = at - c.offset;
                let mut half = c.clone();
                half.anchor = right_id;
                half.offset = Time::ZERO;
                half.source_in += cut;
                for fx in &mut half.effects { fx.shift_keys(Time::ZERO - cut); }
                half.duration -= cut;
                c.duration = cut;
                halves.push(half);
            }
        }
        for mut half in halves {
            half.id = self.new_id();
            self.connected.push(half);
        }
        Ok((left_id, right_id))
    }

    /// Cut a connected clip (`V2+` or `A2+`) at timeline time `t`. Returns the
    /// ids of the left and right halves.
    pub fn split_connected_at(&mut self, id: ClipId, t: Time) -> Result<(ClipId, ClipId), EditError> {
        let i = self.connected.iter().position(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
        let start = self.connected_start(&self.connected[i]).ok_or(EditError::NoSuchClip(id))?;
        let at = t - start;
        if at <= Time::ZERO || at >= self.connected[i].duration {
            return Err(EditError::OnEdge);
        }
        let right_id = self.new_id();
        let left = &mut self.connected[i];
        let mut right = left.clone();
        right.id = right_id;
        right.offset = left.offset + at;
        right.source_in = left.source_in + at;
        for fx in &mut right.effects { fx.shift_keys(Time::ZERO - at); }
        right.duration = left.duration - at;
        left.duration = at;
        self.connected.insert(i + 1, right);
        for tr in self.transitions.iter_mut().filter(|tr| tr.after == id && tr.edge == crate::transitions::TransitionEdge::End) {
            tr.after = right_id;
        }
        Ok((id, right_id))
    }

    /// Bake stacked picture clips down to one row. Wherever one of `ids`
    /// covers another on a lower row, the covered part is cut away; what is
    /// left of every clip then sits on the lowest of their rows, end to end.
    /// Only connected picture clips take part (V2+ and background rows); the
    /// rest of `ids` is ignored. Returns how many pieces there are and the
    /// row they are on. Clips that let the one below show through (keyed,
    /// faded or shrunk) will look different afterwards: this goes by time only.
    /// Moves the sound of main-track clips `ids` onto sound row `lane`: each
    /// clip stays on the main track (same id, same length, so what is
    /// attached to it and everything after keeps its place) but shows
    /// `placeholder` (a black picture) instead, and its sound goes on the
    /// row at the same time with its volume and fades. Returns how many.
    pub fn sound_to_row(&mut self, ids: &[ClipId], placeholder: MediaId, lane: i32) -> Result<usize, EditError> {
        if lane >= 0 {
            return Err(EditError::StorylineLane);
        }
        let forever = Time::from_secs(24.0 * 3600.0);
        let mut moved = 0;
        for &id in ids {
            let i = self.index_of(id)?;
            let old = self.clips[i].clone();
            let c = &mut self.clips[i];
            c.media = placeholder;
            c.name = "Black".into();
            c.source_in = Time::ZERO;
            c.media_duration = forever;
            c.sound = Sound::default();
            let v = self.connect(id, Time::ZERO, old.media, &old.name, old.source_in, old.duration, lane)?;
            if let Some(conn) = self.connected.iter_mut().find(|x| x.id == v) {
                conn.sound = old.sound.clone();
            }
            moved += 1;
        }
        Ok(moved)
    }

    /// Closes the small accidental gaps between clips on each row above or
    /// below the main track: a clip that starts less than `max` after the one
    /// before it ends moves back to meet it. Bigger gaps are left alone (they
    /// are meant). Returns how many gaps were closed.
    pub fn close_small_gaps(&mut self, max: Time) -> usize {
        self.close_gaps_among(None, max)
    }

    /// Near misses: where two clips on a row above or below the main track
    /// almost meet but don't, a gap or an overlap under `max` seconds (most
    /// likely a slip of the mouse). Each is (row, time of the cut, size in
    /// seconds: above 0 a gap, below 0 an overlap).
    pub fn near_misses(&self, max: f64) -> Vec<(i32, f64, f64)> {
        let mut rows: std::collections::BTreeMap<i32, Vec<(f64, f64)>> = Default::default();
        for c in &self.connected {
            if let Some(s) = self.connected_start(c) {
                rows.entry(c.lane).or_default().push((s.secs(), (s + c.duration).secs()));
            }
        }
        let mut out = Vec::new();
        for (lane, mut row) in rows {
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            for w in row.windows(2) {
                let gap = w[1].0 - w[0].1;
                if gap.abs() > 0.001 && gap.abs() < max {
                    out.push((lane, w[0].1, gap));
                }
            }
        }
        out
    }

    /// Footage used more than once: picture clips (the storyline and the rows
    /// above it) from the same file whose used parts overlap by at least
    /// `min` seconds. `footage` says which media count (gameplay, not stills
    /// or logos). Each repeated clip maps to where the other uses start on
    /// the timeline, earliest first.
    pub fn repeated_footage(&self, min: f64, footage: impl Fn(MediaId) -> bool) -> std::collections::HashMap<ClipId, Vec<Time>> {
        // (clip, media, source from, source to, timeline start)
        let mut uses: Vec<(ClipId, MediaId, f64, f64, Time)> = Vec::new();
        for s in self.spans() {
            if let Some(c) = self.clips.get(s.index) {
                uses.push((c.id, c.media, c.source_in.secs(), (c.source_in + c.duration).secs(), s.start));
            }
        }
        for c in &self.connected {
            if c.lane < 1 || c.blurred_background {
                continue;
            }
            if let Some(start) = self.connected_start(c) {
                uses.push((c.id, c.media, c.source_in.secs(), (c.source_in + c.duration).secs(), start));
            }
        }
        uses.retain(|u| footage(u.1));
        let mut out: std::collections::HashMap<ClipId, Vec<Time>> = Default::default();
        for (i, a) in uses.iter().enumerate() {
            for b in &uses[i + 1..] {
                if a.1 == b.1 && a.0 != b.0 && a.3.min(b.3) - a.2.max(b.2) >= min {
                    out.entry(a.0).or_default().push(b.4);
                    out.entry(b.0).or_default().push(a.4);
                }
            }
        }
        for v in out.values_mut() {
            v.sort();
            v.dedup();
        }
        out
    }

    /// Tighten & close up: takes the stretch `a`..`b` out of the video and
    /// pulls everything after it back, so voice and gameplay stay lined up.
    /// Connected clips that `cut` picks (the voice, the picture rows) lose
    /// that stretch; the rest (a music bed) stay whole, and are only trimmed
    /// at the end where they would now run into the next part. The main-track
    /// clip under the stretch gets shorter by the same amount at its end,
    /// which carries the rest of the video back with it.
    pub fn close_up(&mut self, a: Time, b: Time, cut: impl Fn(&Connected) -> bool) -> Result<(), EditError> {
        let d = b - a;
        if d <= Time::ZERO {
            return Ok(());
        }
        let mid = Time::from_secs((a.secs() + b.secs()) / 2.0);
        let Some(span) = self.span_at(mid) else { return Ok(()) };
        // Never across into the next part of the video.
        let (a, b) = (a.max(span.start), b.min(span.end));
        let d = b - a;
        if d <= Time::ZERO {
            return Ok(());
        }
        let tiny = Time::from_secs(1e-4);
        // Only this part of the video: what comes after rides on the main track.
        let here: Vec<(ClipId, Time, Time, bool)> = self
            .connected
            .iter()
            .filter_map(|c| {
                let s = self.connected_start(c)?;
                (s < span.end && s + c.duration > span.start).then_some((c.id, s, s + c.duration, cut(c)))
            })
            .collect();
        let mut keep: Vec<ClipId> = Vec::new();
        for (id, s, e, cuts) in here {
            if !cuts {
                keep.push(id);
                continue;
            }
            if e <= a + tiny {
                continue;
            }
            if s >= b - tiny {
                self.move_connected(id, s - d, None)?;
            } else if s >= a - tiny && e <= b + tiny {
                self.remove_connected(id)?;
            } else if s < a && e > b {
                // Runs right across: take the middle out and close it up.
                let (_, right) = self.split_connected_at(id, b)?;
                let (_, middle) = self.split_connected_at(id, a)?;
                self.remove_connected(middle)?;
                self.move_connected(right, a, None)?;
            } else if s < a {
                // Only ever shortens, so the clip's own end in its file is
                // the limit (not its end on the timeline: a voice take from
                // 40 s into a recording can sit at 2 s).
                let out = self.connected.iter().find(|c| c.id == id).map_or(Time::ZERO, |c| c.source_in + c.duration);
                self.trim_connected_end(id, a - e, out)?;
            } else {
                self.trim_connected_start(id, b - s)?;
                self.move_connected(id, a, None)?;
            }
        }
        let new_end = span.end - d;
        self.trim_end(span.id, Time::ZERO - d)?;
        // A music bed that now runs into the next part ends with this one.
        for id in keep {
            let Some(c) = self.connected.iter().find(|c| c.id == id) else { continue };
            let Some(s) = self.connected_start(c) else { continue };
            let e = s + c.duration;
            if s < new_end && e > new_end + tiny {
                let over = (e - new_end).min(d);
                let out = c.source_in + c.duration;
                self.trim_connected_end(id, Time::ZERO - over, out)?;
            }
        }
        Ok(())
    }

    /// Push: makes `d` of room at `at` in its part of the video. The main-track
    /// clip there (a section) gets `d` longer, carrying the rest of the video
    /// along. In this part, clips `cut` picks that start at or after `at`
    /// move later by `d`; a picture clip running across `at` gets longer at
    /// its end (as far as its file allows: `media_len`), a sound clip running
    /// across it is split and its second half moves. Other clips (a music
    /// bed) stay where they are and are only lengthened at the end, as far
    /// as their file allows. `skip` (the clip being changed) is left alone.
    pub fn open_up(
        &mut self,
        at: Time,
        d: Time,
        skip: Option<ClipId>,
        cut: impl Fn(&Connected) -> bool,
        media_len: impl Fn(MediaId) -> Time,
    ) -> Result<(), EditError> {
        if d <= Time::ZERO {
            return Ok(());
        }
        let tiny = Time::from_secs(1e-4);
        // The part `at` is in; right on its end still counts as this part.
        let Some(span) = self.span_at(at).filter(|s| s.start < at - tiny).or_else(|| self.span_at((at - tiny).max(Time::ZERO))) else { return Ok(()) };
        let here: Vec<(ClipId, Time, Time, bool, bool)> = self
            .connected
            .iter()
            .filter(|c| Some(c.id) != skip)
            .filter_map(|c| {
                let s = self.connected_start(c)?;
                (s < span.end && s + c.duration > span.start).then_some((c.id, s, s + c.duration, cut(c), lane_is_sound(c.lane)))
            })
            .collect();
        let old_end = span.end;
        // The section first, so clips moved below stay inside it.
        let clip_len = self.clips.get(span.index).map(|c| c.media_duration.max(media_len(c.media)));
        if let Some(len) = clip_len {
            if let Some(c) = self.clips.get_mut(span.index) {
                c.media_duration = c.media_duration.max(len);
            }
        }
        self.trim_end(span.id, d)?;
        for (id, s, e, cuts, sound) in here {
            if !cuts {
                // A music bed that reached the end of the part reaches it again.
                if e >= old_end - tiny {
                    if let Some(c) = self.connected.iter().find(|c| c.id == id) {
                        let room = (media_len(c.media) - (c.source_in + c.duration)).max(Time::ZERO);
                        let grow = d.min(room);
                        if grow > Time::ZERO {
                            self.trim_connected_end(id, grow, media_len(c.media))?;
                        }
                    }
                }
                continue;
            }
            if s >= at - tiny {
                self.move_connected(id, s + d, None)?;
            } else if e > at + tiny {
                if sound {
                    let (_, right) = self.split_connected_at(id, at)?;
                    self.move_connected(right, at + d, None)?;
                } else if let Some(c) = self.connected.iter().find(|c| c.id == id) {
                    let len = media_len(c.media);
                    let room = (len - (c.source_in + c.duration)).max(Time::ZERO);
                    let grow = d.min(room);
                    if grow > Time::ZERO {
                        self.trim_connected_end(id, grow, len)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Merge: clips in `ids` that are pieces of one recording, touching on
    /// the same row and carrying on where the one before stopped, become one
    /// clip again (the first piece's look and sound are kept). What sits on
    /// a merged main-track piece moves onto the clip it joined. Returns how
    /// many joins were made, and whether some picked clips could not join
    /// (different files, or a part cut out between them).
    pub fn merge(&mut self, ids: &[ClipId]) -> (usize, bool) {
        let tiny = Time::from_secs(1e-3);
        let mut joined = 0usize;
        let mut leftover = false;
        // Main track: neighbours in order.
        let mut i = 0;
        while i + 1 < self.clips.len() {
            let (a, b) = (&self.clips[i], &self.clips[i + 1]);
            if !(ids.contains(&a.id) && ids.contains(&b.id)) {
                i += 1;
                continue;
            }
            let continues = a.media == b.media && (b.source_in - (a.source_in + a.duration)).secs().abs() < tiny.secs();
            if !continues {
                leftover = true;
                i += 1;
                continue;
            }
            let (keep, gone, at) = (a.id, b.id, a.duration);
            let extra = b.duration;
            for c in self.connected.iter_mut().filter(|c| c.anchor == gone) {
                c.anchor = keep;
                c.offset = c.offset + at;
            }
            for t in self.titles.iter_mut().filter(|t| t.anchor == gone) {
                t.anchor = keep;
                t.offset = t.offset + at;
            }
            for v in self.avatars.iter_mut().filter(|v| v.anchor == gone) {
                v.anchor = keep;
                v.offset = v.offset + at;
            }
            // The cut between them is gone, and so is a transition on it;
            // one at the far end now belongs to the merged clip.
            self.transitions.retain(|t| !(t.after == keep && t.edge == crate::transitions::TransitionEdge::End));
            for t in self.transitions.iter_mut().filter(|t| t.after == gone && t.edge == crate::transitions::TransitionEdge::End) {
                t.after = keep;
            }
            self.clips[i].duration = self.clips[i].duration + extra;
            let _ = self.finish_remove(gone, i + 1);
            joined += 1;
        }
        // Other rows: pieces in time order on each row.
        let mut picked: Vec<(ClipId, i32, Time)> = self
            .connected
            .iter()
            .filter(|c| ids.contains(&c.id))
            .filter_map(|c| self.connected_start(c).map(|s| (c.id, c.lane, s)))
            .collect();
        picked.sort_by(|x, y| x.1.cmp(&y.1).then(x.2.cmp(&y.2)));
        let mut k = 0;
        while k + 1 < picked.len() {
            let (ida, lane_a, sa) = picked[k];
            let (idb, lane_b, sb) = picked[k + 1];
            let (Some(a), Some(b)) = (self.connected.iter().find(|c| c.id == ida).cloned(), self.connected.iter().find(|c| c.id == idb).cloned()) else {
                k += 1;
                continue;
            };
            let touching = lane_a == lane_b && (sb - (sa + a.duration)).secs().abs() < tiny.secs();
            let continues = a.media == b.media && (b.source_in - (a.source_in + a.duration)).secs().abs() < tiny.secs();
            if !(touching && continues) {
                leftover = true;
                k += 1;
                continue;
            }
            // A transition at the far end of the second piece moves to the first.
            self.transitions.retain(|t| !(t.after == ida && t.edge == crate::transitions::TransitionEdge::End));
            for t in self.transitions.iter_mut().filter(|t| t.after == idb && t.edge == crate::transitions::TransitionEdge::End) {
                t.after = ida;
            }
            if let Some(c) = self.connected.iter_mut().find(|c| c.id == ida) {
                c.duration = c.duration + b.duration;
            }
            let _ = self.remove_connected(idb);
            for g in &mut self.link_groups {
                g.retain(|x| *x != idb);
            }
            self.link_groups.retain(|g| g.len() >= 2);
            picked.remove(k + 1);
            joined += 1;
        }
        (joined, leftover)
    }

    /// Magnet: the clips `ids` slide back, row by row, to meet the clip before
    /// them (any size of gap), keeping their order. Returns how many moved.
    pub fn magnet_together(&mut self, ids: &[ClipId]) -> usize {
        self.close_gaps_among(Some(ids), Time::from_secs(f64::MAX / 4.0))
    }

    fn close_gaps_among(&mut self, only: Option<&[ClipId]>, max: Time) -> usize {
        let mut lanes: Vec<i32> = self.connected.iter().filter(|c| only.is_none_or(|o| o.contains(&c.id))).map(|c| c.lane).collect();
        lanes.sort();
        lanes.dedup();
        let mut closed = 0;
        for lane in lanes {
            let mut row: Vec<(ClipId, Time)> = self
                .connected
                .iter()
                .filter(|c| c.lane == lane && only.is_none_or(|o| o.contains(&c.id)))
                .filter_map(|c| self.connected_start(c).map(|s| (c.id, s)))
                .collect();
            row.sort_by_key(|r| r.1);
            let mut prev_end: Option<Time> = None;
            for (id, start) in row {
                let Some(c) = self.connected.iter().find(|c| c.id == id) else { continue };
                let dur = c.duration;
                let mut at = start;
                if let Some(end) = prev_end {
                    let gap = start - end;
                    if gap > Time::ZERO && gap < max && self.move_connected(id, end, None).is_ok() {
                        at = end;
                        closed += 1;
                    }
                }
                prev_end = Some(prev_end.map_or(at + dur, |e| e.max(at + dur)));
            }
        }
        closed
    }

    /// Overwrite, as in other editors: cut away the parts of other clips on
    /// the same row that connected clip `id` now covers, so nothing sits
    /// hidden underneath it. Clips in `keep` (moved together with it) are left
    /// alone. Returns how many pieces were removed.
    pub fn overwrite_under(&mut self, id: ClipId, keep: &[ClipId]) -> Result<usize, EditError> {
        let c = self.connected.iter().find(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
        let (lane, start) = (c.lane, self.connected_start(c).ok_or(EditError::NoSuchClip(id))?);
        let end = start + c.duration;
        let under: Vec<(ClipId, Time, Time)> = self
            .connected
            .iter()
            .filter(|o| o.id != id && o.lane == lane && !keep.contains(&o.id))
            .filter_map(|o| self.connected_start(o).map(|s| (o.id, s, s + o.duration)))
            .filter(|&(_, s, e)| s < end && e > start)
            .collect();
        let mut removed = 0;
        for (oid, s, e) in under {
            let mut hidden = oid;
            if start > s {
                hidden = self.split_connected_at(oid, start)?.1;
            }
            if end < e {
                hidden = self.split_connected_at(hidden, end)?.0;
            }
            self.remove_connected(hidden)?;
            removed += 1;
        }
        Ok(removed)
    }

    pub fn bake_to_one_row(&mut self, ids: &[ClipId]) -> Result<(usize, i32), EditError> {
        // Pictures, or else sound: the rows below the main track work the same,
        // the row nearer the main track (drawn higher) covering the one below.
        // First, clips overlapping on the SAME row: the one drawn on top (added
        // later) wins and the hidden parts under it go.
        let mut tops: Vec<ClipId> = Vec::new();
        let order: Vec<ClipId> = self.connected.iter().rev().filter(|c| ids.contains(&c.id)).map(|c| c.id).collect();
        let mut same_row = 0;
        for id in order {
            if self.connected.iter().any(|c| c.id == id) {
                same_row += self.overwrite_under(id, &tops)?;
                tops.push(id);
            }
        }
        let ids: Vec<ClipId> = ids.iter().copied().filter(|id| self.connected.iter().any(|c| c.id == *id)).collect();
        let ids = &ids[..];
        let pictures = self.connected.iter().filter(|c| ids.contains(&c.id) && is_picture_lane(c.lane)).count();
        let sound = pictures < 2;
        // (id, lane, start, end), top row first.
        let mut stack: Vec<(ClipId, i32, Time, Time)> = self
            .connected
            .iter()
            .filter(|c| ids.contains(&c.id) && if sound { c.lane < 0 && c.lane > BG_LANE_BASE } else { is_picture_lane(c.lane) })
            .filter_map(|c| self.connected_start(c).map(|s| (c.id, c.lane, s, s + c.duration)))
            .collect();
        if stack.len() < 2 {
            // Only one row: what overlapped on it is already sorted out above.
            return if same_row > 0 { Ok((tops.len(), self.connected.iter().find(|c| Some(c.id) == tops.first().copied()).map_or(0, |c| c.lane))) } else { Err(EditError::NothingThere) };
        }
        stack.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
        // Pictures end on the lowest row used; sound on the highest (nearest the main track).
        let row = if sound { stack.iter().map(|c| c.1).max() } else { stack.iter().map(|c| c.1).min() }.unwrap_or(0);
        let mut covered: Vec<(i32, Time, Time)> = Vec::new();
        let mut kept: Vec<ClipId> = Vec::new();
        for &(id, lane, start, end) in &stack {
            // What is left of this clip: (id, start, end) pieces.
            let mut pieces = vec![(id, start, end)];
            for &(_, a, b) in covered.iter().filter(|c| c.0 > lane) {
                let mut next = Vec::new();
                for (mut pid, ps, pe) in pieces {
                    if b <= ps || a >= pe {
                        next.push((pid, ps, pe));
                        continue;
                    }
                    if a > ps {
                        let (left, right) = self.split_connected_at(pid, a)?;
                        next.push((left, ps, a));
                        pid = right;
                    }
                    if b < pe {
                        let (hidden, right) = self.split_connected_at(pid, b)?;
                        self.remove_connected(hidden)?;
                        next.push((right, b, pe));
                    } else {
                        self.remove_connected(pid)?;
                    }
                }
                pieces = next;
            }
            covered.push((lane, start, end));
            kept.extend(pieces.iter().map(|p| p.0));
        }
        for &id in &kept {
            self.set_lane(id, row)?;
        }
        Ok((kept.len(), row))
    }

    /// Move the start of a clip by `delta` (positive = cut more off the
    /// front). Later clips ripple. Connected clips stay on the same picture.
    pub fn trim_start(&mut self, id: ClipId, delta: Time) -> Result<(), EditError> {
        let i = self.index_of(id)?;
        let c = &mut self.clips[i];
        if c.duration - delta <= Time::ZERO {
            return Err(EditError::TooShort);
        }
        let stretchable = c.media_duration >= Time::from_secs(3600.0);
        if !stretchable && c.source_in + delta < Time::ZERO {
            return Err(EditError::OutOfMedia);
        }
        c.source_in = (c.source_in + delta).max(Time::ZERO);
        for fx in &mut c.effects { fx.shift_keys(Time::ZERO - delta); }
        c.duration -= delta;
        for t in self.titles.iter_mut().filter(|t| t.anchor == id) {
            t.offset -= delta; // stays on the same picture
        }
        for avatar in self.avatars.iter_mut().filter(|a| a.anchor == id) {
            avatar.offset -= delta;
        }
        for con in self.connected.iter_mut().filter(|con| con.anchor == id) {
            if !con.linked {
                con.offset -= delta; // stays on the same picture
                continue;
            }
            if delta > Time::ZERO {
                // Cut the linked clip where the picture was cut.
                con.offset -= delta;
                if con.offset < Time::ZERO {
                    for fx in &mut con.effects { fx.shift_keys(con.offset); }
                    con.source_in -= con.offset;
                    con.duration += con.offset;
                    con.offset = Time::ZERO;
                }
            } else if con.offset == Time::ZERO && con.source_in + delta >= Time::ZERO {
                // Flush with the old start: grow with the picture.
                con.source_in += delta;
                for fx in &mut con.effects { fx.shift_keys(Time::ZERO - delta); }
                con.duration -= delta;
            } else {
                con.offset -= delta;
            }
        }
        self.drop_empty_linked();
        Ok(())
    }

    /// A linked clip trimmed down to nothing goes.
    fn drop_empty_linked(&mut self) {
        let lens: std::collections::HashMap<ClipId, Time> = self.clips.iter().map(|c| (c.id, c.duration)).collect();
        self.connected.retain(|c| !c.linked || (c.duration > Time::ZERO && lens.get(&c.anchor).is_some_and(|l| c.offset < *l)));
    }

    /// Move the end of a clip by `delta` (negative = cut more off the end).
    /// Later clips ripple.
    pub fn trim_end(&mut self, id: ClipId, delta: Time) -> Result<(), EditError> {
        let i = self.index_of(id)?;
        let c = &mut self.clips[i];
        if c.duration + delta <= Time::ZERO {
            return Err(EditError::TooShort);
        }
        if c.source_out() + delta > c.media_duration {
            return Err(EditError::OutOfMedia);
        }
        let old = c.duration;
        c.duration += delta;
        let new = c.duration;
        for con in self.connected.iter_mut().filter(|con| con.anchor == id && con.linked) {
            let end = con.offset + con.duration;
            if delta < Time::ZERO && end > new {
                con.duration = new - con.offset; // cut where the picture ends
            } else if delta > Time::ZERO && end == old {
                con.duration += delta; // flush with the old end: grow with it
            }
        }
        self.drop_empty_linked();
        Ok(())
    }

    /// Roll the cut point between `left_id` and the clip immediately after it
    /// by `delta` (positive = later cut, growing `left` and shrinking `right`).
    /// Total timeline duration stays unchanged.
    pub fn roll_edit(&mut self, left_id: ClipId, delta: Time) -> Result<(), EditError> {
        let i = self.index_of(left_id)?;
        if i + 1 >= self.clips.len() {
            return Err(EditError::NothingThere);
        }
        let left = &self.clips[i];
        let right = &self.clips[i + 1];
        if left.duration + delta <= Time::ZERO || right.duration - delta <= Time::ZERO {
            return Err(EditError::TooShort);
        }
        let right_stretchable = right.media_duration >= Time::from_secs(3600.0);
        if left.source_out() + delta > left.media_duration || (!right_stretchable && right.source_in + delta < Time::ZERO) {
            return Err(EditError::OutOfMedia);
        }
        let right_id = right.id;
        self.trim_end(left_id, delta)?;
        self.trim_start(right_id, delta)?;
        Ok(())
    }

    /// Slip a clip's source window by `delta` without changing its duration or
    /// position on the timeline.
    pub fn slip_clip(&mut self, id: ClipId, delta: Time) -> Result<(), EditError> {
        let i = self.index_of(id)?;
        let c = &mut self.clips[i];
        if c.source_in + delta < Time::ZERO || c.source_out() + delta > c.media_duration {
            return Err(EditError::OutOfMedia);
        }
        c.source_in += delta;
        Ok(())
    }

    /// Slip a connected clip's source window by `delta`: the same length at
    /// the same place on the timeline, showing a different part of its file.
    /// `media_duration` is the file's length (zero if unknown: no end check).
    pub fn slip_connected(&mut self, id: ClipId, delta: Time, media_duration: Time) -> Result<(), EditError> {
        let c = self.connected.iter_mut().find(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
        let new_in = c.source_in + delta;
        if new_in < Time::ZERO || (media_duration > Time::ZERO && new_in + c.duration > media_duration) {
            return Err(EditError::OutOfMedia);
        }
        c.source_in = new_in;
        Ok(())
    }

    /// Slide a clip along the timeline by `delta` (positive = move later),
    /// trimming its left and right neighbors so total duration stays unchanged.
    pub fn slide_clip(&mut self, id: ClipId, delta: Time) -> Result<(), EditError> {
        let i = self.index_of(id)?;
        if i == 0 || i + 1 >= self.clips.len() {
            return Err(EditError::NothingThere);
        }
        let prev = &self.clips[i - 1];
        let next = &self.clips[i + 1];
        if prev.duration + delta <= Time::ZERO || next.duration - delta <= Time::ZERO {
            return Err(EditError::TooShort);
        }
        if prev.source_out() + delta > prev.media_duration || next.source_in + delta < Time::ZERO {
            return Err(EditError::OutOfMedia);
        }
        let prev_id = prev.id;
        let next_id = next.id;
        self.trim_end(prev_id, delta)?;
        self.trim_start(next_id, delta)?;
        Ok(())
    }

    /// Reorder: put the clip at `new_index` (clamped). Its connected clips
    /// come with it.
    pub fn move_clip(&mut self, id: ClipId, new_index: usize) -> Result<(), EditError> {
        let i = self.index_of(id)?;
        let clip = self.clips.remove(i);
        let new_index = new_index.min(self.clips.len());
        self.clips.insert(new_index, clip);
        Ok(())
    }

    /// Attach a clip to the storyline clip `anchor`, `offset` after its start.
    #[allow(clippy::too_many_arguments)]
    pub fn connect(
        &mut self,
        anchor: ClipId,
        offset: Time,
        media: MediaId,
        name: &str,
        source_in: Time,
        duration: Time,
        lane: i32,
    ) -> Result<ClipId, EditError> {
        self.index_of(anchor)?;
        if duration <= Time::ZERO {
            return Err(EditError::ZeroLength);
        }
        let id = self.new_id();
        self.connected.push(Connected {
            id,
            media,
            name: name.into(),
            anchor,
            offset,
            source_in,
            duration,
            lane,
            linked: false,
            blurred_background: false,
            grade: Grade::default(),
            sound: Sound::default(),
            motion: Motion::default(),
            effects: Vec::new(),
        });
        Ok(id)
    }

    /// Add a muted, editable background copy that follows its storyline clip.
    pub fn connect_blurred_background(&mut self, id: ClipId, lane: i32, scale: f32) -> Result<ClipId, EditError> {
        if let Some(existing) = self.connected.iter().find(|c| {
            c.anchor == id && c.linked && c.blurred_background && bg_row(c.lane).is_some()
        }) {
            return Ok(existing.id);
        }
        let clip = self.clip(id).ok_or(EditError::NoSuchClip(id))?;
        let name = format!("Blurred background · {}", clip.name);
        let bg = self.connect(id, Time::ZERO, clip.media, &name, clip.source_in, clip.duration, lane)?;
        let copy = self.connected.last_mut().expect("connect just appended the background");
        copy.linked = true;
        copy.blurred_background = true;
        copy.sound.mute = true;
        copy.motion.base.scale = scale;
        let mut blur = Effect::new("blur");
        blur.amount = 0.8;
        copy.effects.push(blur);
        Ok(bg)
    }

    /// Link or unlink a connected clip to its clip's picture.
    pub fn set_linked(&mut self, id: ClipId, linked: bool) -> Result<(), EditError> {
        let c = self.connected.iter_mut().find(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
        c.linked = linked;
        Ok(())
    }

    /// Move a connected clip to another lane (1, 2, ... above the
    /// storyline; -1, -2, ... below). Lane 0 is the storyline itself, so it
    /// is refused. Whether the clip has a picture is not known here, so
    /// keeping video above and sound below is up to the caller.
    pub fn set_lane(&mut self, id: ClipId, lane: i32) -> Result<(), EditError> {
        if lane == 0 {
            return Err(EditError::StorylineLane);
        }
        let c = self.connected.iter_mut().find(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
        c.lane = lane;
        Ok(())
    }

    /// Move a connected clip to `target_time` on the timeline (re-anchoring
    /// it to whichever storyline clip sits there) and optionally to `new_lane`.
    pub fn move_connected(&mut self, id: ClipId, target_time: Time, new_lane: Option<i32>) -> Result<(), EditError> {
        if let Some(lane) = new_lane {
            if lane == 0 {
                return Err(EditError::StorylineLane);
            }
        }
        let spans = self.spans();
        if spans.is_empty() {
            return Err(EditError::NothingThere);
        }
        let clamped = target_time.max(Time::ZERO);
        let span = spans
            .iter()
            .find(|s| clamped < s.end)
            .or_else(|| spans.last())
            .ok_or(EditError::NothingThere)?;
        let offset = if clamped >= span.start {
            clamped - span.start
        } else {
            Time::ZERO
        };
        let anchor = span.id;
        let c = self.connected.iter_mut().find(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
        c.anchor = anchor;
        c.offset = offset;
        if let Some(lane) = new_lane {
            c.lane = lane;
        }
        Ok(())
    }

    /// Move a storyline clip (`id`) onto a connected track (`lane`, e.g. `1` for V2)
    /// at `target_time`, keeping any other storyline clips and unlinked connected
    /// clips intact. Fails if `id` is the only storyline clip left.
    pub fn move_storyline_to_connected(&mut self, id: ClipId, target_time: Time, lane: i32) -> Result<(), EditError> {
        if lane == 0 {
            return Err(EditError::StorylineLane);
        }
        if self.clips.len() <= 1 {
            return Err(EditError::NothingThere);
        }
        // Sound linked to this clip (a voice recorded with it) goes along
        // with it, instead of being deleted with its old place on the main
        // track. It can't stay linked: only main-track clips have linked sound.
        let followers: Vec<(ClipId, Time)> = self.connected.iter().filter(|c| c.anchor == id && c.linked).map(|c| (c.id, c.offset)).collect();
        for c in &mut self.connected {
            if c.anchor == id {
                c.linked = false;
            }
        }
        let clip = self.remove_keep_unlinked(id)?;
        let spans = self.spans();
        let clamped = target_time.max(Time::ZERO);
        let span = spans
            .iter()
            .find(|s| clamped < s.end)
            .or_else(|| spans.last())
            .ok_or(EditError::NothingThere)?;
        let offset = if clamped >= span.start { clamped - span.start } else { Time::ZERO };
        let new_id = self.connect(span.id, offset, clip.media, &clip.name, clip.source_in, clip.duration, lane)?;
        if let Some(c) = self.connected.iter_mut().find(|c| c.id == new_id) {
            c.grade = clip.grade;
            c.sound = clip.sound;
            c.motion = clip.motion;
            c.effects = clip.effects;
        }
        let moved_to = span.start + offset;
        for (follower, rel) in followers {
            self.move_connected(follower, moved_to + rel, None)?;
        }
        Ok(())
    }

    /// Bring a clip from a track above or below down onto the main track, at
    /// storyline position `index`, keeping its look, sound and motion. Later
    /// clips move along to make room. `media_duration` is the length of its
    /// file, which the main track needs for trimming.
    pub fn move_connected_to_storyline(&mut self, id: ClipId, index: usize, media_duration: Time) -> Result<ClipId, EditError> {
        let c = self.connected.iter().find(|c| c.id == id).cloned().ok_or(EditError::NoSuchClip(id))?;
        if c.duration <= Time::ZERO {
            return Err(EditError::ZeroLength);
        }
        self.remove_connected(id)?;
        let new = self.insert(index, c.media, &c.name, c.source_in, c.duration, media_duration.max(c.source_in + c.duration))?;
        let i = self.index_of(new)?;
        let clip = &mut self.clips[i];
        clip.grade = c.grade;
        clip.sound = c.sound;
        clip.motion = c.motion;
        clip.effects = c.effects;
        Ok(new)
    }

    /// Fill part of a Gap Clip (what the Position tool leaves behind) with a
    /// picture `len` long, dropped at `at`. It goes where it was dropped, pulled
    /// back so it fits inside the gap, and the rest of the gap stays a gap, so
    /// nothing else on the timeline moves.
    pub fn fill_gap(&mut self, at: Time, media: MediaId, name: &str, len: Time, media_duration: Time) -> Result<ClipId, EditError> {
        let span = self.span_at(at).ok_or(EditError::NothingThere)?;
        if self.clips[span.index].name != "Gap" {
            return Err(EditError::NothingThere);
        }
        let len = len.min(span.end - span.start);
        if len <= Time::ZERO {
            return Err(EditError::ZeroLength);
        }
        let start = at.max(span.start).min(span.end - len);
        if start > span.start {
            self.split_at(start)?;
        }
        let end = start + len;
        if end < span.end {
            self.split_at(end)?;
        }
        let i = self.span_at(start).map(|s| s.index).ok_or(EditError::NothingThere)?;
        let c = &mut self.clips[i];
        c.media = media;
        c.name = name.into();
        c.source_in = Time::ZERO;
        c.duration = len;
        c.media_duration = media_duration.max(len);
        c.audio_detached = false;
        Ok(c.id)
    }

    /// Trim the start of a connected clip by `delta` (positive shortens from the
    /// left, negative extends earlier up to `source_in == 0`).
    pub fn trim_connected_start(&mut self, id: ClipId, delta: Time) -> Result<(), EditError> {
        self.trim_connected_start_ext(id, delta, Time::ZERO)
    }

    /// Trim the start of a connected clip, allowing still images and backgrounds
    /// (`media_duration >= 3600s`) to extend leftward past `source_in == 0`.
    pub fn trim_connected_start_ext(&mut self, id: ClipId, delta: Time, media_duration: Time) -> Result<(), EditError> {
        let idx = self.connected.iter().position(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
        let cur_start = self.connected_start(&self.connected[idx]).ok_or(EditError::NoSuchClip(id))?;
        let new_start = (cur_start + delta).max(Time::ZERO);
        let actual_delta = new_start - cur_start;
        let stretchable = media_duration >= Time::from_secs(3600.0);
        let c = &self.connected[idx];
        let new_in = c.source_in + actual_delta;
        let new_dur = c.duration - actual_delta;
        if !stretchable && new_in < Time::ZERO {
            return Err(EditError::OutOfMedia);
        }
        if new_dur <= Time::ZERO {
            return Err(EditError::ZeroLength);
        }
        let spans = self.spans();
        let (anchor, offset) = spans
            .iter()
            .find(|s| new_start < s.end)
            .or_else(|| spans.last())
            .map(|s| (s.id, (new_start - s.start).max(Time::ZERO)))
            .unwrap_or((self.connected[idx].anchor, (self.connected[idx].offset + actual_delta).max(Time::ZERO)));
        let c = &mut self.connected[idx];
        c.source_in = new_in.max(Time::ZERO);
        for fx in &mut c.effects { fx.shift_keys(Time::ZERO - actual_delta); }
        c.duration = new_dur;
        c.anchor = anchor;
        c.offset = offset;
        Ok(())
    }

    /// Trim the end of a connected clip by `delta` (positive extends up to
    /// `media_duration`, negative shortens from the right).
    pub fn trim_connected_end(&mut self, id: ClipId, delta: Time, media_duration: Time) -> Result<(), EditError> {
        let c = self.connected.iter_mut().find(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
        let new_dur = c.duration + delta;
        if new_dur <= Time::ZERO {
            return Err(EditError::ZeroLength);
        }
        if c.source_in + new_dur > media_duration {
            return Err(EditError::OutOfMedia);
        }
        c.duration = new_dur;
        Ok(())
    }

    /// Append a slice of the opening clip (`tail` duration, clamped to the
    /// first clip's length) to the end of the storyline so Shorts loop cleanly
    /// back into the opening.
    pub fn append_seamless_loop_tail(&mut self, tail: Time) -> Result<ClipId, EditError> {
        let first = self.clips.first().cloned().ok_or(EditError::NothingThere)?;
        let len = tail.min(first.duration);
        if len <= Time::ZERO {
            return Err(EditError::ZeroLength);
        }
        let id = self.append(first.media, &format!("{} (Loop)", first.name), first.source_in, len, first.media_duration)?;
        if let Some(c) = self.clips.last_mut() {
            c.grade = first.grade;
            c.sound = first.sound;
            c.motion = first.motion;
            c.effects = first.effects;
            c.audio_detached = first.audio_detached;
        }
        Ok(id)
    }

    /// Add a marker at `at` (clamped to >= 0) and return its id.
    pub fn add_marker(&mut self, at: Time, name: &str, color: u8) -> ClipId {
        let id = self.new_id();
        self.markers.push(Marker { id, at: at.max(Time::ZERO), name: name.into(), color });
        self.markers.sort_by_key(|m| m.at);
        id
    }

    pub fn remove_marker(&mut self, id: ClipId) -> bool {
        let before = self.markers.len();
        self.markers.retain(|m| m.id != id);
        self.markers.len() != before
    }

    /// Formats markers as YouTube chapter timestamps (`0:00 Name`).
    pub fn youtube_chapters(&self) -> String {
        self.markers
            .iter()
            .map(|m| {
                let s = m.at.secs().floor().max(0.0) as u64;
                let h = s / 3600;
                let min = (s % 3600) / 60;
                let sec = s % 60;
                if h > 0 {
                    format!("{h}:{min:02}:{sec:02} {}", m.name)
                } else {
                    format!("{min}:{sec:02} {}", m.name)
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    // ---- groups ----------------------------------------------------------

    pub fn group(&self, id: GroupId) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// The group a storyline clip belongs to.
    pub fn group_of(&self, clip: ClipId) -> Option<&Group> {
        self.groups.iter().find(|g| g.clips.contains(&clip))
    }

    pub fn group_span(&self, id: GroupId) -> Option<GroupSpan> {
        let g = self.group(id)?;
        let spans = self.spans();
        let mine: Vec<&Span> = spans.iter().filter(|s| g.clips.contains(&s.id)).collect();
        let (a, b) = (mine.first()?, mine.last()?);
        Some(GroupSpan { start: a.start, end: b.end, first: a.index, last: b.index })
    }

    /// Groups in storyline order.
    pub fn groups_in_order(&self) -> Vec<(&Group, GroupSpan)> {
        let mut out: Vec<_> = self.groups.iter().filter_map(|g| Some((g, self.group_span(g.id)?))).collect();
        out.sort_by_key(|(_, s)| s.first);
        out
    }

    /// Put storyline clips in a new group. Clips leave any group they were in.
    pub fn make_group(&mut self, name: &str, clips: &[ClipId]) -> Result<GroupId, EditError> {
        for id in clips {
            self.index_of(*id)?;
        }
        if clips.is_empty() {
            return Err(EditError::NothingThere);
        }
        for g in &mut self.groups {
            g.clips.retain(|c| !clips.contains(c));
        }
        self.groups.retain(|g| !g.clips.is_empty());
        let id = self.new_id();
        let colour = (self.groups.len() % 8) as u8;
        self.groups.push(Group { id, name: name.into(), colour, clips: clips.to_vec(), compound: false });
        Ok(id)
    }

    /// Collapse a run of storyline clips into a Compound Clip. Every clip
    /// between the first and last given is included, so the block is whole.
    pub fn make_compound(&mut self, name: &str, clips: &[ClipId]) -> Result<GroupId, EditError> {
        let mut idx = Vec::with_capacity(clips.len());
        for id in clips {
            idx.push(self.index_of(*id)?);
        }
        let (Some(&a), Some(&b)) = (idx.iter().min(), idx.iter().max()) else {
            return Err(EditError::NothingThere);
        };
        let run: Vec<ClipId> = self.clips[a..=b].iter().map(|c| c.id).collect();
        let id = self.make_group(name, &run)?;
        if let Some(g) = self.groups.iter_mut().find(|g| g.id == id) {
            g.compound = true;
        }
        Ok(id)
    }

    /// Collapse (`true`) or open (`false`) a group's Compound Clip.
    pub fn set_compound(&mut self, id: GroupId, on: bool) -> Result<(), EditError> {
        let g = self.groups.iter_mut().find(|g| g.id == id).ok_or(EditError::NoSuchClip(id))?;
        g.compound = on;
        Ok(())
    }

    /// The collapsed Compound Clip a storyline clip is inside, if any.
    pub fn compound_of(&self, clip: ClipId) -> Option<&Group> {
        self.group_of(clip).filter(|g| g.compound)
    }

    /// FCPX Position tool: move a storyline clip to timeline time `at`
    /// without rippling anything. The space it leaves becomes a Gap Clip
    /// (`gap_media`), and it overwrites whatever it lands on. Clips hanging
    /// off it travel with it; unlinked clips on what it covers re-attach to
    /// it so they keep their place. Returns the moved clip's new id.
    pub fn position_clip(&mut self, id: ClipId, at: Time, gap_media: MediaId) -> Result<ClipId, EditError> {
        let i = self.index_of(id)?;
        let at = at.max(Time::ZERO);
        let moved = self.clips[i].clone();
        let dur = moved.duration;
        let riders: Vec<Connected> = self.connected.iter().filter(|c| c.anchor == id).cloned().collect();
        self.connected.retain(|c| c.anchor != id);
        let (rider_titles, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.titles).into_iter().partition(|t| t.anchor == id);
        self.titles = keep;
        let (rider_avatars, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut self.avatars)
            .into_iter().partition(|avatar| avatar.anchor == id);
        self.avatars = keep;
        self.transitions.retain(|t| t.after != id);
        // Leave a gap of the same length in its place (same id, so nothing
        // after it moves).
        {
            let c = &mut self.clips[i];
            c.media = gap_media;
            c.name = "Gap".into();
            c.source_in = Time::ZERO;
            c.media_duration = dur;
            c.grade = Grade::default();
            c.sound = Sound::default();
            c.motion = Motion::default();
            c.effects.clear();
            c.audio_detached = false;
        }
        let story = self.storyline_duration();
        if at > story {
            self.append(gap_media, "Gap", Time::ZERO, at - story, at - story)?;
        }
        let end = at + dur;
        for cut in [at, end] {
            if cut < self.storyline_duration() {
                match self.split_at(cut) {
                    Ok(_) | Err(EditError::OnEdge) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        let spans = self.spans();
        let inside: Vec<Span> = spans.iter().filter(|s| s.start >= at && s.end <= end).copied().collect();
        let index = spans.iter().position(|s| s.start >= at).unwrap_or(self.clips.len());
        let new_id = self.new_id();
        for s in &inside {
            for c in self.connected.iter_mut().filter(|c| c.anchor == s.id && !c.linked) {
                c.offset = s.start + c.offset - at;
                c.anchor = new_id;
            }
            for t in self.titles.iter_mut().filter(|t| t.anchor == s.id) {
                t.offset = s.start + t.offset - at;
                t.anchor = new_id;
            }
            for avatar in self.avatars.iter_mut().filter(|a| a.anchor == s.id) {
                avatar.offset = s.start + avatar.offset - at;
                avatar.anchor = new_id;
            }
        }
        for s in &inside {
            self.connected.retain(|c| c.anchor != s.id);
            let idx = self.index_of(s.id)?;
            self.finish_remove(s.id, idx)?;
        }
        let mut clip = moved;
        clip.id = new_id;
        self.clips.insert(index.min(self.clips.len()), clip);
        for mut c in riders {
            c.anchor = new_id;
            self.connected.push(c);
        }
        for mut t in rider_titles {
            t.anchor = new_id;
            self.titles.push(t);
        }
        for mut avatar in rider_avatars {
            avatar.anchor = new_id;
            self.avatars.push(avatar);
        }
        // A gap at the very end does nothing: drop it.
        while self.clips.len() > 1 && self.clips.last().is_some_and(|c| c.media == gap_media && c.id != new_id) {
            let gid = self.clips[self.clips.len() - 1].id;
            self.remove_keep_unlinked(gid)?;
        }
        Ok(new_id)
    }

    /// Shift all video layers up by one track (`V1 -> V2`, `V2 -> V3`, …) and
    /// place a full-length `gap_media` Background clip on `V1` underneath them.
    pub fn shift_video_up(&mut self, gap_media: MediaId) -> Result<ClipId, EditError> {
        let total = self.duration();
        if self.clips.is_empty() || total <= Time::ZERO {
            return Err(EditError::NothingThere);
        }
        let bg_id = self.new_id();
        let spans = self.spans();

        let conn_starts: Vec<Option<Time>> = self.connected.iter().map(|c| self.connected_start(c)).collect();
        for (c, st) in self.connected.iter_mut().zip(conn_starts) {
            if let Some(s) = st {
                c.anchor = bg_id;
                c.offset = s;
            }
            if c.lane > 0 {
                c.lane += 1;
            }
        }

        let title_starts: Vec<Option<Time>> = self.titles.iter().map(|t| self.title_start(t)).collect();
        let avatar_starts: Vec<_> = self.avatars.iter().map(|a| self.avatar_start(a)).collect();
        for (avatar, start) in self.avatars.iter_mut().zip(avatar_starts) {
            if let Some(start) = start {
                avatar.anchor = bg_id;
                avatar.offset = start;
            }
        }
        for (ti, st) in self.titles.iter_mut().zip(title_starts) {
            if let Some(s) = st {
                ti.anchor = bg_id;
                ti.offset = s;
            }
        }

        let old_clips = std::mem::take(&mut self.clips);
        for (clip, span) in old_clips.into_iter().zip(spans) {
            let new_cid = self.new_id();
            for g in &mut self.groups {
                for id in &mut g.clips {
                    if *id == clip.id {
                        *id = new_cid;
                    }
                }
            }
            self.connected.push(Connected {
                id: new_cid,
                media: clip.media,
                name: clip.name,
                anchor: bg_id,
                offset: span.start,
                source_in: clip.source_in,
                duration: clip.duration,
                lane: 1,
                linked: false,
                blurred_background: false,
                grade: clip.grade,
                sound: clip.sound,
                motion: clip.motion,
                effects: clip.effects,
            });
        }

        self.clips.push(Clip {
            id: bg_id,
            media: gap_media,
            name: "Background".into(),
            source_in: Time::ZERO,
            duration: total,
            media_duration: total,
            grade: Grade::default(),
            sound: Sound::default(),
            motion: Motion::default(),
            effects: Vec::new(),
            audio_detached: true,
        });
        Ok(bg_id)
    }

    /// Remove the group. Its clips stay where they are.
    pub fn ungroup(&mut self, id: GroupId) -> Result<(), EditError> {
        let i = self.groups.iter().position(|g| g.id == id).ok_or(EditError::NoSuchClip(id))?;
        self.groups.remove(i);
        Ok(())
    }

    pub fn rename_group(&mut self, id: GroupId, name: &str) -> Result<(), EditError> {
        let g = self.groups.iter_mut().find(|g| g.id == id).ok_or(EditError::NoSuchClip(id))?;
        g.name = name.into();
        Ok(())
    }

    /// Move a whole group so its first clip lands at storyline `index`
    /// (counted without the group's own clips). Connected clips come along.
    pub fn move_group(&mut self, id: GroupId, index: usize) -> Result<(), EditError> {
        let members = self.group(id).ok_or(EditError::NoSuchClip(id))?.clips.clone();
        let (mut block, rest): (Vec<Clip>, Vec<Clip>) = std::mem::take(&mut self.clips).into_iter().partition(|c| members.contains(&c.id));
        self.clips = rest;
        let at = index.min(self.clips.len());
        self.clips.splice(at..at, block.drain(..));
        Ok(())
    }

    /// Delete every clip in a group, and the group. Later clips close up.
    pub fn delete_group(&mut self, id: GroupId) -> Result<(), EditError> {
        let members = self.group(id).ok_or(EditError::NoSuchClip(id))?.clips.clone();
        for clip in members {
            self.remove(clip)?;
        }
        self.groups.retain(|g| g.id != id);
        Ok(())
    }

    /// Checks the rules every edit must keep. Used by tests and on load.
    pub fn check(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for c in &self.clips {
            if c.duration <= Time::ZERO {
                return Err(format!("clip {} has no length", c.id));
            }
            if c.source_in < Time::ZERO || c.source_out() > c.media_duration {
                return Err(format!("clip {} reads outside its media", c.id));
            }
            if !seen.insert(c.id) {
                return Err(format!("duplicate id {}", c.id));
            }
        }
        // Gap check: spans must tile [0, duration) exactly.
        let mut t = Time::ZERO;
        for s in self.spans() {
            if s.start != t {
                return Err(format!("gap or overlap before clip {}", s.id));
            }
            t = s.end;
        }
        for c in &self.connected {
            if !seen.insert(c.id) {
                return Err(format!("duplicate id {}", c.id));
            }
            if self.clip(c.anchor).is_none() {
                return Err(format!("connected clip {} has no anchor", c.id));
            }
            if c.duration <= Time::ZERO {
                return Err(format!("connected clip {} has no length", c.id));
            }
        }
        for t in &self.titles {
            if self.clip(t.anchor).is_none() || t.duration <= Time::ZERO || !seen.insert(t.id) {
                return Err(format!("title {} is broken", t.id));
            }
        }
        for avatar in &self.avatars {
            if self.clip(avatar.anchor).is_none() || avatar.duration <= Time::ZERO || !seen.insert(avatar.id) {
                return Err(format!("avatar {} is broken", avatar.id));
            }
        }
        for t in &self.transitions {
            let exists = self.clip(t.after).is_some() || self.connected.iter().any(|c| c.id == t.after);
            if !exists || t.duration <= Time::ZERO || !seen.insert(t.id) {
                return Err(format!("transition {} is broken", t.id));
            }
        }
        let mut grouped = std::collections::HashSet::new();
        for g in &self.groups {
            if g.clips.is_empty() {
                return Err(format!("group {} is empty", g.id));
            }
            for c in &g.clips {
                if self.clip(*c).is_none() || !grouped.insert(*c) {
                    return Err(format!("group {} lists clip {} wrongly", g.id, c));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifting_a_clip_keeps_its_linked_voice_and_takes_it_along() {
        let mut t = Timeline::default();
        let a = t.append(1, "intro", Time::ZERO, Time::from_secs(4.0), Time::from_secs(10.0)).unwrap();
        let b = t.append(2, "gameplay", Time::ZERO, Time::from_secs(6.0), Time::from_secs(10.0)).unwrap();
        // A voice recorded with the gameplay, 1 s in.
        let voice = t.connect(b, Time::from_secs(1.0), 3, "voice", Time::ZERO, Time::from_secs(2.0), -1).unwrap();
        t.connected.iter_mut().find(|c| c.id == voice).unwrap().linked = true;
        t.move_storyline_to_connected(b, Time::from_secs(2.0), 1).unwrap();
        // The voice is still there, 1 s after where the gameplay went.
        let v = t.connected.iter().find(|c| c.id == voice).expect("the voice was deleted");
        let picture = t.connected.iter().find(|c| c.media == 2).unwrap();
        let (vs, ps) = (t.connected_start(v).unwrap(), t.connected_start(picture).unwrap());
        assert_eq!(vs - ps, Time::from_secs(1.0));
        assert_eq!(t.clips.len(), 1);
        assert_eq!(t.clips[0].id, a);
    }

    #[test]
    fn a_clip_from_a_track_above_can_come_down_to_the_main_track() {
        let mut t = Timeline::default();
        t.append(1, "a", Time::ZERO, Time::from_secs(4.0), Time::from_secs(10.0)).unwrap();
        let b = t.append(2, "b", Time::ZERO, Time::from_secs(4.0), Time::from_secs(10.0)).unwrap();
        let over = t.connect(b, Time::from_secs(1.0), 3, "over", Time::from_secs(2.0), Time::from_secs(3.0), 1).unwrap();
        t.connected.iter_mut().find(|c| c.id == over).unwrap().sound.mute = true;
        let new = t.move_connected_to_storyline(over, 1, Time::from_secs(9.0)).unwrap();
        assert!(t.connected.is_empty());
        let names: Vec<&str> = t.clips.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["a", "over", "b"]);
        let c = t.clip(new).unwrap();
        assert_eq!((c.source_in, c.duration), (Time::from_secs(2.0), Time::from_secs(3.0)));
        // Its settings come with it.
        assert!(c.sound.mute);
        assert!(t.move_connected_to_storyline(over, 0, Time::from_secs(9.0)).is_err());
    }
    use crate::history::History;

    #[test]
    fn a_picture_dropped_in_a_gap_fills_part_of_it_and_nothing_moves() {
        let gap = 99;
        let mut t = Timeline::default();
        let a = t.append(1, "a", s(0.0), s(4.0), s(10.0)).unwrap();
        let g = t.append(gap, "Gap", s(0.0), s(6.0), s(6.0)).unwrap();
        t.append(3, "c", s(0.0), s(4.0), s(10.0)).unwrap();
        let _ = (a, g);
        // 2 s picture dropped 3 s into the gap (at 7 s): it sits there, gap either side.
        t.fill_gap(s(7.0), 7, "pic", s(2.0), s(2.0)).unwrap();
        let shape: Vec<_> = t.spans().iter().map(|sp| (t.clips[sp.index].media, sp.start, sp.end)).collect();
        assert_eq!(shape, vec![(1, s(0.0), s(4.0)), (gap, s(4.0), s(7.0)), (7, s(7.0), s(9.0)), (gap, s(9.0), s(10.0)), (3, s(10.0), s(14.0))]);
        // Dropped near the end of a gap it is pulled back to fit, and a long picture takes the whole gap.
        let mut t2 = Timeline::default();
        t2.append(1, "a", s(0.0), s(4.0), s(10.0)).unwrap();
        t2.append(gap, "Gap", s(0.0), s(6.0), s(6.0)).unwrap();
        t2.fill_gap(s(9.5), 7, "pic", s(5.0), s(5.0)).unwrap();
        let shape2: Vec<_> = t2.spans().iter().map(|sp| (t2.clips[sp.index].media, sp.start, sp.end)).collect();
        assert_eq!(shape2, vec![(1, s(0.0), s(4.0)), (gap, s(4.0), s(5.0)), (7, s(5.0), s(10.0))]);
        // Not a gap: refused.
        assert!(t2.fill_gap(s(1.0), 7, "pic", s(1.0), s(1.0)).is_err());
    }

    #[test]
    fn position_tool_leaves_a_gap_and_overwrites_without_rippling() {
        let mut t = Timeline::default();
        let gap = 99;
        t.append(1, "a", Time::ZERO, s(4.0), s(10.0)).unwrap();
        let b = t.append(2, "b", Time::ZERO, s(2.0), s(10.0)).unwrap();
        t.append(3, "c", Time::ZERO, s(4.0), s(10.0)).unwrap();
        // Move b (4..6) to 1..3: a is overwritten there, b's old place is a gap.
        let nb = t.position_clip(b, s(1.0), gap).unwrap();
        t.check().unwrap();
        let shape: Vec<(u64, Time, Time)> = t.spans().iter().map(|sp| (t.clips[sp.index].media, sp.start, sp.end)).collect();
        assert_eq!(shape, vec![(1, s(0.0), s(1.0)), (2, s(1.0), s(3.0)), (1, s(3.0), s(4.0)), (gap, s(4.0), s(6.0)), (3, s(6.0), s(10.0))]);
        assert_eq!(t.span_of(nb).unwrap().start, s(1.0));
        assert_eq!(t.storyline_duration(), s(10.0));
    }

    #[test]
    fn position_tool_past_the_end_pads_with_a_gap_and_trailing_gaps_go() {
        let mut t = Timeline::default();
        let gap = 99;
        let a = t.append(1, "a", Time::ZERO, s(4.0), s(10.0)).unwrap();
        t.append(2, "b", Time::ZERO, s(2.0), s(10.0)).unwrap();
        t.position_clip(a, s(8.0), gap).unwrap();
        t.check().unwrap();
        let media: Vec<u64> = t.clips.iter().map(|c| c.media).collect();
        assert_eq!(media, vec![gap, 2, gap, 1]);
        assert_eq!(t.storyline_duration(), s(12.0));
        // Moving the last clip back over the gap removes the dangling tail.
        let last = t.clips.last().unwrap().id;
        t.position_clip(last, s(0.0), gap).unwrap();
        t.check().unwrap();
        assert_eq!(t.clips.last().unwrap().media, 2);
    }

    #[test]
    fn compound_clip_takes_the_whole_run_and_can_be_opened() {
        let mut t = Timeline::default();
        let a = t.append(1, "a", Time::ZERO, s(1.0), s(10.0)).unwrap();
        let b = t.append(2, "b", Time::ZERO, s(1.0), s(10.0)).unwrap();
        let c = t.append(3, "c", Time::ZERO, s(1.0), s(10.0)).unwrap();
        let g = t.make_compound("Intro", &[c, a]).unwrap();
        assert_eq!(t.compound_of(b).map(|g| g.id), Some(g));
        assert_eq!(t.group(g).unwrap().clips.len(), 3);
        t.set_compound(g, false).unwrap();
        assert!(t.compound_of(b).is_none());
        assert!(t.group_of(b).is_some());
        t.check().unwrap();
    }

    fn s(secs: f64) -> Time {
        Time::from_secs(secs)
    }

    fn three() -> (Timeline, ClipId, ClipId, ClipId) {
        let mut t = Timeline::default();
        let a = t.append(1, "a", s(0.0), s(4.0), s(10.0)).unwrap();
        let b = t.append(2, "b", s(1.0), s(2.0), s(10.0)).unwrap();
        let c = t.append(3, "c", s(0.0), s(6.0), s(10.0)).unwrap();
        (t, a, b, c)
    }

    #[test]
    fn baking_cuts_the_covered_part_away_and_puts_the_pieces_on_one_row() {
        let (mut t, a, _b, _c) = three();
        let first = Time::ZERO; // `a` is the first clip on the main track
        // A 10 s background on BG1 and a 3 s clip over it on V2, 2 s in.
        let bg = t.connect(a, s(0.0), 8, "bg", s(0.0), s(10.0), bg_lane(1)).unwrap();
        let top = t.connect(a, s(2.0), 9, "top", s(0.0), s(3.0), 1).unwrap();
        let (count, row) = t.bake_to_one_row(&[bg, top]).unwrap();
        assert_eq!((count, row), (3, bg_lane(1)));
        let mut spans: Vec<(f64, f64, MediaId)> = t
            .connected
            .iter()
            .map(|c| {
                let st = t.connected_start(c).unwrap() - first;
                assert_eq!(c.lane, bg_lane(1));
                (st.secs(), (st + c.duration).secs(), c.media)
            })
            .collect();
        spans.sort_by(|x, y| x.0.total_cmp(&y.0));
        assert_eq!(spans, vec![(0.0, 2.0, 8), (2.0, 5.0, 9), (5.0, 10.0, 8)]);
        // The background's last piece carries on from where it was cut.
        assert_eq!(t.connected.iter().find(|c| c.media == 8 && c.source_in > Time::ZERO).unwrap().source_in, s(5.0));
        // One clip alone is nothing to bake.
        assert_eq!(t.bake_to_one_row(&[top]), Err(EditError::NothingThere));
    }

    #[test]
    fn baking_clears_voices_hidden_under_others_on_the_same_row() {
        let (mut t, a, _b, _c) = three();
        let under = t.connect(a, s(0.0), 8, "voice", s(0.0), s(6.0), -2).unwrap();
        let top = t.connect(a, s(1.0), 9, "retake", s(0.0), s(2.0), -2).unwrap();
        t.bake_to_one_row(&[under, top]).unwrap();
        let mut spans: Vec<(f64, f64, MediaId)> = t
            .connected
            .iter()
            .map(|c| {
                let st = t.connected_start(c).unwrap();
                (st.secs(), (st + c.duration).secs(), c.media)
            })
            .collect();
        spans.sort_by(|x, y| x.0.total_cmp(&y.0));
        assert_eq!(spans, vec![(0.0, 1.0, 8), (1.0, 3.0, 9), (3.0, 6.0, 8)]);
    }

    #[test]
    fn sound_moves_off_the_main_track_and_nothing_shifts() {
        let (mut t, a, b, _c) = three();
        let before: Vec<(ClipId, Time)> = t.spans().iter().map(|s| (s.id, s.start)).collect();
        assert_eq!(t.sound_to_row(&[b], 99, -1), Ok(1));
        let after: Vec<(ClipId, Time)> = t.spans().iter().map(|s| (s.id, s.start)).collect();
        assert_eq!(before, after);
        let clip = t.clips.iter().find(|c| c.id == b).unwrap();
        assert_eq!(clip.media, 99);
        let voice = t.connected.iter().find(|c| c.media == 2).unwrap();
        assert_eq!((voice.anchor, voice.lane, voice.offset, voice.duration), (b, -1, Time::ZERO, s(2.0)));
        assert_eq!(voice.source_in, s(1.0));
        assert!(t.sound_to_row(&[a], 99, 1).is_err());
    }

    #[test]
    fn near_misses_find_slivers_but_not_real_gaps_or_touching_clips() {
        let (mut t, a, _b, _c) = three();
        t.connect(a, s(0.0), 8, "x", s(0.0), s(1.0), -1).unwrap();
        t.connect(a, s(1.0), 8, "touching", s(0.0), s(1.0), -1).unwrap();
        t.connect(a, s(2.1), 8, "sliver", s(0.0), s(1.0), -1).unwrap();
        t.connect(a, s(9.0), 8, "real gap", s(0.0), s(1.0), -1).unwrap();
        let n = t.near_misses(0.5);
        assert_eq!(n.len(), 1);
        assert!((n[0].1 - 2.0).abs() < 1e-9 && (n[0].2 - 0.1).abs() < 1e-9);
    }

    #[test]
    fn tighten_keeps_the_sound_and_a_little_room() {
        // 10 per second: silence, sound from 1.0 s to 2.0 s, silence.
        let mut peaks = vec![0.0f32; 40];
        for p in &mut peaks[10..20] {
            *p = 0.5;
        }
        let (a, b) = super::sound_span(&peaks, 10.0, 0.0, 4.0, 0.2).unwrap();
        assert!((a - 0.8).abs() < 1e-9 && (b - 2.2).abs() < 1e-9);
        // Never past the clip's own ends, and nothing for silence.
        let (a, _) = super::sound_span(&peaks, 10.0, 0.9, 4.0, 0.2).unwrap();
        assert!((a - 0.9).abs() < 1e-9);
        assert!(super::sound_span(&peaks, 10.0, 2.5, 4.0, 0.2).is_none());
    }

    #[test]
    fn close_up_pulls_voice_and_gameplay_back_and_keeps_the_music_whole() {
        let (mut t, a, b, _c) = three();
        let a_end = t.span_of(a).unwrap().end;
        let b_start = t.span_of(b).unwrap().start;
        // Voice 0.5..1.5 s and 2.5..3.5 s; gameplay 0..4 s across both; music 0..4 s.
        let v1 = t.connect(a, s(0.5), 9, "v1", s(0.0), s(1.0), -1).unwrap();
        let v2 = t.connect(a, s(2.5), 9, "v2", s(10.0), s(1.0), -1).unwrap();
        t.connect(a, s(0.0), 8, "game", s(0.0), s(4.0), 1).unwrap();
        let m = t.connect(a, s(0.0), 7, "music", s(0.0), a_end, -2).unwrap();
        // Take out the gap 1.5..2.5 s between the two voice clips.
        t.close_up(s(1.5), s(2.5), |c| c.lane != -2).unwrap();
        let start = |t: &Timeline, id| t.connected_start(t.connected.iter().find(|c| c.id == id).unwrap()).unwrap();
        assert_eq!(start(&t, v2), s(1.5));
        assert_eq!(start(&t, v1), s(0.5));
        // The gameplay lost the same second: two pieces, 3 s in all.
        let game: Vec<_> = t.connected.iter().filter(|c| c.media == 8).collect();
        assert_eq!(game.len(), 2);
        assert_eq!(game.iter().map(|c| c.duration).fold(Time::ZERO, |x, y| x + y), s(3.0));
        // The section is a second shorter, and the next one starts a second sooner.
        assert_eq!(t.span_of(b).unwrap().start, b_start - s(1.0));
        // The music is whole but ends with its section.
        let mc = t.connected.iter().find(|c| c.id == m).unwrap();
        assert_eq!(mc.duration, a_end - s(1.0));
    }

    /// A voice take from far into its recording (40 s in) sitting early on
    /// the timeline (0.5 s) used to refuse with "no more source media": the
    /// trim was checked against the clip's timeline end, not its file.
    #[test]
    fn close_up_trims_a_take_from_late_in_its_recording() {
        let (mut t, a, _b, _c) = three();
        let v1 = t.connect(a, s(0.5), 9, "v1", s(40.0), s(1.0), -1).unwrap();
        let v2 = t.connect(a, s(2.5), 9, "v2", s(60.0), s(1.0), -1).unwrap();
        // Silence at the end of v1 and the gap after it: 1.2 .. 2.5 s.
        t.close_up(s(1.2), s(2.5), |_| true).unwrap();
        let clip = |t: &Timeline, id| t.connected.iter().find(|c| c.id == id).unwrap().clone();
        assert_eq!(clip(&t, v1).duration, s(0.7));
        assert_eq!(clip(&t, v1).source_in, s(40.0));
        assert_eq!(t.connected_start(&clip(&t, v2)).unwrap(), s(1.2));
    }

    #[test]
    fn open_up_pushes_the_rest_of_the_part_along() {
        let (mut t, a, b, _c) = three();
        let a_end = t.span_of(a).unwrap().end;
        let b_start = t.span_of(b).unwrap().start;
        // Voice 0.5..1.5 s (being made longer) and 2.5..3.5 s; gameplay 0..4 s; music 0..4 s.
        let v1 = t.connect(a, s(0.5), 9, "v1", s(0.0), s(1.0), -1).unwrap();
        let v2 = t.connect(a, s(2.5), 9, "v2", s(10.0), s(1.0), -1).unwrap();
        let g = t.connect(a, s(0.0), 8, "game", s(0.0), s(4.0), 1).unwrap();
        let m = t.connect(a, s(0.0), 7, "music", s(0.0), a_end, -2).unwrap();
        // One more second at 2 s.
        t.open_up(s(2.0), s(1.0), Some(v1), |c| c.lane != -2, |_| s(60.0)).unwrap();
        let start = |t: &Timeline, id| t.connected_start(t.connected.iter().find(|c| c.id == id).unwrap()).unwrap();
        let dur = |t: &Timeline, id| t.connected.iter().find(|c| c.id == id).unwrap().duration;
        assert_eq!(start(&t, v1), s(0.5));
        assert_eq!(start(&t, v2), s(3.5));
        // The gameplay across 2 s is a second longer; the music too.
        assert_eq!(dur(&t, g), s(5.0));
        assert_eq!(dur(&t, m), a_end + s(1.0));
        // The section is a second longer, and the next part starts a second later.
        assert_eq!(t.span_of(b).unwrap().start, b_start + s(1.0));
    }

    #[test]
    fn merge_joins_split_pieces_back_into_one_clip() {
        let (mut t, a, _b, _c) = three();
        // A voice cut in two, and a different file touching it.
        let v = t.connect(a, s(0.5), 9, "v", s(0.0), s(2.0), -1).unwrap();
        let (l, r) = t.split_connected_at(v, s(1.5)).unwrap();
        let other = t.connect(a, s(2.5), 7, "other", s(0.0), s(1.0), -1).unwrap();
        let (n, leftover) = t.merge(&[l, r, other]);
        assert_eq!(n, 1);
        assert!(leftover);
        let one = t.connected.iter().find(|c| c.id == l).unwrap();
        assert_eq!(one.duration, s(2.0));
        assert!(!t.connected.iter().any(|c| c.id == r));
        // The main track too, keeping what sits on the second piece.
        let (x, y) = t.split_at(s(2.0)).unwrap();
        let on_y = t.connect(y, s(0.5), 5, "on y", s(0.0), s(0.5), 1).unwrap();
        let before = t.connected_start(t.connected.iter().find(|c| c.id == on_y).unwrap()).unwrap();
        assert_eq!(t.merge(&[x, y]), (1, false));
        assert_eq!(t.span_of(x).unwrap().end, s(4.0));
        let after = t.connected_start(t.connected.iter().find(|c| c.id == on_y).unwrap()).unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn repeated_footage_finds_the_same_moment_used_twice() {
        let (mut t, a, _b, _c) = three();
        // Same file 8, overlapping 2 s of source: a repeat.
        let x = t.connect(a, s(0.0), 8, "x", s(10.0), s(4.0), 1).unwrap();
        let y = t.connect(a, s(5.0), 8, "y", s(12.0), s(4.0), 1).unwrap();
        // Same file, a different part: fine. Audio of the same part: not picture.
        let z = t.connect(a, s(9.0), 8, "z", s(30.0), s(2.0), 1).unwrap();
        let v = t.connect(a, s(0.0), 8, "voice", s(10.0), s(4.0), -1).unwrap();
        let r = t.repeated_footage(0.5, |_| true);
        assert!(r.contains_key(&x) && r.contains_key(&y));
        assert!(!r.contains_key(&z) && !r.contains_key(&v));
        assert_eq!(r[&x], vec![t.connected_start(t.connected.iter().find(|c| c.id == y).unwrap()).unwrap()]);
        // Media that is not footage is never flagged.
        assert!(t.repeated_footage(0.5, |_| false).is_empty());
    }

    #[test]
    fn magnet_pulls_the_selected_clips_together() {
        let (mut t, a, _b, _c) = three();
        let x = t.connect(a, s(0.0), 8, "x", s(0.0), s(1.0), -1).unwrap();
        let y = t.connect(a, s(3.0), 8, "y", s(0.0), s(1.0), -1).unwrap();
        let z = t.connect(a, s(9.0), 8, "z", s(0.0), s(1.0), -1).unwrap();
        assert_eq!(t.magnet_together(&[x, y]), 1);
        let start = |id| t.connected_start(t.connected.iter().find(|c| c.id == id).unwrap()).unwrap().secs();
        assert_eq!((start(x), start(y), start(z)), (0.0, 1.0, 9.0));
    }

    #[test]
    fn tiny_gaps_close_and_real_gaps_stay() {
        let (mut t, a, _b, _c) = three();
        t.connect(a, s(0.0), 8, "one", s(0.0), s(2.0), -1).unwrap();
        t.connect(a, s(2.2), 8, "two", s(0.0), s(1.0), -1).unwrap();
        t.connect(a, s(5.0), 8, "three", s(0.0), s(1.0), -1).unwrap();
        assert_eq!(t.close_small_gaps(s(0.5)), 1);
        let mut starts: Vec<f64> = t.connected.iter().map(|c| t.connected_start(c).unwrap().secs()).collect();
        starts.sort_by(f64::total_cmp);
        assert_eq!(starts, vec![0.0, 2.0, 5.0]);
    }

    #[test]
    fn overwriting_cuts_away_only_what_the_clip_covers_on_its_row() {
        let (mut t, a, _b, _c) = three();
        let under = t.connect(a, s(0.0), 8, "voice", s(0.0), s(6.0), -1).unwrap();
        let other_row = t.connect(a, s(0.0), 7, "music", s(0.0), s(6.0), -2).unwrap();
        let top = t.connect(a, s(2.0), 9, "retake", s(0.0), s(2.0), -1).unwrap();
        assert_eq!(t.overwrite_under(top, &[]), Ok(1));
        let mut spans: Vec<(f64, f64, MediaId)> = t
            .connected
            .iter()
            .filter(|c| c.lane == -1)
            .map(|c| {
                let st = t.connected_start(c).unwrap();
                (st.secs(), (st + c.duration).secs(), c.media)
            })
            .collect();
        spans.sort_by(|x, y| x.0.total_cmp(&y.0));
        assert_eq!(spans, vec![(0.0, 2.0, 8), (2.0, 4.0, 9), (4.0, 6.0, 8)]);
        // Another row is never touched, and a fully covered clip goes.
        assert!(t.connected.iter().any(|c| c.id == other_row && c.duration == s(6.0)));
        let wide = t.connect(a, s(0.0), 10, "wide", s(0.0), s(7.0), -1).unwrap();
        t.overwrite_under(wide, &[]).unwrap();
        assert_eq!(t.connected.iter().filter(|c| c.lane == -1).count(), 1);
        let _ = under;
    }

    #[test]
    fn baking_sound_keeps_the_upper_row_and_cuts_the_voice_underneath() {
        let (mut t, a, _b, _c) = three();
        // A 6 s voice on A3 and a 2 s retake over it on A2, 1 s in.
        let under = t.connect(a, s(0.0), 8, "voice", s(0.0), s(6.0), -2).unwrap();
        let over = t.connect(a, s(1.0), 9, "retake", s(0.0), s(2.0), -1).unwrap();
        let (count, row) = t.bake_to_one_row(&[under, over]).unwrap();
        assert_eq!((count, row), (3, -1));
        let mut spans: Vec<(f64, f64, MediaId)> = t
            .connected
            .iter()
            .map(|c| {
                let st = t.connected_start(c).unwrap();
                assert_eq!(c.lane, -1);
                (st.secs(), (st + c.duration).secs(), c.media)
            })
            .collect();
        spans.sort_by(|x, y| x.0.total_cmp(&y.0));
        assert_eq!(spans, vec![(0.0, 1.0, 8), (1.0, 3.0, 9), (3.0, 6.0, 8)]);
    }

    #[test]
    fn deleting_a_clip_keeps_the_titles_on_it_where_they_were() {
        let (mut t, _a, b, _c) = three();
        // b runs 4 s to 6 s; a title over it at 4.5 s.
        let title = t.add_title(s(4.5), s(1.0), "Hello", crate::titles::TitleLook::default()).unwrap();
        assert_eq!(t.title(title).unwrap().anchor, b);
        t.remove_keep_unlinked(b).unwrap();
        let kept = t.title(title).expect("the title was deleted with the clip");
        assert_ne!(kept.anchor, b);
        assert_eq!(t.title_start(kept), Some(s(4.5)));
        t.check().unwrap();
    }

    #[test]
    fn a_connected_clip_moves_to_another_lane_and_keeps_its_place() {
        let (mut t, _a, _b, c) = three();
        let music = t.connect(c, s(1.0), 9, "music", s(0.0), s(2.0), -1).unwrap();
        let start = t.connected_start(&t.connected[0]);
        t.set_lane(music, -3).unwrap();
        assert_eq!(t.connected[0].lane, -3);
        assert_eq!(t.connected_start(&t.connected[0]), start);
        t.check().unwrap();
    }

    #[test]
    fn set_lane_refuses_the_storyline_lane_and_unknown_clips() {
        let (mut t, a, _b, c) = three();
        let broll = t.connect(c, s(0.0), 9, "b-roll", s(0.0), s(1.0), 1).unwrap();
        assert_eq!(t.set_lane(broll, 0), Err(EditError::StorylineLane));
        assert_eq!(t.connected[0].lane, 1);
        // A storyline clip is not a connected clip.
        assert_eq!(t.set_lane(a, 2), Err(EditError::NoSuchClip(a)));
    }

    #[test]
    fn delete_closes_the_space() {
        let (mut t, _a, b, c) = three();
        assert_eq!(t.span_of(c).unwrap().start, s(6.0));
        t.remove(b).unwrap();
        assert_eq!(t.span_of(c).unwrap().start, s(4.0));
        assert_eq!(t.duration(), s(10.0));
        t.check().unwrap();
    }

    #[test]
    fn trim_ripples_later_clips() {
        let (mut t, a, _b, c) = three();
        t.trim_end(a, s(-1.5)).unwrap();
        assert_eq!(t.span_of(c).unwrap().start, s(4.5));
        t.trim_start(a, s(1.0)).unwrap();
        assert_eq!(t.clip(a).unwrap().source_in, s(1.0));
        assert_eq!(t.span_of(c).unwrap().start, s(3.5));
        t.check().unwrap();
    }

    #[test]
    fn trim_respects_media_limits() {
        let (mut t, a, _b, c) = three();
        assert_eq!(t.trim_end(a, s(7.0)), Err(EditError::OutOfMedia));
        assert_eq!(t.trim_start(a, s(-0.5)), Err(EditError::OutOfMedia));
        assert_eq!(t.trim_end(c, s(-6.0)), Err(EditError::TooShort));
        t.check().unwrap();
    }

    #[test]
    fn split_keeps_length_and_source() {
        let (mut t, _a, b, _c) = three();
        let before = t.duration();
        let (l, r) = t.split_at(s(4.5)).unwrap();
        assert_eq!(l, b);
        assert_eq!(t.duration(), before);
        assert_eq!(t.clip(l).unwrap().duration, s(0.5));
        assert_eq!(t.clip(r).unwrap().source_in, s(1.5));
        assert_eq!(t.clip(r).unwrap().duration, s(1.5));
        assert_eq!(t.split_at(s(4.0)), Err(EditError::OnEdge));
        assert_eq!(t.split_at(s(99.0)), Err(EditError::NothingThere));
        t.check().unwrap();
    }

    #[test]
    fn connected_clips_travel_with_their_anchor() {
        let (mut t, a, _b, c) = three();
        let title = t.connect(c, s(2.0), 9, "title", s(0.0), s(1.0), 1).unwrap();
        let start = |t: &Timeline| {
            let con = t.connected.iter().find(|x| x.id == title).unwrap();
            t.connected_start(con).unwrap()
        };
        assert_eq!(start(&t), s(8.0));
        t.remove(a).unwrap();
        assert_eq!(start(&t), s(4.0));
        t.move_clip(c, 0).unwrap();
        assert_eq!(start(&t), s(2.0));
        // Splitting before the title moves it onto the right half.
        let (_l, r) = t.split_at(s(1.0)).unwrap();
        assert_eq!(t.connected[0].anchor, r);
        assert_eq!(start(&t), s(2.0));
        t.remove(r).unwrap();
        assert!(t.connected.is_empty());
        t.check().unwrap();
    }

    #[test]
    fn a_linked_voice_is_trimmed_and_split_with_its_picture() {
        let (mut t, a, ..) = three();
        // Voice recorded with clip a: 4 s, starting with it.
        let vo = t.connect(a, s(0.0), 9, "vo", s(0.0), s(4.0), -1).unwrap();
        t.set_linked(vo, true).unwrap();
        let get = |t: &Timeline, id| t.connected.iter().find(|c| c.id == id).cloned().unwrap();
        // Cut 1 s off the front: the voice loses the same second.
        t.trim_start(a, s(1.0)).unwrap();
        let v = get(&t, vo);
        assert_eq!((v.offset, v.source_in, v.duration), (s(0.0), s(1.0), s(3.0)));
        // Cut 1 s off the end: so does the voice.
        t.trim_end(a, s(-1.0)).unwrap();
        assert_eq!(get(&t, vo).duration, s(2.0));
        // Grow both edges back: the voice grows with them.
        t.trim_start(a, s(-1.0)).unwrap();
        t.trim_end(a, s(1.0)).unwrap();
        let v = get(&t, vo);
        assert_eq!((v.offset, v.source_in, v.duration), (s(0.0), s(0.0), s(4.0)));
        // Split in the middle: the voice splits too and each half stays in sync.
        let (l, r) = t.split_at(s(1.5)).unwrap();
        let halves: Vec<_> = t.connected.iter().map(|c| (c.anchor, c.offset, c.source_in, c.duration)).collect();
        assert_eq!(halves, [(l, s(0.0), s(0.0), s(1.5)), (r, s(0.0), s(1.5), s(2.5))]);
        t.check().unwrap();
    }

    #[test]
    fn an_unlinked_clip_keeps_its_place_on_the_picture() {
        let (mut t, a, ..) = three();
        let music = t.connect(a, s(2.0), 9, "music", s(0.0), s(5.0), -1).unwrap();
        t.trim_start(a, s(1.0)).unwrap();
        let m = t.connected.iter().find(|c| c.id == music).unwrap();
        assert_eq!((m.offset, m.duration), (s(1.0), s(5.0)));
    }

    #[test]
    fn groups_follow_edits_and_move_as_one() {
        let (mut t, a, b, c) = three();
        let g = t.make_group("Intro", &[a, b]).unwrap();
        assert_eq!(t.group_span(g).unwrap(), GroupSpan { start: s(0.0), end: s(6.0), first: 0, last: 1 });
        // Splitting inside the group keeps both halves in it.
        let (_l, r) = t.split_at(s(1.0)).unwrap();
        assert_eq!(t.group_of(r).map(|x| x.id), Some(g));
        // Move the whole section after c: c comes first now.
        let title = t.connect(b, s(0.5), 7, "title", s(0.0), s(1.0), 1).unwrap();
        t.move_group(g, usize::MAX).unwrap();
        assert_eq!(t.clips[0].id, c);
        assert_eq!(t.group_span(g).unwrap().start, s(6.0));
        // The title rode along with its clip.
        let con = t.connected.iter().find(|x| x.id == title).unwrap();
        assert_eq!(t.connected_start(con), Some(s(6.0 + 4.0 + 0.5)));
        // Regrouping a clip takes it out of its old group.
        let g2 = t.make_group("Outro", &[c]).unwrap();
        assert_eq!(t.groups_in_order().iter().map(|(x, _)| x.id).collect::<Vec<_>>(), [g2, g]);
        t.check().unwrap();
        // Deleting a section closes the space.
        t.delete_group(g).unwrap();
        assert_eq!(t.duration(), s(6.0));
        assert_eq!(t.groups.len(), 1);
        t.check().unwrap();
    }

    /// Thousands of random edits: the timeline must never have a gap, and
    /// undoing everything must give back the exact starting state.
    #[test]
    fn random_edits_never_leave_a_gap_and_undo_fully() {
        let mut seed = 0x2545F4914F6CDD1Du64;
        let mut rnd = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n.max(1)
        };
        let (mut t, ..) = three();
        let start = t.clone();
        let mut hist = History::with_limit(usize::MAX);
        let mut applied = 0;
        for _ in 0..4000 {
            let before = t.clone();
            let pick = |t: &Timeline, r: u64| t.clips.get(r as usize % t.clips.len().max(1)).map(|c| c.id);
            let r = rnd(1000);
            let delta = Time::from_secs(rnd(4000) as f64 / 1000.0 - 2.0);
            let ok = match rnd(12) {
                11 => t.add_title(Time((rnd(1_000_000) as i64) * t.duration().0.max(1) / 1_000_000), s(1.0), "t", crate::titles::TitleLook::default()).is_ok(),
                10 => pick(&t, r).map(|id| t.set_transition(id, "fade", s(0.2 + rnd(20) as f64 / 10.0)).is_ok()).unwrap_or(false),
                7 => {
                    let ids: Vec<ClipId> = t.clips.iter().skip(r as usize % 3).take(1 + rnd(3) as usize).map(|c| c.id).collect();
                    t.make_group("g", &ids).is_ok()
                }
                8 => t.groups.first().map(|g| g.id).map(|g| t.move_group(g, rnd(10) as usize).is_ok()).unwrap_or(false),
                9 => pick(&t, r).map(|id| {
                    let off = Time::from_secs(rnd(2000) as f64 / 1000.0);
                    t.connect(id, off, 9, "vo", s(0.0), s(0.5 + rnd(30) as f64 / 10.0), -1)
                        .and_then(|c| t.set_linked(c, rnd(2) == 0))
                        .is_ok()
                }).unwrap_or(false),
                0 => t.append(rnd(5), "x", s(1.0), s(0.5 + rnd(30) as f64 / 10.0), s(10.0)).is_ok(),
                1 => t.insert(r as usize, rnd(5), "y", s(0.0), s(1.0), s(10.0)).is_ok(),
                2 => pick(&t, r).map(|id| t.remove(id).is_ok()).unwrap_or(false),
                3 => t.split_at(Time((rnd(1_000_000) as i64) * t.duration().0.max(1) / 1_000_000)).is_ok(),
                4 => pick(&t, r).map(|id| t.trim_start(id, delta).is_ok()).unwrap_or(false),
                5 => pick(&t, r).map(|id| t.trim_end(id, delta).is_ok()).unwrap_or(false),
                _ => pick(&t, r).map(|id| t.move_clip(id, rnd(20) as usize).is_ok()).unwrap_or(false),
            };
            t.check().unwrap();
            if ok {
                hist.record(before);
                applied += 1;
            } else {
                assert_eq!(t, before, "a failed edit must change nothing");
            }
        }
        assert!(applied > 1000);
        while hist.undo(&mut t) {
            t.check().unwrap();
        }
        assert_eq!(t, start);
    }

    #[test]
    fn roll_slip_and_slide_preserve_duration_and_validate_bounds() {
        // Build 3 clips with headroom on both sides: source_in=2s, dur=4s, media=10s
        let mut t = Timeline::default();
        let a = t.append(1, "a", s(2.0), s(4.0), s(10.0)).unwrap();
        let b = t.append(2, "b", s(2.0), s(4.0), s(10.0)).unwrap();
        let c = t.append(3, "c", s(2.0), s(4.0), s(10.0)).unwrap();
        let total = t.duration();
        assert_eq!(total, s(12.0));

        // Roll cut between a and b by +1s
        t.roll_edit(a, s(1.0)).unwrap();
        assert_eq!(t.clip(a).unwrap().duration, s(5.0));
        assert_eq!(t.clip(b).unwrap().duration, s(3.0));
        assert_eq!(t.clip(b).unwrap().source_in, s(3.0));
        assert_eq!(t.duration(), total);

        // Roll out of media fails cleanly without mutating
        let snap = t.clone();
        assert_eq!(t.roll_edit(a, s(-3.5)), Err(EditError::OutOfMedia));
        assert_eq!(t, snap);

        // Slip b by -1.5s
        t.slip_clip(b, s(-1.5)).unwrap();
        assert_eq!(t.clip(b).unwrap().source_in, s(1.5));
        assert_eq!(t.clip(b).unwrap().duration, s(3.0));
        assert_eq!(t.duration(), total);

        // Slide b by +1.0s (a grows to 6s, c shrinks to 3s)
        t.slide_clip(b, s(1.0)).unwrap();
        assert_eq!(t.clip(a).unwrap().duration, s(6.0));
        assert_eq!(t.clip(b).unwrap().duration, s(3.0));
        assert_eq!(t.clip(c).unwrap().duration, s(3.0));
        assert_eq!(t.clip(c).unwrap().source_in, s(3.0));
        assert_eq!(t.duration(), total);

        // Slide on first or last clip fails with NothingThere
        assert_eq!(t.slide_clip(a, s(0.5)), Err(EditError::NothingThere));
        assert_eq!(t.slide_clip(c, s(0.5)), Err(EditError::NothingThere));
        t.check().unwrap();
    }

    #[test]
    fn remove_keep_unlinked_preserves_audio_and_move_connected_repositions() {
        let (mut t, a, b, c) = three();
        // Unlinked music anchored to `a`, linked voiceover anchored to `a`.
        let music = t.connect(a, s(1.0), 9, "music", s(0.0), s(6.0), -1).unwrap();
        let vo = t.connect(a, s(0.0), 10, "vo", s(0.0), s(4.0), -2).unwrap();
        t.set_linked(vo, true).unwrap();

        // Deleting `a` with remove_keep_unlinked drops linked `vo` but keeps `music`!
        t.remove_keep_unlinked(a).unwrap();
        assert!(t.connected.iter().all(|x| x.id != vo));
        let m = t.connected.iter().find(|x| x.id == music).unwrap();
        assert_eq!(m.anchor, b);
        assert_eq!(m.offset, s(1.0));

        // Move `music` across to clip `c` (starts at 2s after `a` was removed) and lane -2.
        t.move_connected(music, s(3.5), Some(-2)).unwrap();
        let m = t.connected.iter().find(|x| x.id == music).unwrap();
        assert_eq!(m.anchor, c);
        assert_eq!(m.offset, s(1.5));
        assert_eq!(m.lane, -2);
        t.check().unwrap();
    }

    #[test]
    fn seamless_loop_tail_repeats_opening_at_end() {
        let (mut t, a, ..) = three();
        let before = t.duration();
        let tail_id = t.append_seamless_loop_tail(s(1.5)).unwrap();
        assert_eq!(t.duration(), before + s(1.5));
        let tail = t.clip(tail_id).unwrap();
        let first = t.clip(a).unwrap();
        assert_eq!(tail.media, first.media);
        assert_eq!(tail.source_in, first.source_in);
        assert_eq!(tail.duration, s(1.5));
        t.check().unwrap();
    }
}
