//! The Script page: write or open the script, read it at a comfortable
//! size, and record the voiceover straight onto the timeline.
//!
//! The script is part of the project (`Project::script`), so it is saved
//! and reopened with it.

use crate::{App, accent, BG0, BG1, DIM, TEXT};
use eframe::egui::{self, Color32, Vec2};
use retrocut_playback::record::RecordingSession;
use std::path::PathBuf;

/// Words a minute when reading a script aloud for a video, until AntonCut
/// has heard how fast you talk.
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

/// Plain spoken text from the script (strips `#` headings and `[notes]`).
pub fn spoken_script_text(script: &str) -> String {
    let mut out = Vec::new();
    let mut note = 0_u32;
    for line in script.lines().filter(|l| !l.trim_start().starts_with('#')) {
        for word in line.split_whitespace() {
            let outside = note == 0 && !word.starts_with('[');
            note += word.matches('[').count() as u32;
            note = note.saturating_sub(word.matches(']').count() as u32);
            if outside {
                out.push(word);
            }
        }
    }
    out.join(" ")
}

fn synthesize_script_tts_wav(text: &str, out_wav: &std::path::Path) -> Result<(), String> {
    if let Some(parent) = out_wav.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp_txt = std::env::temp_dir().join("antoncut_tts_input.txt");
    std::fs::write(&tmp_txt, text).map_err(|e| e.to_string())?;
    let txt_escaped = tmp_txt.to_string_lossy().replace('\'', "''");
    let wav_escaped = out_wav.to_string_lossy().replace('\'', "''");
    let ps = format!(
        "Add-Type -AssemblyName System.Speech; \
         $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $s.SetOutputToWaveFile('{wav_escaped}'); \
         $t = Get-Content -Raw -Encoding UTF8 '{txt_escaped}'; \
         $s.Speak($t); \
         $s.Dispose()"
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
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

/// "about 20 min" for a number of words read at `pace` words a minute.
const GREEN: Color32 = Color32::from_rgb(110, 210, 120);
const AMBER: Color32 = Color32::from_rgb(240, 190, 70);

fn reading_time(words: usize, pace: f32) -> String {
    let mins = words as f32 / pace.max(1.0);
    if mins < 1.0 {
        format!("about {} s", (mins * 60.0).round() as u32)
    } else {
        format!("about {} min", mins.round() as u32)
    }
}

/// Parse `script` into `(heading, body)` sections split by `# ` lines.
fn parse_sections(script: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut cur_title = String::new();
    let mut cur_body = Vec::new();
    for line in script.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("# ") {
            if !cur_title.is_empty() || !cur_body.is_empty() {
                out.push((
                    if cur_title.is_empty() { "Intro".into() } else { cur_title },
                    cur_body.join("\n").trim().to_string(),
                ));
                cur_body.clear();
            }
            cur_title = rest.trim().to_string();
        } else {
            cur_body.push(line);
        }
    }
    if !cur_title.is_empty() || !cur_body.is_empty() || out.is_empty() {
        out.push((
            if cur_title.is_empty() { "Intro".into() } else { cur_title },
            cur_body.join("\n").trim().to_string(),
        ));
    }
    out
}

fn join_sections(sections: &[(String, String)]) -> String {
    sections
        .iter()
        .map(|(title, body)| {
            let t = if title.trim().is_empty() { "Section" } else { title.trim() };
            if body.trim().is_empty() {
                format!("# {t}")
            } else {
                format!("# {t}\n{}", body.trim_end())
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

impl App {
    /// How fast you talk (words a minute), and how many of your recorded
    /// words that was measured on; `None` while it is still the typical pace.
    /// The project's captioned recordings count first; otherwise what was
    /// measured on earlier projects is used.
    pub(crate) fn speaking_pace(&mut self) -> (f32, Option<u32>) {
        let found = retrocut_core::captions::speaking_pace(self.project.transcripts.values().map(|w| w.as_slice()));
        if let Some((wpm, words)) = found {
            let s = &mut self.x.settings;
            if s.speaking_pace.is_none_or(|old| (old - wpm).abs() > 0.5) || s.pace_words != words as u32 {
                s.speaking_pace = Some(wpm);
                s.pace_words = words as u32;
                s.save();
            }
            return (wpm, Some(words as u32));
        }
        match self.x.settings.speaking_pace {
            Some(wpm) => (wpm, Some(self.x.settings.pace_words)),
            None => (READING_SPEED, None),
        }
    }

    /// A chapter marker at the start of each `#` section, where it was said.
    fn mark_script_sections(&mut self) {
        use retrocut_core::script;
        let said: Vec<(String, f64)> = retrocut_core::captions::spoken(&self.project).0.into_iter().map(|w| (w.text, w.start)).collect();
        let found = script::heading_times(&self.project.script, &said);
        let headings: Vec<String> = script::sections(&self.project.script).into_iter().map(|s| s.0).filter(|h| !h.is_empty()).collect();
        if headings.is_empty() {
            self.status = "The script has no # headings to mark.".into();
            return;
        }
        if found.is_empty() {
            self.status = "None of the sections were found in what was said. Are captions made for the voiceover?".into();
            return;
        }
        let names = headings.clone();
        let marks = found.clone();
        self.edit("Marked the script's sections", |t| {
            // Again: the old ones move instead of doubling up.
            t.markers.retain(|m| !names.contains(&m.name));
            for (name, at) in &marks {
                t.add_marker(retrocut_core::Time::from_secs(*at), name, 0);
            }
            Ok(())
        });
        let missing: Vec<&str> = headings.iter().filter(|h| !found.iter().any(|f| &f.0 == *h)).map(String::as_str).collect();
        self.status = if missing.is_empty() {
            format!("Marked all {} sections on the timeline.", found.len())
        } else {
            format!("Marked {} of {} sections. Not found in what was said: {}.", found.len(), headings.len(), missing.join(", "))
        };
    }

    pub(crate) fn script_page(&mut self, ctx: &egui::Context) {
        // How fast you talk: times the whole script and each section.
        let (pace, measured) = self.speaking_pace();
        let mut sections = parse_sections(&self.project.script);
        let mut scroll_to_idx: Option<usize> = None;
        let mut changed = false;
        // What of each section is in the recordings on the timeline so far.
        let cover = (!self.project.transcripts.is_empty()).then(|| {
            let heard: Vec<String> = retrocut_core::captions::spoken(&self.project).0.into_iter().map(|w| w.text).collect();
            retrocut_core::script::coverage(&self.project.script, &heard)
        });
        let cover_of = |title: &str| cover.as_ref().and_then(|c| c.iter().find(|s| s.heading == title.trim()));

        egui::SidePanel::left("script-sections")
            .frame(egui::Frame::new().fill(BG1).inner_margin(12.0))
            .default_width(230.0)
            .width_range(190.0..=320.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Sections").size(15.0).strong().color(Color32::WHITE));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("+ Add").clicked() {
                            let n = sections.len() + 1;
                            sections.push((format!("Section {n}"), String::new()));
                            scroll_to_idx = Some(sections.len() - 1);
                            changed = true;
                        }
                    });
                });
                match &cover {
                    Some(c) => {
                        let parts: Vec<_> = c.iter().filter(|s| !s.lines.is_empty()).collect();
                        let done = parts.iter().filter(|s| s.missing().count() == 0 && s.redo().count() == 0).count();
                        let colour = if done == parts.len() { GREEN } else { AMBER };
                        ui.label(egui::RichText::new(format!("{done} of {} sections recorded", parts.len())).small().strong().color(colour));
                    }
                    None => {
                        ui.label(egui::RichText::new(format!("{} sections total", sections.len())).small().color(DIM));
                        ui.label(egui::RichText::new("Make captions for your recordings to see which sections are done.").small().color(DIM));
                    }
                }
                ui.add_space(6.0);
                egui::ScrollArea::vertical().id_salt("script-outline").auto_shrink(false).show(ui, |ui| {
                    for (idx, (title, body)) in sections.iter().enumerate() {
                        let w = spoken_words(body);
                        let label = if title.is_empty() { "Untitled" } else { title.as_str() };
                        egui::Frame::new()
                            .fill(BG0)
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let state = cover_of(title).filter(|c| !c.lines.is_empty()).map(|c| c.missing().count() == 0 && c.redo().count() == 0);
                                ui.horizontal(|ui| {
                                    match state {
                                        Some(true) => ui.label(egui::RichText::new("✔").strong().color(GREEN)).on_hover_text("Every line is recorded"),
                                        Some(false) => ui.label(egui::RichText::new("●").color(AMBER)).on_hover_text("Lines still to record"),
                                        None => ui.label(""),
                                    };
                                    if ui.add(egui::Button::new(egui::RichText::new(format!("{}. {}", idx + 1, label)).strong().color(Color32::WHITE)).frame(false)).clicked() {
                                        scroll_to_idx = Some(idx);
                                    }
                                });
                                ui.label(egui::RichText::new(format!("{w} words · {}", reading_time(w, pace))).small().color(DIM));
                                if let Some(c) = cover_of(title).filter(|c| !c.lines.is_empty()) {
                                    let missing = c.missing().count();
                                    let redo = c.redo().count();
                                    let (text, colour) = if missing == 0 && redo > 0 {
                                        (format!("{redo} {} to record again", if redo == 1 { "line" } else { "lines" }), AMBER)
                                    } else if missing == 0 {
                                        ("Recorded".to_string(), GREEN)
                                    } else if missing == c.lines.len() {
                                        ("Not recorded yet".to_string(), AMBER)
                                    } else {
                                        (format!("{missing} of {} lines missing", c.lines.len()), AMBER)
                                    };
                                    ui.label(egui::RichText::new(text).small().color(colour));
                                }
                            });
                        ui.add_space(4.0);
                    }

                    if let Some(cover) = &cover {
                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(6.0);
                        let todo: Vec<_> = cover.iter().filter(|c| c.missing().count() > 0).collect();
                        ui.label(egui::RichText::new("Missing from your recording").size(13.0).strong().color(Color32::WHITE));
                        if todo.is_empty() {
                            ui.label(egui::RichText::new("Every line of the script is in your recordings.").small().color(GREEN));
                        } else {
                            ui.label(egui::RichText::new("Lines of the script not found in the captioned recordings on the timeline. Make captions for new recordings first.").small().color(DIM));
                        }
                        for c in todo {
                            let name = if c.heading.is_empty() { "Before the first heading" } else { c.heading.as_str() };
                            egui::CollapsingHeader::new(egui::RichText::new(format!("{name}  ({})", c.missing().count())).color(TEXT)).id_salt(("missing", name)).show(ui, |ui| {
                                for l in c.missing() {
                                    ui.label(egui::RichText::new(format!("• {}", l.text)).small().color(DIM));
                                }
                            });
                        }
                        let redo: Vec<_> = cover.iter().flat_map(|c| c.redo().map(move |l| (c.heading.as_str(), l))).collect();
                        if !redo.is_empty() {
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new("Redo these lines").size(13.0).strong().color(Color32::WHITE));
                            ui.label(egui::RichText::new("Said, but words were dropped or changed in every take. Click one to go to its section.").small().color(DIM));
                            for (heading, l) in redo {
                                let missed = l.missed.join(", ");
                                let text = egui::RichText::new(format!("• {}
   missed: {missed}", l.text)).small().color(TEXT);
                                if ui.add(egui::Label::new(text).sense(egui::Sense::click())).on_hover_text(heading).clicked() {
                                    scroll_to_idx = sections.iter().position(|(t, _)| t.trim() == heading);
                                }
                            }
                        }
                    }

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Voiceover Auto-Order").size(13.0).strong().color(Color32::WHITE));
                    ui.label(egui::RichText::new("Matches clip transcripts (or names) to script sections and orders V1 automatically (Ctrl+Z to undo).").small().color(DIM));
                    ui.add_space(4.0);

                    let plan = match_clips_to_sections(&self.project, &sections);
                    let matched = plan.iter().filter(|p| p.sec_idx.is_some()).count();
                    let total = plan.len();
                    ui.label(egui::RichText::new(format!("{matched}/{total} V1 clips matched")).small().color(if matched > 0 { accent() } else { DIM }));

                    if ui.add_enabled(total > 1 && matched > 0, egui::Button::new("Order V1 by Script")).clicked() {
                        let mut sorted = plan.clone();
                        sorted.sort_by_key(|p| (p.sec_idx.unwrap_or(usize::MAX), p.sub_pos, p.orig_idx));
                        let ordered_ids: Vec<_> = sorted.into_iter().map(|p| p.clip_id).collect();
                        self.edit("Order clips by script", |t| {
                            for (target_idx, cid) in ordered_ids.iter().enumerate() {
                                let _ = t.move_clip(*cid, target_idx);
                            }
                            Ok(())
                        });
                    }
                });
            });

        egui::SidePanel::right("recorder").frame(egui::Frame::new().fill(BG1).inner_margin(12.0)).default_width(300.0).width_range(260.0..=420.0).show(ctx, |ui| self.recorder(ui, ctx));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG0).inner_margin(16.0)).show(ctx, |ui| {
            let words = spoken_words(&self.project.script);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Script").size(18.0).strong().color(Color32::WHITE));
                let at = if measured.is_some() { format!("at your pace ({pace:.0} words a minute)") } else { format!("at a typical pace ({pace:.0} words a minute)") };
                let tip = match measured {
                    Some(n) => format!("Measured from {n} words of your captioned recordings, leaving out pauses longer than a second.\nIt keeps learning as you make captions for more of your recordings."),
                    None => "Make captions for a recording of your own voice, and AntonCut learns how fast you talk.\nIt needs about 40 words.".to_string(),
                };
                ui.label(egui::RichText::new(format!("{words} words to read  ·  {} {at}", reading_time(words, pace))).color(DIM)).on_hover_text(tip);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Slider::new(&mut self.vo.text_size, 14.0..=44.0).show_value(false)).on_hover_text("Text size");
                    ui.label(egui::RichText::new("Text size").color(DIM));
                });
            });
            ui.label(egui::RichText::new("Organize your video into sections (# Heading). Notes in [square brackets] don't count toward reading time.").small().color(DIM));
            let have_words = !self.project.transcripts.is_empty();
            if ui
                .add_enabled(have_words, egui::Button::new("Mark sections on the timeline"))
                .on_hover_text("Puts a chapter marker where you start each # heading's section, found in your captioned recordings.
They export as YouTube chapters. Running it again moves them instead of adding more.")
                .on_disabled_hover_text("Make captions for your recording first: the markers are found from what you said.")
                .clicked()
            {
                self.mark_script_sections();
            }
            ui.add_space(8.0);

            let mut remove_idx: Option<usize> = None;
            let mut move_up: Option<usize> = None;
            egui::ScrollArea::vertical().id_salt("script-sections-body").auto_shrink(false).show(ui, |ui| {
                let n_sections = sections.len();
                for (idx, (title, body)) in sections.iter_mut().enumerate() {
                    let w = spoken_words(body);
                    let frame_resp = egui::Frame::new()
                        .fill(BG1)
                        .corner_radius(8.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(format!("#{}", idx + 1)).strong().color(accent()));
                                if ui.add(egui::TextEdit::singleline(title).desired_width(240.0).hint_text("Section title")).changed() {
                                    changed = true;
                                }
                                ui.label(egui::RichText::new(format!("{w} words · {}", reading_time(w, pace))).small().color(DIM));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if n_sections > 1 && ui.small_button("Delete").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                    if idx > 0 && ui.small_button("Up").clicked() {
                                        move_up = Some(idx);
                                    }
                                });
                            });
                            ui.add_space(4.0);
                            let edit = egui::TextEdit::multiline(body)
                                .desired_width(f32::INFINITY)
                                .desired_rows(5)
                                .font(egui::FontId::proportional(self.vo.text_size))
                                .text_color(TEXT)
                                .hint_text("Write this section's paragraph...");
                            if ui.add(edit).changed() {
                                changed = true;
                            }
                        });
                    if scroll_to_idx == Some(idx) {
                        frame_resp.response.scroll_to_me(Some(egui::Align::TOP));
                    }
                    ui.add_space(8.0);
                }
                if ui.button("+ Add Section").clicked() {
                    let n = sections.len() + 1;
                    sections.push((format!("Section {n}"), String::new()));
                    changed = true;
                }
            });

            if let Some(i) = remove_idx {
                sections.remove(i);
                changed = true;
            }
            if let Some(i) = move_up {
                sections.swap(i, i - 1);
                changed = true;
            }
            if changed {
                self.project.script = join_sections(&sections);
                self.dirty = true;
            }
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
            // About 10 a second is enough for the meter while recording.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            let (level, secs) = (rec.peak_level(), rec.elapsed_secs());
            self.vo.loudest = self.vo.loudest.max(level);
            ui.label(egui::RichText::new(format!("● Recording  {secs:.1} s")).strong().color(Color32::from_rgb(245, 90, 80)));
            ui.add(egui::ProgressBar::new(level).text("Mic level"));
            if level >= PEAKING {
                ui.label(egui::RichText::new("PEAKING: too loud right now").strong().color(Color32::from_rgb(255, 70, 60)));
            } else if self.vo.loudest >= PEAKING {
                ui.label(egui::RichText::new("It peaked earlier in this recording. That part may sound distorted.").small().color(AMBER));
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
            ui.add_space(4.0);
            let prompter = egui::Button::new(egui::RichText::new("▶ Record with Prompter").color(Color32::WHITE)).fill(accent().linear_multiply(0.85)).min_size(Vec2::new(220.0, 30.0));
            if ui.add_enabled(self.vo.check.is_none(), prompter).on_hover_text("Shows the script a sentence at a time, big, and checks off each one as you say it well").clicked() {
                self.open_prompter();
            }
        }
        ui.add_space(6.0);
        ui.checkbox(&mut self.vo.auto_transcribe, "Make captions after recording / TTS");
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Text-to-Speech & AI Script").size(14.0).strong().color(Color32::WHITE));
        ui.label(egui::RichText::new("Turn your written script into a voiceover clip on the timeline (and captions).").small().color(DIM));
        ui.add_space(6.0);
        let spoken = spoken_script_text(&self.project.script);
        let has_spoken = !spoken.is_empty();
        if ui.add_enabled(has_spoken, egui::Button::new("🔊 Generate Voiceover from Script (TTS)").min_size(Vec2::new(220.0, 28.0))).clicked() {
            let wav = self.new_voiceover_file();
            match synthesize_script_tts_wav(&spoken, &wav) {
                Ok(()) => {
                    self.finish_voice_recording(wav, ctx);
                    self.project.captions.show = true;
                }
                Err(e) => self.status = format!("TTS error: {e}"),
            }
        }
        if ui.button("📋 Copy AI Script Prompt").on_hover_text("Copies a prompt formatted with # Sections so you can paste an AI-written script right back in").clicked() {
            ctx.copy_text(
                "Write a YouTube video script formatted with `# Section Name` headings for each part and `[visual note]` brackets for screen cues. Keep sentences punchy and natural for voiceover.".to_string()
            );
            self.status = "Copied AI script prompt to clipboard".into();
        }
        ui.add_space(10.0);
        ui.label(egui::RichText::new("A recording or TTS clip lands at the playhead on the timeline. Record or generate in parts if you like.").small().color(DIM));
    }

    /// The mic check: listen for a few seconds, play it back, and say
    /// whether the level is right, before a real recording is made.
    fn mic_check(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(check) = &self.vo.check {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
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
            let colour = if *good { GREEN } else { AMBER };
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

#[derive(Clone)]
struct ClipScriptMatch {
    clip_id: retrocut_core::timeline::ClipId,
    orig_idx: usize,
    sec_idx: Option<usize>,
    sub_pos: usize,
}

fn tokenize_words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| w.len() >= 3)
        .collect()
}

fn match_clips_to_sections(
    project: &retrocut_core::project::Project,
    sections: &[(String, String)],
) -> Vec<ClipScriptMatch> {
    let sec_tokens: Vec<Vec<String>> = sections
        .iter()
        .map(|(t, b)| tokenize_words(&format!("{t} {b}")))
        .collect();

    project
        .timeline
        .clips
        .iter()
        .enumerate()
        .map(|(orig_idx, clip)| {
            let mut clip_tokens: Vec<String> = project
                .transcripts
                .get(&clip.media)
                .map(|words| {
                    let in_range: Vec<String> = words
                        .iter()
                        .filter(|w| w.end >= clip.source_in && w.start <= clip.source_out())
                        .flat_map(|w| tokenize_words(&w.text))
                        .collect();
                    if in_range.is_empty() {
                        words.iter().flat_map(|w| tokenize_words(&w.text)).collect()
                    } else {
                        in_range
                    }
                })
                .unwrap_or_default();

            if clip_tokens.is_empty() {
                clip_tokens = tokenize_words(&clip.name);
            }

            let mut best: Option<(usize, usize, usize)> = None; // (sec_idx, hits, earliest_pos)
            for (si, stoks) in sec_tokens.iter().enumerate() {
                if stoks.is_empty() || clip_tokens.is_empty() {
                    continue;
                }
                let mut hits = 0usize;
                let mut earliest = usize::MAX;
                for cw in &clip_tokens {
                    if let Some(pos) = stoks.iter().position(|sw| sw == cw) {
                        hits += 1;
                        if pos < earliest {
                            earliest = pos;
                        }
                    }
                }
                if hits > 0 {
                    let replace = match best {
                        None => true,
                        Some((_, best_hits, _)) => hits > best_hits,
                    };
                    if replace {
                        best = Some((si, hits, earliest));
                    }
                }
            }

            ClipScriptMatch {
                clip_id: clip.id,
                orig_idx,
                sec_idx: best.map(|b| b.0),
                sub_pos: best.map(|b| b.2).unwrap_or(usize::MAX),
            }
        })
        .collect()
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
        assert_eq!(reading_time(80, READING_SPEED), "about 30 s");
        assert_eq!(reading_time(3200, READING_SPEED), "about 20 min");
    }
}
