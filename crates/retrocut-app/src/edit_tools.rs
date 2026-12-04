//! Resolve-style edit tools (Select / Trim / Blade), edge-drag trim state,
//! the voiceover recorder's state, and FCPXML/OTIO/EDL interchange UI.

use crate::App;
use eframe::egui;
use retrocut_core::{ClipId, Time, Timeline};
use retrocut_playback::record::RecordingSession;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum EditTool {
    #[default]
    Select,
    BoxSelect,
    Trim,
    Blade,
    Range,
    Position,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrimKind {
    RippleStart,
    RippleEnd,
    Roll,
    Slip,
    Slide,
    ConnStart,
    ConnEnd,
    TitleStart,
    TitleEnd,
}

impl TrimKind {
    pub fn label(self) -> &'static str {
        match self {
            TrimKind::RippleStart | TrimKind::RippleEnd | TrimKind::ConnStart | TrimKind::ConnEnd => "Trim",
            TrimKind::TitleStart | TrimKind::TitleEnd => "Trim title",
            TrimKind::Roll => "Roll",
            TrimKind::Slip => "Slip",
            TrimKind::Slide => "Slide",
        }
    }
}

pub struct TrimDrag {
    pub kind: TrimKind,
    pub clip_id: ClipId,
    pub start_x: f32,
    pub media_duration: Time,
    pub snapshot: Timeline,
}

/// The Script page's recorder (see `script_ui.rs`). The script itself is
/// kept in the project, so it is saved with it.
pub struct VoiceState {
    pub auto_transcribe: bool,
    pub rec: Option<RecordingSession>,
    /// Size of the script's letters, for reading from a distance.
    pub text_size: f32,
    /// The loudest the microphone has been in this recording or mic check.
    pub loudest: f32,
    /// A mic check in progress: a few seconds recorded to a scratch file.
    pub check: Option<RecordingSession>,
    /// What the last mic check found: whether it was fine, and what to do.
    pub check_result: Option<(bool, String)>,
    /// Reading the script with the Prompter (see `prompter_ui.rs`).
    pub prompter: Option<Box<crate::prompter_ui::Prompting>>,
}

impl Default for VoiceState {
    fn default() -> Self {
        Self { auto_transcribe: true, rec: None, text_size: 20.0, loudest: 0.0, check: None, check_result: None, prompter: None }
    }
}

impl App {
    pub(crate) fn step_frames(&mut self, frames: i64) {
        self.stop_playback();
        let f = self.project.format();
        let fps_num = i64::from(f.fps_num.max(1));
        let fps_den = i64::from(f.fps_den.max(1));
        let frame_ticks = Time::from_frames(1, fps_num, fps_den).0.max(1);
        let at = self.playhead.0;
        // From between frames, the first step lands on the adjacent frame boundary.
        let frame = if frames < 0 && at % frame_ticks != 0 {
            at / frame_ticks + 1
        } else {
            at / frame_ticks
        };
        let next = Time::from_frames((frame + frames).max(0), fps_num, fps_den);
        self.skim = None;
        self.skim_paused_for_step = true;
        self.seek(next.min(self.project.timeline.duration()));
    }

    pub(crate) fn add_marker_at_playhead(&mut self) {
        let at = self.playhead;
        let n = self.project.timeline.markers.len() + 1;
        let name = format!("Marker {n}");
        self.edit("Add marker", |t| {
            t.add_marker(at, &name, 0);
            Ok::<_, retrocut_core::EditError>(())
        });
        self.status = format!("Added marker at {}", at.timecode());
    }

    pub(crate) fn ripple_trim_to_playhead(&mut self, trim_start: bool) {
        let at = self.playhead;
        let Some(span) = self.project.timeline.span_at(at) else { return };
        let delta = if trim_start { at - span.start } else { at - span.end };
        if delta == Time::ZERO {
            return;
        }
        let id = span.id;
        let label = if trim_start { "Ripple trim start" } else { "Ripple trim end" };
        if self.edit(label, |t| if trim_start { t.trim_start(id, delta) } else { t.trim_end(id, delta) }).is_some() && trim_start {
            self.seek(span.start);
        }
    }

    pub(crate) fn select_at_playhead(&mut self) {
        if let Some(span) = self.project.timeline.span_at(self.playhead) {
            self.tracks.multi.clear();
            self.selected = Some(span.id);
            self.status = "Selected clip at playhead".into();
        }
    }

    pub(crate) fn select_forward(&mut self) {
        let at = self.playhead;
        let ids: Vec<ClipId> = self
            .project
            .timeline
            .spans()
            .into_iter()
            .filter(|s| s.end > at)
            .map(|s| s.id)
            .collect();
        if let (Some(first), Some(last)) = (ids.first().copied(), ids.last().copied()) {
            self.s.from = Some(first);
            self.selected = Some(last);
            // Every clip from the playhead on, on every row, is the selection
            // (an older box selection used to stay and be what Delete took).
            let tl = &self.project.timeline;
            let mut all = ids;
            all.extend(tl.connected.iter().filter(|c| tl.connected_start(c).is_some_and(|s| s + c.duration > at)).map(|c| c.id));
            self.status = format!("Selected {} clip(s) forward", all.len());
            self.tracks.multi = all;
        }
    }

    pub(crate) fn import_timeline_dialog(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Final Cut / Premiere / OTIO / EDL", &["fcpxml", "fcpxmld", "prproj", "xml", "otio", "edl"])
            .pick_file()
        else {
            return;
        };
        let actual = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("fcpxmld")) {
            path.join("Info.fcpxml")
        } else {
            path.clone()
        };
        let ext = actual.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let probe = |p: &std::path::Path| crate::media_item(p.to_path_buf()).ok();
        let fps = {
            let f = self.project.format();
            f.fps_num as f64 / f.fps_den.max(1) as f64
        };
        let res = if ext == "prproj" {
            match std::fs::read(&actual) {
                Ok(bytes) => retrocut_import::interchange::import_premiere_prproj(&bytes, &probe),
                Err(e) => Err(format!("Could not read {}: {e}", actual.display())),
            }
        } else {
            match std::fs::read_to_string(&actual) {
                Ok(text) => match ext.as_str() {
                    "otio" => retrocut_import::interchange::import_otio(&text, &probe),
                    "edl" => retrocut_import::interchange::import_edl(&text, fps, &probe),
                    "xml" if text.contains("<xmeml") => retrocut_import::interchange::import_xmeml(&text, &probe),
                    _ => retrocut_import::interchange::import_fcpxml(&text, &probe),
                },
                Err(e) => Err(format!("Could not read {}: {e}", actual.display())),
            }
        };
        match res {
            Ok(proj) => {
                self.stop_playback();
                self.project = proj;
                self.history.clear();
                self.path = None;
                self.dirty = true;
                self.selected = None;
                self.playhead = Time::ZERO;
                self.rev += 1;
                for m in &self.project.media {
                    self.queue_assets(m.id);
                }
                self.zoom_to_fit();
                ctx.request_repaint();
                self.status = format!("Imported timeline from {}", path.display());
            }
            Err(e) => self.status = format!("Timeline import failed: {e}"),
        }
    }

    pub(crate) fn export_timeline_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("FCPXML 1.10", &["fcpxml"])
            .add_filter("OpenTimelineIO", &["otio"])
            .add_filter("CMX 3600 EDL", &["edl"])
            .set_file_name(format!("{}.fcpxml", self.project.name))
            .save_file()
        else {
            return;
        };
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("fcpxml").to_lowercase();
        let content = match ext.as_str() {
            "otio" => retrocut_import::interchange::export_otio(&self.project),
            "edl" => retrocut_import::interchange::export_edl(&self.project),
            _ => retrocut_import::interchange::export_fcpxml(&self.project),
        };
        match std::fs::write(&path, content) {
            Ok(()) => self.status = format!("Exported timeline to {}", path.display()),
            Err(e) => self.status = format!("Export failed: {e}"),
        }
    }

    pub(crate) fn finish_voice_recording(&mut self, wav_path: PathBuf, ctx: &egui::Context) {
        self.place_voice_recording(wav_path, ctx);
    }

    /// Puts a finished recording on the timeline at the playhead; returns it.
    pub(crate) fn place_voice_recording(&mut self, wav_path: PathBuf, ctx: &egui::Context) -> Option<retrocut_core::MediaId> {
        if let Ok(item) = crate::media_item(wav_path.clone()) {
            let dur = item.duration;
            let name = item.name.clone();
            let mid = self.project.add_media(item);
            let at = self.playhead;
            if let Some(span) = self.project.timeline.span_at(at) {
                let off = at - span.start;
                // Push: if it would land on another voice clip, make room first.
                let tl = &self.project.timeline;
                let in_the_way = self.x.settings.push_mode
                    && tl.connected.iter().any(|c| c.lane == -1 && tl.connected_start(c).is_some_and(|s| s < at + dur && s + c.duration > at && s < span.end));
                let media_len = |m| self.project.media(m).map_or(Time::ZERO, Self::media_len);
                let mut pushed = self.project.timeline.clone();
                let room = in_the_way && pushed.open_up(at, dur, None, crate::push::moves(-1), media_len).is_ok();
                self.edit("Record voiceover", |t| {
                    if room {
                        *t = pushed;
                    }
                    let span = t.span_at(at).filter(|s| s.start <= at).map_or(span.id, |s| s.id);
                    let off = t.span_of(span).map_or(off, |s| at - s.start);
                    let id = t.connect(span, off, mid, &name, Time::ZERO, dur, -1)?;
                    // Voice clean-up on, like the other voice clips: without it a
                    // new take ("Would you try it?") sounds quieter than the rest.
                    if let Some(c) = t.connected.iter_mut().find(|c| c.id == id) {
                        c.sound.voice = true;
                    }
                    Ok(())
                });
            } else {
                self.edit("Record voiceover", |t| t.append(mid, &name, Time::ZERO, dur, dur).map(|_| ()));
            }
            self.queue_assets(mid);
            self.auto_level_recording(mid, wav_path.clone(), ctx);
            self.status = format!("Added voiceover \"{name}\" ({:.1}s)", dur.secs());
            if self.vo.auto_transcribe {
                self.start_transcribe(ctx, false);
            }
            ctx.request_repaint();
            return Some(mid);
        }
        None
    }
}

/// New recordings measured in the background, waiting to be levelled:
/// (media, its volume change once known).
type Levelling = std::sync::Arc<std::sync::Mutex<Vec<(retrocut_core::MediaId, Option<f32>)>>>;

/// Where a recording's voice should sit: the level the voices in this
/// project are mixed at, so music set under one is under all of them.
pub(crate) const VOICE_LUFS_TARGET: f32 = -26.0;

impl App {
    /// Measures a finished recording in the background and, once known,
    /// sets its clips' volume so it sounds as loud as the rest of the voice,
    /// never peaking (see `debug_log::level_gain`). One undo step.
    pub(crate) fn auto_level_recording(&mut self, mid: retrocut_core::MediaId, path: PathBuf, ctx: &egui::Context) {
        let jobs: Levelling = ctx.data_mut(|d| d.get_temp_mut_or_default::<Levelling>(egui::Id::new("auto-level")).clone());
        jobs.lock().unwrap_or_else(|e| e.into_inner()).push((mid, None));
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let gain = retrocut_media::debug_log::loudness(&path).map(|(l, p)| retrocut_media::debug_log::level_gain(l, p, VOICE_LUFS_TARGET));
            if let Some(slot) = jobs.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().find(|j| j.0 == mid) {
                slot.1 = Some(gain.unwrap_or(f32::NAN));
            }
            ctx2.request_repaint();
        });
    }

    /// Once a frame: applies the volume of recordings that have been measured.
    pub(crate) fn poll_auto_level(&mut self, ctx: &egui::Context) {
        let Some(jobs) = ctx.data(|d| d.get_temp::<Levelling>(egui::Id::new("auto-level"))) else { return };
        let done: Vec<(retrocut_core::MediaId, f32)> = {
            let mut j = jobs.lock().unwrap_or_else(|e| e.into_inner());
            let done = j.iter().filter_map(|(m, g)| g.map(|g| (*m, g))).collect();
            j.retain(|(_, g)| g.is_none());
            done
        };
        for (mid, gain) in done {
            if gain.is_nan() {
                continue;
            }
            let ids: Vec<u64> = self.project.timeline.connected.iter().filter(|c| c.media == mid).map(|c| c.id).chain(self.project.timeline.clips.iter().filter(|c| c.media == mid).map(|c| c.id)).collect();
            self.edit("Levelled the new recording", |t| {
                for id in &ids {
                    if let Some(c) = t.connected.iter_mut().find(|c| c.id == *id) {
                        c.sound.gain_db = gain;
                    } else if let Some(c) = t.clips.iter_mut().find(|c| c.id == *id) {
                        c.sound.gain_db = gain;
                    }
                }
                Ok(())
            });
            self.status = format!("Levelled your new recording ({gain:+.1} dB) so it sounds like the rest of the voice, without peaking.");
        }
    }
}
