//! Offline stabilization: make a new, reusable source; keep the original for Undo.
use crate::{App, media_item};
use eframe::egui;
use retrocut_core::{ClipId, MediaId, MediaItem, Time};
use std::{path::{Path, PathBuf}, process::Stdio, sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::{channel, Receiver}}, time::Duration};

pub(crate) struct State {
    smoothing: u32,
    shakiness: u32,
    accuracy: u32,
    auto_zoom: bool,
    fast: bool,
    rx: Option<Receiver<Event>>,
    cancel: Arc<AtomicBool>,
    note: String,
}
impl Default for State {
    fn default() -> Self {
        Self { smoothing: 30, shakiness: 5, accuracy: 9, auto_zoom: true, fast: false, rx: None, cancel: Arc::new(AtomicBool::new(false)), note: String::new() }
    }
}
enum Event {
    Phase(String),
    Done(Request, Result<MediaItem, String>),
}
#[derive(Clone)]
struct Request {
    epoch: u64,
    clip: ClipId,
    media: MediaId,
    source_in: Time,
    duration: Time,
    speed: f64,
    path: PathBuf,
    smoothing: u32,
    shakiness: u32,
    accuracy: u32,
    auto_zoom: bool,
    fast: bool,
}

fn run(mut cmd: std::process::Command, log: &Path, cancel: &AtomicBool) -> Result<(), String> {
    let error_file = std::fs::File::create(log).map_err(|e| e.to_string())?;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(error_file).spawn().map_err(|e| format!("Could not start FFmpeg: {e}"))?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Stabilization cancelled".into());
        }
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => return Ok(()),
            Some(_) => {
                let log = std::fs::read_to_string(log).unwrap_or_default();
                return Err(log.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"));
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}
fn input(request: &Request, dir: &Path) -> std::process::Command {
    let mut cmd = retrocut_media::command("ffmpeg");
    cmd.current_dir(dir).args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-threads", "2", "-filter_threads", "2", "-ss", &format!("{:.6}", request.source_in.secs()), "-i"])
        .arg(&request.path).args(["-t", &format!("{:.6}", request.duration.secs() * request.speed.abs())]);
    cmd
}
fn make(request: &Request, cancel: &AtomicBool, phase: impl Fn(&str)) -> Result<MediaItem, String> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
    let dir = retrocut_media::background::cache_dir().join("stabilized").join(format!("{}-{stamp}", request.clip));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let log = dir.join("ffmpeg.log");
    let output = dir.join("stabilized.mkv");
    let result = (|| {
        if !request.fast {
            phase("Analyzing camera motion (pass 1 of 2)…");
            let mut cmd = input(request, &dir);
            cmd.args(["-an", "-vf", &format!("vidstabdetect=shakiness={}:accuracy={}:result=motion.trf", request.shakiness, request.accuracy), "-f", "null", "-"]);
            run(cmd, &log, cancel).map_err(|e| format!("Analysis failed. If vidstab is unavailable, try Quick mode. {e}"))?;
        }
        phase("Rendering stabilized clip…");
        let filter = if request.fast {
            format!("deshake=rx={}:ry={}:edge=mirror", if request.shakiness > 5 { 32 } else { 16 }, if request.shakiness > 5 { 32 } else { 16 })
        } else {
            format!("vidstabtransform=input=motion.trf:smoothing={}:optzoom={}:crop=black:interpol=bicubic", request.smoothing, if request.auto_zoom { 1 } else { 0 })
        };
        let mut cmd = input(request, &dir);
        cmd.args(["-map", "0:v:0", "-map", "0:a?", "-vf", &filter, "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "16", "-pix_fmt", "yuv420p", "-c:a", "flac"]).arg(&output);
        run(cmd, &log, cancel)?;
        let mut item = media_item(output.clone()).map_err(|(_, e)| e)?;
        item.name = format!("{} — stabilized", request.path.file_stem().unwrap_or_default().to_string_lossy());
        Ok(item)
    })();
    if result.is_err() { let _ = std::fs::remove_file(&output); }
    result
}

/// Preserve caption words when the stabilized source starts at clip time zero.
pub(crate) fn register_copy(project: &mut retrocut_core::Project, original: MediaId, source_in: Time, _duration: Time, item: MediaItem) -> MediaId {
    let duration = item.duration;
    let media = project.add_media(item);
    if let Some(words) = project.transcripts.get(&original).cloned() {
        let words = words.into_iter().filter_map(|mut word| {
            word.start = (word.start-source_in).max(Time::ZERO);
            word.end = (word.end-source_in).min(duration);
            (word.end > word.start).then_some(word)
        }).collect();
        project.transcripts.insert(media,words);
    }
    media
}

pub(crate) fn clip_speed(project: &retrocut_core::Project, clip: ClipId) -> f64 {
    let raw = project.timeline.effects(clip).and_then(|fx| fx.iter().find(|e| e.on && e.kind == "speed")).map_or(1.0, |e| e.amount as f64);
    if raw < 0.0 { raw.clamp(-8.0,-0.1) } else { raw.clamp(0.1,8.0) }
}

/// The same stabilization engine for AI tools, which run outside the UI process.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stabilized_copy(path: PathBuf, clip: ClipId, source_in: Time, duration: Time, speed: f64, smoothing: u32, shakiness: u32, accuracy: u32, auto_zoom: bool, fast: bool) -> Result<MediaItem, String> {
    let request = Request { epoch:0, clip, media:0, source_in, duration, speed, path, smoothing:smoothing.clamp(1,120), shakiness:shakiness.clamp(1,10), accuracy:accuracy.clamp(1,15), auto_zoom, fast };
    make(&request,&AtomicBool::new(false), |_| {})
}

impl App {
    pub(crate) fn stabilization_section(&mut self, ui: &mut egui::Ui, id: ClipId) {
        let source = self.project.timeline.clip(id).map(|c| (c.media, c.source_in, c.duration))
            .or_else(|| self.project.timeline.connected.iter().find(|c| c.id == id).map(|c| (c.media, c.source_in, c.duration)));
        let Some((media, source_in, duration)) = source else { return };
        let Some(item) = self.project.media(media).cloned().filter(|m| m.has_video && !m.still && m.path.is_file()) else { return };
        egui::CollapsingHeader::new("Stabilization").id_salt(("stabilization", id)).show(ui, |ui| {
            let busy = self.stabilization.rx.is_some();
            ui.add_enabled_ui(!busy, |ui| {
                ui.checkbox(&mut self.stabilization.fast, "Quick mode (single pass)");
                ui.add(egui::Slider::new(&mut self.stabilization.shakiness, 1..=10).text("Shake sensitivity"));
                if !self.stabilization.fast {
                    ui.add(egui::Slider::new(&mut self.stabilization.smoothing, 1..=120).text("Smoothing (frames)"));
                    ui.add(egui::Slider::new(&mut self.stabilization.accuracy, 1..=15).text("Analysis accuracy"));
                    ui.checkbox(&mut self.stabilization.auto_zoom, "Zoom to hide moving edges");
                }
                ui.label("Makes a stabilized copy of this clip. Your original stays available; Undo restores it.");
                if ui.add_enabled(!self.clip_locked(id), egui::Button::new("Stabilize selected clip")).clicked() {
                    let request = Request { epoch: self.epoch, clip: id, media, source_in, duration, speed:clip_speed(&self.project,id), path: item.path,
                        smoothing: self.stabilization.smoothing, shakiness: self.stabilization.shakiness, accuracy: self.stabilization.accuracy,
                        auto_zoom: self.stabilization.auto_zoom, fast: self.stabilization.fast };
                    let (tx, rx) = channel();
                    self.stabilization.rx = Some(rx);
                    self.stabilization.cancel = Arc::new(AtomicBool::new(false));
                    self.stabilization.note = "Starting stabilization…".into();
                    let cancel = self.stabilization.cancel.clone();
                    let ctx = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let result = make(&request, &cancel, |s| { let _ = tx.send(Event::Phase(s.into())); ctx.request_repaint(); });
                        let _ = tx.send(Event::Done(request, result));
                        ctx.request_repaint();
                    });
                }
            });
            if busy {
                ui.horizontal(|ui| { ui.spinner(); if ui.button("Cancel stabilization").clicked() { self.stabilization.cancel.store(true, Ordering::Relaxed); } });
            }
            if !self.stabilization.note.is_empty() { ui.label(&self.stabilization.note); }
        });
    }
    pub(crate) fn collect_stabilization(&mut self) {
        loop {
            let event = self.stabilization.rx.as_ref().and_then(|rx| rx.try_recv().ok());
            let Some(event) = event else { break };
            match event {
                Event::Phase(note) => self.stabilization.note = note,
                Event::Done(request, result) => {
                    self.stabilization.rx = None;
                    let source = self.project.timeline.clip(request.clip).map(|c| (c.media, c.source_in, c.duration))
                        .or_else(|| self.project.timeline.connected.iter().find(|c| c.id == request.clip).map(|c| (c.media, c.source_in, c.duration)));
                    match result {
                        Ok(item) if request.epoch == self.epoch && source == Some((request.media, request.source_in, request.duration)) && request.speed == clip_speed(&self.project,request.clip) && !self.clip_locked(request.clip) && !self.stabilization.cancel.load(Ordering::Relaxed) => {
                            let media_duration = item.duration;
                            let media = register_copy(&mut self.project,request.media,request.source_in,request.duration,item);
                            self.edit("Stabilized clip", |timeline| {
                                if let Some(c) = timeline.clips.iter_mut().find(|c| c.id == request.clip) { c.media = media; c.source_in = Time::ZERO; c.media_duration = media_duration; }
                                else if let Some(c) = timeline.connected.iter_mut().find(|c| c.id == request.clip) { c.media = media; c.source_in = Time::ZERO; }
                                Ok(())
                            });
                            self.stabilization.note = "Stabilized copy applied. Undo restores the original.".into();
                        }
                        Ok(item) => self.stabilization.note = format!("The clip changed during processing. Copy saved at {}", item.path.display()),
                        Err(error) => self.stabilization.note = error,
                    }
                    self.status = self.stabilization.note.clone();
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_stabilization_modes_make_real_video_and_keep_audio_and_original() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("shaky.mkv");
        let out = retrocut_media::command("ffmpeg").args(["-v","error","-y","-f","lavfi","-i","testsrc2=s=200x160:r=15:d=2,crop=160:120:x='20+8*sin(n)':y='20+8*cos(n)'","-f","lavfi","-i","sine=frequency=440:duration=2","-c:v","libx264","-threads","2","-c:a","flac"]).arg(&path).output().unwrap();
        assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));
        let original = std::fs::read(&path).unwrap();
        for fast in [false,true] {
            let request = Request { epoch:0, clip:900001, media:1, source_in:Time::from_secs(0.2), duration:Time::from_secs(1.0), speed:1.0, path:path.clone(), smoothing:10, shakiness:5, accuracy:9, auto_zoom:true, fast };
            let item = make(&request,&AtomicBool::new(false), |_| {}).unwrap();
            assert_eq!((item.width,item.height),(160,120));
            assert!(item.has_audio && item.has_video);
            assert!((item.duration.secs()-1.0).abs()<0.15,"{}",item.duration.secs());
            assert_eq!(std::fs::read(&path).unwrap(),original);
            std::fs::remove_file(item.path).unwrap();
        }
    }
}
