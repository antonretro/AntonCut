//! Copying clips and pasting them, in the same project or in another one.
//!
//! A copy carries its files' library entries with it, because media ids only
//! mean something inside one project: file 3 here is another file there.
//! Pasting finds each file in the project pasted into (by path), adds the
//! ones it doesn't have, and points the pasted clips at those ids.
//!
//! A paste never removes, trims or moves what is already on the timeline. The
//! pasted clips go on the first free rows above (pictures) or below (sound).

use crate::project::{MediaItem, Project};
use crate::time::Time;
use crate::timeline::{bg_lane, bg_row, lane_is_sound, ClipId, EditError, MediaId, Timeline};
use crate::{Effect, Grade, Motion, Sound};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// First line of a copy written as text, so it can go through the system
/// clipboard to another AntonCut window.
const HEADER: &str = "AntonCut clips 1";

/// One copied clip, with everything set on it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CopiedClip {
    /// Its file, as an id into `Clipboard::media` (not into any project).
    pub media: MediaId,
    pub name: String,
    /// When it starts, counted from the earliest copied clip.
    pub start: Time,
    /// The row it was copied from: 0 the main track, 1, 2... above,
    /// -1, -2... sound, below -100 the background rows.
    pub lane: i32,
    /// Whether it shows a picture (false: sound only).
    pub picture: bool,
    pub source_in: Time,
    pub duration: Time,
    pub media_duration: Time,
    #[serde(default, skip_serializing_if = "Grade::is_neutral")]
    pub grade: Grade,
    #[serde(default, skip_serializing_if = "Sound::is_neutral")]
    pub sound: Sound,
    #[serde(default, skip_serializing_if = "Motion::is_identity")]
    pub motion: Motion,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// A main-track clip whose own sound was detached or deleted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub audio_detached: bool,
}

/// What Copy holds: the clips and the library entries of their files.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clipboard {
    pub media: Vec<MediaItem>,
    pub clips: Vec<CopiedClip>,
}

impl Clipboard {
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }

    /// As text for the system clipboard.
    pub fn to_text(&self) -> String {
        format!("{HEADER}\n{}", serde_json::to_string(self).unwrap_or_default())
    }

    /// Read text from the system clipboard. `None` when it isn't a copy of
    /// clips (some other text was copied).
    pub fn from_text(text: &str) -> Option<Clipboard> {
        let json = text.strip_prefix(HEADER)?;
        serde_json::from_str::<Clipboard>(json.trim()).ok().filter(|c| !c.is_empty())
    }
}

/// The three kinds of row a pasted clip can go on. Each kind is stacked on
/// its own, so pictures stay above and sound stays below.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rows {
    Picture,
    Sound,
    Background,
}

impl Rows {
    /// The lane of row `n` (0 = the one nearest the main track).
    fn lane(self, n: i32) -> i32 {
        match self {
            Rows::Picture => 1 + n,
            Rows::Sound => -(1 + n),
            Rows::Background => bg_lane(1 + n),
        }
    }
}

impl CopiedClip {
    /// Which kind of row it goes on, and how far from the main track it was.
    fn row(&self) -> (Rows, i32) {
        match bg_row(self.lane) {
            Some(n) if self.picture => (Rows::Background, n),
            _ if self.picture => (Rows::Picture, self.lane.max(0)),
            _ if lane_is_sound(self.lane) => (Rows::Sound, -self.lane),
            _ => (Rows::Sound, 0),
        }
    }
}

impl Project {
    /// Copy the clips with these ids (main track or any other row). Gap
    /// clips and ids that are not clips are left out.
    pub fn copy_clips(&self, ids: &[ClipId]) -> Clipboard {
        let tl = &self.timeline;
        let mut found: Vec<CopiedClip> = Vec::new();
        for span in tl.spans() {
            let c = &tl.clips[span.index];
            if !ids.contains(&c.id) || c.name == "Gap" {
                continue;
            }
            let Some(m) = self.media(c.media) else { continue };
            found.push(CopiedClip {
                media: c.media,
                name: c.name.clone(),
                start: span.start,
                lane: 0,
                picture: m.has_video,
                source_in: c.source_in,
                duration: c.duration,
                media_duration: c.media_duration,
                grade: c.grade.clone(),
                sound: c.sound.clone(),
                motion: c.motion.clone(),
                effects: c.effects.clone(),
                audio_detached: c.audio_detached,
            });
        }
        for c in &tl.connected {
            if !ids.contains(&c.id) {
                continue;
            }
            let (Some(m), Some(start)) = (self.media(c.media), tl.connected_start(c)) else { continue };
            found.push(CopiedClip {
                media: c.media,
                name: c.name.clone(),
                start,
                lane: c.lane,
                picture: m.has_video && !lane_is_sound(c.lane),
                source_in: c.source_in,
                duration: c.duration,
                media_duration: m.duration.max(c.source_in + c.duration),
                grade: c.grade.clone(),
                sound: c.sound.clone(),
                motion: c.motion.clone(),
                effects: c.effects.clone(),
                audio_detached: false,
            });
        }
        found.sort_by_key(|c| c.start);
        let first = found.first().map_or(Time::ZERO, |c| c.start);
        for c in &mut found {
            c.start -= first;
        }
        let media = self.media.iter().filter(|m| found.iter().any(|c| c.media == m.id)).cloned().collect();
        Clipboard { media, clips: found }
    }

    /// Make sure every file of a copy is in this project's library. Gives
    /// the id each one has here, by its id in the copy. A file that is
    /// already here (same path) is reused, not added twice.
    pub fn adopt_media(&mut self, board: &Clipboard) -> BTreeMap<MediaId, MediaId> {
        board.media.iter().map(|m| (m.id, self.add_media(m.clone()))).collect()
    }

    /// Paste a copy at `at`. See `adopt_media` and `Timeline::paste`.
    pub fn paste_clips(&mut self, board: &Clipboard, at: Time) -> Result<Vec<ClipId>, EditError> {
        let media = self.adopt_media(board);
        self.timeline.paste(&board.clips, &media, at)
    }
}

impl Timeline {
    /// Every clip off the main track as (lane, start, end).
    fn taken_rows(&self) -> Vec<(i32, Time, Time)> {
        self.connected.iter().filter_map(|c| self.connected_start(c).map(|s| (c.lane, s, s + c.duration))).collect()
    }

    /// Put copied clips on the timeline, the earliest at `at`, the others
    /// as far after it as they were. `media` gives each copied file's id in
    /// this project (see `Project::adopt_media`). Gives the new clips' ids.
    ///
    /// Nothing already on the timeline is removed, trimmed or moved: the
    /// clips go on the first rows that are free for the whole paste, pictures
    /// above the main track and sound below it. Only on an empty timeline do
    /// they go on the main track itself.
    pub fn paste(&mut self, clips: &[CopiedClip], media: &BTreeMap<MediaId, MediaId>, at: Time) -> Result<Vec<ClipId>, EditError> {
        if clips.is_empty() || clips.iter().any(|c| !media.contains_key(&c.media)) {
            return Err(EditError::NothingThere);
        }
        if clips.iter().any(|c| c.duration <= Time::ZERO) {
            return Err(EditError::ZeroLength);
        }
        let mut new_ids = Vec::new();
        let mut rest: Vec<&CopiedClip> = clips.iter().collect();
        let mut origin = at.max(Time::ZERO);
        if self.clips.is_empty() {
            // Nothing to stack on: what was on the main track goes on the
            // main track (or the earliest clip, when none of it was).
            let wanted = if clips.iter().any(|c| c.lane == 0) { 0 } else { clips.iter().min_by_key(|c| c.start).map_or(0, |c| c.lane) };
            let mut used_first = false;
            let (main, others): (Vec<&CopiedClip>, Vec<&CopiedClip>) = clips.iter().partition(|c| {
                let take = c.lane == wanted && (wanted == 0 || !used_first);
                used_first |= take;
                take
            });
            let base = main.first().map_or(Time::ZERO, |c| c.start);
            for c in main {
                let id = self.append(media[&c.media], &c.name, c.source_in, c.duration, c.media_duration.max(c.source_in + c.duration))?;
                let clip = self.clips.last_mut().expect("append just added it");
                clip.grade = c.grade.clone();
                clip.sound = c.sound.clone();
                clip.motion = c.motion.clone();
                clip.effects = c.effects.clone();
                clip.audio_detached = c.audio_detached;
                new_ids.push(id);
            }
            rest = others;
            // The others keep their place next to what went on the main track.
            origin = Time::ZERO - base;
        }
        // Each kind of row is moved out as one block, by the same number of
        // rows, so clips that were stacked stay stacked the same way.
        let taken = self.taken_rows();
        let mut shift: BTreeMap<Rows, (i32, i32)> = BTreeMap::new();
        for kind in [Rows::Picture, Rows::Sound, Rows::Background] {
            let of_kind: Vec<&&CopiedClip> = rest.iter().filter(|c| c.row().0 == kind).collect();
            let Some(nearest) = of_kind.iter().map(|c| c.row().1).min() else { continue };
            let free = |k: i32| {
                of_kind.iter().all(|c| {
                    let lane = kind.lane(c.row().1 - nearest + k);
                    let (a, b) = ((origin + c.start).max(Time::ZERO), (origin + c.start).max(Time::ZERO) + c.duration);
                    !taken.iter().any(|(l, s, e)| *l == lane && *s < b && a < *e)
                })
            };
            // Past every clip there is, a row is always free.
            let k = (0..=taken.len() as i32).find(|k| free(*k)).unwrap_or(taken.len() as i32);
            shift.insert(kind, (nearest, k));
        }
        let anchor = self.clips.first().map(|c| c.id).ok_or(EditError::NothingThere)?;
        for c in rest {
            let (kind, row) = c.row();
            let (nearest, k) = shift[&kind];
            let lane = kind.lane(row - nearest + k);
            let id = self.connect(anchor, Time::ZERO, media[&c.media], &c.name, c.source_in, c.duration, lane)?;
            let new = self.connected.last_mut().expect("connect just added it");
            new.grade = c.grade.clone();
            new.sound = c.sound.clone();
            new.motion = c.motion.clone();
            new.effects = c.effects.clone();
            // Off the main track a clip plays its own sound, so one whose
            // sound was taken off stays silent.
            if c.audio_detached {
                new.sound.mute = true;
            }
            self.move_connected(id, (origin + c.start).max(Time::ZERO), None)?;
            new_ids.push(id);
        }
        Ok(new_ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    fn file(path: &str, video: bool) -> MediaItem {
        MediaItem {
            id: 0,
            path: path.into(),
            name: path.rsplit('/').next().unwrap_or(path).into(),
            duration: s(60.0),
            width: if video { 1920 } else { 0 },
            height: if video { 1080 } else { 0 },
            fps: 60.0,
            has_video: video,
            has_audio: true,
            vfr: false,
            still: false,
            codec: "h264".into(),
        }
    }

    /// A project with two files on the main track and a song under them.
    /// A filler file is added first, so its ids don't line up with another
    /// project's.
    fn source() -> (Project, ClipId, ClipId, ClipId) {
        let mut p = Project::default();
        p.add_media(file("C:/v/unused.mp4", true));
        let zelda = p.add_media(file("C:/v/zelda.mp4", true));
        let mario = p.add_media(file("C:/v/mario.mp4", true));
        let song = p.add_media(file("C:/v/song.mp3", false));
        let a = p.timeline.append(zelda, "zelda", s(2.0), s(4.0), s(60.0)).unwrap();
        let b = p.timeline.append(mario, "mario", s(10.0), s(6.0), s(60.0)).unwrap();
        let m = p.timeline.connect(a, s(1.0), song, "song", s(0.0), s(8.0), -1).unwrap();
        (p, a, b, m)
    }

    /// Another project: other files, so other ids, and clips already on it.
    fn target() -> Project {
        let mut p = Project::default();
        let intro = p.add_media(file("C:/v/intro.mp4", true));
        let mario = p.add_media(file("C:/v/mario.mp4", true));
        let a = p.timeline.append(intro, "intro", s(0.0), s(5.0), s(60.0)).unwrap();
        p.timeline.append(mario, "mario", s(0.0), s(20.0), s(60.0)).unwrap();
        p.timeline.connect(a, s(6.0), intro, "overlay", s(0.0), s(3.0), 1).unwrap();
        p
    }

    fn file_of(p: &Project, media: MediaId) -> String {
        p.media(media).map(|m| m.path.to_string_lossy().into_owned()).unwrap_or_default()
    }

    #[test]
    fn a_pasted_clip_brings_its_file_into_the_other_project() {
        let (from, a, _, _) = source();
        let board = from.copy_clips(&[a]);
        assert_eq!(board.media.len(), 1);
        let mut to = target();
        let ids = to.paste_clips(&board, s(1.0)).unwrap();
        assert_eq!(ids.len(), 1);
        let pasted = to.timeline.connected.iter().find(|c| c.id == ids[0]).unwrap();
        // The file's id is 2 in the project copied from; here it is a new
        // library entry with its own id, and the clip points at that one.
        assert_eq!(file_of(&to, pasted.media), "C:/v/zelda.mp4");
        assert_ne!(pasted.media, from.timeline.clips[0].media);
        assert_eq!(to.media.len(), 3);
        // What part of the file it plays is kept.
        assert_eq!((pasted.source_in, pasted.duration), (s(2.0), s(4.0)));
        assert_eq!(to.timeline.connected_start(pasted), Some(s(1.0)));
        assert!(to.timeline.check().is_ok());
    }

    #[test]
    fn a_file_the_other_project_already_has_is_reused() {
        let (from, _, b, _) = source();
        let mut to = target();
        let ids = to.paste_clips(&from.copy_clips(&[b]), s(0.0)).unwrap();
        let pasted = to.timeline.connected.iter().find(|c| c.id == ids[0]).unwrap();
        // mario.mp4 is id 3 where it was copied and id 2 here: same file.
        assert_eq!(file_of(&to, pasted.media), "C:/v/mario.mp4");
        assert_eq!(pasted.media, to.timeline.clips[1].media);
        assert_eq!(to.media.len(), 2);
    }

    #[test]
    fn pasting_deletes_and_moves_nothing_that_was_there() {
        let (from, a, b, m) = source();
        let board = from.copy_clips(&[a, b, m]);
        let mut to = target();
        let before = to.timeline.clone();
        // Right on top of the overlay that is already on the row above.
        let ids = to.paste_clips(&board, s(6.0)).unwrap();
        assert_eq!(ids.len(), 3);
        // The main track is exactly as it was, and so is every clip above it.
        assert_eq!(to.timeline.clips, before.clips);
        assert_eq!(to.timeline.spans(), before.spans());
        assert_eq!(to.timeline.connected[..before.connected.len()], before.connected[..]);
        assert_eq!(to.timeline.connected.len(), before.connected.len() + 3);
        // Nothing pasted shares a row with a clip it overlaps.
        let rows = to.timeline.taken_rows();
        for (i, x) in rows.iter().enumerate() {
            for y in &rows[i + 1..] {
                assert!(x.0 != y.0 || x.2 <= y.1 || y.2 <= x.1, "two clips overlap on row {}", x.0);
            }
        }
        // Pictures went above (clear of the overlay on row 1), sound below.
        let pasted: Vec<_> = to.timeline.connected[before.connected.len()..].to_vec();
        assert_eq!(pasted.iter().map(|c| c.lane).collect::<Vec<_>>(), [2, -1, 2]);
        // They keep their spacing: zelda at 6, the song 1 s in, mario after zelda.
        let starts: Vec<_> = pasted.iter().map(|c| to.timeline.connected_start(c).unwrap()).collect();
        assert_eq!(starts, [s(6.0), s(7.0), s(10.0)]);
        assert!(to.timeline.check().is_ok());
    }

    #[test]
    fn pasting_twice_in_the_same_place_stacks() {
        let (from, a, _, _) = source();
        let board = from.copy_clips(&[a]);
        let mut to = target();
        let one = to.paste_clips(&board, s(0.0)).unwrap()[0];
        let two = to.paste_clips(&board, s(0.0)).unwrap()[0];
        let lane = |id| to.timeline.connected.iter().find(|c| c.id == id).unwrap().lane;
        assert_eq!((lane(one), lane(two)), (1, 2));
    }

    #[test]
    fn an_empty_project_gets_the_clips_on_its_main_track() {
        let (from, a, b, m) = source();
        let mut to = Project::default();
        let ids = to.paste_clips(&from.copy_clips(&[a, b, m]), s(30.0)).unwrap();
        assert_eq!(ids.len(), 3);
        assert_eq!(to.timeline.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["zelda", "mario"]);
        let song = &to.timeline.connected[0];
        assert_eq!((song.lane, to.timeline.connected_start(song)), (-1, Some(s(1.0))));
        assert_eq!(to.media.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["zelda.mp4", "mario.mp4", "song.mp3"]);
        assert!(to.timeline.check().is_ok());
    }

    #[test]
    fn the_look_and_sound_come_along_and_the_copy_survives_as_text() {
        let (mut from, a, _, _) = source();
        from.timeline.sound_mut(a).unwrap().mute = true;
        from.timeline.effects_mut(a).unwrap().push(Effect::new("blur"));
        let board = from.copy_clips(&[a]);
        // Through the system clipboard, as it goes to another window.
        let text = board.to_text();
        assert_eq!(Clipboard::from_text(&text), Some(board));
        assert_eq!(Clipboard::from_text("just some words"), None);
        let mut to = target();
        let id = to.paste_clips(&Clipboard::from_text(&text).unwrap(), s(0.0)).unwrap()[0];
        let pasted = to.timeline.connected.iter().find(|c| c.id == id).unwrap();
        assert!(pasted.sound.mute);
        assert_eq!(pasted.effects.len(), 1);
    }

    #[test]
    fn gaps_and_nothing_are_not_copied() {
        let (mut from, a, _, _) = source();
        let gap = from.add_media(file("C:/v/black.png", true));
        let g = from.timeline.append(gap, "Gap", s(0.0), s(3.0), s(3.0)).unwrap();
        assert!(from.copy_clips(&[g]).is_empty());
        assert!(from.copy_clips(&[9999]).is_empty());
        assert_eq!(from.copy_clips(&[a, g]).clips.len(), 1);
        let mut to = target();
        let before = to.timeline.clone();
        assert!(to.paste_clips(&Clipboard::default(), s(0.0)).is_err());
        assert_eq!(to.timeline, before);
    }
}
