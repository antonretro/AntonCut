//! Beats in the editor (the tracker is `retrocut_core::beats`).
//!
//! - Audio inspector > "Mark the bars": a marker on every bar of the song.
//! - Right-click > Speed & Footage > Cut to the beat (and the Timeline
//!   menu): the cuts between the selected main track clips move onto the
//!   beats of the music under them.
//! - AI tools `music_beats` and `cut_to_beat`.

use crate::App;
use retrocut_core::{ClipId, Project, Time};
use std::collections::HashMap;
use std::io::Read;
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};

/// A clip's beats on the timeline: tempo, beat times (timeline seconds),
/// and which beats start a bar.
#[derive(Clone)]
pub(crate) struct ClipBeats {
    pub bpm: f32,
    pub beats: Vec<f64>,
    pub bars: Vec<usize>,
}

/// Tracked songs, by file, start and length (tracking takes a moment).
fn memo() -> &'static Mutex<HashMap<String, retrocut_core::beats::Beats>> {
    static M: OnceLock<Mutex<HashMap<String, retrocut_core::beats::Beats>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// The beats of sound clip `id` (storyline or connected), on the timeline.
pub(crate) fn clip_beats(project: &Project, id: ClipId) -> Option<ClipBeats> {
    let tl = &project.timeline;
    let (media, source_in, duration) = tl.clip(id).map(|c| (c.media, c.source_in, c.duration)).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| (c.media, c.source_in, c.duration)))?;
    let (start, _) = crate::tracking_ui::span(project, id)?;
    let m = project.media(media).filter(|m| m.has_audio)?;
    let key = format!("{:?}|{:.3}|{:.3}", m.path, source_in.secs(), duration.secs());
    let found = memo().lock().unwrap().get(&key).cloned();
    let b = match found {
        Some(b) => b,
        None => {
            const SR: u32 = 8000;
            let mut child = retrocut_media::command("ffmpeg")
                .args(["-v", "error", "-ss", &format!("{:.4}", source_in.secs()), "-t", &format!("{:.4}", duration.secs()), "-i"])
                .arg(&m.path)
                .args(["-vn", "-ac", "1", "-ar", &SR.to_string(), "-f", "f32le", "-"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let mut raw = Vec::new();
            child.stdout.take()?.read_to_end(&mut raw).ok()?;
            let _ = child.wait();
            let samples: Vec<f32> = raw.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
            let b = retrocut_core::beats::track(&samples, SR as f32)?;
            memo().lock().unwrap().insert(key, b.clone());
            b
        }
    };
    Some(ClipBeats { bpm: b.bpm, beats: b.beats.iter().map(|t| start.secs() + t).collect(), bars: b.bar_starts })
}

/// The music under a stretch of the timeline: the sound-only clip (song)
/// on a sound row that covers most of it.
pub(crate) fn music_under(project: &Project, a: f64, b: f64) -> Option<ClipId> {
    let tl = &project.timeline;
    tl.connected
        .iter()
        .filter(|c| retrocut_core::timeline::lane_is_sound(c.lane) && project.media(c.media).is_some_and(|m| m.has_audio && !m.has_video))
        .filter_map(|c| {
            let (s, len) = crate::tracking_ui::span(project, c.id)?;
            let overlap = (b.min((s + len).secs()) - a.max(s.secs())).max(0.0);
            (overlap > 0.0).then_some((overlap, c.id))
        })
        .max_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, id)| id)
}

impl App {
    /// "Mark the bars": a marker on the first beat of every bar of clip `id`.
    pub(crate) fn mark_bars(&mut self, id: ClipId) {
        let Some(b) = clip_beats(&self.project, id) else {
            self.status = "No steady beat found in this clip.".into();
            return;
        };
        let bars: Vec<f64> = b.bars.iter().filter_map(|i| b.beats.get(*i).copied()).collect();
        let n = bars.len();
        self.edit(&format!("Marked {n} bars"), |t| {
            for (k, at) in bars.iter().enumerate() {
                t.add_marker(Time::from_secs(*at), &format!("Beat · bar {}", k + 1), 2);
            }
            Ok(())
        });
        self.status = format!("{:.0} BPM: marked {n} bars. Clips and cuts snap to them; Cut to the beat moves cuts onto the beats.", b.bpm);
    }

    /// Cut to the beat on the selected main track clips (or all of them).
    pub(crate) fn cut_selection_to_beat(&mut self) {
        let mut ids = self.selection();
        if ids.len() < 2 {
            ids = self.project.timeline.clips.iter().map(|c| c.id).collect();
        }
        let spans: Vec<(f64, f64)> = ids.iter().filter_map(|id| self.project.timeline.span_of(*id).ok().map(|s| (s.start.secs(), s.end.secs()))).collect();
        let (a, b) = (spans.iter().map(|s| s.0).fold(f64::MAX, f64::min), spans.iter().map(|s| s.1).fold(0.0, f64::max));
        let Some(music) = music_under(&self.project, a, b) else {
            self.status = "No music under these clips: put a song on a sound row first.".into();
            return;
        };
        let Some(beats) = clip_beats(&self.project, music) else {
            self.status = "No steady beat found in the music.".into();
            return;
        };
        let n = self.edit("Cut to the beat", |t| t.cut_to_beats(&ids, &beats.beats, 0.4));
        self.status = match n {
            Some(0) => "The cuts are already on the beat.".into(),
            Some(n) => format!("Moved {n} cut(s) onto the beat ({:.0} BPM).", beats.bpm),
            None => self.status.clone(),
        };
    }
}
