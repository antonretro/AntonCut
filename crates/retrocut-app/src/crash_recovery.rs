//! Crash recovery. The work itself is never at risk (autosave writes every
//! change a moment later, see `autosave.rs`); what a crash used to lose is
//! *where you were*. So while AntonCut runs it keeps a small note of it (the
//! open projects, the page, the playhead, the zoom) in
//! `%APPDATA%\RetroCut\sessions`, and removes the note when it closes
//! normally. A note still there with no AntonCut holding it means that one
//! crashed (or the PC lost power): the next start opens its projects again
//! at the same spot and says so.
//!
//! Each running AntonCut holds its own `.lock` file open without sharing, so
//! Windows won't delete it while it runs: that is how a note from a
//! still-running window is told from one left behind.
//!
//! A panic also writes `crash-<time>.txt` there (what went wrong and where),
//! so the next start can point at it.

use crate::{App, Page};
use retrocut_core::Time;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often the note is brought up to date (only written when it changed).
const EVERY: Duration = Duration::from_secs(2);

/// Where you were.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default, Debug)]
pub(crate) struct Spot {
    /// The project on screen.
    pub current: Option<PathBuf>,
    /// The projects in the other tabs.
    pub others: Vec<PathBuf>,
    pub page: String,
    pub playhead: f64,
    pub px_per_sec: f32,
    pub scroll_x: f32,
}

#[derive(Default)]
pub(crate) struct State {
    lock: Option<File>,
    note: Option<PathBuf>,
    last: Option<Spot>,
    next: Option<Instant>,
}

fn dir() -> PathBuf {
    crate::settings::Settings::file().with_file_name("sessions")
}

/// Opens `path` so that no one else can delete it while it stays open.
fn hold(path: &Path) -> Option<File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    o.open(path).ok()
}

/// Notes left by AntonCuts that are no longer running. Each is read once
/// and removed; notes of running ones are left alone.
pub(crate) fn left_behind(dir: &Path) -> Vec<Spot> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let note = e.path();
        if note.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let lock = note.with_extension("lock");
        // Still held: that AntonCut is running.
        if lock.exists() && std::fs::remove_file(&lock).is_err() {
            continue;
        }
        if let Some(s) = std::fs::read_to_string(&note).ok().and_then(|t| serde_json::from_str::<Spot>(&t).ok()) {
            out.push(s);
        }
        let _ = std::fs::remove_file(&note);
    }
    out
}

/// The newest crash report, if one was written in the last day.
fn latest_crash_report(dir: &Path) -> Option<PathBuf> {
    let day = Duration::from_secs(24 * 3600);
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("crash-") && n.ends_with(".txt")))
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
        .filter(|(t, _)| t.elapsed().is_ok_and(|age| age < day))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
}

/// On a panic, write what went wrong and where to `sessions\crash-<time>.txt`
/// (as well as the usual message on the console).
pub(crate) fn install_panic_report() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let dir = dir();
        let _ = std::fs::create_dir_all(&dir);
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let text = format!(
            "AntonCut {} stopped with an error.\n\n{info}\n\nThread: {}\n\n{}\n",
            env!("CARGO_PKG_VERSION"),
            std::thread::current().name().unwrap_or("?"),
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::fs::write(dir.join(format!("crash-{secs}.txt")), text);
        before(info);
    }));
}

fn page_name(page: Page) -> &'static str {
    Page::ALL.iter().find(|(p, ..)| *p == page).map_or("Edit", |(_, n, _)| n)
}

fn page_called(name: &str) -> Option<Page> {
    Page::ALL.iter().find(|(_, n, _)| *n == name).map(|(p, ..)| *p)
}

impl App {
    /// Where you are now, as the note keeps it.
    fn spot(&self) -> Spot {
        Spot {
            current: self.path.clone(),
            others: self.tabs.paths().filter(|p| Some(*p) != self.path.as_deref()).map(Path::to_path_buf).collect(),
            page: page_name(self.page).into(),
            playhead: (self.playhead.secs() * 100.0).round() / 100.0,
            px_per_sec: self.px_per_sec,
            scroll_x: self.tracks.scroll_x.round(),
        }
    }

    /// Once a frame: start the note, and every couple of seconds write it
    /// again if anything in it changed. Never in the windowless mode.
    pub(crate) fn tend_crash_note(&mut self) {
        if self.windowless {
            return;
        }
        let now = Instant::now();
        if self.crash.next.is_some_and(|t| now < t) {
            return;
        }
        self.crash.next = Some(now + EVERY);
        if self.crash.note.is_none() {
            let dir = dir();
            let _ = std::fs::create_dir_all(&dir);
            let note = dir.join(format!("session-{}.json", std::process::id()));
            self.crash.lock = hold(&note.with_extension("lock"));
            if self.crash.lock.is_none() {
                return;
            }
            self.crash.note = Some(note);
        }
        let spot = self.spot();
        if self.crash.last.as_ref() == Some(&spot) {
            return;
        }
        if let (Some(note), Ok(text)) = (&self.crash.note, serde_json::to_string_pretty(&spot)) {
            let tmp = note.with_extension("tmp");
            if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, note).is_ok() {
                self.crash.last = Some(spot);
            }
        }
    }

    /// A normal close: the note goes, so the next start doesn't think it crashed.
    pub(crate) fn clear_crash_note(&mut self) {
        if let Some(note) = self.crash.note.take() {
            let _ = std::fs::remove_file(&note);
            self.crash.lock = None;
            let _ = std::fs::remove_file(note.with_extension("lock"));
        }
    }

    /// Notes left by crashed AntonCuts, dropped (started with a file to open).
    pub(crate) fn forget_crash_notes(&mut self) {
        if !self.windowless {
            left_behind(&dir());
        }
    }

    /// Started with nothing to open: if an AntonCut crashed last time, open
    /// its projects again where it was. True when something was reopened.
    pub(crate) fn recover_after_crash(&mut self) -> bool {
        if self.windowless {
            return false;
        }
        let dir = dir();
        let spots = left_behind(&dir);
        let Some(main) = spots.iter().find(|s| s.current.as_ref().is_some_and(|p| p.is_file())).cloned() else {
            return false;
        };
        // The other tabs first, so the one that was on screen ends up on screen.
        let mut others: Vec<PathBuf> = spots.iter().flat_map(|s| s.others.iter().chain(s.current.iter())).cloned().collect();
        others.retain(|p| Some(p) != main.current.as_ref() && p.is_file());
        others.dedup();
        for p in others {
            self.open(p);
        }
        let Some(current) = main.current.clone() else { return false };
        self.open(current.clone());
        if self.path.as_ref() != Some(&current) {
            return false;
        }
        self.page = page_called(&main.page).filter(|p| *p != Page::Home).unwrap_or(Page::Edit);
        if main.px_per_sec > 0.0 {
            self.px_per_sec = main.px_per_sec;
        }
        self.seek(Time::from_secs(main.playhead.max(0.0)).min(self.project.timeline.duration()));
        self.s.scroll_to = Some(main.scroll_x);
        let name = current.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.status = match latest_crash_report(&dir) {
            Some(r) => format!("AntonCut closed unexpectedly last time. Reopened \"{name}\" where you were; nothing was lost. What went wrong is in {}", r.display()),
            None => format!("AntonCut closed unexpectedly last time. Reopened \"{name}\" where you were; nothing was lost."),
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_whose_window_still_runs_is_left_alone_and_a_crashed_one_is_taken() {
        let dir = std::env::temp_dir().join(format!("antoncut-crash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let spot = |name: &str| Spot { current: Some(PathBuf::from(name)), page: "Edit".into(), ..Default::default() };
        // Running: its lock is held.
        std::fs::write(dir.join("session-1.json"), serde_json::to_string(&spot("running")).unwrap()).unwrap();
        let held = hold(&dir.join("session-1.lock")).unwrap();
        // Crashed: its lock is still there but no one holds it.
        std::fs::write(dir.join("session-2.json"), serde_json::to_string(&spot("crashed")).unwrap()).unwrap();
        std::fs::write(dir.join("session-2.lock"), "").unwrap();
        let found = left_behind(&dir);
        #[cfg(windows)]
        {
            assert_eq!(found, vec![spot("crashed")]);
            assert!(dir.join("session-1.json").is_file(), "a running window's note stays");
        }
        assert!(!dir.join("session-2.json").exists(), "a crashed note is read once");
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pages_go_by_name_and_back() {
        for (p, ..) in Page::ALL {
            assert!(page_called(page_name(p)) == Some(p), "{}", page_name(p));
        }
    }
}
