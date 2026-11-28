//! The project file (`.rcproj`): plain JSON, so it is easy to back up, diff
//! and repair by hand. Media is linked by path, never copied in.

use crate::captions::{CaptionOptions, Word};
use crate::{format::Format, time::Time, timeline::MediaId, timeline::Timeline};
use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const PROJECT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: MediaId,
    pub path: PathBuf,
    pub name: String,
    pub duration: Time,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_video: bool,
    pub has_audio: bool,
    /// Variable frame rate (common in OBS and emulator recordings).
    pub vfr: bool,
    pub still: bool,
    pub codec: String,
}

/// A piece of a media file picked out on the Cutting Board: the part worth
/// using, ready to be put on the timeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub id: u64,
    pub media: MediaId,
    /// Where it starts and ends in the file.
    pub start: Time,
    pub end: Time,
    pub name: String,
}

impl Piece {
    pub fn duration(&self) -> Time {
        self.end - self.start
    }
}

/// How one timeline track looks and behaves: its own name and colour,
/// whether its sub-layers are open, and lock / hide. Kept per track by its
/// short name ("V1", "A2", ...). Mute and solo live in the mixer instead
/// (`Mix`), so they are undoable and reach the export the same way.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackStyle {
    /// Empty: the usual name ("Main", "Overlay", "Voice", "Music").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Tints the header badge and the clips on the track.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<[u8; 3]>,
    /// The sub-layers (keyframes, effects, captions) shown under the track.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub open: bool,
    /// Clips on a locked track can't be selected, moved, trimmed or deleted.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// A hidden video track is left out of the viewer and the export.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

impl TrackStyle {
    pub fn is_default(&self) -> bool {
        *self == TrackStyle::default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub media: Vec<MediaItem>,
    pub timeline: Timeline,
    pub formats: Vec<Format>,
    pub active_format: usize,
    /// Picture shown behind the video wherever it doesn't fill the frame
    /// (4:3 or handheld footage in 16:9, wide footage in a Short).
    #[serde(default)]
    pub backdrop: Option<PathBuf>,
    /// What is said in each media file, word by word, in source time.
    #[serde(default)]
    pub transcripts: BTreeMap<MediaId, Vec<Word>>,
    #[serde(default)]
    pub captions: CaptionOptions,
    /// The script to read for the voiceover (the Script page).
    #[serde(default)]
    pub script: String,
    /// The pieces kept on the Cutting Board.
    #[serde(default)]
    pub pieces: Vec<Piece>,
    /// What has been watched on the Check page (see `review.rs`).
    #[serde(default, skip_serializing_if = "crate::review::Review::is_empty")]
    pub review: crate::review::Review,
    /// Each track's name, colour, open sub-layers, lock and hide, by its
    /// short name ("V1", "A2"). Tracks left as they are aren't listed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tracks: BTreeMap<String, TrackStyle>,
    /// Media pool folders the user put files in, by media id. Files not
    /// listed sit in an automatic folder (see the app's `pool_folder`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub media_folders: BTreeMap<MediaId, String>,
    /// Title, summary, sponsor line and link, extra tags for the YouTube upload.
    #[serde(default, skip_serializing_if = "crate::upload::Upload::is_empty")]
    pub upload: crate::upload::Upload,
    /// The thumbnail's words, frame, picture and colours (the Thumbnail window).
    #[serde(default, skip_serializing_if = "crate::thumbnail::Thumbnail::is_default")]
    pub thumbnail: crate::thumbnail::Thumbnail,
    #[serde(default)]
    next_piece_id: u64,
    next_media_id: MediaId,
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("could not read or write the project file: {0}")]
    Io(#[from] std::io::Error),
    #[error("the project file is damaged: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("this project was made by a newer AntonCut (file version {0})")]
    TooNew(u32),
    #[error("the project file is damaged: {0}")]
    Invalid(String),
}

impl Default for Project {
    fn default() -> Self {
        Project {
            version: PROJECT_VERSION,
            name: "Untitled".into(),
            media: Vec::new(),
            timeline: Timeline::default(),
            formats: Format::presets(),
            active_format: 0,
            backdrop: None,
            transcripts: BTreeMap::new(),
            captions: CaptionOptions::default(),
            script: String::new(),
            pieces: Vec::new(),
            review: Default::default(),
            tracks: BTreeMap::new(),
            media_folders: BTreeMap::new(),
            upload: Default::default(),
            thumbnail: Default::default(),
            next_piece_id: 0,
            next_media_id: 0,
        }
    }
}

impl Project {
    pub fn format(&self) -> &Format {
        &self.formats[self.active_format.min(self.formats.len() - 1)]
    }

    /// The timeline frame rate. Every format shares it.
    pub fn set_fps(&mut self, num: u32, den: u32) {
        for f in &mut self.formats {
            (f.fps_num, f.fps_den) = (num.max(1), den.max(1));
        }
    }

    /// Keep the part of `media` from `start` to `end` on the Cutting Board.
    /// The ends are kept inside the file; `None` when nothing is left (or
    /// the media isn't in the project).
    pub fn add_piece(&mut self, media: MediaId, start: Time, end: Time, name: &str) -> Option<u64> {
        let length = self.media(media)?.duration;
        let (start, end) = (start.max(Time::ZERO), end.min(length));
        if end <= start {
            return None;
        }
        self.next_piece_id += 1;
        let name = if name.trim().is_empty() { format!("Piece {}", self.next_piece_id) } else { name.trim().to_string() };
        self.pieces.push(Piece { id: self.next_piece_id, media, start, end, name });
        Some(self.next_piece_id)
    }

    /// Take a piece off the Cutting Board. The file and the timeline are
    /// not touched.
    pub fn remove_piece(&mut self, id: u64) -> bool {
        let before = self.pieces.len();
        self.pieces.retain(|p| p.id != id);
        self.pieces.len() != before
    }

    /// How many clips on the timeline use this file.
    pub fn uses_of(&self, id: MediaId) -> usize {
        let tl = &self.timeline;
        tl.clips.iter().filter(|c| c.media == id).count() + tl.connected.iter().filter(|c| c.media == id).count()
    }

    /// Take a file out of the project: off the lists, with its Cutting
    /// Board pieces and its transcript. Refused (`None`) while a clip on the
    /// timeline still uses it. The file on disk is never touched.
    pub fn remove_media(&mut self, id: MediaId) -> Option<MediaItem> {
        if self.uses_of(id) > 0 {
            return None;
        }
        let at = self.media.iter().position(|m| m.id == id)?;
        self.pieces.retain(|p| p.media != id);
        self.transcripts.remove(&id);
        Some(self.media.remove(at))
    }

    /// A track's style by short name ("V2"); the usual one when it has none.
    pub fn track_style(&self, short: &str) -> TrackStyle {
        self.tracks.get(short).cloned().unwrap_or_default()
    }

    /// Change a track's style. A track put back to the usual style is
    /// dropped from the list, so untouched projects save as they did.
    pub fn set_track_style(&mut self, short: &str, f: impl FnOnce(&mut TrackStyle)) {
        let mut style = self.track_style(short);
        f(&mut style);
        if style.is_default() {
            self.tracks.remove(short);
        } else {
            self.tracks.insert(short.to_string(), style);
        }
    }

    /// Whether the pictures of connected clips on `lane` are hidden: an
    /// overlay row (1 = V2, 2 = V3, ...) or a background row (BG1, BG2...).
    /// The main track and sound lanes are never hidden.
    pub fn lane_hidden(&self, lane: i32) -> bool {
        let name = if lane > 0 {
            format!("V{}", lane + 1)
        } else if let Some(n) = crate::timeline::bg_row(lane) {
            format!("BG{n}")
        } else {
            return false;
        };
        self.tracks.get(&name).is_some_and(|t| t.hidden)
    }

    pub fn media(&self, id: MediaId) -> Option<&MediaItem> {
        self.media.iter().find(|m| m.id == id)
    }

    /// Add a file to the library. A path that is already there is reused.
    pub fn add_media(&mut self, mut item: MediaItem) -> MediaId {
        if let Some(existing) = self.media.iter().find(|m| m.path == item.path) {
            return existing.id;
        }
        self.next_media_id += 1;
        item.id = self.next_media_id;
        self.media.push(item);
        self.next_media_id
    }

    /// Writes to a temp file first, then swaps it in, so a crash mid-save
    /// can't destroy the old project. The temp file is flushed to disk before
    /// the swap, so the PC losing power right after a save can't leave an
    /// empty project behind.
    pub fn save(&self, path: &Path) -> Result<(), ProjectError> {
        use std::io::Write;
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("acproj.tmp");
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(json.as_bytes())?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Project, ProjectError> {
        let p: Project = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        if p.version > PROJECT_VERSION {
            return Err(ProjectError::TooNew(p.version));
        }
        if p.formats.is_empty() {
            return Err(ProjectError::Invalid("no formats".into()));
        }
        p.timeline.check().map_err(ProjectError::Invalid)?;
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_stay_inside_their_file_and_are_saved() {
        let mut p = Project::default();
        let id = p.add_media(MediaItem {
            id: 0,
            path: "C:/v/zelda.mp4".into(),
            name: "zelda.mp4".into(),
            duration: Time::from_secs(60.0),
            width: 1920,
            height: 1080,
            fps: 60.0,
            has_video: true,
            has_audio: true,
            vfr: false,
            still: false,
            codec: "h264".into(),
        });
        let a = p.add_piece(id, Time::from_secs(5.0), Time::from_secs(12.0), "Boss fight").unwrap();
        // Unnamed pieces are numbered, and the ends are kept inside the file.
        let b = p.add_piece(id, Time::from_secs(-3.0), Time::from_secs(90.0), "  ").unwrap();
        assert_ne!(a, b);
        assert_eq!(p.pieces[0].duration(), Time::from_secs(7.0));
        assert_eq!((p.pieces[1].start, p.pieces[1].end, p.pieces[1].name.as_str()), (Time::ZERO, Time::from_secs(60.0), "Piece 2"));
        // Nothing to keep, or a file that isn't in the project.
        assert_eq!(p.add_piece(id, Time::from_secs(8.0), Time::from_secs(8.0), "x"), None);
        assert_eq!(p.add_piece(id, Time::from_secs(70.0), Time::from_secs(80.0), "x"), None);
        assert_eq!(p.add_piece(999, Time::ZERO, Time::from_secs(1.0), "x"), None);

        let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.pieces, p.pieces);
        assert!(p.remove_piece(a) && !p.remove_piece(a));
        assert_eq!(p.pieces.len(), 1);

        // A file in use on the timeline can't be taken out of the project.
        let clip = p.timeline.append(id, "zelda", Time::ZERO, Time::from_secs(5.0), Time::from_secs(60.0)).unwrap();
        assert_eq!(p.uses_of(id), 1);
        assert!(p.remove_media(id).is_none());
        // Once it isn't, it goes, and its pieces go with it.
        p.timeline.remove(clip).unwrap();
        assert_eq!(p.remove_media(id).map(|m| m.name), Some("zelda.mp4".into()));
        assert!(p.media.is_empty() && p.pieces.is_empty());
        assert!(p.remove_media(id).is_none());
        // A project file from before pieces existed still opens.
        let mut old = serde_json::to_value(Project::default()).unwrap();
        old.as_object_mut().unwrap().remove("pieces");
        old.as_object_mut().unwrap().remove("next_piece_id");
        assert!(serde_json::from_value::<Project>(old).unwrap().pieces.is_empty());
    }

    #[test]
    fn save_and_load_round_trip() {
        let mut p = Project::default();
        let id = p.add_media(MediaItem {
            id: 0,
            path: "C:/v/a.mp4".into(),
            name: "a.mp4".into(),
            duration: Time::from_secs(10.0),
            width: 400,
            height: 240,
            fps: 59.94,
            has_video: true,
            has_audio: true,
            vfr: true,
            still: false,
            codec: "h264".into(),
        });
        p.timeline.append(id, "a.mp4", Time::ZERO, Time::from_secs(10.0), Time::from_secs(10.0)).unwrap();
        p.timeline.split_at(Time::from_secs(3.0)).unwrap();
        let path = std::env::temp_dir().join(format!("retrocut-test-{}.rcproj", std::process::id()));
        p.save(&path).unwrap();
        let back = Project::load(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(p, back);
    }

    #[test]
    fn track_styles_are_saved_and_untouched_tracks_leave_no_trace() {
        let mut p = Project::default();
        p.set_track_style("V3", |s| s.hidden = true);
        p.set_track_style("A2", |s| {
            s.name = "Voice".into();
            s.colour = Some([200, 80, 60]);
        });
        assert!(p.lane_hidden(2));
        assert!(!p.lane_hidden(1));
        // Sound lanes and the main track are never hidden.
        p.set_track_style("V1", |s| s.hidden = true);
        assert!(!p.lane_hidden(0));
        let back: Project = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back.track_style("A2").name, "Voice");
        // Putting a track back to normal takes it off the list.
        p.set_track_style("V3", |s| s.hidden = false);
        assert!(!p.tracks.contains_key("V3"));
        // A project file from before track styles still opens.
        let mut old = serde_json::to_value(Project::default()).unwrap();
        old.as_object_mut().unwrap().remove("tracks");
        assert!(serde_json::from_value::<Project>(old).unwrap().tracks.is_empty());
    }

    #[test]
    fn same_file_is_not_added_twice() {
        let mut p = Project::default();
        let item = MediaItem {
            id: 0,
            path: "C:/v/a.mp4".into(),
            name: "a.mp4".into(),
            duration: Time::from_secs(1.0),
            width: 1,
            height: 1,
            fps: 60.0,
            has_video: true,
            has_audio: false,
            vfr: false,
            still: false,
            codec: "h264".into(),
        };
        let a = p.add_media(item.clone());
        let b = p.add_media(item);
        assert_eq!(a, b);
        assert_eq!(p.media.len(), 1);
    }
}
