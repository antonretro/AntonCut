//! The magnetic timeline.
//!
//! The main storyline is an ordered list of clips with no stored positions: a
//! clip starts where the one before it ends. That makes a gap impossible to
//! represent, so no edit can ever leave one. Removing or trimming a clip
//! ripples everything after it for free.
//!
//! Connected clips (B-roll, titles, music, captions) hang off a storyline clip
//! at an offset and travel with it.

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
    #[serde(default, skip_serializing_if = "Grade::is_neutral")]
    pub grade: Grade,
    #[serde(default, skip_serializing_if = "Sound::is_neutral")]
    pub sound: Sound,
    #[serde(default, skip_serializing_if = "Motion::is_identity")]
    pub motion: Motion,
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
    /// Track faders, ducking depth, master and loudness (the Sound page).
    #[serde(default, skip_serializing_if = "Mix::is_default")]
    pub mix: Mix,
    #[serde(default)]
    pub markers: Vec<Marker>,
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

    pub fn duration(&self) -> Time {
        self.clips.iter().map(|c| c.duration).sum()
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
            Clip { id, media, name: name.into(), source_in, duration, media_duration, grade: Grade::default(), sound: Sound::default(), motion: Motion::default() },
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
        for g in &mut self.groups {
            g.clips.retain(|c| *c != id);
        }
        self.groups.retain(|g| !g.clips.is_empty());
        self.transitions.retain(|t| t.after != id);
        self.titles.retain(|t| t.anchor != id);
        Ok(self.clips.remove(i))
    }

    /// Delete a connected clip.
    pub fn remove_connected(&mut self, id: ClipId) -> Result<Connected, EditError> {
        let i = self.connected.iter().position(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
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
        right.duration = left.duration - at;
        left.duration = at;
        let left_id = left.id;
        self.clips.insert(span.index + 1, right);
        // The transition on the clip's end now sits on the right half's end.
        for tr in self.transitions.iter_mut().filter(|tr| tr.after == left_id) {
            tr.after = right_id;
        }
        // The right half stays in the left half's group.
        for g in self.groups.iter_mut().filter(|g| g.clips.contains(&left_id)) {
            g.clips.push(right_id);
        }
        // Titles after the cut move onto the right half, keeping their place.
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

    /// Move the start of a clip by `delta` (positive = cut more off the
    /// front). Later clips ripple. Connected clips stay on the same picture.
    pub fn trim_start(&mut self, id: ClipId, delta: Time) -> Result<(), EditError> {
        let i = self.index_of(id)?;
        let c = &mut self.clips[i];
        if c.duration - delta <= Time::ZERO {
            return Err(EditError::TooShort);
        }
        if c.source_in + delta < Time::ZERO {
            return Err(EditError::OutOfMedia);
        }
        c.source_in += delta;
        c.duration -= delta;
        for t in self.titles.iter_mut().filter(|t| t.anchor == id) {
            t.offset -= delta; // stays on the same picture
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
                    con.source_in -= con.offset;
                    con.duration += con.offset;
                    con.offset = Time::ZERO;
                }
            } else if con.offset == Time::ZERO && con.source_in + delta >= Time::ZERO {
                // Flush with the old start: grow with the picture.
                con.source_in += delta;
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
        if left.source_out() + delta > left.media_duration || right.source_in + delta < Time::ZERO {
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
            grade: Grade::default(),
            sound: Sound::default(),
            motion: Motion::default(),
        });
        Ok(id)
    }

    /// Link or unlink a connected clip to its clip's picture.
    pub fn set_linked(&mut self, id: ClipId, linked: bool) -> Result<(), EditError> {
        let c = self.connected.iter_mut().find(|c| c.id == id).ok_or(EditError::NoSuchClip(id))?;
        c.linked = linked;
        Ok(())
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
        self.groups.push(Group { id, name: name.into(), colour, clips: clips.to_vec() });
        Ok(id)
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
        for t in &self.transitions {
            if self.clip(t.after).is_none() || t.duration <= Time::ZERO || !seen.insert(t.id) {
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
    use crate::history::History;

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
}
