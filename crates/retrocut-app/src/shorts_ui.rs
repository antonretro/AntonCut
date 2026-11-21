//! Make a Short (right-click a clip > Speed & Footage > Make a Short): the
//! liveliest 45 seconds of the clip, by its sound (see
//! `retrocut_core::shorts`), opened as a new 9:16 project in its own tab,
//! the picture filling the tall frame (the middle kept, the sides cut), and
//! its captions on when it has been transcribed. The project it came from
//! stays open in its tab, unchanged.

use crate::App;
use retrocut_core::{ClipId, MediaItem, Project, Time};
use std::sync::mpsc::{channel, Receiver};

/// How long a Short is, at most.
pub(crate) const SHORT_SECS: f32 = 45.0;
/// The format it is made in.
const FORMAT: &str = "Shorts 9:16";

/// A Short being worked out.
pub(crate) struct Job {
    item: MediaItem,
    name: String,
    from: Time,
    len: Time,
    words: Option<Vec<retrocut_core::Word>>,
    rx: Receiver<(Option<f64>, Option<String>)>,
}

#[derive(Default)]
pub(crate) struct State {
    job: Option<Job>,
}

/// The new project: the clip's best stretch, filling a tall frame.
pub(crate) fn short_project(item: &MediaItem, name: &str, at: Time, len: Time, words: Option<Vec<retrocut_core::Word>>) -> Result<Project, String> {
    let mut p = Project::default();
    p.name = format!("{name} Short");
    if let Some(i) = p.formats.iter().position(|f| f.name == FORMAT) {
        p.active_format = i;
    }
    let id = p.add_media(item.clone());
    if let Some(w) = words {
        p.transcripts.insert(id, w);
        p.captions.show = true;
    }
    let clip = p.timeline.append(id, name, at, len, item.duration).map_err(|e| e.to_string())?;
    let f = p.format();
    let fill = retrocut_core::split_screen::cover([0.0, 0.0, 1.0, 1.0], (item.width.max(1), item.height.max(1)), (f.width, f.height), 0.0);
    if let Some(m) = p.timeline.motion_mut(clip) {
        m.keys.clear();
        m.base = fill;
    }
    Ok(p)
}

impl App {
    /// Start: read the clip's sound in the background.
    pub(crate) fn make_short(&mut self, clicked: ClipId) {
        let tl = &self.project.timeline;
        let found = tl.clip(clicked).map(|c| (c.media, c.source_in, c.name.clone())).or_else(|| tl.connected.iter().find(|c| c.id == clicked).map(|c| (c.media, c.source_in, c.name.clone())));
        let Some((media, source_in, name)) = found else { return };
        // "game.mp4" reads as "game".
        let name = std::path::Path::new(&name).file_stem().filter(|_| name.contains('.')).map_or(name.clone(), |s| s.to_string_lossy().into_owned());
        let Some(item) = self.project.media(media).filter(|m| m.has_video && !m.still).cloned() else {
            self.status = "A Short needs a video clip.".into();
            return;
        };
        let Some((_, len)) = crate::tracking_ui::span(&self.project, clicked) else { return };
        let speed = crate::stabilization_ui::clip_speed(&self.project, clicked).abs();
        let used = Time::from_secs(len.secs() * speed);
        let want = Time::from_secs((SHORT_SECS as f64).min(used.secs()));
        let words = self.project.transcripts.get(&media).cloned();
        let (tx, rx) = channel();
        let (path, from, to) = (item.path.clone(), source_in, source_in + used);
        std::thread::spawn(move || {
            let rate = retrocut_media::thumbs::WAVE_RATE as f32;
            // Laughs, cheers, shouts and explosions count extra when the
            // sound events model is here.
            let heard = retrocut_media::sound_events::listen(&path, from.secs(), to.secs());
            let best = retrocut_media::thumbs::cached_waveform(&path).and_then(|levels| {
                let a = ((from.secs() * rate as f64) as usize).min(levels.len());
                let b = ((to.secs() * rate as f64) as usize).min(levels.len());
                let (events, hop) = heard.as_ref().map_or((&[][..], 1.0), |h| (&h.events[..], h.hop));
                retrocut_core::shorts::best_window_with_events(&levels[a..b], rate, want.secs() as f32, events, hop).map(|s| from.secs() + s)
            });
            // What it heard inside the chosen stretch, for the message.
            let note = best.zip(heard.as_ref()).and_then(|(at, h)| {
                let mut seen: Vec<String> = Vec::new();
                for (t, what, _) in &h.top {
                    let t = from.secs() + t;
                    let what = what.split(',').next().unwrap_or(what).to_lowercase();
                    if t >= at && t < at + want.secs() && !seen.contains(&what) {
                        seen.push(what);
                    }
                }
                (!seen.is_empty()).then(|| seen.into_iter().take(3).collect::<Vec<_>>().join(", "))
            });
            let _ = tx.send((best, note));
        });
        self.shorts.job = Some(Job { item, name, from: source_in, len: want, words, rx });
        self.status = "Listening for the liveliest part…".into();
    }

    /// Once a frame: when the best part is known, open the Short in a new tab.
    pub(crate) fn collect_short(&mut self) {
        let Some((best, heard)) = self.shorts.job.as_ref().and_then(|j| j.rx.try_recv().ok()) else { return };
        let Some(job) = self.shorts.job.take() else { return };
        // No sound to go by: the start of the clip.
        let at = best.map_or(job.from, Time::from_secs);
        match short_project(&job.item, &job.name, at, job.len, job.words) {
            Ok(p) => {
                self.new_project();
                self.project = p;
                self.rev += 1;
                self.dirty = true;
                self.page = crate::Page::Edit;
                self.zoom_to_fit();
                self.status = format!(
                    "Made a {:.0} s Short from {} ({}–{}) in a new tab. The picture fills the tall frame: drag it on the Motion page to keep the action in view.",
                    job.len.secs(),
                    job.name,
                    at.timecode(),
                    (at + job.len).timecode()
                );
                if let Some(h) = heard {
                    self.status.push_str(&format!(" It heard: {h}."));
                }
            }
            Err(e) => self.status = format!("Couldn't make the Short: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_is_tall_and_filled() {
        let item = MediaItem { id: 0, path: "game.mp4".into(), name: "game.mp4".into(), duration: Time::from_secs(600.0), has_video: true, has_audio: true, width: 1920, height: 1080, fps: 60.0, vfr: false, still: false, codec: "h264".into() };
        let p = short_project(&item, "Odyssey", Time::from_secs(120.0), Time::from_secs(45.0), None).unwrap();
        let f = p.format();
        assert_eq!((f.width, f.height), (1080, 1920));
        let c = &p.timeline.clips[0];
        assert_eq!(c.source_in, Time::from_secs(120.0));
        let m = &c.motion.base;
        // Full height of the tall frame, the sides cut evenly.
        assert!(m.crop[0] > 0.3 && m.crop[0] == m.crop[2] && m.crop[1] == 0.0, "{m:?}");
    }
}
