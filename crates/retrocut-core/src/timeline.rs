//! The magnetic timeline.
//!
//! The main storyline is an ordered list of clips with no stored positions: a
//! clip starts where the one before it ends. That makes a gap impossible to
//! represent, so no edit can ever leave one. Removing or trimming a clip
//! ripples everything after it for free.
//!
//! Connected clips (B-roll, titles, music, captions) hang off a storyline clip
//! at an offset and travel with it.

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
    next_id: ClipId,
}

impl Timeline {
    fn new_id(&mut self) -> ClipId {
        self.next_id += 1;
        self.next_id
    }

    pub fn duration(&self) -> Time {
        self.clips.iter().map(|c| c.duration).sum()
    }

    pub fn index_of(&self, id: ClipId) -> Result<usize, EditError> {
        self.clips.iter().position(|c| c.id == id).ok_or(EditError::NoSuchClip(id))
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
            Clip { id, media, name: name.into(), source_in, duration, media_duration },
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
    /// to it are deleted too.
    pub fn remove(&mut self, id: ClipId) -> Result<Clip, EditError> {
        let i = self.index_of(id)?;
        self.connected.retain(|c| c.anchor != id);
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
        for c in self.connected.iter_mut().filter(|c| c.anchor == left_id && c.offset >= at) {
            c.anchor = right_id;
            c.offset -= at;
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
        for con in self.connected.iter_mut().filter(|con| con.anchor == id) {
            con.offset -= delta;
        }
        Ok(())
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
        c.duration += delta;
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
        });
        Ok(id)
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
            let ok = match rnd(7) {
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
}
