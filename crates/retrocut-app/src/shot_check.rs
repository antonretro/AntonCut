//! "Check the shots": looks at five points along every video shot and
//! flags the ones that hit a black or flat, blank picture (a loading
//! screen, a fade between rooms, a menu backdrop). Each can be slid to the
//! nearest part of the same video where all five points look right: same
//! length, same place on the timeline, one undo step for all of them.
//!
//! Runs in the background, a few ffmpeg seeks per shot, so a 20-minute
//! video with 400 shots takes a couple of minutes on a slow drive.

use crate::App;
use retrocut_core::timeline::is_picture_lane;
use retrocut_core::{ClipId, Time};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// One shot to look at.
#[derive(Clone)]
struct Job {
    clip: ClipId,
    name: String,
    path: PathBuf,
    /// Where the shot starts on the timeline (s).
    at: f64,
    source_in: f64,
    len: f64,
    media_len: f64,
}

/// A shot that hits a blank picture, and where it could slide to.
#[derive(Clone, Debug)]
pub struct BadShot {
    pub clip: ClipId,
    pub name: String,
    /// Timeline seconds of the blank moment.
    pub at: f64,
    /// A start in the file where the whole shot looks right, if one is near.
    pub slide_to: Option<f64>,
    /// It shows a menu, results, title or loading screen (the menu spotter)
    /// rather than going black.
    pub menu: bool,
}

pub enum Msg {
    Progress(f32),
    Done(Vec<BadShot>),
}

#[derive(Default)]
pub struct State {
    pub rx: Option<Receiver<Msg>>,
    pub progress: f32,
    /// What the last check found, and the timeline it was made on (not a
    /// revision number: background work like the render cache bumps that
    /// without changing the edit).
    pub found: Option<(retrocut_core::Timeline, Vec<BadShot>)>,
}

/// Points along a shot that are looked at, as shares of its length.
const POINTS: [f64; 5] = [0.05, 0.27, 0.5, 0.73, 0.95];
/// How far either way a shot may slide to find a good stretch (s).
const STEPS: [f64; 14] = [3.0, -3.0, 6.0, -6.0, 10.0, -10.0, 15.0, -15.0, 22.0, -22.0, 30.0, -30.0, 45.0, -45.0];

/// Whether a frame is a real picture: bright enough and with some detail.
fn frame_ok(path: &std::path::Path, at: f64) -> bool {
    match retrocut_media::thumbs::frame_level(path, at) {
        Some((mean, detail)) => mean >= 22.0 && detail >= 14.0,
        // Unreadable: don't flag it here (Media offline says that).
        None => true,
    }
}

/// The first blank point of a shot `len` long from `start` in the file.
fn first_blank(path: &std::path::Path, start: f64, len: f64) -> Option<f64> {
    POINTS.iter().map(|k| len * k).find(|&t| !frame_ok(path, start + t))
}

fn check(job: &Job) -> Option<BadShot> {
    let blank = first_blank(&job.path, job.source_in, job.len)?;
    let slide_to = STEPS
        .iter()
        .map(|s| job.source_in + s)
        .filter(|&u| u >= 0.5 && u + job.len <= job.media_len - 0.5)
        .find(|&u| first_blank(&job.path, u, job.len).is_none());
    Some(BadShot { clip: job.clip, name: job.name.clone(), at: job.at + blank, slide_to, menu: false })
}

/// Shots whose middle is a menu, results or title screen (when the menu
/// spotter can run), each with a nearby start whose middle is gameplay.
fn menu_shots(jobs: &[&Job]) -> Vec<BadShot> {
    let mids: Vec<(&std::path::Path, f64)> = jobs.iter().map(|j| (j.path.as_path(), j.source_in + j.len * 0.5)).collect();
    let Some(menus) = retrocut_media::menu_spot::are_menus(&mids) else { return Vec::new() };
    let flagged: Vec<&&Job> = jobs.iter().zip(&menus).filter(|(_, m)| **m).map(|(j, _)| j).collect();
    // Where each could slide: every step that stays in the file, asked in one go.
    let tries: Vec<(usize, f64)> = flagged
        .iter()
        .enumerate()
        .flat_map(|(i, j)| STEPS.iter().map(move |s| (i, j.source_in + s)).filter(move |(_, u)| *u >= 0.5 && u + j.len <= j.media_len - 0.5))
        .collect();
    let asks: Vec<(&std::path::Path, f64)> = tries.iter().map(|(i, u)| (flagged[*i].path.as_path(), u + flagged[*i].len * 0.5)).collect();
    let ok = retrocut_media::menu_spot::are_menus(&asks).unwrap_or_default();
    flagged
        .iter()
        .enumerate()
        .map(|(i, j)| {
            let slide_to = tries.iter().zip(&ok).find(|((k, u), menu)| *k == i && !**menu && first_blank(&j.path, *u, j.len).is_none()).map(|((_, u), _)| *u);
            BadShot { clip: j.clip, name: j.name.clone(), at: j.at + j.len * 0.5, slide_to, menu: true }
        })
        .collect()
}

impl App {
    /// Every video shot on the timeline: main row and picture rows, not
    /// stills, built-in backgrounds or layers.
    fn shot_jobs(&self) -> Vec<Job> {
        let tl = &self.project.timeline;
        let speed = |id| tl.effects(id).and_then(|fx| fx.iter().find(|e| e.on && e.kind == "speed")).map_or(1.0, |e| (e.amount as f64).abs().max(0.05));
        let real = |media| {
            self.project.media(media).filter(|m| {
                m.has_video && !m.still && !retrocut_media::background::is_generated(&m.path) && !retrocut_core::effects::is_layer(&m.path)
            })
        };
        let mut jobs = Vec::new();
        for c in &tl.clips {
            if let (Some(m), Ok(span)) = (real(c.media), tl.span_of(c.id)) {
                jobs.push(Job {
                    clip: c.id,
                    name: m.name.clone(),
                    path: m.path.clone(),
                    at: span.start.secs(),
                    source_in: c.source_in.secs(),
                    len: c.duration.secs() * speed(c.id),
                    media_len: m.duration.secs(),
                });
            }
        }
        for c in tl.connected.iter().filter(|c| is_picture_lane(c.lane)) {
            if let (Some(m), Some(at)) = (real(c.media), tl.connected_start(c)) {
                jobs.push(Job {
                    clip: c.id,
                    name: m.name.clone(),
                    path: m.path.clone(),
                    at: at.secs(),
                    source_in: c.source_in.secs(),
                    len: c.duration.secs() * speed(c.id),
                    media_len: m.duration.secs(),
                });
            }
        }
        jobs.sort_by(|a, b| a.at.total_cmp(&b.at));
        jobs
    }

    /// Start looking through every shot in the background.
    pub(crate) fn start_shot_check(&mut self, ctx: &eframe::egui::Context) {
        let jobs = self.shot_jobs();
        if jobs.is_empty() {
            self.status = "There are no video shots to check.".into();
            return;
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let n = jobs.len();
            let done = std::sync::atomic::AtomicUsize::new(0);
            let found = std::sync::Mutex::new(Vec::new());
            // A few at once: the time goes on seeking, not on the CPU.
            std::thread::scope(|s| {
                for part in jobs.chunks(n.div_ceil(4)) {
                    let (tx, ctx, done, found) = (tx.clone(), ctx.clone(), &done, &found);
                    s.spawn(move || {
                        for job in part {
                            if let Some(bad) = check(job) {
                                found.lock().unwrap().push(bad);
                            }
                            let d = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                            let _ = tx.send(Msg::Progress(d as f32 / n as f32));
                            ctx.request_repaint();
                        }
                    });
                }
            });
            let mut found = found.into_inner().unwrap();
            // Then menus, results and title screens among the rest.
            let rest: Vec<&Job> = jobs.iter().filter(|j| !found.iter().any(|b: &BadShot| b.clip == j.clip)).collect();
            found.extend(menu_shots(&rest));
            found.sort_by(|a, b| a.at.total_cmp(&b.at));
            let _ = tx.send(Msg::Done(found));
            ctx.request_repaint();
        });
        self.h.shots.rx = Some(rx);
        self.h.shots.progress = 0.0;
        self.status = "Checking every shot for black or blank moments…".into();
    }

    pub(crate) fn poll_shot_check(&mut self) {
        let Some(rx) = &self.h.shots.rx else { return };
        let mut finished = None;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Msg::Progress(p) => self.h.shots.progress = p,
                Msg::Done(found) => finished = Some(found),
            }
        }
        if let Some(found) = finished {
            self.status = match found.len() {
                0 => "Every shot looks right: no black, blank or menu moments.".into(),
                n => format!("{n} shot{} hit a black, blank or menu moment; see the Check list.", if n == 1 { "" } else { "s" }),
            };
            self.h.shots.found = Some((self.project.timeline.clone(), found));
            self.h.shots.rx = None;
        }
    }

    /// Slide every flagged shot that has a good stretch nearby: one undo step.
    pub(crate) fn slide_bad_shots(&mut self) {
        let Some((_, found)) = &self.h.shots.found else { return };
        let moves: Vec<(ClipId, f64)> = found.iter().filter_map(|b| Some((b.clip, b.slide_to?))).collect();
        if moves.is_empty() {
            self.status = "No good stretch was found near those shots; pick another part with a double-click.".into();
            return;
        }
        let n = moves.len();
        let done = self.edit("Slid shots off black, blank or menu moments", |t| {
            for (id, to) in &moves {
                let to = Time::from_secs(*to);
                if let Some(c) = t.clips.iter_mut().find(|c| c.id == *id) {
                    c.source_in = to;
                } else if let Some(c) = t.connected.iter_mut().find(|c| c.id == *id) {
                    c.source_in = to;
                }
            }
            Ok(())
        });
        if done.is_some() {
            self.status = format!("Slid {n} shot{} to a good moment of the same video.", if n == 1 { "" } else { "s" });
            self.h.shots.found = None;
        }
    }

    /// The flagged shots as problems for the Check list, while the timeline
    /// is as it was when they were found.
    pub(crate) fn shot_problems(&self) -> Vec<retrocut_core::review::Problem> {
        use retrocut_core::review::{Fix, Problem, Severity};
        match &self.h.shots.found {
            Some((tl, found)) if *tl == self.project.timeline => found
                .iter()
                .map(|b| {
                    let mut p = if b.menu {
                        Problem::new(b.at, "menu_shot", Severity::Warning, format!("{} shows a menu, results or title screen here", b.name))
                    } else {
                        Problem::new(b.at, "blank_shot", Severity::Warning, format!("{} goes black or blank here", b.name))
                    };
                    p.fix = Some(Fix {
                        text: if b.slide_to.is_some() { "\"Slide them to a good moment\" moves it a few seconds along the same video".into() } else { "double-click the clip and pick another part".into() },
                        tool: None,
                    });
                    p
                })
                .collect(),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_that_crosses_black_is_found_and_slid_off_it() {
        let dir = std::env::temp_dir().join(format!("antoncut-shotcheck-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("game.mp4");
        // 30 s of a busy test picture with black from 10 s to 13 s.
        let made = retrocut_media::command("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=30"])
            .args(["-vf", "drawbox=x=0:y=0:w=iw:h=ih:color=black:t=fill:enable='between(t,10,13)'", "-c:v", "libx264", "-preset", "ultrafast", "-g", "15"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success());
        let job = |source_in: f64| Job { clip: 7, name: "game.mp4".into(), path: path.clone(), at: 100.0, source_in, len: 4.0, media_len: 30.0 };
        // 9-13 s runs into the black.
        let bad = check(&job(9.0)).expect("the black should be found");
        assert!(bad.at > 100.0 && bad.at < 104.0, "{bad:?}");
        let to = bad.slide_to.expect("a good stretch nearby");
        assert!(to + 4.0 <= 10.0 || to >= 13.0, "slid to {to}");
        // 2-6 s is fine.
        assert!(check(&job(2.0)).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }
}
