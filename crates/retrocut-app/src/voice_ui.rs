//! "Make my voice sound good": one click that cleans up and levels every
//! voice in the video, and lowers music under it.
//!
//! - Voice clips (sound that has been transcribed, or the clips selected)
//!   get noise removal, voice clean-up (rumble cut, even level) and a little
//!   treble for clearer speech, and their volume is set from a measurement of
//!   how loud they really are, so a quiet take and a loud one end up alike.
//! - Music (sound that isn't speech) is set to lower itself under voices.
//!
//! Measuring runs ffmpeg on just the part of each file the clip uses, on a
//! thread of its own; the settings go on as one undo step when it's done,
//! and every one of them can still be changed on the Sound page.

use crate::App;
use eframe::egui;
use retrocut_core::{ClipId, Time};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// Where a voice should sit before the mix, in LUFS: a little under
/// YouTube's -14 for the whole video, leaving room for music and effects.
const VOICE_LUFS: f32 = -16.0;

/// The ask, from a button where `self` can't be reached (the Sound page).
const ASK: &str = "voice-sound-good";

#[derive(Default)]
pub(crate) struct State {
    /// Voice clips measured: (clip, loudness in LUFS if it could be read).
    pending: Option<(Receiver<Vec<(ClipId, Option<f32>)>>, Vec<ClipId>)>,
}

/// Ask for it from anywhere (the next frame starts it).
pub(crate) fn ask(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(ASK), true));
}

/// The volume change that brings a measured voice to [`VOICE_LUFS`], kept
/// within what the Sound page allows.
pub(crate) fn level_for(measured: f32) -> f32 {
    (VOICE_LUFS - measured).clamp(-12.0, 12.0)
}

impl App {
    /// Start: find the voices and the music, and measure the voices.
    pub(crate) fn make_voice_sound_good(&mut self) {
        if self.voice.pending.is_some() {
            return;
        }
        let tl = &self.project.timeline;
        let transcribed = |m: retrocut_core::MediaId| self.project.transcripts.contains_key(&m);
        let has_sound = |m: retrocut_core::MediaId| self.project.media(m).is_some_and(|x| x.has_audio);
        // (clip, media, where in the file, how long)
        let mut clips: Vec<(ClipId, retrocut_core::MediaId, Time, Time)> = tl.clips.iter().map(|c| (c.id, c.media, c.source_in, c.duration)).collect();
        clips.extend(tl.connected.iter().map(|c| (c.id, c.media, c.source_in, c.duration)));
        let picked = self.selection();
        let voices: Vec<_> = clips
            .iter()
            .filter(|c| has_sound(c.1) && if picked.is_empty() { transcribed(c.1) } else { picked.contains(&c.0) })
            .copied()
            .collect();
        if voices.is_empty() {
            self.status = if picked.is_empty() {
                "No voice found: make captions for your voiceover first, or select the clips with your voice.".into()
            } else {
                "None of the selected clips has sound.".into()
            };
            return;
        }
        let jobs: Vec<(ClipId, PathBuf, f64, f64)> = voices
            .iter()
            .filter_map(|c| self.project.media(c.1).map(|m| (c.0, m.path.clone(), c.2.secs(), c.3.secs())))
            .collect();
        let music: Vec<ClipId> = tl
            .connected
            .iter()
            .filter(|c| retrocut_core::timeline::lane_is_sound(c.lane) && has_sound(c.media) && !transcribed(c.media) && !voices.iter().any(|v| v.0 == c.id))
            .map(|c| c.id)
            .collect();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let measured = jobs.into_iter().map(|(id, path, from, secs)| (id, retrocut_media::loudness_of(&path, from, secs))).collect();
            let _ = tx.send(measured);
        });
        self.voice.pending = Some((rx, music));
        self.status = format!("Listening to {} voice clip{}…", voices.len(), if voices.len() == 1 { "" } else { "s" });
    }

    /// Once a frame: start when asked, and put the settings on when measured.
    pub(crate) fn collect_voice(&mut self, ctx: &egui::Context) {
        if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new(ASK))).is_some() {
            self.make_voice_sound_good();
        }
        let Some((rx, _)) = &self.voice.pending else { return };
        let Ok(measured) = rx.try_recv() else {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            return;
        };
        let music = self.voice.pending.take().map(|p| p.1).unwrap_or_default();
        let levels: Vec<String> = measured.iter().filter_map(|(_, l)| l.map(|l| format!("{:+.1} dB", level_for(l)))).collect();
        let done = self.edit("Made the voice sound good", |t| {
            for (id, loud) in &measured {
                let sound = match t.clips.iter_mut().find(|c| c.id == *id) {
                    Some(c) => &mut c.sound,
                    None => match t.connected.iter_mut().find(|c| c.id == *id) {
                        Some(c) => &mut c.sound,
                        None => continue,
                    },
                };
                sound.denoise = sound.denoise.max(0.4);
                sound.voice = true;
                if sound.treble.abs() < 0.01 {
                    sound.treble = 2.0;
                }
                if let Some(l) = loud {
                    sound.gain_db = level_for(*l);
                }
            }
            for id in &music {
                if let Some(c) = t.connected.iter_mut().find(|c| c.id == *id) {
                    c.sound.duck = true;
                }
            }
            Ok(())
        });
        if done.is_some() {
            let ducked = if music.is_empty() { String::new() } else { format!("; {} music clip{} lower under it", music.len(), if music.len() == 1 { "" } else { "s" }) };
            self.status = format!(
                "Voice cleaned up and levelled ({}){ducked}. Undo takes it back; the Sound page has every setting.",
                if levels.is_empty() { "level not measured".into() } else { levels.join(", ") }
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::level_for;

    #[test]
    fn a_voice_is_brought_to_the_target_level_within_limits() {
        assert!((level_for(-22.0) - 6.0).abs() < 1e-4);
        assert!((level_for(-10.0) + 6.0).abs() < 1e-4);
        // A nearly silent or deafening clip isn't pushed past what the Sound page allows.
        assert_eq!(level_for(-60.0), 12.0);
        assert_eq!(level_for(5.0), -12.0);
    }
}
