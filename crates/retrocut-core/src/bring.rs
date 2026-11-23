//! Bringing a section in from another project: the clips, cuts, motion,
//! looks, effects and music of a stretch of an older edit (e.g. the Mario
//! Kart part of last year's Top 10 in Resolve) replace the footage of a
//! section here. The section's own titles stay; the old voice does not come
//! along (a new one is recorded).
//!
//! The section takes the old part's length when it is one main-track clip
//! (a Top 10 section usually is: black under footage on V2). Its old
//! footage rows are cleared first; its music stays unless the old part had
//! music of its own.

use crate::timeline::{is_picture_lane, lane_is_sound, GroupId};
use crate::{EditError, MediaId, Project, Time};
use std::collections::BTreeMap;

/// What a bring-in did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brought {
    pub clips: usize,
    pub removed: usize,
    pub old_len: Time,
    pub new_len: Time,
}

/// A sound file that is a voice recording (not music or game sound).
pub fn is_voice(name: &str) -> bool {
    let n = name.to_lowercase();
    ["mainoutput", "voice", "prompter", "narration", "motiv", "recording", "vo_", "voiceover"].iter().any(|w| n.contains(w))
}

impl Project {
    /// Replace section `group`'s footage with what `src` has from `from` to
    /// `to` (timeline seconds there). See the module notes.
    pub fn bring_section(&mut self, src: &Project, from: Time, to: Time, group: GroupId) -> Result<Brought, EditError> {
        if to <= from {
            return Err(EditError::ZeroLength);
        }
        let len = to - from;
        let span = self.timeline.group_span(group).ok_or(EditError::NothingThere)?;
        let g = self.timeline.group(group).ok_or(EditError::NothingThere)?.clone();
        let old_len = span.end - span.start;
        let start = span.start;

        // The old part's clips, as (start from `from`, lane, clip data).
        struct Piece {
            at: Time,
            lane: i32,
            media: MediaId,
            name: String,
            source_in: Time,
            duration: Time,
            grade: crate::Grade,
            sound: crate::Sound,
            motion: crate::Motion,
            effects: Vec<crate::Effect>,
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let stl = &src.timeline;
        for s in stl.spans() {
            let c = &stl.clips[s.index];
            let (a, b) = (s.start.max(from), s.end.min(to));
            if b <= a || c.name == "Gap" || src.media(c.media).is_none() {
                continue;
            }
            pieces.push(Piece {
                at: a - from,
                lane: 1,
                media: c.media,
                name: c.name.clone(),
                source_in: c.source_in + (a - s.start),
                duration: b - a,
                grade: c.grade.clone(),
                sound: c.sound.clone(),
                motion: c.motion.clone(),
                effects: c.effects.clone(),
            });
        }
        for c in &stl.connected {
            let Some(s) = stl.connected_start(c) else { continue };
            let Some(m) = src.media(c.media) else { continue };
            if s < from || s >= to || (lane_is_sound(c.lane) && is_voice(&m.name)) {
                continue;
            }
            // Pictures go one row up (the old main track takes row 1).
            let lane = if is_picture_lane(c.lane) { c.lane + 1 } else { c.lane };
            pieces.push(Piece {
                at: s - from,
                lane,
                media: c.media,
                name: c.name.clone(),
                source_in: c.source_in,
                duration: c.duration.min(to - s),
                grade: c.grade.clone(),
                sound: c.sound.clone(),
                motion: c.motion.clone(),
                effects: c.effects.clone(),
            });
        }
        if pieces.is_empty() {
            return Err(EditError::NothingThere);
        }
        let brings_music = pieces.iter().any(|p| lane_is_sound(p.lane));

        // Clear the section's old footage (and its music when replaced).
        let tl = &self.timeline;
        let doomed: Vec<_> = tl
            .connected
            .iter()
            .filter(|c| tl.connected_start(c).is_some_and(|s| s >= start && s < span.end))
            .filter(|c| is_picture_lane(c.lane) || (brings_music && lane_is_sound(c.lane)))
            .map(|c| c.id)
            .collect();
        for id in &doomed {
            self.timeline.remove_connected(*id)?;
        }

        // The section takes the old part's length (one main-track clip only).
        let mut new_len = old_len;
        if g.clips.len() == 1 && len != old_len {
            let id = g.clips[0];
            let room = self.timeline.clip(id).map(|c| c.media_duration - c.source_in).unwrap_or(Time::ZERO);
            if len <= room || self.timeline.clip(id).is_some_and(|c| self.media(c.media).is_some_and(|m| m.still || crate::effects::is_layer(&m.path) || m.path.to_string_lossy().starts_with("antoncut-bg:"))) {
                if let Some(c) = self.timeline.clips.iter_mut().find(|c| c.id == id) {
                    c.media_duration = c.media_duration.max(c.source_in + len);
                }
                self.timeline.trim_end(id, len - old_len)?;
                new_len = len;
                // Music left in the section ends with it.
                let end = start + len;
                let tl = &self.timeline;
                let long: Vec<(crate::ClipId, Time)> =
                    tl.connected.iter().filter_map(|c| tl.connected_start(c).filter(|s| *s >= start && *s < end).map(|s| (c.id, s + c.duration))).filter(|(_, e)| *e > end).map(|(id, e)| (id, e - end)).collect();
                for (id, over) in long {
                    if let Some(c) = self.timeline.connected.iter_mut().find(|c| c.id == id) {
                        c.duration = c.duration - over;
                    }
                }
            }
        }

        // The files, then the clips, hung on the section's main-track clips.
        let ids: BTreeMap<MediaId, MediaId> = pieces.iter().map(|p| p.media).collect::<std::collections::BTreeSet<_>>().into_iter().filter_map(|m| Some((m, self.add_media(src.media(m)?.clone())))).collect();
        let spans: Vec<_> = self.timeline.spans().into_iter().filter(|s| g.clips.contains(&s.id)).collect();
        let mut n = 0;
        for p in pieces {
            let at = start + p.at;
            if p.at >= new_len {
                continue;
            }
            let Some(anchor) = spans.iter().rev().find(|s| s.start <= at).or(spans.first()) else { break };
            let anchor_in = self.timeline.clip(anchor.id).map(|c| c.source_in).unwrap_or(Time::ZERO);
            let _ = anchor_in;
            let dur = p.duration.min(new_len - p.at);
            let id = self.timeline.connect(anchor.id, at - anchor.start, ids[&p.media], &p.name, p.source_in, dur, p.lane)?;
            if let Some(c) = self.timeline.connected.iter_mut().find(|c| c.id == id) {
                c.grade = p.grade;
                c.sound = p.sound;
                c.motion = p.motion;
                c.effects = p.effects;
            }
            n += 1;
        }
        Ok(Brought { clips: n, removed: doomed.len(), old_len, new_len })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn voice_files_are_told_apart() {
        assert!(super::is_voice("MainOutput_2026-02-16.wav"));
        assert!(super::is_voice("prompter-1795054259.wav"));
        assert!(!super::is_voice("Mario Circuit - Mario Kart 8 Music Extended.mp3"));
    }
}
