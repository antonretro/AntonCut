//! The Sound page: a mixer (track faders, mute, solo, ducking, master and
//! loudness) and the selected clip's volume, fades and effects.
//!
//! The preview and the export share one mixer, so what you hear here is
//! what ships.

use crate::{App, accent, BG2, DIM, TEXT};
use eframe::egui::{self, Color32};
use retrocut_core::{ClipId, Loudness, Sound, Time, Timeline};
use std::sync::mpsc::{channel, Receiver};

#[derive(Default)]
pub struct State {
    /// The timeline before a run of slider drags, recorded as one undo step.
    before: Option<Timeline>,
    /// A loudness measurement running in the background.
    measuring: Option<Receiver<Result<Option<(f32, f32)>, String>>>,
    /// The last measurement: (LUFS, true peak).
    pub last: Option<(f32, f32)>,
}

/// A lane's name in the mixer.
pub(crate) fn lane_name(lane: i32) -> String {
    match lane {
        0 => "Main audio".into(),
        -1 => "Music & VO".into(),
        l if l < 0 => format!("Audio {}", 1 - l),
        l => format!("Overlay {l} sound"),
    }
}

fn db_text(v: f32) -> String {
    if v <= -59.9 { "-∞ dB".into() } else { format!("{v:+.1} dB") }
}

struct AudioIssue {
    id: ClipId,
    name: String,
    reason: String,
    suggested_db: f32,
}

impl App {
    /// The clip whose sound is edited: the selected clip with sound,
    /// otherwise the storyline clip under the playhead.
    pub(crate) fn sound_target(&self) -> Option<ClipId> {
        let tl = &self.project.timeline;
        let has_audio = |m| self.project.media(m).is_some_and(|x| x.has_audio);
        if let Some(id) = self.selected {
            if tl.clips.iter().any(|c| c.id == id && has_audio(c.media)) || tl.connected.iter().any(|c| c.id == id && has_audio(c.media)) {
                return Some(id);
            }
        }
        let span = tl.span_at(self.playhead.min(tl.duration() - Time::from_frames(1, 600, 1)))?;
        tl.clip(span.id).filter(|c| has_audio(c.media)).map(|c| c.id)
    }

    /// A change to the mix or a clip's sound; a run of them is one undo step.
    fn tweak_sound(&mut self, f: impl FnOnce(&mut Timeline)) {
        if self.sd.before.is_none() {
            self.sd.before = Some(self.project.timeline.clone());
        }
        f(&mut self.project.timeline);
        self.rev += 1;
        self.dirty = true;
    }

    pub(crate) fn settle_sound_edits(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.sd.measuring {
            if let Ok(result) = rx.try_recv() {
                self.sd.measuring = None;
                match result {
                    Ok(Some((i, tp))) => {
                        self.sd.last = Some((i, tp));
                        let target = self.project.timeline.mix.loudness.lufs();
                        self.project.timeline.mix.measured_db = target.map(|t| retrocut_playback::export::loudness_gain(i, t));
                        self.rev += 1;
                        self.dirty = true;
                        self.status = format!("Loudness: {i:.1} LUFS, peaks {tp:.1} dBTP");
                    }
                    Ok(None) => self.status = "The timeline is silent: nothing to measure.".into(),
                    Err(e) => self.status = format!("Could not measure the loudness: {e}"),
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
        }
        if self.sd.before.is_some() && !ctx.is_using_pointer() && !ctx.wants_keyboard_input() {
            let before = self.sd.before.take().unwrap();
            if before != self.project.timeline {
                self.history.record_named(before, "Changed the sound");
                self.status = "Changed the sound".into();
            }
        }
    }

    fn measure_loudness(&mut self) {
        let plan = retrocut_playback::plan(&self.project);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            tx.send(retrocut_playback::export::measure_loudness(&plan, |_| true)).ok();
        });
        self.sd.measuring = Some(rx);
        self.status = "Measuring the loudness…".into();
    }

    /// Lanes that have sound on them, main first.
    fn sound_lanes(&self) -> Vec<i32> {
        let tl = &self.project.timeline;
        let has_audio = |m| self.project.media(m).is_some_and(|x| x.has_audio);
        let mut lanes: Vec<i32> = Vec::new();
        if tl.clips.iter().any(|c| has_audio(c.media)) {
            lanes.push(0);
        }
        for c in tl.connected.iter().filter(|c| has_audio(c.media)) {
            if !lanes.contains(&c.lane) {
                lanes.push(c.lane);
            }
        }
        lanes.sort_by_key(|l| if *l == 0 { (0, 0) } else if *l < 0 { (1, -*l) } else { (2, *l) });
        lanes
    }

    fn clip_peak_db(&self, id: ClipId) -> Option<f32> {
        let tl = &self.project.timeline;
        let media_id = tl.clips.iter().find(|c| c.id == id).map(|c| c.media)
            .or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.media))?;
        let peaks = self.waves.get(&media_id)?;
        let max_p = peaks.iter().copied().fold(0.0f32, f32::max).max(0.0001);
        Some(20.0 * max_p.log10())
    }

    fn guess_clip_role(&self, id: ClipId) -> &'static str {
        let tl = &self.project.timeline;
        let name = tl.clips.iter().find(|c| c.id == id).map(|c| c.name.as_str())
            .or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.name.as_str()))
            .unwrap_or("")
            .to_lowercase();
        if ["subscribe", "bell", "sfx", "whoosh", "pop", "chime", "ding", "click"].iter().any(|k| name.contains(k)) {
            "SFX / Subscribe"
        } else if ["music", "bgm", "song", "beat", "lofi", "track", "theme"].iter().any(|k| name.contains(k)) {
            "Music"
        } else {
            "Voice"
        }
    }

    fn scan_audio_issues(&self) -> Vec<AudioIssue> {
        let tl = &self.project.timeline;
        let mut out = Vec::new();
        let has_audio = |m| self.project.media(m).is_some_and(|x| x.has_audio);
        let check = |id: ClipId, name: &str, s: &retrocut_core::sound::Sound, out: &mut Vec<AudioIssue>| {
            if s.mute {
                return;
            }
            let Some(raw_db) = self.clip_peak_db(id) else { return };
            let eff_db = raw_db + s.gain_db;
            if eff_db > -1.0 {
                let target = -4.0;
                out.push(AudioIssue {
                    id,
                    name: name.to_string(),
                    reason: format!("Peaking ({eff_db:+.1} dBFS)"),
                    suggested_db: (target - raw_db).clamp(-36.0, 12.0),
                });
            } else if eff_db < -20.0 {
                let target = -8.0;
                out.push(AudioIssue {
                    id,
                    name: name.to_string(),
                    reason: format!("Too quiet ({eff_db:+.1} dBFS)"),
                    suggested_db: (target - raw_db).clamp(-36.0, 12.0),
                });
            }
        };
        for c in tl.clips.iter().filter(|c| has_audio(c.media) && !c.audio_detached) {
            check(c.id, &c.name, &c.sound, &mut out);
        }
        for c in tl.connected.iter().filter(|c| has_audio(c.media)) {
            check(c.id, &c.name, &c.sound, &mut out);
        }
        out
    }

    pub(crate) fn mixer_panel(&mut self, ui: &mut egui::Ui) {
        let head = crate::strip(ui, crate::theme::HEADER_H, BG2);
        crate::theme::panel_title(ui.painter(), head, "Mixer");
        // The whole mix's level while playing. (The mixer adds every clip
        // into one stereo pair, so there is no level per track to show.)
        let meter = egui::Rect::from_min_size(egui::pos2(head.right() - 130.0, head.center().y - 5.0), egui::vec2(118.0, 10.0));
        if meter.left() > head.left() + 80.0 {
            self.meter.paint(ui.painter(), meter);
            ui.interact(meter.expand(3.0), ui.id().with("mixer-meter"), egui::Sense::hover()).on_hover_text(self.meter.tip());
        }
        let lanes = self.sound_lanes();
        // With the names given to the timeline's tracks.
        let names: Vec<String> = lanes.iter().map(|l| self.mixer_lane_name(*l)).collect();
        // Rows whose clips are all muted (game footage under a voiceover):
        // their faders do nothing, so say so.
        let all_muted: Vec<bool> = lanes
            .iter()
            .map(|&lane| {
                let tl = &self.project.timeline;
                let mut sounds: Vec<bool> = if lane == 0 {
                    tl.clips.iter().filter(|c| self.project.media(c.media).is_some_and(|m| m.has_audio)).map(|c| c.sound.mute).collect()
                } else {
                    tl.connected.iter().filter(|c| c.lane == lane && self.project.media(c.media).is_some_and(|m| m.has_audio)).map(|c| c.sound.mute).collect()
                };
                sounds.dedup();
                sounds == [true]
            })
            .collect();
        // Every strip's name gets the same two-line space, so the faders line up.
        const NAME_H: f32 = 40.0;
        // Narrow enough that the meter, six rows and Master fit the panel.
        const STRIP_W: f32 = 62.0;
        // A strip's name, centred in a box the same size on every strip.
        let name_box = |ui: &mut egui::Ui, name: &str, colour: Color32, note: Option<&str>| {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(STRIP_W, NAME_H), egui::Sense::hover());
            let mut job = egui::text::LayoutJob::default();
            job.halign = egui::Align::Center;
            job.wrap.max_width = STRIP_W - 2.0;
            job.wrap.max_rows = 2;
            job.append(name, 0.0, egui::TextFormat { font_id: egui::FontId::proportional(11.5), color: colour, ..Default::default() });
            if let Some(n) = note {
                job.append(&format!("
{n}"), 0.0, egui::TextFormat { font_id: egui::FontId::proportional(9.5), color: DIM, ..Default::default() });
                job.wrap.max_rows = 3;
            }
            let galley = ui.painter().layout_job(job);
            ui.painter().galley(egui::pos2(rect.center().x, rect.top() + 2.0), galley, colour);
            resp
        };
        let mut mix = self.project.timeline.mix.clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Auto YouTube Master (-14 LUFS)").on_hover_text("One-click YouTube loudness target, voice clarity, and music ducking").clicked() {
                        self.tweak_sound(|tl| retrocut_core::auto_youtube_master(tl));
                        self.measure_loudness();
                        self.status = "Applied Auto YouTube Mastering (-14 LUFS) & measuring loudness…".into();
                        return;
                    }
                    if ui.button("Balance Music & Voice (-20 dB)").on_hover_text("Drops music to -20 dB or lower, ducks it under speech, and keeps voice louder").clicked() {
                        self.tweak_sound(|tl| retrocut_core::balance_music_and_voice(tl));
                        self.status = "Balanced music (-20 dB) under voice".into();
                        return;
                    }
                    let scan_id = ui.id().with("audio-health-open");
                    let mut show_scan = ui.data(|d| d.get_temp::<bool>(scan_id)).unwrap_or(false);
                    if ui.selectable_label(show_scan, "🔍 Analyze All Audio")
                        .on_hover_text("Scans every clip's peak levels to catch clipping, overly loud, or too-quiet clips and fix them")
                        .clicked()
                    {
                        show_scan = !show_scan;
                        ui.data_mut(|d| d.insert_temp(scan_id, show_scan));
                    }
                    ui.menu_button("Emotive Mix…", |ui| {
                        for (preset, name) in retrocut_core::EmotivePreset::ALL {
                            if ui.button(name).clicked() {
                                self.tweak_sound(|tl| preset.apply(tl));
                                self.measure_loudness();
                                self.status = format!("Applied Emotive Mix: {name}");
                                ui.close_menu();
                            }
                        }
                    });
                });
                let scan_open = ui.data(|d| d.get_temp::<bool>(ui.id().with("audio-health-open"))).unwrap_or(false);
                if scan_open {
                    ui.add_space(6.0);
                    let issues = self.scan_audio_issues();
                    egui::Frame::new().fill(BG2).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                        if issues.is_empty() {
                            ui.label(egui::RichText::new("✔ All timeline audio clips look clean (no clipping or level outliers).").small().color(Color32::from_rgb(125, 225, 155)));
                        } else {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(format!("⚠ {} audio level issue(s) found", issues.len())).small().strong().color(Color32::from_rgb(245, 180, 75)));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button("Auto-Match All").clicked() {
                                        let fixes: Vec<(ClipId, f32)> = issues.iter().map(|i| (i.id, i.suggested_db)).collect();
                                        self.tweak_sound(|tl| {
                                            for (cid, db) in &fixes {
                                                if let Some(s) = tl.sound_mut(*cid) {
                                                    s.gain_db = *db;
                                                }
                                            }
                                        });
                                        self.status = format!("Auto-matched {} audio clip(s)", fixes.len());
                                    }
                                });
                            });
                            for issue in &issues {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(format!("• {} — {} (set {:+.1} dB)", issue.name, issue.reason, issue.suggested_db)).small().color(TEXT));
                                    if ui.small_button("Fix").clicked() {
                                        let cid = issue.id;
                                        let db = issue.suggested_db;
                                        self.tweak_sound(|tl| {
                                            if let Some(s) = tl.sound_mut(cid) {
                                                s.gain_db = db;
                                            }
                                        });
                                        self.status = format!("Fixed \"{}\" to {db:+.1} dB", issue.name);
                                    }
                                });
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                if lanes.is_empty() {
                    ui.label(egui::RichText::new("No sound on the timeline yet.").color(DIM));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // Tall faders.
                    ui.spacing_mut().slider_width = 150.0;
                    // The live level of the whole mix, big enough to read. First, so it is never cut off.
                    egui::Frame::new().fill(Color32::from_gray(26)).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
                        ui.vertical(|ui| {
                            let (rect, resp) = ui.allocate_exact_size(egui::vec2(58.0, 238.0), egui::Sense::hover());
                            self.meter.paint_tall(ui.painter(), rect.shrink2(egui::vec2(0.0, 6.0)));
                            resp.on_hover_text(format!("{}
Not changed by the playback volume: this is the level the export will have (before loudness).", self.meter.tip()));
                        });
                    });
                    for ((lane, name), muted) in lanes.iter().zip(&names).zip(&all_muted) {
                        let lane = *lane;
                        egui::Frame::new().fill(Color32::from_gray(32)).corner_radius(4.0).inner_margin(5.0).show(ui, |ui| {
                            ui.set_width(STRIP_W);
                            ui.vertical_centered(|ui| {
                                name_box(ui, name, if *muted { DIM } else { TEXT }, muted.then_some("muted"))
                                    .on_hover_text(if *muted { "Every clip on this row has its sound muted, so this fader changes nothing. Unmute clips in the Inspector's Audio tab." } else { "Volume for every clip on this row" });
                                let mut v = mix.tracks.get(&lane).copied().unwrap_or(0.0);
                                let r = ui.add(egui::Slider::new(&mut v, -60.0..=12.0).vertical().show_value(false));
                                if r.double_clicked() {
                                    v = 0.0;
                                }
                                if v != mix.tracks.get(&lane).copied().unwrap_or(0.0) {
                                    if v == 0.0 { mix.tracks.remove(&lane) } else { mix.tracks.insert(lane, v) };
                                }
                                ui.label(egui::RichText::new(db_text(v)).small().monospace());
                                ui.horizontal(|ui| {
                                    let mut m = mix.muted.contains(&lane);
                                    if ui.toggle_value(&mut m, "M").on_hover_text("Mute this track").changed() {
                                        if m { mix.muted.push(lane) } else { mix.muted.retain(|x| *x != lane) }
                                    }
                                    let mut s = mix.solo.contains(&lane);
                                    if ui.toggle_value(&mut s, "S").on_hover_text("Solo: hear only the soloed tracks").changed() {
                                        if s { mix.solo.push(lane) } else { mix.solo.retain(|x| *x != lane) }
                                    }
                                });
                                track_fx_button(ui, &mut mix, lane);
                            });
                        });
                    }
                    egui::Frame::new().fill(Color32::from_gray(40)).corner_radius(4.0).inner_margin(5.0).show(ui, |ui| {
                        ui.set_width(STRIP_W);
                        ui.vertical_centered(|ui| {
                            name_box(ui, "Master", accent(), None);
                            let r = ui.add(egui::Slider::new(&mut mix.master_db, -60.0..=12.0).vertical().show_value(false));
                            if r.double_clicked() {
                                mix.master_db = 0.0;
                            }
                            ui.label(egui::RichText::new(db_text(mix.master_db)).small().monospace());
                            // Same height as the other strips' Mute/Solo and FX rows.
                            ui.add_space(2.0 * (ui.spacing().interact_size.y + ui.spacing().item_spacing.y));
                        });
                    });
                });
                ui.add_space(12.0);
                if ui
                    .add(egui::Button::new(egui::RichText::new("🎙 Make my voice sound good").strong()).min_size(egui::vec2(220.0, 28.0)))
                    .on_hover_text("Cleans up and levels every voice (captioned sound, or the clips selected), and lowers music under it.
One undo step; every setting stays on this page to change.")
                    .clicked()
                {
                    crate::voice_ui::ask(ui.ctx());
                }
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Ducking").color(TEXT).strong());
                ui.add(egui::Label::new(egui::RichText::new("Clips set to \"Lower under voices\" (on the right) dip by this much while other sound plays.").color(DIM).small()).wrap());
                ui.add(egui::Slider::new(&mut mix.duck_db, 3.0..=30.0).custom_formatter(|v, _| format!("-{v:.0} dB")));
                ui.add_space(12.0);
                ui.label(egui::RichText::new("Loudness").color(TEXT).strong());
                egui::ComboBox::from_id_salt("loudness").selected_text(mix.loudness.name()).width(220.0).show_ui(ui, |ui| {
                    for (l, name) in Loudness::ALL {
                        ui.selectable_value(&mut mix.loudness, l, name);
                    }
                });
                ui.add(egui::Label::new(egui::RichText::new("The export measures the whole mix and brings it to this level, with a limiter so nothing clips.").color(DIM).small()).wrap());
                ui.horizontal(|ui| {
                    let busy = self.sd.measuring.is_some();
                    if ui.add_enabled(!busy && !lanes.is_empty(), egui::Button::new(if busy { "Measuring…" } else { "Measure now" })).on_hover_text("Measure the mix, so the preview plays at the export's level too").clicked() {
                        self.measure_loudness();
                    }
                    if let Some((i, tp)) = self.sd.last {
                        ui.label(egui::RichText::new(format!("{i:.1} LUFS · peak {tp:.1}")).small().monospace());
                    }
                });
                if let (Some(target), Some(g)) = (mix.loudness.lufs(), mix.measured_db) {
                    ui.label(egui::RichText::new(format!("Preview plays {g:+.1} dB to reach {target:.0} LUFS")).color(DIM).small());
                }
            });
        });
        if mix != self.project.timeline.mix {
            if mix.loudness != self.project.timeline.mix.loudness {
                // A new target needs a new measurement.
                mix.measured_db = match (mix.loudness.lufs(), self.sd.last) {
                    (Some(t), Some((i, _))) => Some(retrocut_playback::export::loudness_gain(i, t)),
                    _ => None,
                };
            }
            self.tweak_sound(|t| t.mix = mix);
        }
    }

    pub(crate) fn sound_inspector(&mut self, ui: &mut egui::Ui) {
        let head = crate::strip(ui, crate::theme::HEADER_H, BG2);
        let target = self.sound_target();
        let tl = &self.project.timeline;
        let name = target.and_then(|id| tl.clips.iter().find(|c| c.id == id).map(|c| c.name.clone()).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.name.clone())));
        let length = target.and_then(|id| tl.clips.iter().find(|c| c.id == id).map(|c| c.duration).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.duration)));
        let title = name.map_or("Clip sound".into(), |n| format!("Clip sound  ·  {n}"));
        crate::theme::panel_title(ui.painter(), head, title);
        let (Some(id), Some(length)) = (target, length) else {
            egui::Frame::new().inner_margin(12.0).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new("Click a clip with sound on the timeline (or move the playhead over one) to change its volume, fades and effects.").color(DIM)).wrap());
            });
            return;
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.sound_sections_for(ui, id, length, true);
            });
        });
    }

    /// A clip's sound as folding sections, for the Inspector's Audio tab.
    pub(crate) fn sound_sections(&mut self, ui: &mut egui::Ui, id: ClipId, on_page: bool) {
        let tl = &self.project.timeline;
        let length = tl.clips.iter().find(|c| c.id == id).map(|c| c.duration).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.duration));
        if let Some(length) = length {
            self.sound_sections_for(ui, id, length, on_page);
        }
    }

    /// The sections themselves, for the Inspector and the Sound page.
    fn sound_sections_for(&mut self, ui: &mut egui::Ui, id: ClipId, length: Time, on_page: bool) {
        let batch_ids: Vec<ClipId> = if self.tracks.multi.len() > 1 && self.tracks.multi.contains(&id) {
            self.tracks.multi.clone()
        } else {
            vec![id]
        };
        if batch_ids.len() > 1 {
            ui.label(egui::RichText::new(format!("⚡ Adjusting audio across {} selected clips", batch_ids.len())).small().color(accent()));
            ui.add_space(4.0);
        }
        let survey_id = ui.id().with(("auto-vol-survey", id));
        let mut survey_open = ui.data(|d| d.get_temp::<bool>(survey_id)).unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            let auto_btn = egui::Button::new(egui::RichText::new("✨ Auto Volume").small().color(Color32::WHITE))
                .fill(accent().linear_multiply(0.75));
            if ui.add(auto_btn)
                .on_hover_text("Analyzes this clip's peak level and asks its role (Voice, Music, or SFX/Subscribe) to set the ideal volume")
                .clicked()
            {
                survey_open = !survey_open;
                ui.data_mut(|d| d.insert_temp(survey_id, survey_open));
            }
            if let Some(peak_db) = self.clip_peak_db(id) {
                ui.label(egui::RichText::new(format!("Peak: {peak_db:+.1} dBFS")).small().color(DIM));
            }
        });
        if survey_open {
            let guess = self.guess_clip_role(id);
            egui::Frame::new().fill(BG2).corner_radius(6.0).inner_margin(8.0).show(ui, |ui| {
                ui.label(egui::RichText::new(format!("What is this clip? (Suggested: {guess})")).small().strong().color(TEXT));
                ui.horizontal_wrapped(|ui| {
                    let roles = [
                        ("🎙 Voice", -6.0_f32, true, false),
                        ("🎵 Music", -20.0_f32, false, true),
                        ("🔔 SFX / Subscribe", -11.0_f32, false, false),
                        ("📢 Loud Accent", -4.0_f32, false, false),
                    ];
                    for (label, target_peak, voice, duck) in roles {
                        if ui.small_button(label).clicked() {
                            let peak = self.clip_peak_db(id).unwrap_or(-6.0);
                            let new_db = (target_peak - peak).clamp(-36.0, 12.0);
                            let ids = batch_ids.clone();
                            self.edit("Auto Volume", |t| {
                                for cid in ids {
                                    if let Some(s) = t.sound_mut(cid) {
                                        s.gain_db = new_db;
                                        s.voice = voice;
                                        s.duck = duck;
                                    }
                                }
                                Ok(())
                            });
                            self.status = format!("Auto Volume ({label}): set to {new_db:+.1} dB");
                            ui.data_mut(|d| d.insert_temp(survey_id, false));
                        }
                    }
                });
            });
            ui.add_space(4.0);
        }
        let old = self.project.timeline.sound(id).cloned().unwrap_or_default();
        let mut s = old.clone();
        let half = (length.secs() as f32 / 2.0).max(0.1);
        let scope = if on_page { "sound-page" } else { "inspector-audio" };
        for (i, part) in SoundPart::ALL.into_iter().enumerate() {
            let open = crate::inspector_ui::starts_open(on_page, i);
            let differs = part.differs(&s);
            let reset = crate::inspector_ui::section(ui, scope, part.title(), open, Some(differs), |ui| match part {
                SoundPart::Volume => sound_volume(ui, &mut s),
                SoundPart::Fades => sound_fades(ui, &mut s, half),
                SoundPart::CleanUp => sound_clean_up(ui, &mut s),
                SoundPart::Ducking => sound_ducking(ui, &mut s),
                SoundPart::Effects => sound_effects(ui, &mut s),
            });
            if reset {
                part.reset(&mut s);
            }
        }
        ui.add_space(6.0);
        let has_beat_markers = self.project.timeline.markers.iter().any(|m| m.name.starts_with("Beat "));
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Mark the bars")
                .on_hover_text("Finds the song's tempo and beats and puts a marker on every bar. Clips and cuts snap to them.")
                .clicked()
            {
                self.mark_bars(id);
            }
            if ui
                .button("✂ Cut to the beat")
                .on_hover_text("Moves the cuts between the selected main track clips (or all of them) onto this music's beats")
                .clicked()
            {
                self.cut_selection_to_beat();
            }
            if ui.add_enabled(has_beat_markers, egui::Button::new("🧹 Clear Beats"))
                .on_hover_text("Remove all auto-detected Beat markers from the timeline")
                .clicked()
            {
                self.edit("Cleared beat markers", |t| {
                    t.markers.retain(|m| !m.name.starts_with("Beat "));
                    Ok(())
                });
                self.status = "Cleared Beat markers from timeline.".into();
            }
        });
        ui.add_space(6.0);
        if ui.add_enabled(!s.is_neutral(), egui::Button::new("Reset")).on_hover_text("Put all of this clip's sound settings back").clicked() {
            s = Sound::default();
        }
        ui.add_space(6.0);
        ui.add(egui::Label::new(egui::RichText::new("Tip: double-click a name to reset it. Press Space to hear the change.").color(DIM).small()).wrap());
        if s != old {
            self.tweak_sound(|t| {
                for &cid in &batch_ids {
                    if let Some(x) = t.sound_mut(cid) {
                        *x = s.clone();
                    }
                }
            });
        }
    }
}

/// The parts of a clip's sound, one folding section each.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum SoundPart {
    Volume,
    Fades,
    CleanUp,
    Ducking,
    Effects,
}

impl SoundPart {
    pub(crate) const ALL: [SoundPart; 5] = [SoundPart::Volume, SoundPart::Fades, SoundPart::CleanUp, SoundPart::Ducking, SoundPart::Effects];

    pub(crate) fn title(self) -> &'static str {
        match self {
            SoundPart::Volume => "Volume",
            SoundPart::Fades => "Fades",
            SoundPart::CleanUp => "Voice and clean-up",
            SoundPart::Ducking => "Ducking",
            SoundPart::Effects => "Sound effects",
        }
    }

    /// Put this part of the clip's sound back to the default.
    pub(crate) fn reset(self, s: &mut Sound) {
        let d = Sound::default();
        match self {
            SoundPart::Volume => (s.gain_db, s.mute) = (d.gain_db, d.mute),
            SoundPart::Fades => (s.fade_in, s.fade_out) = (d.fade_in, d.fade_out),
            SoundPart::CleanUp => (s.denoise, s.voice, s.bass, s.treble) = (d.denoise, d.voice, d.bass, d.treble),
            SoundPart::Ducking => s.duck = d.duck,
            SoundPart::Effects => s.fx.clear(),
        }
    }

    /// True when this part isn't at its default.
    pub(crate) fn differs(self, s: &Sound) -> bool {
        let mut d = s.clone();
        self.reset(&mut d);
        d != *s
    }
}

/// A mixer strip's FX button: the track's EQ (low, mid, high) and
/// compressor, with ready-made settings. Lit when the track has any.
fn track_fx_button(ui: &mut egui::Ui, mix: &mut retrocut_core::Mix, lane: i32) {
    let mut fx = mix.track_fx.get(&lane).copied().unwrap_or_default();
    let on = !fx.is_flat();
    let label = egui::RichText::new("FX").small().color(if on { accent() } else { TEXT });
    ui.menu_button(label, |ui| {
        ui.set_min_width(230.0);
        ui.label(egui::RichText::new(format!("{}: EQ and compressor", lane_name(lane))).strong());
        ui.label(egui::RichText::new("On every clip in this track, in the preview and the export.").small().color(DIM));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (name, preset, tip) in retrocut_core::sound::TrackFx::PRESETS {
                if ui.selectable_label(fx == preset, name).on_hover_text(tip).clicked() {
                    fx = preset;
                }
            }
        });
        ui.separator();
        for (name, v, tip) in [("Low", &mut fx.low, "Below 120 Hz: rumble, bass"), ("Mid", &mut fx.mid, "Around 1 kHz: body, honk"), ("High", &mut fx.high, "Above 6 kHz: clarity, hiss")] {
            ui.horizontal(|ui| {
                ui.add_sized([36.0, 18.0], egui::Label::new(name)).on_hover_text(tip);
                let r = ui.add(egui::Slider::new(v, -12.0..=12.0).suffix(" dB").fixed_decimals(1));
                if r.double_clicked() {
                    *v = 0.0;
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add_sized([36.0, 18.0], egui::Label::new("Comp")).on_hover_text("Compressor: evens out loud and quiet parts");
            let r = ui.add(egui::Slider::new(&mut fx.comp, 0.0..=1.0).custom_formatter(|v, _| if v <= 0.001 { "off".into() } else { format!("{:.0}%", v * 100.0) }));
            if r.double_clicked() {
                fx.comp = 0.0;
            }
        });
        ui.label(egui::RichText::new("Double-click a slider to reset it.").small().color(DIM));
    })
    .response
    .on_hover_text(if on { "This track has EQ or a compressor: click to change" } else { "EQ and compressor for this track" });
    if fx.is_flat() {
        mix.track_fx.remove(&lane);
    } else {
        mix.track_fx.insert(lane, fx);
    }
}

fn sound_volume(ui: &mut egui::Ui, s: &mut Sound) {
    let (l, _) = crate::theme::prop_row(ui, "Volume", s.gain_db != 0.0, |ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - crate::theme::VALUE_W - 64.0).max(40.0);
        ui.add(egui::Slider::new(&mut s.gain_db, -60.0..=12.0).custom_formatter(|v, _| db_text(v as f32)));
        ui.checkbox(&mut s.mute, "Mute");
    });
    if l.on_hover_text("Double-click to reset").double_clicked() {
        s.gain_db = 0.0;
    }
}

fn sound_fades(ui: &mut egui::Ui, s: &mut Sound, half: f32) {
    let (l, _) = crate::theme::prop_row(ui, "Fade in", s.fade_in > 0.0, |ui| ui.add(egui::Slider::new(&mut s.fade_in, 0.0..=half).suffix(" s").max_decimals(2)));
    if l.double_clicked() {
        s.fade_in = 0.0;
    }
    let (l, _) = crate::theme::prop_row(ui, "Fade out", s.fade_out > 0.0, |ui| ui.add(egui::Slider::new(&mut s.fade_out, 0.0..=half).suffix(" s").max_decimals(2)));
    if l.double_clicked() {
        s.fade_out = 0.0;
    }
}

fn sound_clean_up(ui: &mut egui::Ui, s: &mut Sound) {
    crate::theme::prop_row(ui, "Noise removal", s.denoise > 0.0, |ui| {
        ui.add(egui::Slider::new(&mut s.denoise, 0.0..=1.0).custom_formatter(|v, _| if v == 0.0 { "Off".into() } else { format!("{:.0} %", v * 100.0) }))
            .on_hover_text("Takes out steady background noise: fans, hiss, hum");
    });
    crate::theme::prop_row(ui, "Voice", s.voice, |ui| {
        ui.checkbox(&mut s.voice, "Clean up a voice").on_hover_text("Cuts low rumble and evens out loud and quiet words");
    });
    crate::theme::prop_row(ui, "Bass", s.bass != 0.0, |ui| ui.add(egui::Slider::new(&mut s.bass, -12.0..=12.0).custom_formatter(|v, _| format!("{v:+.1} dB"))));
    crate::theme::prop_row(ui, "Treble", s.treble != 0.0, |ui| ui.add(egui::Slider::new(&mut s.treble, -12.0..=12.0).custom_formatter(|v, _| format!("{v:+.1} dB"))));
}

/// The clip's sound effects (Reverb, Echo, Pitch...): each with its own
/// switch, strength and remove button, run top to bottom.
fn sound_effects(ui: &mut egui::Ui, s: &mut Sound) {
    use retrocut_core::sound::{audio_fx_name, AudioFx, AUDIO_FX};
    let mut remove = None;
    for (i, fx) in s.fx.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.checkbox(&mut fx.on, "").on_hover_text("Switch this effect on or off (it stays in the list)");
            let name = audio_fx_name(&fx.kind);
            ui.label(egui::RichText::new(if name.is_empty() { fx.kind.as_str() } else { name }).color(if fx.on { TEXT } else { DIM }));
            let text = fx.clone();
            ui.add_enabled(fx.on, egui::Slider::new(&mut fx.amount, 0.0..=1.0).custom_formatter(move |v, _| AudioFx { amount: v as f32, ..text.clone() }.amount_text()));
            if ui.small_button("✕").on_hover_text("Remove this effect").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        s.fx.remove(i);
    }
    egui::ComboBox::from_id_salt("add-sound-fx").selected_text("+ Add a sound effect").width(200.0).show_ui(ui, |ui| {
        let mut group = "";
        for (id, name, g, hint) in AUDIO_FX {
            if *g != group {
                group = g;
                ui.label(egui::RichText::new(*g).color(DIM).small());
            }
            if ui.selectable_label(false, *name).on_hover_text(*hint).clicked() {
                s.fx.push(AudioFx::new(id));
            }
        }
    });
}

fn sound_ducking(ui: &mut egui::Ui, s: &mut Sound) {
    ui.checkbox(&mut s.duck, "Lower under voices").on_hover_text("This clip dips while any other sound plays (set how far in the mixer). Use it on music.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_clip_has_no_changed_sound_sections() {
        assert!(SoundPart::ALL.iter().all(|p| !p.differs(&Sound::default())));
    }

    #[test]
    fn mute_marks_volume_and_resetting_it_keeps_the_fades() {
        let mut s = Sound { mute: true, fade_in: 1.0, ..Sound::default() };
        let changed: Vec<SoundPart> = SoundPart::ALL.into_iter().filter(|p| p.differs(&s)).collect();
        assert_eq!(changed, vec![SoundPart::Volume, SoundPart::Fades]);
        SoundPart::Volume.reset(&mut s);
        assert!(!s.mute);
        assert_eq!(s.fade_in, 1.0);
    }

    #[test]
    fn ducking_is_its_own_section() {
        let s = Sound { duck: true, ..Sound::default() };
        assert!(SoundPart::Ducking.differs(&s));
        assert!(!SoundPart::CleanUp.differs(&s));
    }
}

impl App {
    /// The Effects library's Audio tab: every sound effect by group.
    /// Double-click (or +) adds it to the selected clip's sound.
    pub(crate) fn audio_fx_browser(&mut self, ui: &mut egui::Ui) {
        use retrocut_core::sound::{AudioFx, AUDIO_FX};
        let target = self.sound_target();
        let mut add: Option<&'static str> = None;
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            let label = match target {
                Some(_) => "Double-click to add to the selected clip's sound. Set them in the Inspector's Audio tab, under Sound effects.",
                None => "Select a clip with sound first, then double-click an effect to add it.",
            };
            ui.add(egui::Label::new(egui::RichText::new(label).color(DIM).small()).wrap());
            ui.add_space(4.0);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let mut group = "";
                for (id, name, g, hint) in AUDIO_FX {
                    if *g != group {
                        group = g;
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(*g).color(TEXT).strong());
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(target.is_some(), egui::Button::new("+").small()).on_hover_text("Add to the selected clip").clicked() {
                            add = Some(id);
                        }
                        let r = ui.add(egui::Label::new(egui::RichText::new(*name).color(TEXT)).sense(egui::Sense::click())).on_hover_text(*hint);
                        if r.double_clicked() && target.is_some() {
                            add = Some(id);
                        }
                        ui.label(egui::RichText::new(*hint).color(DIM).small());
                    });
                }
            });
        });
        if let (Some(kind), Some(id)) = (add, target) {
            let name = retrocut_core::sound::audio_fx_name(kind);
            self.edit(&format!("Added {name}"), |t| {
                if let Some(s) = t.sound_mut(id) {
                    s.fx.push(AudioFx::new(kind));
                }
                Ok(())
            });
            self.status = format!("Added {name} to the clip's sound");
        }
    }
}
