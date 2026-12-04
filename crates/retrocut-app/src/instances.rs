//! One window per project, and AI edits that go straight into that window.
//!
//! Every AntonCut window listens on a private local channel (127.0.0.1, a
//! port the system picks) and leaves a card for itself in
//! `%APPDATA%\RetroCut\windows\<process id>.json`: its port and a secret an
//! asker must send back. A card is never trusted on its own: a window that
//! crashed leaves its card behind, nobody answers on that port, and the
//! first asker deletes the card. So nothing stays locked after a crash.
//!
//! - Launching AntonCut with a project that is open in another window
//!   brings that window to the front instead of opening a second copy
//!   (`hand_over`). File ▸ Open does the same (`open_elsewhere`).
//! - `AntonCut --mcp` (the AI tools) takes the project from the window that
//!   has it open, unsaved changes included, and hands its edit back. The
//!   window makes it one undo step (`answer`). If the project changed in the
//!   window while the tool ran, the edit is refused, never merged blindly.
//! - A project file changed on disk by anything else while there are unsaved
//!   changes here: the user is asked which to keep, and the other one is
//!   kept in File ▸ Versions (`conflict_window`).

use crate::App;
use eframe::egui;
use retrocut_core::Project;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// For quick questions: is it open here, come to the front.
pub(crate) const SHORT: Duration = Duration::from_secs(2);
/// For handing a whole project over and back.
pub(crate) const LONG: Duration = Duration::from_secs(20);

/// Where the windows' cards are, and which process is asking.
#[derive(Clone)]
pub(crate) struct Registry {
    pub dir: PathBuf,
    pub me: u32,
}

/// Another AntonCut window, from its card.
#[derive(Clone, Debug)]
pub(crate) struct Window {
    pub pid: u32,
    port: u16,
    token: String,
    card: PathBuf,
}

impl Registry {
    pub fn real() -> Registry {
        let dir = crate::settings::Settings::file().parent().map(|p| p.join("windows")).unwrap_or_default();
        Registry { dir, me: std::process::id() }
    }

    /// Every other window's card. Some may be left over from a crash.
    pub fn windows(&self) -> Vec<Window> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        entries
            .flatten()
            .filter_map(|e| {
                let card = e.path();
                if card.extension()? != "json" {
                    return None;
                }
                let v: Value = serde_json::from_str(&std::fs::read_to_string(&card).ok()?).ok()?;
                let w = Window { pid: v["pid"].as_u64()? as u32, port: v["port"].as_u64()? as u16, token: v["token"].as_str()?.to_string(), card };
                (w.pid != self.me).then_some(w)
            })
            .collect()
    }

    /// The window that has `path` open (on screen or in a tab), if any.
    pub fn owner_of(&self, path: &Path) -> Option<Window> {
        self.windows().into_iter().find(|w| w.ask(json!({ "op": "open?", "path": path }), SHORT).is_ok_and(|r| r["open"] == true))
    }
}

impl Window {
    /// Send one question and wait for the answer. A window that is gone has
    /// its card deleted.
    pub fn ask(&self, mut msg: Value, wait: Duration) -> Result<Value, String> {
        msg["token"] = json!(self.token);
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let Ok(mut stream) = TcpStream::connect_timeout(&addr, SHORT) else {
            std::fs::remove_file(&self.card).ok();
            return Err("that AntonCut window is closed".into());
        };
        stream.set_read_timeout(Some(wait)).ok();
        stream.set_write_timeout(Some(wait)).ok();
        writeln!(stream, "{msg}").and_then(|_| stream.flush()).map_err(|e| e.to_string())?;
        let mut line = String::new();
        let late = "the AntonCut window did not answer in time".to_string();
        BufReader::new(stream).read_line(&mut line).map_err(|_| late.clone())?;
        let answer: Value = serde_json::from_str(&line).map_err(|_| late)?;
        match answer["error"].as_str() {
            Some("bad token") => {
                // Its port now belongs to something else: the card is stale.
                std::fs::remove_file(&self.card).ok();
                Err("that AntonCut window is closed".into())
            }
            Some(why) => Err(why.to_string()),
            None => Ok(answer),
        }
    }

    /// Bring it to the front, showing `path`.
    pub fn focus(&self, path: &Path) -> Result<Value, String> {
        allow_focus(self.pid);
        self.ask(json!({ "op": "focus", "path": path }), SHORT)
    }
}

/// Let window `pid` take the front: Windows only lets the program the user
/// is using hand that over.
fn allow_focus(pid: u32) {
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        extern "system" {
            fn AllowSetForegroundWindow(pid: u32) -> i32;
        }
        // SAFETY: a plain Win32 call with no pointers.
        unsafe {
            AllowSetForegroundWindow(pid);
        }
    }
    #[cfg(not(windows))]
    let _ = pid;
}

/// The same file however it was written: `C:/a/B.acproj`, `c:\a\b.acproj`.
pub(crate) fn path_key(path: &Path) -> String {
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = full.to_string_lossy().replace('/', "\\");
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_lowercase()
}

/// A short sum of the whole project, to tell whether it changed between
/// handing it out and getting it back.
pub(crate) fn fingerprint(project: &Project) -> String {
    let bytes = serde_json::to_value(project).and_then(|v| serde_json::to_vec(&v)).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(Instant::now().elapsed().as_nanos());
    h.finish()
}

fn is_project(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("acproj") || e.eq_ignore_ascii_case("rcproj"))
}

/// Start-up: every project in `args` that is open in another window has
/// that window brought to the front and is taken out of `args`. True when
/// nothing is left to open, so this launch can stop.
pub(crate) fn hand_over(reg: &Registry, args: &mut Vec<PathBuf>) -> bool {
    if !args.iter().any(|p| is_project(p)) {
        return false;
    }
    args.retain(|p| {
        if !is_project(p) {
            return true;
        }
        // An old .rcproj opens as its .acproj copy.
        let copy = p.with_extension("acproj");
        let owner = reg.owner_of(p).or_else(|| (copy != *p && copy.is_file()).then(|| reg.owner_of(&copy)).flatten());
        match owner {
            Some(w) => {
                // Even if it is too busy to come forward, it has the
                // project: a second copy is what loses work.
                w.focus(p).ok();
                false
            }
            None => true,
        }
    });
    !args.iter().any(|p| is_project(p))
}

/// A question from another program, waiting for the window's answer.
struct Request {
    msg: Value,
    at: Instant,
    reply: Sender<Value>,
}

/// This window's side: its card, and the questions coming in.
#[derive(Default)]
pub(crate) struct Hub {
    inbox: Option<Receiver<Request>>,
    /// The projects open here (`path_key`s), read by the listening thread.
    open: Arc<Mutex<Vec<String>>>,
    /// The paths `open` was made from, to redo it only when they change.
    published: Vec<PathBuf>,
    card: Option<PathBuf>,
    /// What the card says (pid, port, token), to write it again if it goes.
    card_text: String,
    /// When the card was last looked for (see `keep_card`).
    card_checked: Option<Instant>,
    /// The file on screen changed on disk while there were unsaved changes.
    pub conflict: bool,
    /// The AI connected through the AI tools, and its changes to show.
    pub ai: crate::ai_fx::AiFx,
}

impl Drop for Hub {
    fn drop(&mut self) {
        if let Some(card) = &self.card {
            std::fs::remove_file(card).ok();
        }
    }
}

impl Hub {
    /// Start listening and leave this window's card.
    pub fn listen(&mut self, reg: &Registry, wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<()> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let token = format!("{:016x}{:016x}", random(), random());
        std::fs::create_dir_all(&reg.dir)?;
        let card = reg.dir.join(format!("{}.json", reg.me));
        let card_text = json!({ "pid": reg.me, "port": port, "token": token }).to_string();
        std::fs::write(&card, &card_text)?;
        self.card_text = card_text;
        let (tx, rx) = channel();
        let open = self.open.clone();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        std::thread::Builder::new().name("antoncut-windows".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let (tx, open, token, wake) = (tx.clone(), open.clone(), token.clone(), wake.clone());
                std::thread::spawn(move || serve(stream, &token, &open, &tx, &*wake));
            }
        })?;
        self.inbox = Some(rx);
        self.card = Some(card);
        Ok(())
    }

    pub fn listening(&self) -> bool {
        self.inbox.is_some()
    }

    /// Put this window's card back if it has gone while the window is still
    /// open. Another program deletes a card when it can't reach the window in
    /// time (busy starting up, the PC short of memory), and without it no
    /// one can find this window again: the AI tools then edit a copy of the
    /// project instead of the window. Looked for every 2 seconds.
    fn keep_card(&mut self) {
        let Some(card) = &self.card else { return };
        if self.card_checked.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.card_checked = Some(Instant::now());
        if !card.is_file() {
            if let Some(dir) = card.parent() {
                std::fs::create_dir_all(dir).ok();
            }
            std::fs::write(card, &self.card_text).ok();
        }
    }

    /// Tell askers which projects are open here.
    fn publish(&mut self, paths: Vec<PathBuf>) {
        if paths != self.published {
            *self.open.lock().unwrap() = paths.iter().map(|p| path_key(p)).collect();
            self.published = paths;
        }
    }
}

/// One connection: read the question, answer it.
fn serve(stream: TcpStream, token: &str, open: &Mutex<Vec<String>>, inbox: &Sender<Request>, wake: &dyn Fn()) {
    stream.set_read_timeout(Some(LONG)).ok();
    let Ok(read) = stream.try_clone() else { return };
    let mut line = String::new();
    if BufReader::new(read).read_line(&mut line).is_err() {
        return;
    }
    let Ok(msg) = serde_json::from_str::<Value>(&line) else { return };
    let answer = if msg["token"].as_str() != Some(token) {
        json!({ "error": "bad token" })
    } else if msg["op"] == "open?" {
        // Answered here, so it works even while the window is minimised.
        let key = path_key(Path::new(msg["path"].as_str().unwrap_or("")));
        json!({ "open": open.lock().unwrap().contains(&key) })
    } else {
        let (reply, answer) = channel();
        if inbox.send(Request { msg, at: Instant::now(), reply }).is_err() {
            return;
        }
        wake();
        answer.recv_timeout(LONG).unwrap_or_else(|_| json!({ "error": "the AntonCut window is busy and did not answer in time" }))
    };
    let mut stream = stream;
    writeln!(stream, "{answer}").and_then(|_| stream.flush()).ok();
}

impl App {
    /// Start-up of the real window: listen for other AntonCut programs.
    pub(crate) fn listen_for_windows(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        if let Err(e) = self.inst.listen(&Registry::real(), move || ctx.request_repaint()) {
            eprintln!("AntonCut: could not listen for other windows: {e}");
        }
        self.publish_open();
    }

    fn publish_open(&mut self) {
        let paths: Vec<PathBuf> = self.path.iter().cloned().chain(self.tabs.paths().map(Path::to_path_buf)).collect();
        self.inst.publish(paths);
    }

    /// File ▸ Open of a project that another window has open: bring that
    /// window forward instead. True when it did.
    pub(crate) fn open_elsewhere(&mut self, path: &Path) -> bool {
        if !self.inst.listening() {
            return false;
        }
        let Some(w) = Registry::real().owner_of(path) else { return false };
        w.focus(path).ok();
        self.status = format!("{} is open in another AntonCut window, so that window was brought to the front.", path.display());
        true
    }

    /// Once a frame: say which projects are open here, and answer questions.
    pub(crate) fn serve_windows(&mut self, ctx: &egui::Context) {
        self.conflict_window(ctx);
        self.ai_paint(ctx);
        if !self.inst.listening() {
            return;
        }
        self.inst.keep_card();
        self.publish_open();
        let requests: Vec<Request> = self.inst.inbox.as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
        for r in requests {
            // The asker has given up waiting: doing it now would be a surprise.
            if r.at.elapsed() > LONG - Duration::from_secs(2) {
                continue;
            }
            let answer = self.answer(ctx, &r.msg);
            r.reply.send(answer).ok();
        }
        self.publish_open();
    }

    /// Answer one question about a project open here.
    pub(crate) fn answer(&mut self, ctx: &egui::Context, msg: &Value) -> Value {
        // Which AI is talking, and what it is doing.
        if let Some(name) = msg["ai"].as_str() {
            self.inst.ai.heard(name);
        }
        if msg["op"] == "ai" {
            match msg["state"].as_str() {
                Some("bye") => self.inst.ai.gone(),
                Some("idle") => self.inst.ai.busy = None,
                // A long job (listening to a recording) says how far it is.
                Some("busy") => {
                    if let Some(label) = msg["label"].as_str() {
                        self.inst.ai.busy = Some((label.to_string(), Instant::now()));
                    }
                }
                _ => {}
            }
            ctx.request_repaint();
            return json!({ "ok": true });
        }
        if msg["op"] == "state" || msg["op"] == "control" {
            // Window-level operations target the active project on screen when no path is given.
            let has_path = msg["path"].as_str().is_some_and(|s| !s.is_empty());
            if !has_path && self.path.is_some() {
                // Allowed directly on the front tab
            }
        }
        let key = path_key(Path::new(msg["path"].as_str().unwrap_or("")));
        let on_screen = (msg["path"].as_str().unwrap_or("").is_empty() && matches!(msg["op"].as_str(), Some("state" | "control")))
            || self.path.as_deref().is_some_and(|p| path_key(p) == key);
        let tab = if on_screen { None } else { self.tabs.find_where(|p| path_key(p) == key) };
        if !on_screen && tab.is_none() {
            return json!({ "error": "that project is not open in this AntonCut window" });
        }
        match msg["op"].as_str().unwrap_or("") {
            "focus" => {
                if let Some(tab) = tab {
                    self.switch_tab(tab);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.status = "This project was opened again, so this window was brought to the front.".into();
                json!({ "ok": true })
            }
            "get" => {
                if let Some(label) = msg["label"].as_str() {
                    self.inst.ai.busy = Some((label.to_string(), Instant::now()));
                }
                let (project, dirty) = match tab {
                    Some(t) => self.tabs.doc(t).map(|d| (&d.project, d.dirty)).unwrap(),
                    None => (&self.project, self.dirty),
                };
                json!({ "project": project, "base": fingerprint(project), "dirty": dirty })
            }
            "apply" => {
                let new: Project = match serde_json::from_value(msg["project"].clone()) {
                    Ok(p) => p,
                    Err(e) => return json!({ "error": format!("the edit could not be read: {e}") }),
                };
                let base = msg["base"].as_str().unwrap_or("");
                let what = msg["what"].as_str().unwrap_or("AI edit");
                let save = msg["save"].as_bool().unwrap_or(false);
                let label = msg["label"].as_str().unwrap_or("");
                let show = self.x.settings.ai_effects < 2 && tab.is_none();
                let changed_meanwhile = json!({ "error": "The project was changed in the AntonCut window while this ran, so this edit was not put in. Nothing was lost. Run it again." });
                match tab {
                    None => {
                        if fingerprint(&self.project) != base {
                            return changed_meanwhile;
                        }
                        let was_dirty = self.dirty;
                        if new != self.project {
                            let targets = crate::ai_fx::what_changed(&self.project, &new);
                            self.inst.ai.changed(what, label, targets, show);
                            self.take_in(new, what);
                            self.dirty = true;
                            self.status = what.to_string();
                        }
                        // Saved as before when nothing else was waiting to
                        // be; the user's own unsaved work is theirs to save.
                        if !was_dirty || save {
                            self.save_now();
                        }
                        json!({ "ok": true, "saved": !self.dirty })
                    }
                    Some(t) => {
                        let Some(doc) = self.tabs.doc_mut(t) else { return changed_meanwhile };
                        if fingerprint(&doc.project) != base {
                            return changed_meanwhile;
                        }
                        let was_dirty = doc.dirty;
                        if new != doc.project {
                            self.inst.ai.changed(what, label, Vec::new(), false);
                            let before = std::mem::replace(&mut doc.project, new);
                            doc.history.record_named(before.timeline, what);
                            doc.dirty = true;
                        }
                        if !was_dirty || save {
                            if let Err(e) = doc.save(&mut self.autosave_backed_up) {
                                self.status = e;
                            }
                        }
                        json!({ "ok": true, "saved": !doc.dirty })
                    }
                }
            }
            "state" => {
                let fmt = self.project.format();
                json!({
                    "path": self.path,
                    "name": self.project.name,
                    "playhead": self.playhead.secs(),
                    "frame": (self.playhead.secs() * fmt.fps_num.max(1) as f64 / fmt.fps_den.max(1) as f64).round() as i64,
                    "playing": self.player.is_playing(),
                    "quality": self.preview_quality.label(),
                    "selected_clips": self.selection(),
                    "selected_title": self.ti.selected,
                    "undo_name": self.history.undo_name(),
                    "redo_name": self.history.redo_name(),
                    "history": self.history.names(),
                    "history_done": self.history.position(),
                    "dirty": self.dirty,
                })
            }
            "control" => {
                if let Some(q) = msg["quality"].as_str() {
                    self.preview_quality = match q.to_lowercase().as_str() {
                        "high" | "720p" | "720" => crate::PreviewQuality::High,
                        "full" | "1080p" | "1080" | "native" => crate::PreviewQuality::Full,
                        _ => crate::PreviewQuality::Fast,
                    };
                    self.shown = None;
                    self.rev += 1;
                }
                if let Some(to) = msg["seek"].as_f64() {
                    let dur = self.project.timeline.duration();
                    self.seek(retrocut_core::Time::from_secs(to.max(0.0)).min(dur));
                    self.shown = None;
                }
                if let Some(frame) = msg["frame"].as_i64() {
                    let f = self.project.format();
                    let dur = self.project.timeline.duration();
                    let to = retrocut_core::Time::from_frames(frame.max(0), f.fps_num.max(1) as i64, f.fps_den.max(1) as i64);
                    self.seek(to.min(dur));
                    self.shown = None;
                }
                if let Some(play) = msg["play"].as_bool() {
                    if play != self.player.is_playing() {
                        self.toggle_play();
                    }
                }
                if msg["undo"].as_bool() == Some(true) {
                    self.undo();
                }
                if msg["redo"].as_bool() == Some(true) {
                    self.redo();
                }
                if let Some(done) = msg["history_go"].as_u64() {
                    self.history_go_to(done as usize);
                }
                if let Some(on) = msg["second_screen"].as_bool() {
                    crate::second_screen::set(ctx, on);
                }
                ctx.request_repaint();
                let fmt = self.project.format();
                json!({
                    "ok": true,
                    "playhead": self.playhead.secs(),
                    "frame": (self.playhead.secs() * fmt.fps_num.max(1) as f64 / fmt.fps_den.max(1) as f64).round() as i64,
                    "playing": self.player.is_playing(),
                    "quality": self.preview_quality.label(),
                })
            }
            other => json!({ "error": format!("unknown question {other}") }),
        }
    }

    /// Before writing over the file on screen while it holds a change made
    /// outside: keep that version, so saving here can't lose it.
    pub(crate) fn keep_outside_version(&mut self) {
        if std::mem::take(&mut self.inst.conflict) {
            if let Some(path) = &self.path {
                crate::autosave::keep_version_of(path);
            }
        }
    }

    /// The file changed on disk while there were unsaved changes here: ask.
    fn conflict_window(&mut self, ctx: &egui::Context) {
        if !self.inst.conflict {
            return;
        }
        let Some(path) = self.path.clone() else {
            self.inst.conflict = false;
            return;
        };
        let (mut load, mut keep) = (false, false);
        egui::Window::new("Project changed outside AntonCut")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.label("This project's file was changed outside this window (by an AI or another program), and you have unsaved changes here.");
                ui.label("Nothing is lost either way: the version you don't keep is saved in File > Versions.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    load = ui.button("Load the new version").clicked();
                    keep = ui.button("Keep mine").clicked();
                });
            });
        if load {
            crate::autosave::keep_project_as_version(&path, &self.project);
            self.inst.conflict = false;
            if let Ok(new) = Project::load(&path) {
                self.take_in(new, "Changed outside AntonCut");
                self.dirty = false;
                self.status = "Loaded the new version. Yours is in File > Versions.".into();
            }
        } else if keep {
            self.save_now();
            self.status = "Kept your version. The other one is in File > Versions.".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windowless::Windowless;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("antoncut-instances-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn listening(dir: &Path, me: u32) -> Hub {
        let mut hub = Hub::default();
        hub.listen(&Registry { dir: dir.into(), me }, || {}).unwrap();
        hub
    }

    #[test]
    fn a_window_puts_its_card_back_when_it_goes() {
        let dir = std::env::temp_dir().join(format!("antoncut-card-back-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let project = dir.join("Short.acproj");
        std::fs::write(&project, "{}").unwrap();
        let mut hub = listening(&dir, 7);
        hub.publish(vec![project.clone()]);
        let asker = Registry { dir: dir.clone(), me: 8 };
        assert!(asker.owner_of(&project).is_some());
        // Something deleted the card (an asker that couldn't get through).
        std::fs::remove_file(dir.join("7.json")).unwrap();
        assert!(asker.owner_of(&project).is_none());
        hub.keep_card();
        assert!(asker.owner_of(&project).is_some(), "the window can be found again");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_window_is_found_by_the_project_it_has_open() {
        let dir = temp("find");
        let project = dir.join("Top 10.acproj");
        std::fs::write(&project, "{}").unwrap();
        let mut hub = listening(&dir, 1);
        hub.publish(vec![project.clone()]);
        let asker = Registry { dir: dir.clone(), me: 2 };
        // However the path is written.
        let other_spelling = PathBuf::from(project.to_string_lossy().replace('\\', "/").to_uppercase());
        assert_eq!(asker.owner_of(&other_spelling).map(|w| w.pid), Some(1));
        assert!(asker.owner_of(&dir.join("Other.acproj")).is_none());
        // A window doesn't find itself.
        assert!(Registry { dir: dir.clone(), me: 1 }.owner_of(&project).is_none());
        drop(hub);
        assert!(asker.windows().is_empty(), "closing the window takes its card away");
    }

    #[test]
    fn a_card_left_by_a_crash_is_ignored_and_cleared() {
        let dir = temp("crash");
        let port = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port(); // closed again
        let card = dir.join("999.json");
        std::fs::write(&card, json!({ "pid": 999, "port": port, "token": "x" }).to_string()).unwrap();
        let asker = Registry { dir: dir.clone(), me: 2 };
        assert!(asker.owner_of(&dir.join("a.acproj")).is_none());
        assert!(!card.exists());
    }

    #[test]
    fn a_wrong_secret_gets_no_answer() {
        let dir = temp("token");
        let hub = listening(&dir, 1);
        let mut w = Registry { dir: dir.clone(), me: 2 }.windows().pop().unwrap();
        w.token = "guess".into();
        assert!(w.ask(json!({ "op": "open?", "path": "x" }), SHORT).is_err());
        drop(hub);
    }

    #[test]
    fn launching_a_project_open_elsewhere_hands_over_and_stops() {
        let dir = temp("handover");
        let open = dir.join("Open.acproj");
        let closed = dir.join("Closed.acproj");
        let mut hub = listening(&dir, 1);
        hub.publish(vec![open.clone()]);
        // Answer the window's side on a thread, as its frames would.
        let inbox = hub.inbox.take().unwrap();
        let seen = std::thread::spawn(move || {
            let r = inbox.recv_timeout(SHORT).unwrap();
            r.reply.send(json!({ "ok": true })).unwrap();
            r.msg["op"].as_str().unwrap().to_string()
        });
        let reg = Registry { dir: dir.clone(), me: 2 };
        let mut args = vec![PathBuf::from("--play"), open.clone()];
        assert!(hand_over(&reg, &mut args), "nothing left to open");
        assert_eq!(args, vec![PathBuf::from("--play")]);
        assert_eq!(seen.join().unwrap(), "focus");
        // A project open nowhere, or no project at all, starts as before.
        let mut args = vec![closed.clone()];
        assert!(!hand_over(&reg, &mut args));
        assert_eq!(args, vec![closed]);
        assert!(!hand_over(&reg, &mut vec![dir.join("clip.mp4")]));
    }

    fn add_a_marker(p: &mut Project) {
        p.timeline.add_marker(retrocut_core::Time::from_secs(2.0), "#10", 0);
    }

    fn editor_with(path: &Path) -> Windowless {
        let mut w = Windowless::new(1200.0, 800.0);
        let mut p = Project::default();
        p.name = "Top 10".into();
        p.save(path).unwrap();
        w.app.project = p;
        w.app.path = Some(path.to_path_buf());
        w.app.dirty = false;
        w
    }

    #[test]
    fn an_ai_edit_becomes_one_undo_step_and_is_saved() {
        let dir = temp("apply");
        let path = dir.join("Top 10.acproj");
        let mut w = editor_with(&path);
        let ctx = w.ctx.clone();
        let got = w.app.answer(&ctx, &json!({ "op": "get", "path": path }));
        let mut edited: Project = serde_json::from_value(got["project"].clone()).unwrap();
        add_a_marker(&mut edited);
        let r = w.app.answer(&ctx, &json!({ "op": "apply", "path": path, "base": got["base"], "project": edited, "what": "AI: add marker" }));
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(w.app.project.timeline.markers.len(), 1);
        assert_eq!(w.app.history.undo_name(), Some("AI: add marker"));
        assert!(!w.app.dirty, "nothing else was unsaved, so it is saved like before");
        assert_eq!(Project::load(&path).unwrap().timeline.markers.len(), 1);
        w.app.undo();
        assert!(w.app.project.timeline.markers.is_empty());
    }

    #[test]
    fn an_ai_edit_made_on_an_old_copy_is_refused() {
        let dir = temp("stale");
        let path = dir.join("Top 10.acproj");
        let mut w = editor_with(&path);
        let ctx = w.ctx.clone();
        let got = w.app.answer(&ctx, &json!({ "op": "get", "path": path }));
        // The user changes something while the AI works, and doesn't save.
        w.app.project.script = "my own words".into();
        w.app.dirty = true;
        let r = w.app.answer(&ctx, &json!({ "op": "apply", "path": path, "base": got["base"], "project": Project::default(), "what": "AI" }));
        assert!(r["error"].as_str().unwrap().contains("Run it again"));
        assert_eq!(w.app.project.script, "my own words");
        assert!(w.app.dirty);
        // Taken again, the AI's copy has the user's work in it, and the
        // user's unsaved work stays theirs to save.
        let got = w.app.answer(&ctx, &json!({ "op": "get", "path": path }));
        assert_eq!(got["dirty"], true);
        let mut edited: Project = serde_json::from_value(got["project"].clone()).unwrap();
        assert_eq!(edited.script, "my own words");
        add_a_marker(&mut edited);
        let r = w.app.answer(&ctx, &json!({ "op": "apply", "path": path, "base": got["base"], "project": edited, "what": "AI" }));
        assert_eq!(r["saved"], false);
        assert!(w.app.dirty);
        assert!(Project::load(&path).unwrap().timeline.markers.is_empty());
    }

    #[test]
    fn a_project_not_open_here_is_not_touched() {
        let dir = temp("notopen");
        let mut w = editor_with(&dir.join("A.acproj"));
        let ctx = w.ctx.clone();
        let r = w.app.answer(&ctx, &json!({ "op": "get", "path": dir.join("B.acproj") }));
        assert!(r["error"].is_string());
    }
}
