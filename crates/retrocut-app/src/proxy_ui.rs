//! Editing copies (proxies) made in the background: small 720p copies of
//! camera and phone footage in which every picture stands alone, so the
//! preview jumps to any spot about six times faster (measured: 96 ms against
//! 575 ms on 1080p60). Exports always use the original files.
//!
//! One copy is made at a time, at low priority, in the order footage comes
//! in. The preview switches to each copy as soon as it is ready.

use crate::App;
use retrocut_core::project::MediaItem;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;

pub(crate) struct State {
    tx: Sender<PathBuf>,
    done: Receiver<PathBuf>,
    /// Files already asked for, so each is queued once.
    asked: Mutex<HashSet<PathBuf>>,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel::<PathBuf>();
        let (done_tx, done) = channel();
        std::thread::spawn(move || {
            for path in rx {
                if retrocut_media::cache::existing_proxy(&path).is_none() && retrocut_media::cache::make_proxy(&path).is_ok() {
                    let _ = done_tx.send(path);
                }
            }
        });
        State { tx, done, asked: Mutex::new(HashSet::new()) }
    }
}

/// Footage worth a copy: real video (not a still, a made-up background or a
/// layer) that is big enough for jumping in it to be slow. Small retro
/// captures decode quickly as they are.
pub(crate) fn wants_copy(m: &MediaItem) -> bool {
    m.has_video
        && !m.still
        && !retrocut_media::background::is_generated(&m.path)
        && !retrocut_core::effects::is_layer(&m.path)
        && m.width.max(m.height) >= 1280
        && m.duration.secs() >= 5.0
}

impl State {
    /// Queue a copy of this footage if it wants one and hasn't been asked for.
    pub(crate) fn ask(&self, m: &MediaItem) {
        if !wants_copy(m) {
            return;
        }
        let fresh = self.asked.lock().map(|mut set| set.insert(m.path.clone())).unwrap_or(false);
        if fresh {
            let _ = self.tx.send(m.path.clone());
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
    }
}
