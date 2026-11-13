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
    /// can't destroy the old project.
    pub fn save(&self, path: &Path) -> Result<(), ProjectError> {
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("rcproj.tmp");
        std::fs::write(&tmp, json)?;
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
