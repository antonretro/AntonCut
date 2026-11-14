//! The Script page: write or open the script, read it at a comfortable
//! size, and record the voiceover straight onto the timeline.
//!
//! The script is part of the project (`Project::script`), so it is saved
//! and reopened with it.

use crate::{App, accent, BG0, BG1, DIM, TEXT};
use eframe::egui::{self, Color32, Vec2};
use retrocut_playback::record::RecordingSession;
use std::path::PathBuf;

/// Words a minute when reading a script aloud for a video.
const READING_SPEED: f32 = 160.0;

/// Words to be read aloud: headings (`#`) and notes in [square brackets]
/// are left out.
pub fn spoken_words(script: &str) -> usize {
    let mut words = 0;
    let mut note = 0_u32;
    for line in script.lines().filter(|l| !l.trim_start().starts_with('#')) {
        for word in line.split_whitespace() {
            let outside = note == 0 && !word.starts_with('[');
            note += word.matches('[').count() as u32;
            note = note.saturating_sub(word.matches(']').count() as u32);
            if outside {
                words += 1;
            }
        }
    }
    words
}

/// How long a mic check listens.
const CHECK_SECS: f64 = 4.0;
/// At or above this level the microphone is clipping.
const PEAKING: f32 = 0.98;
/// Below this at its loudest, the voice is too quiet to use well.
const TOO_QUIET: f32 = 0.12;

/// What a mic check says about the loudest level it heard (0 to 1):
/// whether it is fine, and what to do.
pub fn mic_verdict(loudest: f32) -> (bool, String) {
    if loudest >= PEAKING {
        (false, "Too loud: it is peaking. Move back a little or turn the microphone down, then check again.".into())
    } else if loudest < 0.01 {
        (false, "Nothing was heard. Is the right microphone picked in Windows, and is it unmuted?".into())
    } else if loudest < TOO_QUIET {
        (false, "Too quiet. Move closer or turn the microphone up, then check again.".into())
    } else if loudest > 0.85 {
        (true, "Good, but close to the top. Keep this distance and don't get louder.".into())
    } else {
        (true, "Sounds good: clear, with room to spare. You're ready to record.".into())
    }
}

/// "about 20 min" for a number of words.
fn reading_time(words: usize) -> String {
    let mins = words as f32 / READING_SPEED;
    if mins < 1.0 {
        format!("about {} s", (mins * 60.0).round() as u32)
    } else {
        format!("about {} min", mins.round() as u32)
    }
}

impl App {
    pub(crate) fn script_page(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("recorder").frame(egui::Frame::new().fill(BG1).inner_margin(12.0)).default_width(300.0).width_range(260.0..=420.0).show(ctx, |ui| self.recorder(ui, ctx));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0).inner_margin(16.0)).show(ctx, |ui| {
            let words = spoken_words(&self.project.script);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Script").size(18.0).strong().color(Color32::WHITE));
                ui.label(egui::RichText::new(format!("{words} words to read  ·  {}", reading_time(words))).color(DIM));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Slider::new(&mut self.vo.text_size, 14.0..=44.0).show_value(false)).on_hover_text("Text size");
                    ui.label(egui::RichText::new("Text size").color(DIM));
                });
            });
            ui.label(egui::RichText::new("Lines starting with # are headings, and notes in [square brackets] are for you. Neither counts towards the reading time.").small().color(DIM));
            ui.add_space(6.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let edit = egui::TextEdit::multiline(&mut self.project.script)
                    .desired_width(f32::INFINITY)
                    .desired_rows(24)
                    .font(egui::FontId::proportional(self.vo.text_size))
                    .text_color(TEXT)
                    .hint_text("Write or paste your script here, or open one with \"Open script\".");
                if ui.add(edit).changed() {
                    self.dirty = true;
                }
            });
        });
    }

    /// The right-hand side of the Script page: open a script, record.
    fn recorder(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(egui::RichText::new("Voiceover").size(15.0).strong().color(Color32::WHITE));
        ui.add_space(6.0);
        if ui.button("Open script (.txt, .md)…").clicked() {
            if let Some(p) = rfd::FileDialog::new().add_filter("Text or Markdown", &["txt", "md"]).pick_file() {
                match std::fs::read_to_string(&p) {
                    Ok(text) => {
                        self.project.script = text;
                        self.dirty = true;
                        self.status = format!("Opened script {}", p.display());
                    }
                    Err(e) => self.status = format!("Could not open the script: {e}"),
                }
            }
        }
        if ui.button("Import a voice recording…").on_hover_text("Use a recording made somewhere else").clicked() {
            self.pick_files(ctx);
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(10.0);

        self.mic_check(ui, ctx);
        ui.add_space(8.0);
        if let Some(rec) = &self.vo.rec {
            ctx.request_repaint();
            let (level, secs) = (rec.peak_level(), rec.elapsed_secs());
            self.vo.loudest = self.vo.loudest.max(level);
            ui.label(egui::RichText::new(format!("● Recording  {secs:.1} s")).strong().color(Color32::from_rgb(245, 90, 80)));
            ui.add(egui::ProgressBar::new(level).text("Mic level"));
            if level >= PEAKING {
                ui.label(egui::RichText::new("PEAKING: too loud right now").strong().color(Color32::from_rgb(255, 70, 60)));
            } else if self.vo.loudest >= PEAKING {
                ui.label(egui::RichText::new("It peaked earlier in this recording. That part may sound distorted.").small().color(Color32::from_rgb(240, 190, 70)));
            }
            ui.add_space(6.0);
            if ui.add(egui::Button::new(egui::RichText::new("Stop and add to the timeline").color(Color32::WHITE)).min_size(Vec2::new(220.0, 30.0))).clicked() {
                if let Some(session) = self.vo.rec.take() {
                    match session.finish() {
                        Ok(wav) => self.finish_voice_recording(wav, ctx),
                        Err(e) => self.status = format!("Recording error: {e}"),
                    }
                }
            }
        } else {
            let record = egui::Button::new(egui::RichText::new("● Record from the microphone").color(Color32::WHITE)).fill(accent().linear_multiply(0.85)).min_size(Vec2::new(220.0, 30.0));
            if ui.add_enabled(self.vo.check.is_none(), record).clicked() {
                match RecordingSession::start(self.new_voiceover_file()) {
                    Ok(session) => {
                        self.vo.loudest = 0.0;
                        self.vo.rec = Some(session);
                        self.status = "Recording voiceover…".into();
                    }
                    Err(e) => self.status = format!("Could not start the microphone: {e}"),
                }
            }
        }
        ui.add_space(6.0);
        ui.checkbox(&mut self.vo.auto_transcribe, "Make captions after recording");
        ui.add_space(10.0);
        ui.label(egui::RichText::new("A recording lands at the playhead on the timeline. Record in parts if you like: move the playhead and record again.").small().color(DIM));
    }

    /// The mic check: listen for a few seconds, play it back, and say
    /// whether the level is right, before a real recording is made.
    fn mic_check(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(check) = &self.vo.check {
            ctx.request_repaint();
            let (level, secs) = (check.peak_level(), check.elapsed_secs());
            self.vo.loudest = self.vo.loudest.max(level);
            ui.label(egui::RichText::new("Say: \"Check, one, two\" in your normal voice").strong().color(Color32::WHITE));
            ui.add(egui::ProgressBar::new(level).text(format!("Listening  {:.0} s", (CHECK_SECS - secs).max(0.0).ceil())));
            if secs >= CHECK_SECS {
                let verdict = mic_verdict(self.vo.loudest);
                if let Some(Ok(wav)) = self.vo.check.take().map(RecordingSession::finish) {
                    // Play it back, so you hear what the microphone hears.
                    retrocut_media::command("ffplay").args(["-nodisp", "-autoexit", "-loglevel", "quiet"]).arg(&wav).spawn().ok();
                }
                self.vo.check_result = Some(verdict);
            }
            return;
        }
        if ui.add_enabled(self.vo.rec.is_none(), egui::Button::new("Mic check")).on_hover_text("Listens for 4 seconds, plays it back, and tells you if the level is right").clicked() {
            let file = std::env::temp_dir().join("AntonCut-mic-check.wav");
            match RecordingSession::start(file) {
                Ok(session) => {
                    self.vo.loudest = 0.0;
                    self.vo.check_result = None;
                    self.vo.check = Some(session);
                }
                Err(e) => self.vo.check_result = Some((false, format!("Could not start the microphone: {e}"))),
            }
        }
        if let Some((good, what)) = &self.vo.check_result {
            let colour = if *good { Color32::from_rgb(110, 210, 120) } else { Color32::from_rgb(240, 190, 70) };
            ui.add(egui::Label::new(egui::RichText::new(what).color(colour)).wrap());
        }
    }

    /// Where the next recording is saved: next to the project, or in the
    /// temp folder until the project has a file.
    fn new_voiceover_file(&self) -> PathBuf {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let dir = self.path.as_ref().and_then(|p| p.parent()).map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("AntonCut-Voiceovers"));
        dir.join(format!("voiceover-{stamp}.wav"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_and_notes_are_not_counted_as_words_to_read() {
        assert_eq!(spoken_words(""), 0);
        assert_eq!(spoken_words("# Intro\nHello there, I'm Anton.\n"), 4);
        assert_eq!(spoken_words("I got mine for [PRICE]. Nice."), 5);
        assert_eq!(spoken_words("Before [SHOW THE HAUL ON CAMERA.] after"), 2);
        assert_eq!(spoken_words("[CHECK: 9,000.]\n## 9. Animal Crossing\nAt number nine"), 3);
    }

    #[test]
    fn a_mic_check_says_what_to_do() {
        assert!(!mic_verdict(1.0).0 && mic_verdict(1.0).1.contains("peaking"));
        assert!(!mic_verdict(0.0).0 && mic_verdict(0.0).1.contains("Nothing was heard"));
        assert!(!mic_verdict(0.05).0 && mic_verdict(0.05).1.contains("Too quiet"));
        assert!(mic_verdict(0.5).0 && mic_verdict(0.5).1.contains("ready to record"));
        assert!(mic_verdict(0.9).0 && mic_verdict(0.9).1.contains("close to the top"));
    }

    #[test]
    fn reading_time_is_rounded_to_what_you_would_say() {
        assert_eq!(reading_time(80), "about 30 s");
        assert_eq!(reading_time(3200), "about 20 min");
    }
}
