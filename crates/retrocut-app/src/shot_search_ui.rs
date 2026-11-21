//! "Describe a shot" on the Library page: type what should be on screen
//! ("racing karts", "a dark cave", "a boss fight") and AntonCut finds those
//! moments in the videos listed (see `retrocut_media::clip_search`). Each
//! video is looked at once, in the background; a found moment goes on the
//! end of the storyline as a 5 s clip. Shown only when the CLIP pack is here.

use crate::App;
use eframe::egui;
use retrocut_core::Time;
use retrocut_media::clip_search::{self, Hit};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// How long a found moment is when it is added.
const SHOT_SECS: f64 = 5.0;
/// It starts this much before the frame that matched.
const LEAD_SECS: f64 = 1.0;

enum Msg {
    Looked(f32, PathBuf),
    Ready(Option<usize>),
    Found(Option<Vec<Hit>>),
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) query: String,
    pub(crate) hits: Vec<Hit>,
    pub(crate) note: String,
    busy: Option<Receiver<Msg>>,
    /// Found moments waiting for their video to finish importing.
    waiting: Vec<Hit>,
}

impl State {
    pub(crate) fn busy(&self) -> bool {
        self.busy.is_some()
    }
}

pub(crate) fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

impl App {
    /// Look at the listed videos (only new ones take time), then search.
    pub(crate) fn find_shots(&mut self, files: Vec<PathBuf>, ctx: &egui::Context) {
        let query = self.shots.query.trim().to_string();
        if query.is_empty() || self.shots.busy() {
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let ready = clip_search::index(&files, |f, p| {
                tx.send(Msg::Looked(f, p.to_path_buf())).ok();
                ctx.request_repaint();
            });
            tx.send(Msg::Ready(ready)).ok();
            tx.send(Msg::Found(clip_search::search(&files, &query, 30))).ok();
            ctx.request_repaint();
        });
        self.shots.busy = Some(rx);
        self.shots.note = "Looking at the videos…".into();
    }

    /// Once a frame: progress, results, and found moments whose video has
    /// just been imported.
    pub(crate) fn collect_shots(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.shots.busy {
            let mut finished = false;
            while let Ok(m) = rx.try_recv() {
                match m {
                    Msg::Looked(f, p) => {
                        self.shots.note = format!("Looking at the videos… {:.0}%  ({})", f * 100.0, p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
                    }
                    Msg::Ready(None) => self.shots.note = "Footage search couldn't run.".into(),
                    Msg::Ready(Some(_)) => self.shots.note = "Searching…".into(),
                    Msg::Found(hits) => {
                        finished = true;
                        match hits {
                            Some(h) => {
                                self.shots.note = if h.is_empty() { "Nothing found. Try other words, or list more videos.".into() } else { format!("{} moments, best first. Double-click one to add it.", h.len()) };
                                self.shots.hits = h;
                            }
                            None => self.shots.note = "Footage search couldn't run.".into(),
                        }
                    }
                }
            }
            if finished {
                self.shots.busy = None;
            }
        }
        if !self.shots.waiting.is_empty() {
            let waiting = std::mem::take(&mut self.shots.waiting);
            for h in waiting {
                if self.project.media.iter().any(|m| m.path == h.path) {
                    self.add_found_shot(&h, ctx);
                } else if self.pending > 0 {
                    self.shots.waiting.push(h);
                }
            }
        }
    }

    /// Put a found moment on the end of the storyline (importing its video
    /// first when it isn't in the project yet).
    pub(crate) fn add_found_shot(&mut self, h: &Hit, ctx: &egui::Context) {
        let Some(m) = self.project.media.iter().find(|m| m.path == h.path).cloned() else {
            self.shots.waiting.push(h.clone());
            self.import(vec![h.path.clone()], ctx);
            return;
        };
        let total = m.duration.secs();
        let len = SHOT_SECS.min(total);
        let from = (h.secs - LEAD_SECS).clamp(0.0, (total - len).max(0.0));
        let name = m.name.clone();
        if let Some(id) = self.edit("Added the shot", |t| t.insert(usize::MAX, m.id, &name, Time::from_secs(from), Time::from_secs(len), m.duration)) {
            self.selected = Some(id);
            self.status = format!("Added {name} from {} to the end of the storyline.", clock(from));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn clock_reads_like_a_player() {
        assert_eq!(super::clock(59.9), "0:59");
        assert_eq!(super::clock(125.0), "2:05");
        assert_eq!(super::clock(3725.0), "1:02:05");
    }
}
