//! Smart B-roll fill: fill a section with good moments from a media pool
//! folder (say "Metroid Dread"), cut to a Top 10 pace: about a shot every
//! 3 s, quick cuts mixed with holds. Done in the background: each candidate
//! moment is looked at twice, 0.7 s apart, and kept when it is bright
//! enough, has detail (not a flat menu or black) and moves. The shots go on
//! V2 over the section, replacing what is there, as one undo step.

use crate::App;
use retrocut_core::timeline::GroupId;
use retrocut_core::{ClipId, MediaId, Time};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// Seconds per shot on average, and the pattern of lengths (quick cuts
/// mixed with holds) stretched to fill the section exactly.
const AVERAGE: f64 = 3.1;
const PATTERN: [f64; 12] = [3.2, 1.6, 4.8, 2.4, 1.2, 5.5, 2.8, 3.6, 2.0, 4.2, 1.4, 3.0];

pub enum Msg {
    Progress(f32),
    /// (media, source start) for each shot, in the order they play.
    Done(Vec<(MediaId, f64)>),
}

#[derive(Default)]
pub struct State {
    pub job: Option<(GroupId, String, Receiver<Msg>)>,
    pub progress: f32,
    /// Sections waiting their turn (Auto Top 10), with their folders.
    pub queue: Vec<(GroupId, String)>,
    /// Said again once the queue is done (sections that had no folder).
    pub note: Option<String>,
}

/// How good a moment looks: None for black, flat or still, else higher is
/// better (detail, plus some movement; a huge change is usually a cut).
fn score(path: &std::path::Path, t: f64) -> Option<f32> {
    let a = retrocut_media::thumbs::frame_gray(path, t)?;
    let b = retrocut_media::thumbs::frame_gray(path, t + 0.7)?;
    let n = a.len() as f32;
    let mean = a.iter().map(|&v| v as f32).sum::<f32>() / n;
    let spread = (a.iter().map(|&v| (v as f32 - mean).powi(2)).sum::<f32>() / n).sqrt();
    let motion = a.iter().zip(&b).map(|(&x, &y)| (x as f32 - y as f32).abs()).sum::<f32>() / n;
    if !(28.0..=225.0).contains(&mean) || spread < 22.0 || !(1.5..=70.0).contains(&motion) {
        return None;
    }
    Some(spread * 0.6 + motion.min(25.0) * 2.0)
}

/// Pick `need` moments from `files` (path, media, length): the best-looking
/// ones, at least 12 s apart in a file, mixed so the files take turns.
fn pick(files: &[(PathBuf, MediaId, f64)], need: usize, on_progress: &dyn Fn(f32)) -> Vec<(MediaId, f64)> {
    let per = (need * 2 / files.len().max(1) + 1).max(3);
    let total = (per * files.len()).max(1);
    let mut cands: Vec<(f32, MediaId, f64)> = Vec::new();
    let mut looked = 0;
    for (path, media, len) in files {
        let (lo, hi) = (25.0_f64.min(len * 0.05), len - 15.0);
        if hi <= lo {
            continue;
        }
        for i in 0..per {
            let t = lo + (hi - lo) * (i as f64 + 0.5) / per as f64;
            if let Some(s) = score(path, t) {
                cands.push((s, *media, t));
            }
            looked += 1;
            on_progress(looked as f32 / total as f32);
        }
    }
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Menus, results and title screens look busy enough to score well: the
    // menu spotter (when it can run) takes them out of the best ones.
    let check = cands.len().min(need * 2 + 6);
    let paths: Vec<(&std::path::Path, f64)> = cands[..check]
        .iter()
        .filter_map(|(_, m, t)| files.iter().find(|f| f.1 == *m).map(|f| (f.0.as_path(), *t)))
        .collect();
    if paths.len() == check {
        if let Some(menus) = retrocut_media::menu_spot::are_menus(&paths) {
            let mut i = 0;
            cands.retain(|_| {
                let keep = i >= check || !menus[i];
                i += 1;
                keep
            });
        }
    }
    let mut chosen: Vec<(MediaId, f64)> = Vec::new();
    for (_, m, t) in cands {
        if chosen.iter().all(|(cm, ct)| *cm != m || (ct - t).abs() >= 12.0) {
            chosen.push((m, t));
        }
        if chosen.len() >= need {
            break;
        }
    }
    // Take turns between files, each in its own order.
    let mut by: Vec<(MediaId, Vec<f64>)> = Vec::new();
    for (m, t) in chosen {
        match by.iter_mut().find(|(bm, _)| *bm == m) {
            Some((_, v)) => v.push(t),
            None => by.push((m, vec![t])),
        }
    }
    for (_, v) in &mut by {
        v.sort_by(|a, b| a.total_cmp(b));
        v.reverse();
    }
    let mut order = Vec::new();
    while by.iter().any(|(_, v)| !v.is_empty()) {
        for (m, v) in &mut by {
            if let Some(t) = v.pop() {
                order.push((*m, t));
            }
        }
    }
    order
}

/// The videos of pool folder `folder` to take shots from (longest first,
/// at most six) and how many shots section `gid` wants.
pub(crate) fn fill_job(project: &retrocut_core::Project, gid: GroupId, folder: &str) -> Option<(Vec<(PathBuf, MediaId, f64)>, usize)> {
    let span = project.timeline.group_span(gid)?;
    let need = (((span.end - span.start).secs() / AVERAGE).round() as usize).max(2);
    let mut files: Vec<(PathBuf, MediaId, f64)> = project
        .media
        .iter()
        .filter(|m| m.has_video && !m.still)
        .filter(|m| project.media_folders.get(&m.id).cloned().unwrap_or_else(|| crate::tracks::auto_folder(crate::tracks::PoolGroup::Videos, &m.path).1) == folder)
        .map(|m| (m.path.clone(), m.id, m.duration.secs()))
        .filter(|f| f.2 > 30.0)
        .collect();
    files.sort_by(|a, b| b.2.total_cmp(&a.2));
    files.truncate(6);
    (!files.is_empty()).then_some((files, need))
}

/// Pick the shots (slow: looks at the footage).
pub(crate) fn pick_shots(files: &[(PathBuf, MediaId, f64)], need: usize) -> Vec<(MediaId, f64)> {
    pick(files, need, &|_| {})
}

/// Put picked shots on V2 over section `gid`, replacing what is there.
pub(crate) fn apply_fill(t: &mut retrocut_core::Timeline, gid: GroupId, shots: &[(MediaId, f64)], names: &[(MediaId, String, Time)]) -> Result<usize, retrocut_core::EditError> {
    let span = t.group_span(gid).ok_or(retrocut_core::EditError::NothingThere)?;
    let old: Vec<ClipId> = t
        .connected
        .iter()
        .filter(|c| c.lane == 1 && t.connected_start(c).is_some_and(|s| s >= span.start && s < span.end))
        .map(|c| c.id)
        .collect();
    t.connected.retain(|c| !old.contains(&c.id));
    let n = shots.len();
    let len = (span.end - span.start).secs();
    let lens: Vec<f64> = (0..n).map(|i| PATTERN[i % PATTERN.len()]).collect();
    let k = len / lens.iter().sum::<f64>();
    let spans = t.spans();
    let mut at = span.start.secs();
    let mut put = 0;
    for ((media, from), l) in shots.iter().zip(lens) {
        let l = l * k;
        let Some((_, name, media_len)) = names.iter().find(|(id, ..)| id == media) else { continue };
        let source = from.min((media_len.secs() - l).max(0.0));
        let Some(under) = spans.iter().find(|s| s.start.secs() <= at + 1e-6 && at < s.end.secs()) else { continue };
        let anchor = t.clips[under.index].id;
        let id = t.connect(anchor, Time::from_secs(at) - under.start, *media, name, Time::from_secs(source), Time::from_secs(l), 1)?;
        if let Some(s) = t.sound_mut(id) {
            s.mute = true;
        }
        at += l;
        put += 1;
    }
    Ok(put)
}

impl App {
    /// The folders the media pool shows that have videos, by name.
    pub(crate) fn video_folders(&self) -> Vec<(String, usize)> {
        let mut out: Vec<(String, usize)> = Vec::new();
        for m in self.project.media.iter().filter(|m| m.has_video && !m.still && crate::tracks::pool_group(m.still, m.has_video, &m.path) == crate::tracks::PoolGroup::Videos) {
            let f = self.project.media_folders.get(&m.id).cloned().unwrap_or_else(|| crate::tracks::auto_folder(crate::tracks::PoolGroup::Videos, &m.path).1);
            match out.iter_mut().find(|(n, _)| *n == f) {
                Some((_, c)) => *c += 1,
                None => out.push((f, 1)),
            }
        }
        out.sort_by_key(|(n, _)| n.to_lowercase());
        out
    }

    /// Start filling section `gid` with footage from pool folder `folder`.
    pub(crate) fn start_broll_fill(&mut self, gid: GroupId, folder: &str, ctx: &eframe::egui::Context) {
        let Some((files, need)) = fill_job(&self.project, gid, folder) else {
            self.status = format!("\"{folder}\" has no video longer than 30 s to take shots from.");
            return;
        };
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let ctx2 = ctx.clone();
            let shots = pick(&files, need, &move |p| {
                let _ = tx2.send(Msg::Progress(p));
                ctx2.request_repaint();
            });
            let _ = tx.send(Msg::Done(shots));
            ctx.request_repaint();
        });
        let name = self.project.timeline.group(gid).map(|g| g.name.clone()).unwrap_or_default();
        self.status = format!("Picking about {need} shots from \"{folder}\" for {name}…");
        self.broll.job = Some((gid, folder.to_string(), rx));
        self.broll.progress = 0.0;
    }

    /// Once a frame: progress, and when the shots are picked, put them in.
    pub(crate) fn poll_broll_fill(&mut self) {
        let Some((gid, folder, rx)) = &self.broll.job else { return };
        let (gid, folder) = (*gid, folder.clone());
        let mut done = None;
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Msg::Progress(p) => self.broll.progress = p,
                Msg::Done(s) => done = Some(s),
            }
        }
        let Some(shots) = done else {
            self.status = format!("Picking shots from \"{folder}\": {:.0}%", self.broll.progress * 100.0);
            return;
        };
        self.broll.job = None;
        if shots.is_empty() {
            self.status = format!("No good moments found in \"{folder}\" (all dark, flat or still).");
            return;
        }
        let names: Vec<(MediaId, String, Time)> = self.project.media.iter().map(|m| (m.id, m.name.clone(), m.duration)).collect();
        let n = shots.len();
        let filled = self.edit(&format!("Filled the section with {n} shots from {folder}"), |t| apply_fill(t, gid, &shots, &names));
        if filled.is_some() {
            self.status = format!("Filled with {n} shots from \"{folder}\" (one undo step). Check them with Check the shots.");
        }
    }
}
