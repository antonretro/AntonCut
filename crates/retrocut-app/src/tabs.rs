//! Several projects open at once, as tabs along the top, and copying clips
//! from one to another.
//!
//! One project is on screen: it lives in `App` as it always has. The others
//! are put away whole (`Doc`: the project, its undo steps, its file, whether
//! it has unsaved changes, where the playhead was) and swapped back in when
//! their tab is clicked. Nothing about a put-away project is thrown out, so
//! closing one tab can't lose another's work.

use crate::{autosave, App, Page, BG1, DIM, TEXT};
use eframe::egui;
use retrocut_core::{ClipId, Clipboard, History, MediaId, Project, Time, Timeline};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

/// An open project that is not on screen.
#[derive(Default)]
pub(crate) struct Doc {
    pub project: Project,
    pub history: History<Timeline>,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub selected: Option<ClipId>,
    pub lib_selected: Option<MediaId>,
    pub playhead: Time,
    pub px_per_sec: f32,
    pub mark_in: Option<Time>,
    pub mark_out: Option<Time>,
    pub version_since: Option<Instant>,
    /// Its thumbnails and waveforms, kept so coming back doesn't remake them.
    pub strips: HashMap<MediaId, Vec<Option<egui::TextureHandle>>>,
    pub waves: HashMap<MediaId, Vec<f32>>,
}

impl Doc {
    /// Write it to its file if it has unsaved changes (see `autosave::write_project`).
    pub fn save(&mut self, backed_up: &mut HashSet<PathBuf>) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        if let Some((path, _)) = autosave::write_project(&mut self.project, &self.path, backed_up)? {
            self.path = Some(path);
            self.dirty = false;
            self.version_since.get_or_insert_with(Instant::now);
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct State {
    /// The open projects that are not on screen, in tab order.
    parked: Vec<Doc>,
    /// Which tab the project on screen is.
    active: usize,
    /// The last clips copied, for Edit ▸ Paste.
    pub board: Option<Clipboard>,
}

impl State {
    /// How many projects are open, the one on screen included.
    pub fn count(&self) -> usize {
        self.parked.len() + 1
    }

    pub fn active(&self) -> usize {
        self.active
    }

    /// Where tab `tab` (not the one on screen) is in `parked`.
    fn slot(&self, tab: usize) -> usize {
        if tab < self.active { tab } else { tab - 1 }
    }

    /// A put-away project by its tab.
    pub fn doc(&self, tab: usize) -> Option<&Doc> {
        (tab != self.active).then(|| self.parked.get(self.slot(tab))).flatten()
    }

    /// The tab of the put-away project saved in `path`.
    pub fn find(&self, path: &Path) -> Option<usize> {
        let at = self.parked.iter().position(|d| d.path.as_deref() == Some(path))?;
        Some(if at < self.active { at } else { at + 1 })
    }

    /// The first put-away project whose file passes `test`.
    pub fn find_where(&self, test: impl Fn(&Path) -> bool) -> Option<usize> {
        let at = self.parked.iter().position(|d| d.path.as_deref().is_some_and(&test))?;
        Some(if at < self.active { at } else { at + 1 })
    }

    pub fn doc_mut(&mut self, tab: usize) -> Option<&mut Doc> {
        if tab == self.active {
            return None;
        }
        let slot = self.slot(tab);
        self.parked.get_mut(slot)
    }

    /// The files of the put-away projects.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.parked.iter().filter_map(|d| d.path.as_deref())
    }

    /// Put the project on screen away and take tab `to` out.
    pub fn switch(&mut self, live: Doc, to: usize) -> Doc {
        self.parked.insert(self.active.min(self.parked.len()), live);
        let to = to.min(self.parked.len() - 1);
        self.active = to;
        self.parked.remove(to)
    }

    /// Put the project on screen away to make room for a new tab at the end.
    pub fn park_for_new(&mut self, live: Doc) {
        self.parked.insert(self.active.min(self.parked.len()), live);
        self.active = self.parked.len();
    }

    /// The project on screen was closed. Gives the one to show now: the tab
    /// to its right, or to its left when it was the last. `None` when it was
    /// the only one open. The other tabs are not touched.
    pub fn close_active(&mut self) -> Option<Doc> {
        if self.parked.is_empty() {
            return None;
        }
        self.active = self.active.min(self.parked.len() - 1);
        Some(self.parked.remove(self.active))
    }

    pub fn any_dirty(&self) -> bool {
        self.parked.iter().any(|d| d.dirty)
    }

    /// Write every put-away project with unsaved changes to its own file.
    /// Gives what went wrong, if anything did; the rest are still written.
    pub fn save_parked(&mut self, backed_up: &mut HashSet<PathBuf>) -> Vec<String> {
        self.parked.iter_mut().filter_map(|d| d.save(backed_up).err()).collect()
    }

    /// Closing the window: keep a version of each put-away project that was
    /// saved since its last one.
    pub fn keep_versions(&mut self) {
        for d in &mut self.parked {
            if d.version_since.take().is_some() {
                if let Some(path) = &d.path {
                    autosave::keep_version_of(path);
                }
            }
        }
    }
}

impl App {
    /// A project nobody has done anything in: opening another one takes its
    /// place, not a new tab.
    fn is_blank(&self) -> bool {
        let p = &self.project;
        self.path.is_none() && !self.dirty && p.media.is_empty() && p.timeline.clips.is_empty() && p.script.trim().is_empty()
    }

    /// Take the project on screen out of the app, as it is.
    fn take_doc(&mut self) -> Doc {
        Doc {
            project: std::mem::take(&mut self.project),
            history: std::mem::take(&mut self.history),
            path: self.path.take(),
            dirty: std::mem::take(&mut self.dirty),
            selected: self.selected.take(),
            lib_selected: self.lib_selected.take(),
            playhead: self.playhead,
            px_per_sec: self.px_per_sec,
            mark_in: self.mark_in.take(),
            mark_out: self.mark_out.take(),
            version_since: self.version_since.take(),
            strips: std::mem::take(&mut self.strips),
            waves: std::mem::take(&mut self.waves),
        }
    }

    /// Put a project on screen.
    fn show_doc(&mut self, doc: Doc) {
        self.player.pause();
        self.project = doc.project;
        self.history = doc.history;
        self.path = doc.path;
        self.dirty = doc.dirty;
        self.selected = doc.selected;
        self.lib_selected = doc.lib_selected;
        self.playhead = doc.playhead;
        self.px_per_sec = doc.px_per_sec;
        self.mark_in = doc.mark_in;
        self.mark_out = doc.mark_out;
        self.version_since = doc.version_since;
        // Ids from the project that was on screen mean nothing in this one.
        self.tracks.multi.clear();
        self.ti.selected = None;
        self.s.from = None;
        self.trim_drag = None;
        self.skim = None;
        self.motion_preview = None;
        // Pictures still being made for the other project are dropped; the
        // ones this project already had are kept, the rest are asked for.
        self.reset_caption_job();
        self.epoch += 1;
        self.epoch_live.store(self.epoch, Relaxed);
        self.strips = doc.strips;
        self.waves = doc.waves;
        for m in &self.project.media {
            let strip_done = self.strips.get(&m.id).is_some_and(|s| s.iter().all(Option::is_some));
            let wave_done = !m.has_audio || self.waves.contains_key(&m.id);
            if !(strip_done && wave_done) {
                self.queue_assets(m.id);
            }
        }
        match self.path.clone() {
            Some(path) => self.note_saved(&path),
            None => self.x.forget_file(),
        }
        self.shown = None;
        self.rev += 1;
        if self.page == Page::Home {
            self.page = Page::Edit;
        }
    }

    /// Before another project is opened or started: the one on screen goes
    /// into a tab of its own, unless nothing was done in it. In the Preset
    /// Editor the project on screen is the preset, so it is left alone.
    pub(crate) fn make_room(&mut self) {
        if self.is_blank() || self.presets.editor.is_some() {
            return;
        }
        self.stop_playback();
        if !self.x.settings.no_autosave {
            self.save_now();
        }
        let live = self.take_doc();
        self.tabs.park_for_new(live);
    }

    /// Show another open project.
    pub(crate) fn switch_tab(&mut self, to: usize) {
        if to == self.tabs.active() || to >= self.tabs.count() {
            return;
        }
        if self.pending > 0 {
            self.status = "Files are still being imported into this project. Switch when they are in.".into();
            return;
        }
        if self.presets.editor.is_some() {
            self.status = "Finish in the Preset Editor first, then switch project.".into();
            return;
        }
        self.stop_playback();
        // Written first, so the tab left behind is safe on disk too.
        if !self.x.settings.no_autosave {
            self.save_now();
        }
        let live = self.take_doc();
        let doc = self.tabs.switch(live, to);
        self.show_doc(doc);
        self.status = format!("Now in \"{}\"", self.project.name);
    }

    /// The project on screen is closed (the question about saving it has
    /// been answered). The next tab is shown; with no other project open,
    /// it is back to Home with an empty one.
    pub(crate) fn close_tab(&mut self) {
        self.player.pause();
        match self.tabs.close_active() {
            Some(doc) => {
                drop(self.take_doc());
                self.show_doc(doc);
                self.status = format!("Closed. Now in \"{}\"", self.project.name);
            }
            None => {
                self.reset_project();
                self.page = Page::Home;
            }
        }
    }

    /// The strip of open projects, under the menu bar. Only there when more
    /// than one is open.
    pub(crate) fn tab_bar(&mut self, ctx: &egui::Context) {
        if self.tabs.count() < 2 {
            return;
        }
        let active = self.tabs.active();
        let tabs: Vec<(String, bool, Option<PathBuf>)> = (0..self.tabs.count())
            .map(|i| match self.tabs.doc(i) {
                Some(d) => (d.project.name.clone(), d.dirty, d.path.clone()),
                None => (self.project.name.clone(), self.dirty, self.path.clone()),
            })
            .collect();
        let (mut go, mut close, mut new) = (None, None, false);
        let frame = egui::Frame::new().fill(BG1).inner_margin(egui::Margin::symmetric(6, 2));
        egui::TopBottomPanel::top("project_tabs").frame(frame).show(ctx, |ui| {
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, (name, dirty, path)) in tabs.iter().enumerate() {
                        let on = i == active;
                        let label = format!("{name}{}", if *dirty { " •" } else { "" });
                        let text = egui::RichText::new(label).color(if on { TEXT } else { DIM });
                        let hint = match path {
                            Some(p) => p.display().to_string(),
                            None => "Not saved to a file yet".into(),
                        };
                        let tab = ui.selectable_label(on, text).on_hover_text(hint);
                        if tab.clicked() {
                            go = Some(i);
                        }
                        if tab.middle_clicked() || ui.small_button("×").on_hover_text("Close this project").clicked() {
                            close = Some(i);
                        }
                        ui.separator();
                    }
                    if ui.small_button("+").on_hover_text("New project in a new tab").clicked() {
                        new = true;
                    }
                });
            });
        });
        if let Some(i) = go {
            self.switch_tab(i);
            // From Home, a click on the open project's own tab goes back to it.
            if self.tabs.active() == i && self.page == Page::Home {
                self.page = Page::Edit;
            }
        }
        if let Some(i) = close {
            // Closing asks about unsaved changes, so show the project first.
            self.switch_tab(i);
            if self.tabs.active() == i {
                self.confirm_close_project = true;
            }
        }
        if new {
            self.new_project();
            self.page = Page::Edit;
        }
    }

    // ---- copy and paste --------------------------------------------------

    /// Copy the selected clips. They also go on the system clipboard, so
    /// they can be pasted in another AntonCut window. Also snapshots the
    /// primary clip's attributes so "Paste Attributes" works right after Ctrl+C.
    pub(crate) fn copy_clips(&mut self, ctx: &egui::Context) {
        let sel = self.selection();
        if let Some(&first) = sel.first() {
            self.copy_attributes(first);
        }
        let board = self.project.copy_clips(&sel);
        if board.is_empty() {
            if self.page == Page::Edit {
                self.status = "Select a clip on the timeline to copy it.".into();
            }
            return;
        }
        ctx.copy_text(board.to_text());
        let n = board.clips.len();
        self.status = format!("Copied {n} clip{} (Ctrl+V pastes clip; Ctrl+Alt+V or right-click > Paste Attributes pastes Motion/Look/FX/Sound).", if n == 1 { "" } else { "s" });
        self.tabs.board = Some(board);
    }

    /// Paste copied clips at the playhead, on free rows: nothing already on
    /// the timeline is deleted or moved. Files this project doesn't have yet
    /// are added to its media pool.
    pub(crate) fn paste_clips(&mut self, board: &Clipboard) {
        let known: HashSet<MediaId> = self.project.media.iter().map(|m| m.id).collect();
        let media = self.project.adopt_media(board);
        let added: Vec<MediaId> = self.project.media.iter().map(|m| m.id).filter(|id| !known.contains(id)).collect();
        for id in &added {
            self.queue_assets(*id);
        }
        if !added.is_empty() {
            self.dirty = true;
        }
        let at = self.playhead;
        let Some(ids) = self.edit("Pasted", |t| t.paste(&board.clips, &media, at)) else { return };
        self.selected = ids.first().copied();
        self.tracks.multi = if ids.len() > 1 { ids.clone() } else { Vec::new() };
        let n = ids.len();
        self.status = match added.len() {
            0 => format!("Pasted {n} clip{} on a free row. Nothing under it was changed.", if n == 1 { "" } else { "s" }),
            f => format!("Pasted {n} clip{} on a free row and added {f} file{} to this project.", if n == 1 { "" } else { "s" }, if f == 1 { "" } else { "s" }),
        };
    }

    /// Edit ▸ Paste: the last clips copied in this window.
    pub(crate) fn paste_last_copy(&mut self) {
        match self.tabs.board.clone() {
            Some(board) => self.paste_clips(&board),
            None => self.status = "Nothing copied yet. Select a clip and press Ctrl+C.".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrocut_core::MediaItem;

    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("antoncut-tabs-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A saved project with one clip of `file`, named `name`.
    fn saved(dir: &Path, name: &str, file: &str) -> Doc {
        let mut project = Project::default();
        let id = project.add_media(MediaItem {
            id: 0,
            path: file.into(),
            name: file.into(),
            duration: s(60.0),
            width: 1920,
            height: 1080,
            fps: 60.0,
            has_video: true,
            has_audio: true,
            vfr: false,
            still: false,
            codec: "h264".into(),
        });
        project.timeline.append(id, file, s(0.0), s(10.0), s(60.0)).unwrap();
        project.name = name.into();
        let path = dir.join(format!("{name}.rcproj"));
        project.save(&path).unwrap();
        Doc { project, path: Some(path), px_per_sec: 60.0, ..Default::default() }
    }

    /// An edit as the app makes one: an undo step, and unsaved changes.
    fn cut(doc: &mut Doc, at: f64) {
        let before = doc.project.timeline.clone();
        doc.project.timeline.split_at(s(at)).unwrap();
        doc.history.record_named(before, "Cut");
        doc.dirty = true;
    }

    #[test]
    fn closing_one_project_keeps_the_others_unsaved_work() {
        let dir = folder("close");
        let mut a = saved(&dir, "Zelda video", "C:/v/zelda.mp4");
        cut(&mut a, 4.0);
        a.playhead = s(4.0);
        let mut b = saved(&dir, "Mario video", "C:/v/mario.mp4");
        cut(&mut b, 2.0);
        let b_path = b.path.clone().unwrap();
        let b_on_disk = std::fs::read_to_string(&b_path).unwrap();

        // Zelda is put away with its unsaved cut; Mario is on screen.
        let mut tabs = State::default();
        tabs.park_for_new(a);
        assert_eq!((tabs.count(), tabs.active()), (2, 1));
        assert!(tabs.any_dirty());

        // Mario is closed without saving.
        drop(b);
        let mut a = tabs.close_active().expect("Zelda is still open");
        assert_eq!((tabs.count(), tabs.active()), (1, 0));

        // Zelda still has its cut, can still undo it, and is where it was.
        assert_eq!(a.project.name, "Zelda video");
        assert!(a.dirty);
        assert_eq!(a.project.timeline.clips.len(), 2);
        assert!(a.history.can_undo());
        assert_eq!(a.playhead, s(4.0));

        // And it saves to its own file, cut and all.
        let mut backed_up = HashSet::new();
        a.save(&mut backed_up).unwrap();
        assert!(!a.dirty);
        let on_disk = Project::load(a.path.as_ref().unwrap()).unwrap();
        assert_eq!(on_disk.timeline.clips.len(), 2);
        assert_eq!(on_disk, a.project);
        // What was there before this session's first save is kept beside it.
        // (Backups take the new `.acproj` ending, whatever the project's.)
        assert!(dir.join("Zelda video.backup.acproj").is_file());
        // Closing Mario without saving left Mario's file as it was.
        assert_eq!(std::fs::read_to_string(&b_path).unwrap(), b_on_disk);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn closing_the_only_project_leaves_no_tab_behind() {
        let mut tabs = State::default();
        assert!(tabs.close_active().is_none());
        assert_eq!((tabs.count(), tabs.active()), (1, 0));
    }

    #[test]
    fn every_open_project_saves_to_its_own_file() {
        let dir = folder("save");
        let mut a = saved(&dir, "A", "C:/v/a.mp4");
        let mut b = saved(&dir, "B", "C:/v/b.mp4");
        let c = saved(&dir, "C", "C:/v/c.mp4");
        cut(&mut a, 3.0);
        cut(&mut b, 5.0);
        cut(&mut b, 7.0);
        let c_on_disk = std::fs::read_to_string(c.path.as_ref().unwrap()).unwrap();
        let mut tabs = State::default();
        tabs.park_for_new(a);
        tabs.park_for_new(b);
        tabs.park_for_new(c);
        // A fourth project is on screen; the three put away are written.
        let mut backed_up = HashSet::new();
        assert!(tabs.save_parked(&mut backed_up).is_empty());
        assert!(!tabs.any_dirty());
        let clips = |name: &str| Project::load(&dir.join(format!("{name}.rcproj"))).unwrap().timeline.clips.len();
        assert_eq!((clips("A"), clips("B"), clips("C")), (2, 3, 1));
        // Each file holds its own project, not another tab's.
        assert_eq!(Project::load(&dir.join("A.rcproj")).unwrap().media[0].name, "C:/v/a.mp4");
        assert_eq!(Project::load(&dir.join("B.rcproj")).unwrap().media[0].name, "C:/v/b.mp4");
        // One with no changes isn't written again.
        assert_eq!(std::fs::read_to_string(dir.join("C.rcproj")).unwrap(), c_on_disk);
        assert!(!dir.join("C.backup.rcproj").exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn switching_keeps_the_tabs_in_order_and_each_project_whole() {
        let dir = folder("switch");
        let names = |tabs: &State, live: &Doc| -> Vec<String> {
            (0..tabs.count()).map(|i| tabs.doc(i).unwrap_or(live).project.name.clone()).collect()
        };
        let mut a = saved(&dir, "A", "C:/v/a.mp4");
        cut(&mut a, 3.0);
        let mut tabs = State::default();
        tabs.park_for_new(a);
        tabs.park_for_new(saved(&dir, "B", "C:/v/b.mp4"));
        let mut live = saved(&dir, "C", "C:/v/c.mp4");
        live.playhead = s(9.0);
        assert_eq!(names(&tabs, &live), ["A", "B", "C"]);
        assert_eq!(tabs.find(&dir.join("A.rcproj")), Some(0));
        assert_eq!(tabs.find(&dir.join("C.rcproj")), None);

        // To A and back to C: same order, and each is as it was left.
        let live = tabs.switch(live, 0);
        assert_eq!((live.project.name.as_str(), live.dirty, live.project.timeline.clips.len()), ("A", true, 2));
        assert_eq!(names(&tabs, &live), ["A", "B", "C"]);
        assert_eq!(tabs.find(&dir.join("C.rcproj")), Some(2));
        let live = tabs.switch(live, 2);
        assert_eq!((live.project.name.as_str(), live.playhead), ("C", s(9.0)));
        assert_eq!(names(&tabs, &live), ["A", "B", "C"]);
        assert!(tabs.doc(0).is_some_and(|d| d.dirty && d.history.can_undo()));

        // Closing the middle one shows the tab to its right.
        let live = tabs.switch(live, 1);
        assert_eq!(live.project.name, "B");
        drop(live);
        let live = tabs.close_active().unwrap();
        assert_eq!(names(&tabs, &live), ["A", "C"]);
        assert_eq!(tabs.active(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_clip_copied_in_one_open_project_pastes_into_another() {
        let dir = folder("paste");
        let from = saved(&dir, "From", "C:/v/zelda.mp4");
        let mut to = saved(&dir, "To", "C:/v/mario.mp4");
        // Each project has one file, so file 1 is a different file in each.
        let board = from.project.copy_clips(&[from.project.timeline.clips[0].id]);
        let before = to.project.timeline.clone();
        let ids = to.project.paste_clips(&Clipboard::from_text(&board.to_text()).unwrap(), s(2.0)).unwrap();
        // Mario's own clip is untouched; Zelda sits on the row above it.
        assert_eq!(to.project.timeline.clips, before.clips);
        let pasted = to.project.timeline.connected.iter().find(|c| c.id == ids[0]).unwrap();
        assert_eq!(pasted.lane, 1);
        assert_eq!(to.project.media(pasted.media).unwrap().name, "C:/v/zelda.mp4");
        assert_eq!(to.project.media(to.project.timeline.clips[0].media).unwrap().name, "C:/v/mario.mp4");
        // It plays: from 2 s the picture is Zelda's file (it fills the frame,
        // so it covers Mario) and both are heard; before 2 s it is Mario alone.
        let plan = retrocut_playback::plan(&to.project);
        let shows = |t: f64, file: &str| {
            plan.video_at(s(t)).is_some_and(|v| {
                v.source.as_ref().is_some_and(|src| src.path == Path::new(file)) || v.overlays.iter().any(|o| o.src.path == Path::new(file))
            })
        };
        assert!(shows(3.0, "C:/v/zelda.mp4"), "at 3 s the plan shows {:?}", plan.video_at(s(3.0)));
        assert!(shows(1.0, "C:/v/mario.mp4") && !shows(1.0, "C:/v/zelda.mp4"));
        let heard = |file: &str| plan.audio.iter().any(|a| a.path == Path::new(file) && a.start <= s(3.0) && a.end > s(3.0));
        assert!(heard("C:/v/zelda.mp4") && heard("C:/v/mario.mp4"));
        // Both save on their own, and the pasted clip's file is in the save.
        to.dirty = true;
        to.save(&mut HashSet::new()).unwrap();
        let on_disk = Project::load(&dir.join("To.rcproj")).unwrap();
        assert_eq!(on_disk.media.len(), 2);
        assert_eq!(Project::load(&dir.join("From.rcproj")).unwrap(), from.project);
        std::fs::remove_dir_all(&dir).ok();
    }
}
