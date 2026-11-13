//! AntonCut desktop app (milestone 0): window, pages, library with drag and
//! drop import, format switcher and the magnetic timeline.
//!
//! Milestone 1 adds preview playback with sound (Space to play and pause).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autosave;
mod captions_ui;
mod capture_ui;
mod check_ui;
mod cutting_ui;
mod edit_tools;
mod fonts;
mod home;
mod ideas;
mod inspector_ui;
mod library;
mod look_ui;
mod mcp;
mod motion_ui;
mod pages;
mod prefs_ui;
mod relink;
mod resolve_ui;
mod script_ui;
mod sections;
mod titles_ui;
mod timeline_ui;
mod transitions_ui;
mod updates;
mod settings;
mod sound_ui;
mod takes_ui;
mod theme;
mod tracks;

use eframe::egui::{self, Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::{ClipId, EditError, Format, History, MediaId, MediaItem, Project, Time, Timeline};
use retrocut_media::thumbs;
use retrocut_playback::Player;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Instant;

// Colours live in `theme.rs`; re-exported here so every page can keep
// writing `crate::ACCENT` and friends.
pub(crate) use theme::{ACCENT, BG0, BG1, BG2, CLIP_AUDIO, CLIP_STILL, CLIP_VIDEO, DIM, LINE, PLAYHEAD, TEXT, WAVE};
const STILL_SECS: f64 = 5.0;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Ideas,
    Library,
    Cutting,
    Script,
    Edit,
    Look,
    Motion,
    Sound,
    Captions,
    Check,
    Ship,
}

impl Page {
    const ALL: [(Page, &'static str, &'static str); 12] = [
        (Page::Home, "Home", ""),
        (Page::Ideas, "Ideas", ""),
        (Page::Library, "Library", ""),
        (Page::Cutting, "Cutting Board", ""),
        // In the order a video is made: write and record, clean up the
        // voice (captions and Take Picker), then cut the picture to it.
        (Page::Script, "Script", ""),
        (Page::Captions, "Captions", ""),
        (Page::Edit, "Edit", ""),
        (Page::Look, "Look", ""),
        (Page::Motion, "Motion", ""),
        (Page::Sound, "Sound", ""),
        // Watch it all through before it goes out.
        (Page::Check, "Check", ""),
        (Page::Ship, "Ship", ""),
    ];

    fn icon(self) -> Icon {
        match self {
            Page::Home => Icon::Home,
            Page::Ideas => Icon::Group,
            Page::Library => Icon::Pool,
            Page::Cutting => Icon::Blade,
            Page::Script => Icon::Wave,
            Page::Edit => Icon::Edit,
            Page::Look => Icon::Look,
            Page::Motion => Icon::Motion,
            Page::Sound => Icon::Sound,
            Page::Captions => Icon::Captions,
            Page::Check => Icon::Check,
            Page::Ship => Icon::Ship,
        }
    }
}

type Probed = Result<MediaItem, (PathBuf, String)>;

struct App {
    project: Project,
    history: History<Timeline>,
    path: Option<PathBuf>,
    dirty: bool,
    /// Project files already backed up this session (see `autosave.rs`).
    autosave_backed_up: std::collections::HashSet<PathBuf>,
    page: Page,
    selected: Option<ClipId>,
    lib_selected: Option<MediaId>,
    playhead: Time,
    px_per_sec: f32,
    status: String,
    pending: usize,
    tx: Sender<Probed>,
    rx: Receiver<Probed>,
    started: Instant,
    first_frame_ms: Option<u128>,
    player: Player,
    /// The frame on screen in the viewer.
    texture: Option<egui::TextureHandle>,
    /// Goes up on every timeline change, so the viewer knows to refresh.
    rev: u64,
    /// The (playhead, rev) the viewer last asked a frame for.
    shown: Option<(Time, u64)>,
    /// Dev flags: `--timeline` puts imported files on the timeline,
    /// `--play` starts playback once they are in.
    auto_timeline: bool,
    auto_play: bool,
    /// Media pool panel shown on the Edit page.
    show_pool: bool,
    /// Text typed in the media pool search box.
    lib_filter: String,
    /// Thumbnails along each video file (or one for a still), filled in by
    /// the background worker.
    strips: HashMap<MediaId, Vec<Option<egui::TextureHandle>>>,
    /// Waveform peaks for each file with sound.
    waves: HashMap<MediaId, Vec<f32>>,
    /// Goes up when a different project is loaded, so late results for the
    /// old one are dropped.
    epoch: u64,
    epoch_live: Arc<AtomicU64>,
    asset_tx: Sender<AssetJob>,
    asset_rx: Receiver<Asset>,
    /// Library, backdrop, export and settings state (see `pages.rs`).
    x: pages::State,
    /// Captions state (see `captions_ui.rs`).
    c: captions_ui::State,
    /// Sections and selection ranges (see `sections.rs`).
    s: sections::State,
    /// Transitions browser and selection (see `transitions_ui.rs`).
    t: transitions_ui::State,
    /// Home screen, first-run setup, tour and help (see `home.rs`).
    h: home::State,
    /// Titles tab, selection and inspector (see `titles_ui.rs`).
    ti: titles_ui::State,
    /// The Look page: grades (see `look_ui.rs`).
    lk: look_ui::State,
    /// The Sound page: mixer and clip sound (see `sound_ui.rs`).
    sd: sound_ui::State,
    /// The Motion page (see `motion_ui.rs`).
    mo: motion_ui::State,
    /// Open DaVinci Resolve project (see `resolve_ui.rs`).
    ri: resolve_ui::State,
    /// Active edit tool (Select / Trim / Blade) and edge-drag trim state.
    tool: edit_tools::EditTool,
    trim_drag: Option<edit_tools::TrimDrag>,
    /// J/K/L shuttle speed (-4..=4).
    shuttle: i8,
    /// Mark In / Out points (`I` / `O` / `Alt+X`).
    mark_in: Option<Time>,
    mark_out: Option<Time>,
    /// Script-to-Voice teleprompter & mic recorder (see `edit_tools.rs`).
    vo: edit_tools::VoiceState,
    /// Timeline rows, dragging clips between them, right-click menus (see `tracks.rs`).
    tracks: tracks::State,
    /// Built-in Game & Audio Recorder (see `capture_ui.rs`).
    cap: capture_ui::State,
}

/// Reads a file's details and makes the library entry for it.
pub(crate) fn media_item(path: PathBuf) -> Probed {
    match retrocut_media::probe(&path) {
        Ok(info) => Ok(MediaItem {
            id: 0,
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            duration: Time::from_secs(info.duration.unwrap_or(STILL_SECS)),
            width: info.width,
            height: info.height,
            fps: info.fps,
            has_video: info.has_video,
            has_audio: info.has_audio,
            vfr: info.vfr,
            still: info.still,
            codec: if info.has_video { info.video_codec } else { info.audio_codec },
            path,
        }),
        Err(e) => Err((path, e.to_string())),
    }
}

fn main() -> eframe::Result {
    let started = Instant::now();
    // `retrocut --mcp`: no window, an AI assistant drives the editor instead.
    if std::env::args().any(|a| a == "--mcp") {
        mcp::run();
        return Ok(());
    }
    // Probing every graphics backend costs about 0.4 s at start. DirectX 12 is
    // on every Windows 10/11 PC, so use it unless the user picked another.
    #[cfg(windows)]
    if std::env::var_os("WGPU_BACKEND").is_none() {
        std::env::set_var("WGPU_BACKEND", "dx12");
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("AntonCut")
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size([900.0, 560.0])
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "AntonCut",
        options,
        Box::new(move |cc| {
            captions_ui::install_fonts(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx);
            let (tx, rx) = channel();
            let epoch_live = Arc::new(AtomicU64::new(0));
            let (asset_tx, asset_rx) = asset_worker(cc.egui_ctx.clone(), epoch_live.clone());
            let mut app = App {
                project: Project::default(),
                history: History::default(),
                path: None,
                dirty: false,
                autosave_backed_up: Default::default(),
                page: Page::Edit,
                selected: None,
                lib_selected: None,
                playhead: Time::ZERO,
                px_per_sec: 60.0,
                status: "Drop video, audio or image files anywhere to import them.".into(),
                pending: 0,
                tx,
                rx,
                started,
                first_frame_ms: None,
                player: {
                    let ctx = cc.egui_ctx.clone();
                    Player::new(Arc::new(move || ctx.request_repaint()))
                },
                texture: None,
                rev: 0,
                shown: None,
                auto_timeline: false,
                auto_play: false,
                show_pool: true,
                lib_filter: String::new(),
                strips: HashMap::new(),
                waves: HashMap::new(),
                epoch: 0,
                epoch_live,
                asset_tx,
                asset_rx,
                x: pages::State::new(),
                c: Default::default(),
                s: Default::default(),
                t: Default::default(),
                h: Default::default(),
                ti: Default::default(),
                lk: Default::default(),
                sd: Default::default(),
                mo: Default::default(),
                ri: Default::default(),
                tool: Default::default(),
                trim_drag: None,
                shuttle: 0,
                mark_in: None,
                mark_out: None,
                vo: Default::default(),
                tracks: Default::default(),
                cap: Default::default(),
            };
            app.apply_default_fps();
            app.rescan_library(&cc.egui_ctx);
            // Partial files from an export that never finished (crash or power cut).
            let leftovers = retrocut_playback::export::clean_leftovers();
            if !leftovers.is_empty() {
                app.status = format!("Removed {} unfinished export file(s) from last time.", leftovers.len());
            }
            // `retrocut file.rcproj` or `retrocut clip.mp4 ...`
            let mut args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
            let mut flag = |name: &str| {
                let n = args.len();
                args.retain(|a| a.as_os_str() != name);
                args.len() != n
            };
            app.auto_timeline = flag("--timeline");
            app.auto_play = flag("--play");
            // Dev flags: start on another page.
            app.s.show = flag("--sections");
            app.t.browsing = flag("--transitions");
            app.ti.browsing = flag("--titles");
            let inspect = flag("--inspect");
            for (name, page) in [("--library", Page::Library), ("--ship", Page::Ship), ("--captions", Page::Captions), ("--look", Page::Look), ("--sound", Page::Sound), ("--motion", Page::Motion), ("--ideas", Page::Ideas), ("--cutting", Page::Cutting), ("--script", Page::Script), ("--check", Page::Check)] {
                if flag(name) {
                    app.page = page;
                }
            }
            let setup = flag("--setup");
            let tour = flag("--tour");
            let home = flag("--home");
            let plain = args.is_empty() && app.page == Page::Edit && !app.s.show && !app.t.browsing && !app.ti.browsing;
            match args.first() {
                Some(p) if p.extension().is_some_and(|e| e == "rcproj") => app.open(p.clone()),
                _ => app.import(args, &cc.egui_ctx),
            }
            // Opened with nothing: start at Home, and on first run ask the setup questions.
            if plain || home {
                app.page = Page::Home;
                if !app.x.settings.onboarded {
                    app.h.setup = Some(0);
                }
            }
            if setup {
                app.h.setup = Some(0);
            }
            if tour {
                app.start_tour();
            }
            // Dev flag: open with the first title selected, to see the inspector.
            if inspect {
                app.ti.selected = app.project.timeline.titles.first().map(|t| t.id);
            }
            Ok(Box::new(app))
        }),
    )
}

impl App {
    // ---- project ---------------------------------------------------------

    fn import(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        for path in paths {
            self.pending += 1;
            let (tx, ctx) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                tx.send(media_item(path)).ok();
                ctx.request_repaint();
            });
        }
    }

    fn collect_imports(&mut self) {
        while let Ok(result) = self.rx.try_recv() {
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
                        self.append_media(id);
                    }
                }
                Err((path, why)) => {
                    self.status = format!("Could not import {}: {why}", path.display());
                }
            }
        }
    }

    fn open(&mut self, path: PathBuf) {
        match Project::load(&path) {
            Ok(p) => {
                self.player.pause();
                self.project = p;
                self.reset_assets();
                self.rev += 1;
                self.history.clear();
                self.selected = None;
                self.lib_selected = None;
                self.playhead = Time::ZERO;
                self.dirty = false;
                self.status = format!("Opened {}", path.display());
                self.remember(&path);
                self.path = Some(path);
            }
            Err(e) => self.status = format!("Could not open {}: {e}", path.display()),
        }
    }

    fn save(&mut self, save_as: bool) {
        let path = match (&self.path, save_as) {
            (Some(p), false) => Some(p.clone()),
            _ => rfd::FileDialog::new()
                .add_filter("AntonCut project", &["rcproj"])
                .set_file_name(format!("{}.rcproj", self.project.name))
                .save_file(),
        };
        let Some(path) = path else { return };
        if let Some(stem) = path.file_stem() {
            self.project.name = stem.to_string_lossy().into_owned();
        }
        match self.project.save(&path) {
            Ok(()) => {
                self.status = format!("Saved {}", path.display());
                self.remember(&path);
                self.path = Some(path);
                self.dirty = false;
            }
            Err(e) => self.status = format!("Save failed: {e}"),
        }
    }

    // ---- edits -----------------------------------------------------------

    /// Run an edit. If it works it becomes one undo step; if not, the
    /// timeline is untouched and the reason shows in the status bar.
    fn edit<R>(&mut self, what: &str, f: impl FnOnce(&mut Timeline) -> Result<R, EditError>) -> Option<R> {
        self.stop_playback();
        let before = self.project.timeline.clone();
        match f(&mut self.project.timeline) {
            Ok(r) => {
                self.history.record(before);
                self.rev += 1;
                self.dirty = true;
                self.status = what.to_string();
                Some(r)
            }
            Err(e) => {
                self.project.timeline = before;
                self.status = format!("{what}: {e}");
                None
            }
        }
    }

    fn media_len(m: &MediaItem) -> Time {
        // A still can be stretched as long as you like.
        if m.still { Time::from_secs(24.0 * 3600.0) } else { m.duration }
    }

    fn append_media(&mut self, id: MediaId) {
        self.insert_media_at(id, usize::MAX);
    }

    fn insert_media_at(&mut self, id: MediaId, index: usize) {
        let Some(m) = self.project.media(id).cloned() else { return };
        // The first clip sets the frame rate, unless the user has picked one
        // before. After that it never changes on its own.
        let mut matched = None;
        if self.project.timeline.clips.is_empty() && self.x.settings.fps.is_none() && m.has_video && !m.still && m.fps > 1.0 {
            let (label, n, d) = Format::nearest_rate(m.fps);
            if self.project.format().rate_label() != label {
                self.project.set_fps(n, d);
                matched = Some(label);
            }
        }
        let new = self.edit("Added to timeline", |t| {
            t.insert(index, m.id, &m.name, Time::ZERO, m.duration, Self::media_len(&m))
        });
        if new.is_some() {
            self.selected = new;
            if let Some(label) = matched {
                self.status = format!("Added to timeline. Frame rate set to {label} fps to match the footage");
            }
        }
    }

    fn connect_media(&mut self, id: MediaId) {
        let lane = self.project.media(id).map_or(-1, |m| if m.has_video { 1 } else { -1 });
        self.connect_media_at(id, self.playhead, lane);
    }

    fn connect_media_at(&mut self, id: MediaId, at: Time, lane: i32) {
        let Some(m) = self.project.media(id).cloned() else { return };
        if self.project.timeline.clips.is_empty() {
            self.insert_media_at(id, usize::MAX);
            return;
        }
        let spans = self.project.timeline.spans();
        let clamped = at.max(Time::ZERO);
        let Some(span) = spans.iter().find(|s| clamped < s.end).or_else(|| spans.last()) else {
            self.status = "Put a clip on the main timeline first.".into();
            return;
        };
        let offset = if clamped >= span.start { clamped - span.start } else { Time::ZERO };
        let safe_lane = if m.has_video { lane.max(1) } else { lane.min(-1) };
        let new = self.edit("Connected clip on timeline", |t| {
            t.connect(span.id, offset, m.id, &m.name, Time::ZERO, m.duration, safe_lane)
        });
        if new.is_some() {
            self.selected = new;
        }
    }

    /// What dropping `m` on the main track at `at` would do (see
    /// `tracks::main_drop`), with the free track above worked out.
    pub(crate) fn main_drop_at(&self, at: Time, m: &MediaItem) -> tracks::MainDrop {
        let tl = &self.project.timeline;
        let under = tl.span_at(at).and_then(|s| tl.clips.get(s.index)).and_then(|c| self.project.media(c.media)).map(|u| u.has_video);
        let taken: Vec<(i32, f64, f64)> = tl
            .connected
            .iter()
            .filter(|c| c.lane > 0)
            .filter_map(|c| tl.connected_start(c).map(|s| (c.lane, s.secs(), (s + c.duration).secs())))
            .collect();
        let lane = tracks::free_lane(&taken, at.secs(), (at + m.duration).secs());
        tracks::main_drop(m.has_video, m.has_audio, under, lane)
    }

    /// Lay a file over the main-track clip at `at`, on `lane` above it, and
    /// say so: the clip underneath keeps playing, sound and all.
    pub(crate) fn cover_with(&mut self, id: MediaId, at: Time, lane: i32) {
        let tl = &self.project.timeline;
        let under = tl.span_at(at).and_then(|s| tl.clips.get(s.index)).map(|c| c.name.clone());
        let name = self.project.media(id).map(|m| m.name.clone()).unwrap_or_default();
        self.connect_media_at(id, at, lane);
        if let Some(under) = under {
            self.status = format!("Put \"{name}\" over \"{under}\". Its sound keeps playing underneath.");
        }
    }

    fn delete_selected(&mut self) {
        let range = self.selection();
        if range.len() > 1 {
            self.selected = None;
            self.edit(&format!("Deleted {} clips", range.len()), |t| {
                range.iter().try_for_each(|id| t.remove_keep_unlinked(*id).map(|_| ()))
            });
            self.playhead = self.playhead.min(self.project.timeline.duration());
            return;
        }
        let Some(id) = self.selected.take() else { return };
        self.edit("Deleted clip", |t| {
            t.remove_keep_unlinked(id).map(|_| ()).or_else(|_| t.remove_connected(id).map(|_| ()))
        });
        self.playhead = self.playhead.min(self.project.timeline.duration());
    }

    pub(crate) fn detach_audio_to_lane(&mut self, id: ClipId, lane: i32) {
        let Some((media, name, source_in, duration)) = self
            .project
            .timeline
            .clip(id)
            .map(|c| (c.media, c.name.clone(), c.source_in, c.duration))
        else {
            return;
        };
        if !self.project.media(media).is_some_and(|m| m.has_audio) {
            return;
        }
        let target_lane = lane.min(-1);
        let new = self.edit("Detached audio", |t| {
            let i = t.index_of(id)?;
            t.clips[i].audio_detached = true;
            t.clips[i].sound.mute = true;
            t.connect(id, Time::ZERO, media, &format!("{name} (Audio)"), source_in, duration, target_lane)
        });
        if new.is_some() {
            self.selected = new;
        }
    }

    pub(crate) fn delete_storyline_audio(&mut self, id: ClipId) {
        self.edit("Deleted clip audio (A1)", |t| {
            let i = t.index_of(id)?;
            t.clips[i].audio_detached = true;
            t.clips[i].sound.mute = true;
            Ok(())
        });
    }

    fn split(&mut self) {
        let at = self.playhead;
        if let Some((_, right)) = self.edit("Split at playhead", |t| t.split_at(at)) {
            self.selected = Some(right);
        }
    }

    fn nudge(&mut self, by: isize) {
        let Some(id) = self.selected else { return };
        let Ok(i) = self.project.timeline.index_of(id) else { return };
        let to = i.saturating_add_signed(by);
        self.edit("Moved clip", |t| t.move_clip(id, to));
    }

    fn undo(&mut self) {
        self.stop_playback();
        if self.history.undo(&mut self.project.timeline) {
            self.rev += 1;
            self.status = "Undo".into();
            self.dirty = true;
            self.selected = None;
        }
    }

    fn redo(&mut self) {
        self.stop_playback();
        if self.history.redo(&mut self.project.timeline) {
            self.rev += 1;
            self.status = "Redo".into();
            self.dirty = true;
            self.selected = None;
        }
    }

    fn pick_files(&mut self, ctx: &egui::Context) {
        if let Some(files) = rfd::FileDialog::new().pick_files() {
            self.import(files, ctx);
        }
    }

    // ---- thumbnails and waveforms ----------------------------------------

    /// Ask the background worker for a file's thumbnails and waveform.
    fn queue_assets(&self, id: MediaId) {
        let Some(m) = self.project.media(id) else { return };
        self.asset_tx
            .send(AssetJob {
                epoch: self.epoch,
                id,
                path: m.path.clone(),
                still: m.still,
                has_video: m.has_video,
                has_audio: m.has_audio,
                secs: m.duration.secs(),
                size: (m.width, m.height),
            })
            .ok();
    }

    /// A different project was loaded: drop the old pictures and make new ones.
    fn reset_assets(&mut self) {
        self.epoch += 1;
        self.epoch_live.store(self.epoch, Relaxed);
        self.strips.clear();
        self.waves.clear();
        for m in &self.project.media {
            self.queue_assets(m.id);
        }
    }

    fn collect_assets(&mut self, ctx: &egui::Context) {
        while let Ok(asset) = self.asset_rx.try_recv() {
            match asset {
                Asset::Thumb { epoch, id, index, count, size, rgba } if epoch == self.epoch => {
                    let image = egui::ColorImage::from_rgba_premultiplied([size.0 as usize, size.1 as usize], &rgba);
                    let tex = ctx.load_texture(format!("thumb-{id}-{index}"), image, egui::TextureOptions::LINEAR);
                    let strip = self.strips.entry(id).or_insert_with(|| vec![None; count]);
                    if let Some(slot) = strip.get_mut(index) {
                        *slot = Some(tex);
                    }
                }
                Asset::Wave { epoch, id, peaks } if epoch == self.epoch => {
                    self.waves.insert(id, peaks);
                }
                _ => {} // for a project that is no longer open
            }
        }
    }

    // ---- playback --------------------------------------------------------

    fn new_project(&mut self) {
        self.player.pause();
        self.project = Project::default();
        self.apply_default_fps();
        self.reset_assets();
        self.history.clear();
        self.path = None;
        self.x.forget_file();
        self.dirty = false;
        self.selected = None;
        self.lib_selected = None;
        self.playhead = Time::ZERO;
        self.rev += 1;
        self.status = "New project".into();
    }

    /// Pause, leaving the playhead where playback had got to.
    fn stop_playback(&mut self) {
        if let Some(at) = self.player.pause() {
            self.playhead = at;
        }
    }

    /// The plan for the viewer: with the grades, unless the Look page's
    /// before / after is showing the original.
    fn view_plan(&self) -> retrocut_playback::Plan {
        let mut plan = retrocut_playback::plan(&self.project);
        if self.lk.compare {
            for seg in &mut plan.video {
                if let Some(s) = &mut seg.source {
                    s.grade = None;
                }
                if let Some(b) = &mut seg.blend {
                    b.to.grade = None;
                }
            }
        }
        plan
    }

    fn toggle_play(&mut self) {
        if self.player.is_playing() {
            self.stop_playback();
            return;
        }
        let plan = self.view_plan();
        if plan.duration <= Time::ZERO {
            self.status = "Nothing to play yet.".into();
            return;
        }
        if self.playhead >= plan.duration {
            self.playhead = Time::ZERO;
        }
        self.player.play(plan, self.playhead);
    }

    /// Move the playhead by hand. This pauses, so dragging scrubs.
    fn seek(&mut self, to: Time) {
        self.stop_playback();
        self.playhead = to;
    }

    /// Once per UI frame: follow playback, or refresh the paused frame, and
    /// put any new frame on screen.
    fn tick(&mut self, ctx: &egui::Context) {
        if self.auto_play && self.pending == 0 && !self.project.timeline.clips.is_empty() {
            self.auto_play = false;
            self.toggle_play();
        }
        if self.player.is_playing() {
            self.playhead = self.player.position();
            if self.player.ended() {
                self.player.pause();
                self.playhead = self.project.timeline.duration();
            }
            ctx.request_repaint();
        } else if self.shown != Some((self.playhead, self.rev)) {
            self.shown = Some((self.playhead, self.rev));
            let plan = self.view_plan();
            self.player.show(&plan, self.playhead);
        }
        self.collect_assets(ctx);
        self.collect_transition_previews(ctx);
        self.settle_title_edits(ctx);
        self.settle_look_edits(ctx);
        self.settle_sound_edits(ctx);
        self.settle_motion_edits(ctx);
        self.background(ctx);
        if let Some(frame) = self.player.poll() {
            if frame.is_blank() {
                self.texture = None;
            } else {
                let image = egui::ColorImage::from_rgba_premultiplied(
                    [frame.width as usize, frame.height as usize],
                    &frame.rgba,
                );
                // Small (retro) sources are scaled up with sharp pixels.
                let options = if frame.width < 640 { egui::TextureOptions::NEAREST } else { egui::TextureOptions::LINEAR };
                match &mut self.texture {
                    Some(tex) => tex.set(image, options),
                    None => self.texture = Some(ctx.load_texture("viewer", image, options)),
                }
            }
        }
    }

    // ---- input -----------------------------------------------------------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() || self.h.setup.is_some() {
            return;
        }
        let (del, split, undo, redo, save, save_as, open, left, right, home, end) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.key_pressed(Key::B),
                cmd && !i.modifiers.shift && i.key_pressed(Key::Z),
                cmd && (i.key_pressed(Key::Y) || (i.modifiers.shift && i.key_pressed(Key::Z))),
                cmd && !i.modifiers.shift && i.key_pressed(Key::S),
                cmd && i.modifiers.shift && i.key_pressed(Key::S),
                cmd && i.key_pressed(Key::O),
                i.modifiers.alt && i.key_pressed(Key::ArrowLeft),
                i.modifiers.alt && i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
            )
        });
        if ctx.input(|i| i.key_pressed(Key::Space)) {
            self.toggle_play();
        }
        if ctx.input(|i| i.key_pressed(Key::F9)) {
            self.toggle_game_recording();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Comma)) {
            self.h.prefs = true;
        }
        if self.page == Page::Look && ctx.input(|i| i.key_pressed(Key::Backslash)) {
            self.lk.compare = !self.lk.compare;
            self.rev += 1;
        }
        let (group, link, fit, transition) = ctx.input(|i| {
            let m = i.modifiers;
            (
                !m.command && !m.alt && i.key_pressed(Key::G),
                m.command && m.alt && i.key_pressed(Key::L),
                m.shift && !m.command && i.key_pressed(Key::Z),
                m.command && !m.shift && i.key_pressed(Key::T),
            )
        });
        if transition {
            self.add_default_transition();
        }
        if group {
            self.group_selection();
        }
        if link {
            self.toggle_link();
        }
        if fit {
            self.zoom_to_fit();
        }
        if del && !self.delete_selected_title() && !self.delete_selected_transition() {
            self.delete_selected();
        }
        if split {
            self.split();
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if save {
            self.save(false);
        }
        if save_as {
            self.save(true);
        }
        if open {
            self.open_dialog();
        }
        if left {
            self.nudge(-1);
        }
        if right {
            self.nudge(1);
        }
        if home {
            self.seek(Time::ZERO);
        }
        if end {
            self.seek(self.project.timeline.duration());
        }
        // DaVinci Resolve compatible shortcuts: A/T tools, J/K/L shuttle, I/O marks, M marker,
        // Ctrl+Shift+[/] ripple trim, Shift+V select at playhead, Alt+Y select forward, Arrow stepping.
        let (tool_a, tool_t, key_j, key_k, key_l, key_i, key_o, clear_io, key_m, trim_s, trim_e, sel_v, sel_y, step_l, step_r, step_fl, step_fr) = ctx.input(|i| {
            let m = i.modifiers;
            let bare = !m.command && !m.alt && !m.shift;
            (
                bare && i.key_pressed(Key::A),
                bare && i.key_pressed(Key::T),
                bare && i.key_pressed(Key::J),
                bare && i.key_pressed(Key::K),
                bare && i.key_pressed(Key::L),
                bare && i.key_pressed(Key::I),
                bare && i.key_pressed(Key::O),
                m.alt && !m.command && i.key_pressed(Key::X),
                bare && i.key_pressed(Key::M),
                m.command && m.shift && i.key_pressed(Key::OpenBracket),
                m.command && m.shift && i.key_pressed(Key::CloseBracket),
                m.shift && !m.command && !m.alt && i.key_pressed(Key::V),
                m.alt && !m.command && i.key_pressed(Key::Y),
                bare && i.key_pressed(Key::ArrowLeft),
                bare && i.key_pressed(Key::ArrowRight),
                m.shift && !m.command && !m.alt && i.key_pressed(Key::ArrowLeft),
                m.shift && !m.command && !m.alt && i.key_pressed(Key::ArrowRight),
            )
        });
        if tool_a {
            self.tool = edit_tools::EditTool::Select;
            self.status = "Selection mode (A)".into();
        }
        if tool_t {
            self.tool = edit_tools::EditTool::Trim;
            self.status = "Trim Edit mode (T) â€” drag edges to Ripple, cuts to Roll, Alt+drag to Slip, Shift+Alt+drag to Slide".into();
        }
        if key_k {
            self.shuttle = 0;
            self.stop_playback();
        } else if key_l {
            self.shuttle = if self.shuttle <= 0 { 1 } else { (self.shuttle * 2).min(4) };
            if !self.player.is_playing() {
                self.toggle_play();
            }
            self.status = format!("Shuttle {}x", self.shuttle);
        } else if key_j {
            self.shuttle = if self.shuttle >= 0 { -1 } else { (self.shuttle * 2).max(-4) };
            self.stop_playback();
            self.step_frames((self.shuttle as i64) * 2);
            self.status = format!("Shuttle {}x", self.shuttle);
        }
        if key_i {
            self.mark_in = Some(self.playhead);
            self.status = format!("Marked In at {}", self.playhead.timecode());
        }
        if key_o {
            self.mark_out = Some(self.playhead);
            self.status = format!("Marked Out at {}", self.playhead.timecode());
        }
        if clear_io {
            self.mark_in = None;
            self.mark_out = None;
            self.status = "Cleared In/Out marks".into();
        }
        if key_m {
            self.add_marker_at_playhead();
        }
        if trim_s {
            self.ripple_trim_to_playhead(true);
        }
        if trim_e {
            self.ripple_trim_to_playhead(false);
        }
        if sel_v {
            self.select_at_playhead();
        }
        if sel_y {
            self.select_forward();
        }
        if step_l {
            self.step_frames(-1);
        }
        if step_r {
            self.step_frames(1);
        }
        if step_fl {
            self.step_frames(-30);
        }
        if step_fr {
            self.step_frames(30);
        }
    }

    fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("AntonCut project", &["rcproj"]).pick_file() {
            self.open(p);
        }
    }

    // ---- panels ----------------------------------------------------------

    fn file_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.menu_button("File", |ui| {
            if ui.button("New project").clicked() {
                self.new_project();
                ui.close_menu();
            }
            if ui.button("Openâ€¦   Ctrl+O").clicked() {
                ui.close_menu();
                self.open_dialog();
            }
            ui.menu_button("Open recent", |ui| {
                if self.x.settings.recent.is_empty() {
                    ui.weak("No projects saved yet");
                }
                for path in self.x.settings.recent.clone() {
                    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if ui.button(name).on_hover_text(path.display().to_string()).clicked() {
                        ui.close_menu();
                        self.open(path);
                    }
                }
            });
            if ui.button("Open DaVinci Resolve projectâ€¦").on_hover_text("Open a timeline from your Resolve projects (read-only)").clicked() {
                ui.close_menu();
                self.open_resolve_dialog();
            }
            if ui.button("Save   Ctrl+S").clicked() {
                ui.close_menu();
                self.save(false);
            }
            if ui.button("Save asâ€¦   Ctrl+Shift+S").clicked() {
                ui.close_menu();
                self.save(true);
            }
            ui.separator();
            if ui.button("Import mediaâ€¦").clicked() {
                ui.close_menu();
                self.pick_files(ctx);
            }
            if ui.button("Import timeline (FCPXML / OTIO / EDL)â€¦").clicked() {
                ui.close_menu();
                self.import_timeline_dialog(ctx);
            }
            if ui.button("Export timeline (FCPXML / OTIO / EDL)â€¦").clicked() {
                ui.close_menu();
                self.export_timeline_dialog();
            }
            if ui.button("Find missing files").on_hover_text("Search this PC for footage that was moved, and link it back").clicked() {
                ui.close_menu();
                self.start_relink(ctx);
            }
        });
        ui.menu_button("Edit", |ui| {
            if ui.add_enabled(self.history.can_undo(), egui::Button::new("Undo   Ctrl+Z")).clicked() {
                self.undo();
                ui.close_menu();
            }
            if ui.add_enabled(self.history.can_redo(), egui::Button::new("Redo   Ctrl+Y")).clicked() {
                self.redo();
                ui.close_menu();
            }
            ui.separator();
            if ui.add_enabled(self.selected.is_some(), egui::Button::new("Delete the selected clip   Del")).clicked() {
                self.delete_selected();
                ui.close_menu();
            }
            if ui.button("Add a cross dissolve   Ctrl+T").clicked() {
                self.add_default_transition();
                ui.close_menu();
            }
            if ui.button("Add a marker   M").on_hover_text("A marker is also a YouTube chapter").clicked() {
                self.add_marker_at_playhead();
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Add a video track").on_hover_text("One more empty row above the main track, until the project is closed").clicked() {
                self.add_track(true);
                ui.close_menu();
            }
            if ui.button("Add an audio track").on_hover_text("One more empty row below the main audio, until the project is closed").clicked() {
                self.add_track(false);
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Preferencesâ€¦   Ctrl+,").clicked() {
                self.h.prefs = true;
                ui.close_menu();
            }
        });
        ui.menu_button("View", |ui| {
            // Panels on the Edit page.
            if ui.checkbox(&mut self.show_pool, "Media Pool").clicked() {
                ui.close_menu();
            }
            if ui.checkbox(&mut self.s.show, "Sections").clicked() {
                ui.close_menu();
            }
        });
        ui.menu_button("Go", |ui| {
            for (page, name, _) in Page::ALL {
                if ui.selectable_label(self.page == page, name).clicked() {
                    self.page = page;
                    ui.close_menu();
                }
            }
        });
    }

    /// Thin bar across the top: panel toggle and menus on the left, the
    /// project name in the middle, the output format on the right.
    fn top_bar(&mut self, ctx: &egui::Context) {
        let frame = egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(6, 3));
        egui::TopBottomPanel::top("top").frame(frame).show(ctx, |ui| {
            let bar = ui.max_rect();
            ui.horizontal(|ui| {
                self.file_menu(ui, ctx);
                self.help_menu(ui);
                ui.separator();
                let rec = self.cap.session.is_some();
                let label = if rec {
                    let secs = self.cap.started.map(|s| s.elapsed().as_secs()).unwrap_or(0);
                    format!("■ Stop ({:02}:{:02})", secs / 60, secs % 60)
                } else {
                    "● Record (F9)".to_string()
                };
                let btn = egui::Button::new(
                    egui::RichText::new(label)
                        .size(12.0)
                        .color(if rec { Color32::WHITE } else { Color32::from_rgb(245, 110, 105) }),
                )
                .fill(if rec { Color32::from_rgb(185, 42, 42) } else { BG2 });
                if ui.add(btn).on_hover_text("Start / stop low-lag GPU game & mic recording (F9)").clicked() {
                    self.toggle_game_recording();
                }
                if ui
                    .selectable_label(self.cap.open, egui::RichText::new("⚙").size(12.0))
                    .on_hover_text("Game & Audio Recorder settings")
                    .clicked()
                {
                    self.cap.open = !self.cap.open;
                }
                let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let current = self.project.format().name.clone();
                    egui::ComboBox::from_id_salt("format").selected_text(current).width(130.0).show_ui(ui, |ui| {
                        for (i, f) in self.project.formats.iter().enumerate() {
                            let label = format!("{}   {}Ã—{}", f.name, f.width, f.height);
                            ui.selectable_value(&mut self.project.active_format, i, label);
                        }
                    });
                    ui.label(egui::RichText::new("Format").color(DIM));
                    ui.separator();
                    self.fps_menu(ui);
                    ui.separator();
                    self.backdrop_menu(ui);
                });
                self.h.areas.insert("format", right.response.rect);
            });
            ui.painter().text(
                bar.center(),
                Align2::CENTER_CENTER,
                format!("{}{}", self.project.name, if self.dirty { "  â€¢  edited" } else { "" }),
                FontId::proportional(12.5),
                TEXT,
            );
        });
    }

    /// Page switcher along the bottom, centred, with the status on the left.
    fn bottom_bar(&mut self, ctx: &egui::Context) {
        let pages = egui::TopBottomPanel::bottom("pages").exact_height(46.0).frame(egui::Frame::new().fill(BG2)).show(ctx, |ui| {
            let bar = ui.max_rect();
            // Wide enough for "Cutting Board", narrower when the window is small
            // so every tab stays on screen.
            let tab = (bar.width() / Page::ALL.len() as f32).min(96.0);
            let x0 = bar.center().x - tab * Page::ALL.len() as f32 / 2.0;
            let p = ui.painter().clone();
            p.line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0_f32, LINE));
            let status = if self.pending > 0 { format!("Importing {}â€¦", self.pending) } else { self.status.clone() };
            p.with_clip_rect(Rect::from_min_max(bar.min, Pos2::new(x0 - 12.0, bar.max.y))).text(
                bar.left_center() + Vec2::new(12.0, 0.0),
                Align2::LEFT_CENTER,
                status,
                FontId::proportional(11.5),
                DIM,
            );
            if let Some(ms) = self.first_frame_ms {
                p.text(
                    bar.right_center() - Vec2::new(12.0, 0.0),
                    Align2::RIGHT_CENTER,
                    format!("AntonCut  Â·  started in {ms} ms"),
                    FontId::proportional(11.0),
                    Color32::from_gray(90),
                );
            }
            for (i, (page, name, _)) in Page::ALL.into_iter().enumerate() {
                let rect = Rect::from_min_size(Pos2::new(x0 + i as f32 * tab, bar.top()), Vec2::new(tab, bar.height()));
                let resp = ui.interact(rect, ui.id().with(("page", i)), Sense::click());
                let on = self.page == page;
                let colour = if on { Color32::WHITE } else if resp.hovered() { TEXT } else { DIM };
                if on {
                    // A faint accent wash under a solid accent bar, so the
                    // current page reads at a glance.
                    let tile = rect.shrink2(Vec2::new(3.0, 0.0));
                    p.rect_filled(tile, 0.0, ACCENT.linear_multiply(0.10));
                    p.rect_filled(Rect::from_min_size(tile.min, Vec2::new(tile.width(), 2.5)), 0.0, ACCENT);
                } else if resp.hovered() {
                    p.rect_filled(rect.shrink2(Vec2::new(3.0, 0.0)), 0.0, theme::HOVER);
                }
                let icon = Rect::from_center_size(rect.center() - Vec2::new(0.0, 7.0), Vec2::splat(14.0));
                paint_icon(&p, page.icon(), icon, if on { ACCENT } else { colour });
                p.text(rect.center() + Vec2::new(0.0, 12.0), Align2::CENTER_CENTER, name, FontId::proportional(10.5), colour);
                if resp.clicked() {
                    self.page = page;
                }
            }
        });
        self.h.areas.insert("pages", pages.response.rect);
    }

    /// Media pool: a searchable grid of everything imported.
    fn media_pool(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let head = strip(ui, crate::theme::HEADER_H, BG2);
        crate::theme::panel_title(ui.painter(), head, "Media Pool");
        let import = Rect::from_min_size(Pos2::new(head.right() - 30.0, head.top() + 2.0), Vec2::new(26.0, 22.0));
        if icon_at(ui, import, "import", Icon::Import, "Import media", true, false) {
            self.pick_files(ctx);
        }
        self.missing_bar(ui, ctx);
        let (mut append, mut select) = (None, None);
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.lib_filter).hint_text("Search").desired_width(f32::INFINITY));
            ui.add_space(4.0);
            if self.project.media.is_empty() {
                ui.label(egui::RichText::new("Drop files anywhere to import.\nDouble-click a clip to add it to the timeline.").color(DIM));
            }
            let filter = self.lib_filter.to_lowercase();
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    for m in self.project.media.iter().filter(|m| m.name.to_lowercase().contains(&filter)) {
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(124.0, 92.0), Sense::click_and_drag());
                        if resp.drag_started() {
                            resp.dnd_set_drag_payload(tracks::MediaDrag(m.id));
                        }
                        if resp.dragged() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                        }
                        let p = ui.painter();
                        let thumb = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 70.0));
                        let (tint, icon) = if m.still {
                            (CLIP_STILL, Icon::Picture)
                        } else if m.has_video {
                            (CLIP_VIDEO, Icon::Film)
                        } else {
                            (CLIP_AUDIO, Icon::Wave)
                        };
                        p.rect_filled(thumb, 3.0, tint.linear_multiply(0.22));
                        let poster = self.strips.get(&m.id).and_then(|s| s.iter().flatten().next());
                        if let Some(tex) = poster {
                            paint_cover(p, tex, thumb.shrink(1.0));
                        } else if let (false, Some(peaks)) = (m.has_video, self.waves.get(&m.id)) {
                            // The whole file's waveform across the tile.
                            let body = thumb.shrink2(Vec2::new(6.0, 10.0));
                            let pps = body.width() / (m.duration.secs() as f32).max(0.01);
                            paint_wave(p, body, body, peaks, 0.0, pps, tint.linear_multiply(1.5));
                        } else {
                            paint_icon(p, icon, Rect::from_center_size(thumb.center(), Vec2::splat(26.0)), tint.linear_multiply(1.3));
                        }
                        let on = self.lib_selected == Some(m.id);
                        let edge = if on { Stroke::new(2.0_f32, ACCENT) } else if resp.hovered() { Stroke::new(1.0_f32, Color32::from_gray(120)) } else { Stroke::new(1.0_f32, LINE) };
                        p.rect_stroke(thumb, 3.0, edge, StrokeKind::Inside);
                        p.rect_filled(
                            Rect::from_min_max(thumb.right_bottom() - Vec2::new(57.0, 18.0), thumb.right_bottom() - Vec2::new(2.0, 2.0)),
                            2.0,
                            Color32::from_black_alpha(165),
                        );
                        p.text(thumb.right_bottom() - Vec2::new(5.0, 4.0), Align2::RIGHT_BOTTOM, m.duration.timecode(), FontId::monospace(10.0), Color32::WHITE);
                        if self.x.is_missing(m.id) {
                            p.rect_filled(thumb, 3.0, Color32::from_rgba_unmultiplied(110, 18, 18, 215));
                            p.text(thumb.center(), Align2::CENTER_CENTER, "MISSING", FontId::proportional(12.0), Color32::WHITE);
                        }
                        if m.vfr {
                            p.text(thumb.left_top() + Vec2::new(5.0, 4.0), Align2::LEFT_TOP, "VFR", FontId::proportional(9.5), Color32::from_rgb(255, 200, 80));
                        }
                        p.with_clip_rect(rect).text(
                            Pos2::new(rect.left() + 2.0, thumb.bottom() + 4.0),
                            Align2::LEFT_TOP,
                            &m.name,
                            FontId::proportional(11.0),
                            if on { Color32::WHITE } else { TEXT },
                        );
                        if resp.clicked() {
                            select = Some(m.id);
                        }
                        if resp.double_clicked() {
                            append = Some(m.id);
                        }
                        let mut tip = m.path.display().to_string();
                        if m.has_video {
                            tip += &format!("\n{}Ã—{}", m.width, m.height);
                            if !m.still {
                                tip += &format!("  {:.2} fps{}", m.fps, if m.vfr { " (variable)" } else { "" });
                            }
                        }
                        resp.on_hover_text(format!("{tip}\n{}", m.codec));
                    }
                });
            });
        });
        if let Some(id) = select {
            self.lib_selected = Some(id);
        }
        if let Some(id) = append {
            self.append_media(id);
        }
    }

    /// Viewer: a title strip, the picture, and transport controls under it.
    fn viewer(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let f = self.project.format().clone();
        let tl = &self.project.timeline;
        let under = tl.span_at(self.playhead).and_then(|s| tl.clip(s.id)).map(|c| c.name.clone());

        let head = strip(ui, 24.0, BG1);
        let p = ui.painter().clone();
        p.text(head.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, under.unwrap_or_else(|| "Timeline".into()), FontId::proportional(11.5), TEXT);
        p.text(
            head.right_center() - Vec2::new(10.0, 0.0),
            Align2::RIGHT_CENTER,
            format!("{}  Â·  {}Ã—{}{}", f.name, f.width, f.height, if self.player.has_audio() { "" } else { "  Â·  no sound device" }),
            FontId::proportional(11.0),
            DIM,
        );

        let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), (ui.available_height() - 36.0).max(40.0)), Sense::hover());
        p.rect_filled(area, 0.0, BG0);
        let avail = area.shrink(10.0);
        let (w, h) = if avail.width() / avail.height() > f.aspect() {
            (avail.height() * f.aspect(), avail.height())
        } else {
            (avail.width(), avail.width() / f.aspect())
        };
        let canvas = Rect::from_center_size(avail.center(), Vec2::new(w, h));
        p.rect_filled(canvas, 0.0, Color32::BLACK);
        let backdrop = self.x.backdrop_texture();
        if let Some(tex) = backdrop {
            paint_cover(&p, tex, canvas);
        }
        self.lk.picture = None;
        match &self.texture {
            Some(tex) => {
                // Fit the frame inside the canvas, keeping its shape.
                let size = tex.size_vec2();
                let scale = (canvas.width() / size.x).min(canvas.height() / size.y);
                let rect = Rect::from_center_size(canvas.center(), size * scale);
                self.lk.picture = Some(rect);
                p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None if backdrop.is_some() && !self.project.timeline.clips.is_empty() => {}
            None => {
                let text = if self.project.timeline.clips.is_empty() { "Add a clip to the timeline" } else { "No picture here" };
                p.text(canvas.center(), Align2::CENTER_CENTER, text, FontId::proportional(16.0), Color32::from_gray(110));
            }
        }
        self.mo.canvas = Some(canvas);
        match self.page {
            Page::Look => self.mask_on_canvas(ui),
            Page::Motion => self.motion_on_canvas(ui),
            _ => self.titles_on_canvas(ui, canvas),
        }
        self.draw_captions(&p, canvas);

        let bar = strip(ui, 36.0, BG1);
        p.text(bar.left_center() + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, self.playhead.timecode(), FontId::monospace(14.0), Color32::WHITE);
        p.text(
            bar.right_center() - Vec2::new(12.0, 0.0),
            Align2::RIGHT_CENTER,
            self.project.timeline.duration().timecode(),
            FontId::monospace(12.0),
            DIM,
        );
        let button = |i: f32| Rect::from_center_size(bar.center() + Vec2::new(i * 34.0, 0.0), Vec2::new(30.0, 26.0));
        if icon_at(ui, button(-1.0), "start", Icon::ToStart, "Go to start (Home)", true, false) {
            self.seek(Time::ZERO);
        }
        let playing = self.player.is_playing();
        if icon_at(ui, button(0.0), "play", if playing { Icon::Pause } else { Icon::Play }, "Play / pause (Space)", true, playing) {
            self.toggle_play();
        }
        if icon_at(ui, button(1.0), "end", Icon::ToEnd, "Go to end (End)", true, false) {
            self.seek(self.project.timeline.duration());
        }
    }

}

impl eframe::App for App {
    fn on_exit(&mut self) {
        // Never leave ffmpeg writing a half file after the window closes.
        self.x.stop_export();
        // Nothing is lost on closing: the last changes are written now.
        self.save_now();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.first_frame_ms.is_none() {
            self.first_frame_ms = Some(self.started.elapsed().as_millis());
        }
        self.collect_imports();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            if self.page == Page::Home {
                // Footage dropped on Home: open the project it belongs to, or start one.
                match dropped.iter().find(|p| p.extension().is_some_and(|e| e == "rcproj")) {
                    Some(p) => self.open(p.clone()),
                    None => {
                        if self.path.is_some() || !self.project.media.is_empty() {
                            self.new_project();
                        }
                        let f = self.preferred_format();
                        if let Some(i) = self.project.formats.iter().position(|x| x.name == f) {
                            self.project.active_format = i;
                        }
                    }
                }
                self.page = Page::Edit;
            }
            self.import(dropped.into_iter().filter(|p| !p.extension().is_some_and(|e| e == "rcproj")).collect(), ctx);
        }
        self.shortcuts(ctx);
        self.tick(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{}{} â€” AntonCut",
            self.project.name,
            if self.dirty { " â€¢" } else { "" }
        )));

        self.top_bar(ctx);
        self.bottom_bar(ctx);
        self.resolve_windows(ctx);
        self.capture_windows(ctx);
        let flat = |fill: Color32| egui::Frame::new().fill(fill);
        match self.page {
            Page::Edit => {
                if self.show_pool {
                    let pool = egui::SidePanel::left("pool")
                        .frame(flat(BG1))
                        .default_width(290.0)
                        .width_range(160.0..=560.0)
                        .show(ctx, |ui| {
                            self.left_tabs(ui);
                            if self.t.browsing {
                                self.transitions_browser(ui);
                            } else if self.ti.browsing {
                                self.titles_browser(ui);
                            } else {
                                self.media_pool(ui, ctx);
                            }
                        });
                    self.h.areas.insert("pool", pool.response.rect);
                }
                if self.ti.selected.is_some() {
                    egui::SidePanel::right("inspector")
                        .frame(flat(BG1))
                        .default_width(300.0)
                        .width_range(240.0..=460.0)
                        .show(ctx, |ui| self.title_inspector(ui));
                } else if self.selected.is_some() {
                    egui::SidePanel::right("clip-inspector")
                        .frame(flat(BG1))
                        .default_width(340.0)
                        .width_range(300.0..=500.0)
                        .show(ctx, |ui| self.clip_inspector(ui));
                }
                if self.s.show {
                    egui::SidePanel::right("sections")
                        .frame(flat(BG1))
                        .default_width(250.0)
                        .width_range(180.0..=420.0)
                        .show(ctx, |ui| self.sections_panel(ui));
                }
                let timeline = egui::TopBottomPanel::bottom("timeline")
                    .frame(flat(BG0))
                    .resizable(true)
                    .default_height(300.0)
                    .min_height(220.0)
                    .show(ctx, |ui| self.timeline(ui));
                let viewer = egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| self.viewer(ui));
                self.h.areas.insert("timeline", timeline.response.rect);
                self.h.areas.insert("viewer", viewer.response.rect);
            }
            Page::Look => {
                egui::SidePanel::right("look")
                    .frame(flat(BG1))
                    .default_width(360.0)
                    .width_range(330.0..=520.0)
                    .show(ctx, |ui| self.look_inspector(ui));
                egui::TopBottomPanel::bottom("timeline")
                    .frame(flat(BG0))
                    .resizable(true)
                    .default_height(240.0)
                    .min_height(180.0)
                    .show(ctx, |ui| self.timeline(ui));
                egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| self.viewer(ui));
            }
            Page::Motion => {
                egui::SidePanel::right("motion")
                    .frame(flat(BG1))
                    .default_width(340.0)
                    .width_range(300.0..=500.0)
                    .show(ctx, |ui| self.motion_inspector(ui));
                egui::TopBottomPanel::bottom("timeline")
                    .frame(flat(BG0))
                    .resizable(true)
                    .default_height(240.0)
                    .min_height(180.0)
                    .show(ctx, |ui| self.timeline(ui));
                egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| self.viewer(ui));
            }
            Page::Sound => {
                egui::SidePanel::left("mixer")
                    .frame(flat(BG1))
                    .default_width(420.0)
                    .width_range(260.0..=700.0)
                    .show(ctx, |ui| self.mixer_panel(ui));
                egui::SidePanel::right("clip-sound")
                    .frame(flat(BG1))
                    .default_width(330.0)
                    .width_range(280.0..=480.0)
                    .show(ctx, |ui| self.sound_inspector(ui));
                egui::TopBottomPanel::bottom("timeline")
                    .frame(flat(BG0))
                    .resizable(true)
                    .default_height(260.0)
                    .min_height(180.0)
                    .show(ctx, |ui| self.timeline(ui));
                egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| self.viewer(ui));
            }
            Page::Home => self.home_page(ctx),
            Page::Ideas => self.ideas_page(ctx),
            Page::Library => self.library_page(ctx),
            Page::Cutting => self.cutting_page(ctx),
            Page::Script => self.script_page(ctx),
            Page::Captions => self.captions_page(ctx),
            Page::Check => self.check_page(ctx),
            Page::Ship => {
                egui::CentralPanel::default().frame(flat(BG1)).show(ctx, |ui| self.ship_page(ui, ctx));
            }
        }

        self.help_windows(ctx);
        self.autosave(ctx);
        self.setup_window(ctx);
        self.tour_overlay(ctx);

        // A hint while files are dragged over the window.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.screen_rect();
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(170));
            p.text(screen.center(), Align2::CENTER_CENTER, "Drop to import", FontId::proportional(32.0), Color32::WHITE);
        }
    }
}

// ---- drawing helpers -----------------------------------------------------

/// A full-width strip of fixed height with a line under it. Returns its
/// rectangle so the caller can place text and buttons in it.
fn strip(ui: &mut egui::Ui, height: f32, fill: Color32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, fill);
    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0_f32, LINE));
    rect
}

/// AntonCut's own icons, drawn from simple shapes so they stay sharp at any
/// size and need no image files.
#[derive(Clone, Copy)]
enum Icon {
    Pool,
    Play,
    Pause,
    ToStart,
    ToEnd,
    Blade,
    Trash,
    Left,
    Right,
    Undo,
    Redo,
    Append,
    Connect,
    Import,
    Minus,
    Plus,
    Edit,
    Look,
    Motion,
    Sound,
    Captions,
    Ship,
    Film,
    Wave,
    Picture,
    Link,
    Group,
    Transition,
    Home,
    Check,
}

fn paint_icon(p: &egui::Painter, icon: Icon, r: Rect, c: Color32) {
    let s = Stroke::new(1.5_f32, c);
    let at = |x: f32, y: f32| Pos2::new(r.left() + r.width() * x, r.top() + r.height() * y);
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([at(a.0, a.1), at(b.0, b.1)], s);
    };
    let poly = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::convex_polygon(pts.iter().map(|q| at(q.0, q.1)).collect(), c, Stroke::NONE));
    };
    let fill = |x0: f32, y0: f32, x1: f32, y1: f32| {
        p.rect_filled(Rect::from_min_max(at(x0, y0), at(x1, y1)), 1.0, c);
    };
    let frame = |x0: f32, y0: f32, x1: f32, y1: f32| {
        p.rect_stroke(Rect::from_min_max(at(x0, y0), at(x1, y1)), 1.5, s, StrokeKind::Inside);
    };
    // A curved arrow; `flip` mirrors it for redo.
    let curve = |flip: bool| {
        let fx = |x: f32| if flip { 1.0 - x } else { x };
        let pts: Vec<Pos2> = (0..=10)
            .map(|i| {
                let a = std::f32::consts::PI * (1.0 - i as f32 / 10.0 * 1.2);
                at(fx(0.55 + 0.36 * a.cos()), 0.62 - 0.36 * a.sin())
            })
            .collect();
        p.add(egui::Shape::line(pts, s));
        poly(&[(fx(0.0), 0.36), (fx(0.42), 0.44), (fx(0.14), 0.8)]);
    };
    match icon {
        Icon::Pool => {
            fill(0.04, 0.04, 0.44, 0.44);
            fill(0.56, 0.04, 0.96, 0.44);
            fill(0.04, 0.56, 0.44, 0.96);
            fill(0.56, 0.56, 0.96, 0.96);
        }
        Icon::Play => poly(&[(0.2, 0.06), (0.92, 0.5), (0.2, 0.94)]),
        Icon::Pause => {
            fill(0.16, 0.08, 0.42, 0.92);
            fill(0.58, 0.08, 0.84, 0.92);
        }
        Icon::ToStart => {
            fill(0.06, 0.12, 0.2, 0.88);
            poly(&[(0.94, 0.12), (0.28, 0.5), (0.94, 0.88)]);
        }
        Icon::ToEnd => {
            fill(0.8, 0.12, 0.94, 0.88);
            poly(&[(0.06, 0.12), (0.72, 0.5), (0.06, 0.88)]);
        }
        Icon::Blade => {
            line((0.5, 0.0), (0.5, 1.0));
            poly(&[(0.02, 0.28), (0.36, 0.5), (0.02, 0.72)]);
            poly(&[(0.98, 0.28), (0.64, 0.5), (0.98, 0.72)]);
        }
        Icon::Trash => {
            frame(0.2, 0.3, 0.8, 1.0);
            line((0.08, 0.2), (0.92, 0.2));
            line((0.36, 0.05), (0.64, 0.05));
        }
        Icon::Left => poly(&[(0.76, 0.1), (0.2, 0.5), (0.76, 0.9)]),
        Icon::Right => poly(&[(0.24, 0.1), (0.8, 0.5), (0.24, 0.9)]),
        Icon::Undo => curve(false),
        Icon::Redo => curve(true),
        Icon::Append => {
            fill(0.02, 0.3, 0.52, 0.7);
            line((0.78, 0.28), (0.78, 0.72));
            line((0.58, 0.5), (0.98, 0.5));
        }
        Icon::Connect => {
            fill(0.02, 0.62, 0.98, 0.94);
            fill(0.28, 0.08, 0.78, 0.38);
            line((0.32, 0.38), (0.32, 0.62));
        }
        Icon::Import => {
            line((0.5, 0.04), (0.5, 0.5));
            poly(&[(0.24, 0.38), (0.76, 0.38), (0.5, 0.72)]);
            line((0.08, 0.94), (0.92, 0.94));
        }
        Icon::Minus => line((0.15, 0.5), (0.85, 0.5)),
        Icon::Plus => {
            line((0.15, 0.5), (0.85, 0.5));
            line((0.5, 0.15), (0.5, 0.85));
        }
        Icon::Edit => {
            fill(0.04, 0.1, 0.7, 0.32);
            fill(0.3, 0.4, 0.96, 0.62);
            fill(0.04, 0.7, 0.5, 0.92);
        }
        Icon::Look => {
            p.circle_stroke(r.center(), r.width() * 0.44, s);
            p.circle_filled(r.center(), r.width() * 0.16, c);
        }
        Icon::Motion => poly(&[(0.5, 0.02), (0.98, 0.5), (0.5, 0.98), (0.02, 0.5)]),
        Icon::Sound => {
            fill(0.06, 0.42, 0.24, 0.94);
            fill(0.31, 0.08, 0.49, 0.94);
            fill(0.56, 0.3, 0.74, 0.94);
            fill(0.81, 0.58, 0.98, 0.94);
        }
        Icon::Captions => {
            frame(0.0, 0.14, 1.0, 0.86);
            line((0.2, 0.42), (0.8, 0.42));
            line((0.2, 0.62), (0.58, 0.62));
        }
        Icon::Ship => {
            line((0.5, 0.66), (0.5, 0.2));
            poly(&[(0.24, 0.34), (0.76, 0.34), (0.5, 0.0)]);
            line((0.08, 0.94), (0.92, 0.94));
        }
        Icon::Film => {
            frame(0.02, 0.14, 0.98, 0.86);
            poly(&[(0.38, 0.32), (0.7, 0.5), (0.38, 0.68)]);
        }
        Icon::Wave => {
            for (i, h) in [0.3, 0.7, 1.0, 0.5, 0.85, 0.4, 0.2].into_iter().enumerate() {
                let x = 0.04 + i as f32 * 0.14;
                fill(x, 0.5 - h * 0.45, x + 0.08, 0.5 + h * 0.45);
            }
        }
        Icon::Link => {
            // Two chain links.
            p.rect_stroke(Rect::from_min_max(at(0.0, 0.25), at(0.6, 0.75)), r.height() * 0.25, s, StrokeKind::Inside);
            p.rect_stroke(Rect::from_min_max(at(0.4, 0.25), at(1.0, 0.75)), r.height() * 0.25, s, StrokeKind::Inside);
        }
        Icon::Home => {
            poly(&[(0.5, 0.02), (0.98, 0.46), (0.02, 0.46)]);
            fill(0.16, 0.46, 0.84, 0.98);
        }
        Icon::Transition => {
            // Two clips meeting under a crossing.
            fill(0.0, 0.3, 0.4, 0.7);
            fill(0.6, 0.3, 1.0, 0.7);
            line((0.25, 0.05), (0.75, 0.95));
            line((0.25, 0.95), (0.75, 0.05));
        }
        Icon::Group => {
            // A bracket over three clips.
            line((0.02, 0.1), (0.98, 0.1));
            line((0.02, 0.1), (0.02, 0.3));
            line((0.98, 0.1), (0.98, 0.3));
            fill(0.02, 0.45, 0.3, 0.9);
            fill(0.36, 0.45, 0.64, 0.9);
            fill(0.7, 0.45, 0.98, 0.9);
        }
        Icon::Check => {
            // A tick.
            line((0.06, 0.52), (0.38, 0.84));
            line((0.38, 0.84), (0.94, 0.16));
        }
        Icon::Picture => {
            frame(0.02, 0.12, 0.98, 0.88);
            poly(&[(0.14, 0.76), (0.42, 0.4), (0.7, 0.76)]);
            p.circle_filled(at(0.72, 0.36), r.width() * 0.07, c);
        }
    }
}

/// An icon button drawn at a rectangle the caller chose. Returns true when
/// clicked. `on` lights it up in the accent colour.
fn icon_at(ui: &egui::Ui, rect: Rect, id: impl std::hash::Hash, icon: Icon, tip: &str, enabled: bool, on: bool) -> bool {
    let resp = ui.interact(rect, ui.id().with(id), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let radius = theme::RADIUS_SMALL;
    if enabled && resp.is_pointer_button_down_on() {
        p.rect_filled(rect, radius, theme::PRESS);
    } else if enabled && resp.hovered() {
        p.rect_filled(rect, radius, theme::HOVER);
    }
    if resp.has_focus() {
        p.rect_stroke(rect, radius, Stroke::new(1.0_f32, theme::FOCUS), StrokeKind::Inside);
    }
    let colour = if !enabled {
        theme::ICON_OFF
    } else if on {
        ACCENT
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        theme::ICON
    };
    let side = (rect.width().min(rect.height()) - 8.0).max(8.0);
    paint_icon(p, icon, Rect::from_center_size(rect.center(), Vec2::splat(side)), colour);
    let clicked = resp.clicked();
    resp.on_hover_text(tip);
    enabled && clicked
}

/// An icon button placed by the normal layout, toolbar height.
fn icon_btn(ui: &mut egui::Ui, icon: Icon, tip: &str, enabled: bool, on: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(theme::TOOL_H + 2.0, theme::TOOL_H), Sense::hover());
    icon_at(ui, rect, tip, icon, tip, enabled, on)
}

/// A flat text button the same height and style as `icon_btn`, so a toolbar
/// mixing words and icons lines up. `on` fills it with the accent.
fn tool_text(ui: &mut egui::Ui, label: &str, on: bool) -> egui::Response {
    let font = FontId::proportional(theme::FONT_BODY);
    let width = ui.painter().layout_no_wrap(label.into(), font.clone(), TEXT).size().x;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width + 2.0 * theme::TOOL_PAD, theme::TOOL_H), Sense::click());
    let p = ui.painter();
    let radius = theme::RADIUS_SMALL;
    if on {
        p.rect_filled(rect, radius, ACCENT.linear_multiply(0.45));
        p.rect_stroke(rect, radius, Stroke::new(1.0_f32, ACCENT.linear_multiply(0.8)), StrokeKind::Inside);
    } else if resp.is_pointer_button_down_on() {
        p.rect_filled(rect, radius, theme::PRESS);
    } else if resp.hovered() {
        p.rect_filled(rect, radius, theme::HOVER);
    }
    if resp.has_focus() {
        p.rect_stroke(rect, radius, Stroke::new(1.0_f32, theme::FOCUS), StrokeKind::Inside);
    }
    let colour = if on || resp.hovered() { Color32::WHITE } else { theme::ICON };
    p.text(rect.center(), Align2::CENTER_CENTER, label, font, colour);
    resp
}

/// A short vertical rule between groups of toolbar buttons.
fn tool_gap(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(13.0, theme::TOOL_H), Sense::hover());
    let x = rect.center().x.round() + 0.5;
    ui.painter().line_segment([Pos2::new(x, rect.top() + 5.0), Pos2::new(x, rect.bottom() - 5.0)], Stroke::new(1.0_f32, LINE));
}

// ---- thumbnails and waveforms --------------------------------------------

/// Thumbnails made per video file, spread evenly along its length.
const THUMBS: usize = 12;
const THUMB_HEIGHT: u32 = 54;

struct AssetJob {
    epoch: u64,
    id: MediaId,
    path: PathBuf,
    still: bool,
    has_video: bool,
    has_audio: bool,
    secs: f64,
    size: (u32, u32),
}

enum Asset {
    Thumb { epoch: u64, id: MediaId, index: usize, count: usize, size: (u32, u32), rgba: Vec<u8> },
    Wave { epoch: u64, id: MediaId, peaks: Vec<f32> },
}

/// One background thread that makes thumbnails and waveforms, a file at a
/// time, so importing a folder never starts dozens of ffmpeg processes.
/// Work for a project that has since been closed is skipped.
fn asset_worker(ctx: egui::Context, live: Arc<AtomicU64>) -> (Sender<AssetJob>, Receiver<Asset>) {
    let (job_tx, job_rx) = channel::<AssetJob>();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for job in job_rx {
            let stale = || live.load(Relaxed) != job.epoch;
            let count = if job.still { 1 } else { THUMBS };
            let size = thumbs::thumb_size(job.size.0, job.size.1, THUMB_HEIGHT);
            let thumb = |index: usize| {
                let at = (index as f64 + 0.5) / count as f64 * job.secs;
                if let Some(rgba) = thumbs::thumbnail(&job.path, job.still, at, size) {
                    tx.send(Asset::Thumb { epoch: job.epoch, id: job.id, index, count, size, rgba }).ok();
                    ctx.request_repaint();
                }
            };
            // First picture, then the waveform, then the rest of the strip,
            // so something useful shows up quickly.
            if job.has_video && !stale() {
                thumb(0);
            }
            if job.has_audio && !stale() {
                if let Some(peaks) = thumbs::waveform(&job.path) {
                    tx.send(Asset::Wave { epoch: job.epoch, id: job.id, peaks }).ok();
                    ctx.request_repaint();
                }
            }
            if job.has_video {
                for index in 1..count {
                    if stale() {
                        break;
                    }
                    thumb(index);
                }
            }
        }
    });
    (job_tx, rx)
}

/// The part of a timeline clip under its title band.
fn clip_body(lane: Rect) -> Rect {
    let r = lane.shrink2(Vec2::new(0.5, 2.0));
    Rect::from_min_max(Pos2::new(r.left() + 2.0, r.top() + 15.0), r.max - Vec2::new(2.0, 2.0))
}

/// Tiles thumbnails along a video clip, each showing the source moment under
/// it. Only the part inside `view` is drawn.
fn paint_filmstrip(
    p: &egui::Painter,
    body: Rect,
    view: Rect,
    strip: &[Option<egui::TextureHandle>],
    source_in: f64,
    media_secs: f64,
    pps: f32,
) {
    let Some(first) = strip.iter().flatten().next() else { return };
    let visible = body.intersect(view);
    if visible.width() <= 0.0 || body.height() < 6.0 {
        return;
    }
    let size = first.size_vec2();
    let w = (body.height() * size.x / size.y).max(8.0);
    let p = p.with_clip_rect(visible);
    let mut x = body.left() + ((visible.left() - body.left()) / w).floor().max(0.0) * w;
    while x < visible.right() {
        let t = source_in + ((x + w * 0.5 - body.left()) / pps) as f64;
        let i = if media_secs > 0.0 { (t / media_secs * strip.len() as f64) as usize } else { 0 };
        let tex = strip[i.min(strip.len() - 1)].as_ref().unwrap_or(first);
        let rect = Rect::from_min_size(Pos2::new(x, body.top()), Vec2::new(w, body.height()));
        p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        x += w;
    }
}

/// Draws a waveform one pixel column at a time. Levels are shown on a
/// square-root scale so quiet speech is still visible.
fn paint_wave(p: &egui::Painter, body: Rect, view: Rect, peaks: &[f32], source_in: f64, pps: f32, colour: Color32) {
    let visible = body.intersect(view);
    if visible.width() <= 0.0 || body.height() < 4.0 {
        return;
    }
    let rate = thumbs::WAVE_RATE as f64;
    let (mid, half) = (body.center().y, body.height() * 0.5);
    let per_px = (rate / pps as f64).max(1.0);
    let mut x = visible.left().floor();
    while x < visible.right() {
        let a = (source_in + ((x - body.left()) / pps) as f64) * rate;
        let (a, b) = (a.max(0.0) as usize, ((a + per_px).max(0.0) as usize).min(peaks.len()));
        if a < b {
            let peak = peaks[a..b].iter().fold(0f32, |m, v| m.max(*v));
            let h = (peak.sqrt() * half).max(0.5);
            p.line_segment([Pos2::new(x + 0.5, mid - h), Pos2::new(x + 0.5, mid + h)], Stroke::new(1.0_f32, colour));
        }
        x += 1.0;
    }
}

/// Draws a texture so it fills `rect`, cropping the edges that don't fit.
fn paint_cover(p: &egui::Painter, tex: &egui::TextureHandle, rect: Rect) {
    let size = tex.size_vec2();
    let (ta, ra) = (size.x / size.y, rect.width() / rect.height());
    let uv = if ta > ra {
        let w = ra / ta;
        Rect::from_min_max(Pos2::new(0.5 - w / 2.0, 0.0), Pos2::new(0.5 + w / 2.0, 1.0))
    } else {
        let h = ta / ra;
        Rect::from_min_max(Pos2::new(0.0, 0.5 - h / 2.0), Pos2::new(1.0, 0.5 + h / 2.0))
    };
    p.image(tex.id(), rect, uv, Color32::WHITE);
}
