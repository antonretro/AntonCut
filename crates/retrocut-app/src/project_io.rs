//! Start-up, the files given on the command line, importing, opening and saving a project.
//! Moved out of main.rs (refactor, Nov 20); nothing changed.

use crate::*;

impl App {
    /// What a real start does on top of `new`: the user's settings, the
    /// sound device, the splash, and tidying up after the last run.
    pub(crate) fn start_up(&mut self, ctx: &egui::Context, started: Instant) {
        self.windowless = false;
        self.started = started;
        self.x.settings = settings::Settings::load();
        self.player = Player::new({
            let ctx = ctx.clone();
            Arc::new(move || ctx.request_repaint())
        });
        // The drop hint is there from the start; it isn't news.
        self.toast.seen = self.status.clone();
        autosave::learn_local_offset();
        self.apply_default_fps();
        self.rescan_library(ctx);
        // Partial files from an export that never finished (crash or power cut).
        let leftovers = retrocut_playback::export::clean_leftovers();
        if !leftovers.is_empty() {
            self.status = format!("Removed {} unfinished export file(s) from last time.", leftovers.len());
        }
        std::thread::spawn(|| {
            let _ = retrocut_media::cache::compact_cache(retrocut_media::cache::DEFAULT_CACHE_CAP_BYTES);
        });
    }

    /// The command line: project files or footage to open, and the dev
    /// flags that start on another page or window.
    pub(crate) fn apply_args(&mut self, mut args: Vec<PathBuf>, ctx: &egui::Context) {
        // `retrocut file.rcproj` or `retrocut clip.mp4 ...`
        let mut flag = |name: &str| {
            let n = args.len();
            args.retain(|a| a.as_os_str() != name);
            args.len() != n
        };
        self.auto_timeline = flag("--timeline");
        self.auto_play = flag("--play");
        // Dev flags: start on another page.
        self.s.show = flag("--sections");
        self.t.browsing = flag("--transitions");
        self.ti.browsing = flag("--titles");
        let inspect = flag("--inspect");
        let select_first = flag("--select-first");
        let colour_tab = flag("--colour-tab");
        let effects_tab = flag("--effects-tab");
        let voice_editor = flag("--voice-editor");
        let footage_picker = flag("--footage-picker");
        let focus_first = flag("--focus-first");
        let prompter = flag("--prompter");
        // Dev flags: open the command search, the History or the
        // Versions window at start, to picture them.
        if flag("--commands") {
            // A typo on purpose, to show it still finds Export.
            self.cmds.show_pinned("exprot");
        }
        self.history_open = flag("--history");
        if flag("--sponsors") {
            self.open_sponsors();
        }
        if flag("--thumbnail") {
            self.open_thumbnail();
        }
        self.versions_open = flag("--versions");
        for (name, page) in [("--library", Page::Library), ("--ship", Page::Ship), ("--captions", Page::Captions), ("--look", Page::Look), ("--sound", Page::Sound), ("--motion", Page::Motion), ("--ideas", Page::Ideas), ("--cutting", Page::Cutting), ("--script", Page::Script), ("--check", Page::Check)] {
            if flag(name) {
                self.page = page;
            }
        }
        let track_pick = flag("--track-pick");
        let setup = flag("--setup");
        let tour = flag("--tour");
        let home = flag("--home");
        let plain = args.is_empty() && self.page == Page::Edit && !self.s.show && !self.t.browsing && !self.ti.browsing;
        match args.first() {
            // Several project files: each opens in its own tab.
            Some(p) if is_project_file(p) => {
                for p in args.iter().filter(|p| is_project_file(p)) {
                    self.open(p.clone());
                }
            }
            _ => self.import(args, &ctx),
        }
        // Opened with nothing after a crash: back where it was.
        let recovered = if plain && !home {
            self.recover_after_crash()
        } else {
            // Opened with a file: that is what was asked for. An old note
            // from a crash would only reopen the wrong thing later.
            self.forget_crash_notes();
            false
        };
        // Opened with nothing: start at Home, and on first run ask the setup questions.
        if (plain && !recovered) || home {
            self.page = Page::Home;
            if !self.x.settings.onboarded {
                self.h.setup = Some(0);
            }
        }
        if setup {
            self.h.setup = Some(0);
        }
        // Dev flag: wait for a click on a point to track in the first clip.
        if track_pick {
            if let Some(id) = self.project.timeline.clips.first().map(|c| c.id) {
                self.page = Page::Edit;
                self.start_track_pick(id);
            }
        }
        if tour {
            self.start_tour();
        }
        // Dev flag: open with the first title selected, to see the inspector.
        if inspect {
            self.ti.selected = self.project.timeline.titles.first().map(|t| t.id);
        }
        // Dev flag: open with the first storyline clip selected, to see
        // the Inspector on a clip.
        if select_first {
            self.selected = self.project.timeline.clips.first().map(|c| c.id);
        }
        // Dev flag: open the Voice Editor on the first recording with words.
        if voice_editor {
            self.open_voice_editor(None);
        }
        // Dev flag: open the first section on its own (focus mode).
        if focus_first {
            if let Some(gid) = self.project.timeline.groups.first().map(|g| g.id) {
                self.s.focus = Some(gid);
                self.s.view_width = 960.0;
                self.jump_to_group(gid, true);
            }
        }
        // Dev flag: open the footage picker on the first clip with video.
        if footage_picker {
            let ids: Vec<ClipId> = self.project.timeline.connected.iter().map(|c| c.id).chain(self.project.timeline.clips.iter().map(|c| c.id)).collect();
            if let Some(id) = ids.into_iter().find(|id| self.clip_footage(*id).is_some_and(|f| self.project.media(f.0).is_some_and(|m| m.has_video && !m.still))) {
                self.open_footage_picker(&ctx, id);
            }
        }
        // Dev flag: open the Prompter on the project's script.
        if prompter {
            self.open_prompter();
        }
        // Dev flag: start the Inspector on a video clip's Colour tab.
        if colour_tab {
            inspector_ui::remember_tab(&ctx, inspector_ui::Kind::VideoClip, inspector_ui::Tab::Colour);
        }
        if effects_tab {
            inspector_ui::remember_tab(&ctx, inspector_ui::Kind::VideoClip, inspector_ui::Tab::Effects);
        }
    }
}

impl App {
    // ---- project ---------------------------------------------------------

    pub(crate) fn import(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let mut expanded = Vec::new();
        for path in paths {
            if path.is_dir() {
                if let Ok(entries) = std::fs::read_dir(&path) {
                    let mut sub: Vec<PathBuf> = entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            p.is_file()
                                && p.extension()
                                    .and_then(|e| e.to_str())
                                    .map(|e| {
                                        matches!(
                                            e.to_ascii_lowercase().as_str(),
                                            "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v"
                                                | "mp3" | "wav" | "flac" | "m4a" | "ogg" | "aac"
                                                | "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
                                        )
                                    })
                                    .unwrap_or(false)
                        })
                        .collect();
                    sub.sort();
                    expanded.extend(sub);
                }
            } else {
                expanded.push(path);
            }
        }
        for path in expanded {
            self.pending += 1;
            let n = self.import_given;
            self.import_given += 1;
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                tx.send((n, media_item(path))).ok();
                ctx.request_repaint();
            });
        }
    }

    pub(crate) fn collect_imports(&mut self) {
        while let Ok((n, result)) = self.rx.try_recv() {
            self.import_waiting.insert(n, result);
        }
        while let Some(result) = self.import_waiting.remove(&self.import_next) {
            self.import_next += 1;
            self.pending = self.pending.saturating_sub(1);
            match result {
                Ok(item) => {
                    let name = item.name.clone();
                    let known = self.project.media.len();
                    let id = self.project.add_media(item);
                    if self.project.media.len() > known {
                        self.queue_assets(id);
                    }
                    self.lib_selected = Some(id);
                    self.dirty = true;
                    self.status = format!("Imported {name}");
                    if self.auto_timeline {
                        if let Some(m) = self.project.media(id).cloned() {
                            if !m.has_video && !self.project.timeline.clips.is_empty() {
                                self.connect_media_at(id, self.playhead, -1);
                            } else {
                                self.append_media(id);
                            }
                        } else {
                            self.append_media(id);
                        }
                    }
                }
                Err((path, why)) => {
                    self.status = format!("Could not import {}: {why}", path.display());
                }
            }
            if self.pending == 0 {
                self.auto_timeline = false;
            }
        }
    }

    /// Open a project file. The project on screen stays open in a tab of
    /// its own; one that is already open is shown, not opened twice.
    pub(crate) fn open(&mut self, path: PathBuf) {
        if let Some(tab) = self.tabs.find(&path) {
            self.switch_tab(tab);
            return;
        }
        if self.open_elsewhere(&path) {
            return;
        }
        // An old `.rcproj` already copied to `.acproj` when it was first
        // opened: its later edits went to the copy, so open the copy while it
        // is the newer of the two.
        let path = {
            let copy = path.with_extension("acproj");
            let changed = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rcproj")) && copy.is_file() && changed(&copy) >= changed(&path) {
                copy
            } else {
                path
            }
        };
        match Project::load(&path) {
            Ok(p) => {
                let mut open_path = path;
                let mut upgraded = false;
                if open_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rcproj")) {
                    let ac_path = open_path.with_extension("acproj");
                    if !ac_path.exists() && p.save(&ac_path).is_ok() {
                        open_path = ac_path;
                        upgraded = true;
                    }
                }
                if let Some(tab) = self.tabs.find(&open_path) {
                    self.switch_tab(tab);
                    return;
                }
                self.player.pause();
                // Opening the file that is on screen reads it again in place.
                if self.path.as_ref() != Some(&open_path) {
                    self.make_room();
                }
                self.project = p;
                self.reset_assets();
                self.rev += 1;
                self.history.clear();
                self.selected = None;
                self.lib_selected = None;
                self.tracks.multi.clear();
                self.version_since = None;
                self.playhead = Time::ZERO;
                self.dirty = false;
                self.saved_at = None;
                self.status = if upgraded {
                    format!("Upgraded and opened {}", open_path.display())
                } else if self.tabs.count() > 1 {
                    format!("Opened {} in a new tab", open_path.display())
                } else {
                    format!("Opened {}", open_path.display())
                };
                self.remember(&open_path);
                self.path = Some(open_path);
                // Back where you were: zoom, scroll and playhead.
                self.restore_view();
            }
            Err(e) => self.status = format!("Could not open {}: {e}", path.display()),
        }
    }

    /// Hide both side panels, or bring them back.
    pub(crate) fn toggle_focus_layout(&mut self) {
        let focused = !self.show_pool && !self.show_inspector;
        self.show_pool = focused;
        self.show_inspector = focused;
        self.status = if focused { "Side panels back (Tab hides them)".into() } else { "Focus layout: Tab brings the side panels back".into() };
    }

    pub(crate) fn save(&mut self, save_as: bool) {
        let path = match (&self.path, save_as) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new()
                .add_filter("AntonCut project", &["acproj"])
                .set_file_name(format!("{}.acproj", self.project.name))
                .save_file(),
        };
        let Some(path) = path else { return };
        if let Some(stem) = path.file_stem() {
            self.project.name = stem.to_string_lossy().into_owned();
        }
        if self.path.as_ref() == Some(&path) {
            self.keep_outside_version();
        }
        match self.project.save(&path) {
            Ok(()) => {
                self.status = format!("Saved {}", path.display());
                self.remember(&path);
                self.path = Some(path);
                self.dirty = false;
                self.saved_at = Some(Instant::now());
            }
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    // ---- edits -----------------------------------------------------------
}
