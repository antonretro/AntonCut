//! Editing copies (proxies) made in the background: small 720p copies of
//! camera and phone footage in which every picture stands alone, so the
//! preview jumps to any spot about six times faster (measured: 96 ms against
//! 575 ms on 1080p60). Exports always use the original files.
//!
//! One copy is made at a time, at low priority, in the order footage comes
//! in. The preview switches to each copy as soon as it is ready.
//!
//! Long captures (over 5 minutes, like 50-minute game recordings) would make
//! copies gigabytes big, so they get 20-second chunk copies of only the parts
//! the timeline uses, nearest the playhead first. A Top 10 with 330 shots
//! needs about 3 GB of chunks instead of 60 GB of whole copies.

use crate::App;
use retrocut_core::project::MediaItem;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

pub(crate) struct State {
    tx: Sender<(PathBuf, Option<u32>)>,
    done: Receiver<PathBuf>,
    /// Files (and chunks of long files) already asked for, so each is queued once.
    asked: Mutex<HashSet<(PathBuf, Option<u32>)>>,
    /// The timeline revision last looked at for chunks of long captures.
    scanned_rev: Option<u64>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel::<(PathBuf, Option<u32>)>();
        let (done_tx, done) = channel();
        std::thread::spawn(move || {
            use retrocut_media::cache::{existing_chunk_proxy, existing_proxy, make_chunk_proxy, make_proxy};
            for (path, chunk) in rx {
                let made = match chunk {
                    None => existing_proxy(&path).is_none() && make_proxy(&path).is_ok(),
                    Some(k) => existing_chunk_proxy(&path, k).is_none() && make_chunk_proxy(&path, k).is_ok(),
                };
                if made {
                    let _ = done_tx.send(path);
                }
            }
        });
        State { tx, done, asked: Mutex::new(HashSet::new()), scanned_rev: None }
    }
}

/// Footage worth a copy: real video (not a still, a made-up background or a
/// layer) that is big enough for jumping in it to be slow, and not an
/// hour-long raw capture (which would tie up the background encoder for
/// minutes and fill gigabytes of cache). Small retro captures decode quickly
/// as they are.
pub(crate) fn wants_copy(m: &MediaItem) -> bool {
    m.has_video
        && !m.still
        && !retrocut_media::background::is_generated(&m.path)
        && !retrocut_core::effects::is_layer(&m.path)
        && m.width.max(m.height) >= 1280
        && (5.0..=300.0).contains(&m.duration.secs())
}

/// A long capture (over 5 minutes) that gets chunk copies of the parts the
/// timeline uses instead of one whole copy.
pub(crate) fn wants_chunks(m: &MediaItem) -> bool {
    m.has_video
        && !m.still
        && !retrocut_media::background::is_generated(&m.path)
        && !retrocut_core::effects::is_layer(&m.path)
        && m.width.max(m.height) >= 1280
        && m.duration.secs() > 300.0
}

impl State {
    /// Queue a copy of this footage if it wants one and hasn't been asked for.
    pub(crate) fn ask(&self, m: &MediaItem) {
        if !wants_copy(m) {
            return;
        }
        self.queue(m.path.clone(), None);
    }

    fn queue(&self, path: PathBuf, chunk: Option<u32>) {
        let fresh = self.asked.lock().map(|mut set| set.insert((path.clone(), chunk))).unwrap_or(false);
        if fresh {
            let _ = self.tx.send((path, chunk));
        }
    }
}

impl App {
    /// Once a frame: when a copy is ready, plan the preview again so it is used.
    pub(crate) fn collect_proxies(&mut self) {
        let mut ready = 0;
        while self.proxies.done.try_recv().is_ok() {
            ready += 1;
        }
        if ready > 0 {
            // A fresh plan picks the copies up (see `swap_proxy`).
            self.rev += 1;
        }
        self.ask_chunks();
    }

    /// When the timeline has changed: queue chunk copies for every clip cut
    /// from a long capture, the ones nearest the playhead first.
    fn ask_chunks(&mut self) {
        if self.proxies.scanned_rev == Some(self.rev) {
            return;
        }
        self.proxies.scanned_rev = Some(self.rev);
        let tl = &self.project.timeline;
        let speed = |id| {
            tl.effects(id)
                .and_then(|fx| fx.iter().find(|e| e.on && e.kind == "speed"))
                .map_or(1.0_f64, |e| (e.amount as f64).abs().max(0.05))
        };
        // (distance from the playhead, file, chunk)
        let mut want: Vec<(f64, PathBuf, u32)> = Vec::new();
        let mut add = |id, media, at: Option<retrocut_core::Time>, source_in: retrocut_core::Time, len: retrocut_core::Time| {
            let Some(m) = self.project.media(media) else { return };
            if !wants_chunks(m) {
                return;
            }
            let from = source_in.secs();
            let to = from + len.secs() * speed(id);
            // A long shot needs several chunks; cover it in pieces.
            let step = retrocut_media::cache::CHUNK_LEN - retrocut_media::cache::CHUNK_STEP;
            let mut a = from;
            while a < to {
                let b = (a + step).min(to);
                if let Some(k) = retrocut_media::cache::chunk_for(a, b) {
                    let d = at.map_or(f64::MAX, |t| (t.secs() + (a - from) - self.playhead.secs()).abs());
                    want.push((d, m.path.clone(), k));
                }
                a = b;
            }
        };
        for c in &tl.clips {
            add(c.id, c.media, tl.span_of(c.id).ok().map(|s| s.start), c.source_in, c.duration);
        }
        for c in &tl.connected {
            if retrocut_core::timeline::is_picture_lane(c.lane) {
                add(c.id, c.media, tl.connected_start(c), c.source_in, c.duration);
            }
        }
        want.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, path, k) in want {
            self.proxies.queue(path, Some(k));
        }
    }
}
