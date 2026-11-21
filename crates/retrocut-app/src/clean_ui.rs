//! Cleaned voice copies made in the background: every clip with Noise
//! removal on gets a DeepFilterNet copy of its sound (see
//! `retrocut_media::voice_clean`), one at a time. The preview and the export
//! switch to it as soon as it is ready; until then the plain noise filter
//! plays. Nothing happens without the voice clean-up pack.

use crate::App;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};

pub(crate) struct State {
    tx: Sender<(PathBuf, f32)>,
    done: Receiver<Option<PathBuf>>,
    /// (file, strength in dB) already asked for.
    asked: HashSet<(PathBuf, u32)>,
    scanned_rev: Option<u64>,
    /// Copies being made.
    working: usize,
}

impl Default for State {
    fn default() -> Self {
        let (tx, rx) = channel::<(PathBuf, f32)>();
        let (done_tx, done) = channel();
        std::thread::spawn(move || {
            for (path, amount) in rx {
                let _ = done_tx.send(retrocut_media::voice_clean::make(&path, amount));
            }
        });
        State { tx, done, asked: HashSet::new(), scanned_rev: None, working: 0 }
    }
}

/// Make every cleaned copy the project needs now (waits). For exports run
/// without the window's background worker.
pub(crate) fn clean_now(project: &retrocut_core::Project) {
    if !retrocut_media::voice_clean::available() {
        return;
    }
    let tl = &project.timeline;
    for (media, amount) in tl.clips.iter().map(|c| (c.media, c.sound.denoise)).chain(tl.connected.iter().map(|c| (c.media, c.sound.denoise))).filter(|(_, d)| *d > 0.0) {
        if let Some(m) = project.media(media).filter(|m| m.has_audio) {
            retrocut_media::voice_clean::make(&m.path, amount);
        }
    }
}

impl App {
    /// Once a frame: ask for copies the timeline now needs; when one is
    /// ready, plan again so it is heard.
    pub(crate) fn collect_cleaned(&mut self) {
        while let Ok(made) = self.cleaned.done.try_recv() {
            self.cleaned.working = self.cleaned.working.saturating_sub(1);
            if made.is_some() {
                self.rev += 1;
                if self.cleaned.working == 0 {
                    self.status = "Voice cleaned up (noise removal by DeepFilterNet).".into();
                }
            }
        }
        if self.cleaned.scanned_rev == Some(self.rev) {
            return;
        }
        self.cleaned.scanned_rev = Some(self.rev);
        if !retrocut_media::voice_clean::available() {
            return;
        }
        let tl = &self.project.timeline;
        let wanted: Vec<(retrocut_core::MediaId, f32)> =
            tl.clips.iter().map(|c| (c.media, c.sound.denoise)).chain(tl.connected.iter().map(|c| (c.media, c.sound.denoise))).filter(|(_, d)| *d > 0.0).collect();
        for (media, amount) in wanted {
            let Some(m) = self.project.media(media).filter(|m| m.has_audio && m.duration.secs() <= retrocut_media::voice_clean::MAX_SECS) else { continue };
            let key = (m.path.clone(), retrocut_media::voice_clean::limit_db(amount));
            if retrocut_media::voice_clean::existing(&m.path, amount).is_some() || !self.cleaned.asked.insert(key) {
                continue;
            }
            if self.cleaned.tx.send((m.path.clone(), amount)).is_ok() {
                self.cleaned.working += 1;
            }
        }
    }
}
