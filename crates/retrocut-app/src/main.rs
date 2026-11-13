//! AntonCut desktop app (milestone 0): window, pages, library with drag and
//! drop import, format switcher and the magnetic timeline.
//!
//! Milestone 1 adds preview playback with sound (Space to play and pause).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autosave;
mod captions_ui;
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
mod relink;
mod resolve_ui;
mod script_ui;
mod sections;
mod titles_ui;
mod transitions_ui;
mod updates;
mod settings;
mod sound_ui;
mod takes_ui;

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

// AntonCut's palette: neutral dark greys, an orange accent, a red playhead.
const ACCENT: Color32 = Color32::from_rgb(255, 122, 26);
const PLAYHEAD: Color32 = Color32::from_rgb(235, 64, 58);
const BG0: Color32 = Color32::from_rgb(15, 15, 17); // viewer and timeline
const BG1: Color32 = Color32::from_rgb(27, 27, 31); // panels
const BG2: Color32 = Color32::from_rgb(37, 37, 42); // bars and headers
const LINE: Color32 = Color32::from_rgb(52, 52, 58);
const TEXT: Color32 = Color32::from_rgb(205, 205, 210);
const DIM: Color32 = Color32::from_rgb(128, 128, 136);
const CLIP_VIDEO: Color32 = Color32::from_rgb(58, 108, 172);
const CLIP_AUDIO: Color32 = Color32::from_rgb(48, 136, 92);
const CLIP_STILL: Color32 = Color32::from_rgb(138, 92, 176);
const WAVE: Color32 = Color32::from_rgb(150, 232, 186); // waveform on audio clips
const STILL_SECS: f64 = 5.0;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Ideas,
    Library,
    Script,
    Edit,
    Look,
    Motion,
    Sound,
    Captions,
    Ship,
}

impl Page {
    const ALL: [(Page, &'static str, &'static str); 10] = [
        (Page::Home, "Home", ""),
        (Page::Ideas, "Ideas", ""),
        (Page::Library, "Library", ""),
        // In the order a video is made: write and record, clean up the
        // voice (captions and Take Picker), then cut the picture to it.
        (Page::Script, "Script", ""),
        (Page::Captions, "Captions", ""),
        (Page::Edit, "Edit", ""),
        (Page::Look, "Look", ""),
        (Page::Motion, "Motion", ""),
        (Page::Sound, "Sound", ""),
        (Page::Ship, "Ship", ""),
    ];

    fn icon(self) -> Icon {
        match self {
            Page::Home => Icon::Home,
            Page::Ideas => Icon::Group,
            Page::Library => Icon::Pool,
            Page::Script => Icon::Wave,
            Page::Edit => Icon::Edit,
            Page::Look => Icon::Look,
            Page::Motion => Icon::Motion,
            Page::Sound => Icon::Sound,
            Page::Captions => Icon::Captions,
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
            style(&cc.egui_ctx);
            captions_ui::install_fonts(&cc.egui_ctx);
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
            for (name, page) in [("--library", Page::Library), ("--ship", Page::Ship), ("--captions", Page::Captions), ("--look", Page::Look), ("--sound", Page::Sound), ("--motion", Page::Motion)] {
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

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG1;
    v.window_fill = BG2;
    v.extreme_bg_color = BG0;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.linear_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.hyperlink_color = ACCENT;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.inactive.bg_fill = Color32::from_rgb(48, 48, 54);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(48, 48, 54);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(62, 62, 70);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(72, 72, 80);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(6.0, 4.0);
        s.spacing.button_padding = Vec2::new(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        use egui::{FontFamily::Monospace, FontFamily::Proportional, TextStyle};
        s.text_styles = [
            (TextStyle::Small, FontId::new(10.5, Proportional)),
            (TextStyle::Body, FontId::new(12.0, Proportional)),
            (TextStyle::Button, FontId::new(12.0, Proportional)),
            (TextStyle::Heading, FontId::new(14.0, Proportional)),
            (TextStyle::Monospace, FontId::new(12.0, Monospace)),
        ]
        .into();
    });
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
            t.append(m.id, &m.name, Time::ZERO, m.duration, Self::media_len(&m))
        });
        if new.is_some() {
            self.selected = new;
            if let Some(label) = matched {
                self.status = format!("Added to timeline. Frame rate set to {label} fps to match the footage");
            }
        }
    }

    fn connect_media(&mut self, id: MediaId) {
        let Some(m) = self.project.media(id).cloned() else { return };
        let Some(span) = self.project.timeline.span_at(self.playhead) else {
            self.status = "Put the playhead over a timeline clip first.".into();
            return;
        };
        let (offset, lane) = (self.playhead - span.start, if m.has_video { 1 } else { -1 });
        self.edit("Connected at playhead", |t| {
            t.connect(span.id, offset, m.id, &m.name, Time::ZERO, m.duration, lane)
        });
    }

    fn delete_selected(&mut self) {
        let range = self.selection();
        if range.len() > 1 {
            self.selected = None;
            self.edit(&format!("Deleted {} clips", range.len()), |t| range.iter().try_for_each(|id| t.remove(*id).map(|_| ())));
            self.playhead = self.playhead.min(self.project.timeline.duration());
            return;
        }
        let Some(id) = self.selected.take() else { return };
        self.edit("Deleted clip", |t| {
            t.remove(id).map(|_| ()).or_else(|_| t.remove_connected(id).map(|_| ()))
        });
        self.playhead = self.playhead.min(self.project.timeline.duration());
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
            self.status = "Trim Edit mode (T) — drag edges to Ripple, cuts to Roll, Alt+drag to Slip, Shift+Alt+drag to Slide".into();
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
            if ui.button("Open…   Ctrl+O").clicked() {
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
            if ui.button("Open DaVinci Resolve project…").on_hover_text("Open a timeline from your Resolve projects (read-only)").clicked() {
                ui.close_menu();
                self.open_resolve_dialog();
            }
            if ui.button("Save   Ctrl+S").clicked() {
                ui.close_menu();
                self.save(false);
            }
            if ui.button("Save as…   Ctrl+Shift+S").clicked() {
                ui.close_menu();
                self.save(true);
            }
            ui.separator();
            if ui.button("Import media…").clicked() {
                ui.close_menu();
                self.pick_files(ctx);
            }
            if ui.button("Import timeline (FCPXML / OTIO / EDL)…").clicked() {
                ui.close_menu();
                self.import_timeline_dialog(ctx);
            }
            if ui.button("Export timeline (FCPXML / OTIO / EDL)…").clicked() {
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
                let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let current = self.project.format().name.clone();
                    egui::ComboBox::from_id_salt("format").selected_text(current).width(130.0).show_ui(ui, |ui| {
                        for (i, f) in self.project.formats.iter().enumerate() {
                            let label = format!("{}   {}×{}", f.name, f.width, f.height);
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
                format!("{}{}", self.project.name, if self.dirty { "  •  edited" } else { "" }),
                FontId::proportional(12.5),
                TEXT,
            );
        });
    }

    /// Page switcher along the bottom, centred, with the status on the left.
    fn bottom_bar(&mut self, ctx: &egui::Context) {
        let pages = egui::TopBottomPanel::bottom("pages").exact_height(46.0).frame(egui::Frame::new().fill(BG2)).show(ctx, |ui| {
            let bar = ui.max_rect();
            const W: f32 = 70.0;
            let x0 = bar.center().x - W * Page::ALL.len() as f32 / 2.0;
            let p = ui.painter().clone();
            p.line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0_f32, LINE));
            let status = if self.pending > 0 { format!("Importing {}…", self.pending) } else { self.status.clone() };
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
                    format!("AntonCut  ·  started in {ms} ms"),
                    FontId::proportional(11.0),
                    Color32::from_gray(90),
                );
            }
            for (i, (page, name, _)) in Page::ALL.into_iter().enumerate() {
                let rect = Rect::from_min_size(Pos2::new(x0 + i as f32 * W, bar.top()), Vec2::new(W, bar.height()));
                let resp = ui.interact(rect, ui.id().with(("page", i)), Sense::click());
                let on = self.page == page;
                let colour = if on { Color32::WHITE } else if resp.hovered() { TEXT } else { DIM };
                if on {
                    p.rect_filled(rect.shrink2(Vec2::new(4.0, 0.0)), 0.0, Color32::from_white_alpha(10));
                    p.line_segment(
                        [rect.left_top() + Vec2::new(4.0, 1.0), rect.right_top() + Vec2::new(-4.0, 1.0)],
                        Stroke::new(2.0_f32, ACCENT),
                    );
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
        let head = strip(ui, 26.0, BG2);
        ui.painter().text(head.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, "Media Pool", FontId::proportional(12.0), TEXT);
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
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(124.0, 92.0), Sense::click());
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
                            tip += &format!("\n{}×{}", m.width, m.height);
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
            format!("{}  ·  {}×{}{}", f.name, f.width, f.height, if self.player.has_audio() { "" } else { "  ·  no sound device" }),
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

    /// Compact tool strip between the viewer and the timeline.
    fn timeline_tools(&mut self, ui: &mut egui::Ui) {
        egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let lib = self.lib_selected;
                if icon_btn(ui, Icon::Append, "Add the selected media to the end of the timeline", lib.is_some(), false) {
                    self.append_media(lib.unwrap());
                }
                if icon_btn(ui, Icon::Connect, "Connect the selected media at the playhead (video above, audio below)", lib.is_some(), false) {
                    self.connect_media(lib.unwrap());
                }
                if icon_btn(ui, Icon::Link, "Link the selected sound to the selected clip: it trims and splits with the picture. On a connected clip: link or unlink it (Ctrl+Alt+L)", self.selected.is_some(), false) {
                    let on_connected = self.selected.is_some_and(|id| self.project.timeline.connected.iter().any(|c| c.id == id));
                    if on_connected { self.toggle_link() } else { self.link_sound() }
                }
                if icon_btn(ui, Icon::Group, "Group the selected clips into a section (G). Shift+click to select several", self.selected.is_some(), false) {
                    self.group_selection();
                }
                let cuts = self.project.timeline.clips.len() > 1;
                if icon_btn(ui, Icon::Transition, "Add a cross dissolve (Ctrl+T): at both ends of the selected clip, or on the cut nearest the playhead. More in the Transitions tab", cuts, false) {
                    self.add_default_transition();
                }
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                if icon_btn(ui, Icon::Blade, "Split at the playhead (B)", true, false) {
                    self.split();
                }
                let sel = self.selected.is_some();
                if icon_btn(ui, Icon::Trash, "Delete the selected clip (Del). Later clips close the space", sel, false) {
                    self.delete_selected();
                }
                if icon_btn(ui, Icon::Left, "Move the clip earlier (Alt+Left)", sel, false) {
                    self.nudge(-1);
                }
                if icon_btn(ui, Icon::Right, "Move the clip later (Alt+Right)", sel, false) {
                    self.nudge(1);
                }
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                if ui.selectable_label(self.tool == edit_tools::EditTool::Select, "Select (A)").clicked() {
                    self.tool = edit_tools::EditTool::Select;
                }
                if ui.selectable_label(self.tool == edit_tools::EditTool::Trim, "Trim (T)").on_hover_text("Drag edges to Ripple, cuts to Roll, Alt+drag to Slip, Shift+Alt+drag to Slide").clicked() {
                    self.tool = edit_tools::EditTool::Trim;
                }
                if ui.small_button("Marker (M)").on_hover_text("Add a marker / YouTube chapter at the playhead").clicked() {
                    self.add_marker_at_playhead();
                }
                if ui.small_button("Script & Voice").on_hover_text("Go to the Script page: write or open your script and record the voiceover").clicked() {
                    self.page = Page::Script;
                }
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(6.0);
                if icon_btn(ui, Icon::Undo, "Undo (Ctrl+Z)", self.history.can_undo(), false) {
                    self.undo();
                }
                if icon_btn(ui, Icon::Redo, "Redo (Ctrl+Y)", self.history.can_redo(), false) {
                    self.redo();
                }
                self.transition_controls(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(ui, Icon::Plus, "Zoom in", true, false) {
                        self.px_per_sec = (self.px_per_sec * 1.4).min(400.0);
                    }
                    ui.spacing_mut().slider_width = 110.0;
                    ui.add(egui::Slider::new(&mut self.px_per_sec, 4.0..=400.0).logarithmic(true).show_value(false));
                    if icon_btn(ui, Icon::Minus, "Zoom out", true, false) {
                        self.px_per_sec = (self.px_per_sec / 1.4).max(4.0);
                    }
                });
            });
        });
    }

    /// Timeline: track headers on the left, ruler and lanes on the right.
    ///
    /// The magnetic storyline is drawn as V1 (picture) and A1 (its sound).
    /// Connected clips sit on V2 (video) and A2 (music and voiceover).
    fn timeline(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        self.timeline_tools(ui);
        const HEAD: f32 = 124.0;
        const RULER: f32 = 28.0;
        const SECT: f32 = 20.0;
        const TITLES: f32 = 24.0;
        // (short name, long name, height)
        const TRACKS: [(&str, &str, f32); 4] =
            [("V2", "Overlay", 32.0), ("V1", "Main", 46.0), ("A1", "Main audio", 40.0), ("A2", "Music & VO", 32.0)];
        let lane_bg = [Color32::from_rgb(21, 21, 24), Color32::from_rgb(25, 25, 29), Color32::from_rgb(21, 21, 24), Color32::from_rgb(19, 19, 22)];
        let pps = self.px_per_sec;
        let total = self.project.timeline.duration().secs() as f32;
        let height = ui.available_height().max(190.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // Track headers, fixed while the lanes scroll.
            let (hr, hp) = ui.allocate_painter(Vec2::new(HEAD, height), Sense::hover());
            let h = hr.rect;
            hp.rect_filled(h, 0.0, BG1);
            let corner = Rect::from_min_size(h.min, Vec2::new(HEAD, RULER));
            hp.rect_filled(corner, 0.0, BG2);
            hp.text(corner.center(), Align2::CENTER_CENTER, self.playhead.timecode(), FontId::monospace(15.0), Color32::WHITE);
            let sect = Rect::from_min_size(Pos2::new(h.left(), h.top() + RULER), Vec2::new(HEAD, SECT));
            hp.rect_filled(sect, 0.0, Color32::from_rgb(23, 23, 27));
            hp.text(sect.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, "Sections", FontId::proportional(10.5), DIM);
            let trow = Rect::from_min_size(Pos2::new(h.left(), h.top() + RULER + SECT), Vec2::new(HEAD, TITLES));
            hp.rect_filled(trow, 0.0, Color32::from_rgb(22, 20, 26));
            let badge = Rect::from_center_size(Pos2::new(trow.left() + 20.0, trow.center().y), Vec2::new(26.0, 17.0));
            hp.rect_filled(badge, 3.0, titles_ui::CLIP_TITLE.linear_multiply(0.6));
            hp.text(badge.center(), Align2::CENTER_CENTER, "T", FontId::proportional(10.5), Color32::WHITE);
            hp.text(Pos2::new(trow.left() + 40.0, trow.center().y), Align2::LEFT_CENTER, "Titles", FontId::proportional(11.0), TEXT);
            let mut y = h.top() + RULER + SECT + TITLES;
            for (short, long, th) in TRACKS {
                let row = Rect::from_min_size(Pos2::new(h.left(), y), Vec2::new(HEAD, th));
                hp.line_segment([row.left_top(), row.right_top()], Stroke::new(1.0_f32, LINE));
                let badge = Rect::from_center_size(Pos2::new(row.left() + 20.0, row.center().y), Vec2::new(26.0, 17.0));
                let video = short.starts_with('V');
                hp.rect_filled(badge, 3.0, if video { CLIP_VIDEO } else { CLIP_AUDIO }.linear_multiply(0.55));
                hp.text(badge.center(), Align2::CENTER_CENTER, short, FontId::proportional(10.5), Color32::WHITE);
                hp.text(Pos2::new(row.left() + 40.0, row.center().y), Align2::LEFT_CENTER, long, FontId::proportional(11.0), TEXT);
                y += th;
            }
            hp.line_segment([Pos2::new(h.left(), y), Pos2::new(h.right(), y)], Stroke::new(1.0_f32, LINE));
            hp.line_segment([h.right_top(), h.right_bottom()], Stroke::new(1.0_f32, LINE));

            let mut lanes_area = egui::ScrollArea::horizontal().id_salt("lanes").auto_shrink(false);
            if let Some(x) = self.s.scroll_to.take() {
                lanes_area = lanes_area.horizontal_scroll_offset(x);
            }
            lanes_area.show(ui, |ui| {
                self.s.view_width = ui.clip_rect().width();
                let size = Vec2::new((total * pps + 300.0).max(ui.available_width()), height);
                let view = ui.clip_rect();
                let (resp, p) = ui.allocate_painter(size, Sense::click_and_drag());
                let o = resp.rect.min;
                let x_of = |t: Time| o.x + t.secs() as f32 * pps;
                p.rect_filled(resp.rect, 0.0, BG0);

                // Lanes.
                let mut tops = [0.0f32; 4];
                let mut y = o.y + RULER + SECT + TITLES;
                for (i, (_, _, th)) in TRACKS.into_iter().enumerate() {
                    tops[i] = y;
                    let lane = Rect::from_min_max(Pos2::new(o.x, y), Pos2::new(resp.rect.max.x, y + th));
                    p.rect_filled(lane, 0.0, lane_bg[i]);
                    p.line_segment([lane.left_top(), lane.right_top()], Stroke::new(1.0_f32, Color32::from_rgb(38, 38, 43)));
                    y += th;
                }
                p.line_segment([Pos2::new(o.x, y), Pos2::new(resp.rect.max.x, y)], Stroke::new(1.0_f32, Color32::from_rgb(38, 38, 43)));
                let lane_rect = |i: usize, a: Time, b: Time| {
                    Rect::from_min_max(Pos2::new(x_of(a), tops[i]), Pos2::new(x_of(b), tops[i] + TRACKS[i].2))
                };

                // Ruler: labelled ticks about 90 px apart, with 4 small ticks between.
                let ruler = Rect::from_min_size(o, Vec2::new(size.x, RULER));
                p.rect_filled(ruler, 0.0, BG1);
                p.line_segment([ruler.left_bottom(), ruler.right_bottom()], Stroke::new(1.0_f32, LINE));
                let step = [0.1, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0, 600.0]
                    .into_iter()
                    .find(|s| s * pps >= 90.0)
                    .unwrap_or(1800.0);
                let mut n = 0;
                while o.x + n as f32 * step / 5.0 * pps < resp.rect.max.x {
                    let x = o.x + n as f32 * step / 5.0 * pps;
                    let major = n % 5 == 0;
                    let top = ruler.bottom() - if major { 12.0 } else { 5.0 };
                    p.line_segment([Pos2::new(x, top), Pos2::new(x, ruler.bottom())], Stroke::new(1.0_f32, Color32::from_gray(if major { 110 } else { 62 })));
                    if major {
                        p.text(
                            Pos2::new(x + 4.0, ruler.top() + 4.0),
                            Align2::LEFT_TOP,
                            Time::from_secs((n as f32 * step / 5.0) as f64).timecode(),
                            FontId::monospace(10.0),
                            Color32::from_gray(150),
                        );
                    }
                    n += 1;
                }

                let click = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.dragged());
                let shift = ui.input(|i| i.modifiers.shift);
                let alt = ui.input(|i| i.modifiers.alt);
                let sel = self.selection();

                // Edge-drag trimming (Ripple, Roll, Slip, Slide) on storyline clips.
                let edge_px = 7.0f32;
                let spans_now = self.project.timeline.spans();
                if let Some(hover) = ui.ctx().pointer_hover_pos().filter(|pos| pos.y >= tops[1] && pos.y <= tops[2] + TRACKS[2].2) {
                    for s in &spans_now {
                        let lx = x_of(s.start);
                        let rx = x_of(s.end);
                        if (hover.x - lx).abs() <= edge_px && s.index > 0 && self.tool == edit_tools::EditTool::Trim {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
                            break;
                        } else if (hover.x - lx).abs() <= edge_px || (hover.x - rx).abs() <= edge_px {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                            break;
                        }
                    }
                }
                if resp.drag_started() {
                    if let Some(pos) = resp.interact_pointer_pos().filter(|pos| pos.y >= tops[1] && pos.y <= tops[2] + TRACKS[2].2) {
                        for s in &spans_now {
                            let lx = x_of(s.start);
                            let rx = x_of(s.end);
                            let kind = if (pos.x - lx).abs() <= edge_px {
                                if s.index > 0 && self.tool == edit_tools::EditTool::Trim {
                                    Some((edit_tools::TrimKind::Roll, self.project.timeline.clips[s.index - 1].id))
                                } else {
                                    Some((edit_tools::TrimKind::RippleStart, s.id))
                                }
                            } else if (pos.x - rx).abs() <= edge_px {
                                if s.index + 1 < spans_now.len() && self.tool == edit_tools::EditTool::Trim {
                                    Some((edit_tools::TrimKind::Roll, s.id))
                                } else {
                                    Some((edit_tools::TrimKind::RippleEnd, s.id))
                                }
                            } else if pos.x > lx + edge_px && pos.x < rx - edge_px && alt {
                                let k = if shift { edit_tools::TrimKind::Slide } else { edit_tools::TrimKind::Slip };
                                Some((k, s.id))
                            } else {
                                None
                            };
                            if let Some((kind, clip_id)) = kind {
                                self.trim_drag = Some(edit_tools::TrimDrag {
                                    kind,
                                    clip_id,
                                    start_x: pos.x,
                                    snapshot: self.project.timeline.clone(),
                                });
                                break;
                            }
                        }
                    }
                }
                if resp.dragged() {
                    if let (Some(drag), Some(pos)) = (&self.trim_drag, resp.interact_pointer_pos()) {
                        let dt = Time::from_secs(((pos.x - drag.start_x) / pps) as f64);
                        let mut next = drag.snapshot.clone();
                        let res = match drag.kind {
                            edit_tools::TrimKind::RippleStart => next.trim_start(drag.clip_id, dt),
                            edit_tools::TrimKind::RippleEnd => next.trim_end(drag.clip_id, dt),
                            edit_tools::TrimKind::Roll => next.roll_edit(drag.clip_id, dt),
                            edit_tools::TrimKind::Slip => next.slip_clip(drag.clip_id, dt),
                            edit_tools::TrimKind::Slide => next.slide_clip(drag.clip_id, dt),
                        };
                        if res.is_ok() {
                            self.project.timeline = next;
                            self.rev += 1;
                            self.status = format!("{} {:+.2}s", drag.kind.label(), dt.secs());
                        }
                    }
                }
                if resp.drag_stopped() {
                    if let Some(drag) = self.trim_drag.take() {
                        if self.project.timeline != drag.snapshot {
                            self.history.record(drag.snapshot);
                            self.dirty = true;
                            self.rev += 1;
                        }
                    }
                }
                let sect_row = Rect::from_min_size(Pos2::new(o.x, o.y + RULER), Vec2::new(size.x, SECT));
                let lanes_rect = Rect::from_min_max(Pos2::new(o.x, o.y + RULER + SECT + TITLES), resp.rect.max);
                let title_row = Rect::from_min_size(Pos2::new(o.x, o.y + RULER + SECT), Vec2::new(size.x, TITLES));
                let section_hit = self.paint_sections(&p, sect_row, lanes_rect, x_of, click.filter(|_| resp.clicked() || resp.double_clicked()));
                let mut hit: Option<ClipId> = None;
                let draw = |lane: Rect, name: &str, fill: Color32, selected: bool| {
                    let r = lane.shrink2(Vec2::new(0.5, 2.0));
                    p.rect_filled(r, 3.0, fill);
                    // Darker title band along the top of the clip.
                    let band = Rect::from_min_size(r.min, Vec2::new(r.width(), r.height().min(15.0)));
                    p.rect_filled(band, 3.0, Color32::from_black_alpha(70));
                    let edge = if selected { Stroke::new(2.0_f32, ACCENT) } else { Stroke::new(1.0_f32, Color32::from_black_alpha(190)) };
                    p.rect_stroke(r, 3.0, edge, StrokeKind::Inside);
                    p.with_clip_rect(r.shrink2(Vec2::new(4.0, 0.0))).text(
                        r.left_top() + Vec2::new(6.0, 1.5),
                        Align2::LEFT_TOP,
                        name,
                        FontId::proportional(10.5),
                        Color32::WHITE,
                    );
                };

                // Fades as slopes and the volume change as a number on sound clips.
                let sound_marks = |r: Rect, s: &retrocut_core::Sound| {
                    let body = clip_body(r);
                    let line = Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 200));
                    if s.fade_in > 0.0 {
                        let x = (body.left() + s.fade_in * pps).min(body.right());
                        p.line_segment([body.left_bottom(), Pos2::new(x, body.top())], line);
                    }
                    if s.fade_out > 0.0 {
                        let x = (body.right() - s.fade_out * pps).max(body.left());
                        p.line_segment([Pos2::new(x, body.top()), body.right_bottom()], line);
                    }
                    let label = if s.mute { Some("muted".to_string()) } else if s.gain_db != 0.0 { Some(format!("{:+.0} dB", s.gain_db)) } else { None };
                    let label = match (label, s.duck) {
                        (Some(l), true) => Some(format!("{l} · ducks")),
                        (None, true) => Some("ducks".into()),
                        (l, false) => l,
                    };
                    if let Some(l) = label.filter(|_| r.width() > 50.0) {
                        p.with_clip_rect(r).text(r.right_top() + Vec2::new(-6.0, 1.5), Align2::RIGHT_TOP, l, FontId::proportional(10.0), Color32::WHITE);
                    }
                };
                // Keyframes as small diamonds along the bottom of the clip.
                let keys = |r: Rect, m: &retrocut_core::Motion| {
                    for k in &m.keys {
                        let x = r.left() + k.at.secs() as f32 * pps;
                        if x >= r.left() - 1.0 && x <= r.right() + 1.0 {
                            let c = Pos2::new(x.clamp(r.left() + 4.0, r.right() - 4.0), r.bottom() - 7.0);
                            let d = 4.0;
                            p.add(egui::Shape::convex_polygon(vec![c + Vec2::new(0.0, -d), c + Vec2::new(d, 0.0), c + Vec2::new(0.0, d), c + Vec2::new(-d, 0.0)], Color32::WHITE, Stroke::new(1.0_f32, Color32::BLACK)));
                        }
                    }
                };
                // A small colour dot on clips that have a look.
                let graded = |r: Rect| {
                    if r.width() > 24.0 {
                        let c = Pos2::new(r.right() - 9.0, r.top() + 9.0);
                        p.circle(c, 4.0, ACCENT, Stroke::new(1.0_f32, Color32::from_black_alpha(200)));
                    }
                };
                // Storyline: picture on V1, its sound on A1, always edge to edge.
                for s in self.project.timeline.spans() {
                    let c = &self.project.timeline.clips[s.index];
                    let (video, audio, still, secs) = match self.project.media(c.media) {
                        Some(m) => (m.has_video, m.has_audio, m.still, m.duration.secs()),
                        None => (true, false, false, 0.0),
                    };
                    let on = sel.contains(&c.id);
                    for (lane, show, fill) in [(1, video, if still { CLIP_STILL } else { CLIP_VIDEO }), (2, audio, CLIP_AUDIO)] {
                        if show {
                            let rect = lane_rect(lane, s.start, s.end);
                            draw(rect, &c.name, fill, on);
                            if lane == 1 && !c.grade.is_neutral() {
                                graded(rect);
                            }
                            if lane == 1 {
                                keys(rect, &c.motion);
                            }
                            if lane == 2 && !c.sound.is_neutral() {
                                sound_marks(rect, &c.sound);
                            }
                            let body = clip_body(rect);
                            if lane == 1 {
                                if let Some(strip) = self.strips.get(&c.media) {
                                    paint_filmstrip(&p, body, view, strip, c.source_in.secs(), secs, pps);
                                }
                            } else if let Some(peaks) = self.waves.get(&c.media) {
                                paint_wave(&p, body, view, peaks, c.source_in.secs(), pps, WAVE);
                            }
                            if click.is_some_and(|pos| rect.contains(pos)) {
                                hit = Some(c.id);
                            }
                        }
                    }
                }
                // Connected clips: video on V2, sound on A2, with a short
                // stem showing where they are attached.
                for c in &self.project.timeline.connected {
                    let Some(start) = self.project.timeline.connected_start(c) else { continue };
                    let m = self.project.media(c.media);
                    let above = c.lane > 0 && m.is_some_and(|m| m.has_video);
                    let fill = match m {
                        Some(m) if m.still => CLIP_STILL,
                        Some(m) if !m.has_video => CLIP_AUDIO,
                        _ => CLIP_VIDEO,
                    };
                    let rect = lane_rect(if above { 0 } else { 3 }, start, start + c.duration);
                    // A linked clip lights up with its picture.
                    let on = self.selected == Some(c.id) || (c.linked && sel.contains(&c.anchor));
                    draw(rect, &c.name, fill.linear_multiply(0.85), on);
                    if above && !c.grade.is_neutral() {
                        graded(rect);
                    }
                    if above {
                        keys(rect, &c.motion);
                    }
                    if !above && !c.sound.is_neutral() {
                        sound_marks(rect, &c.sound);
                    }
                    if c.linked && rect.width() > 30.0 {
                        let mark = Rect::from_min_size(Pos2::new(rect.right() - 20.0, rect.top() + 3.0), Vec2::new(14.0, 10.0));
                        paint_icon(&p, Icon::Link, mark, Color32::WHITE);
                    }
                    let body = clip_body(rect);
                    if above {
                        if let Some(strip) = self.strips.get(&c.media) {
                            let secs = m.map_or(0.0, |m| m.duration.secs());
                            paint_filmstrip(&p, body, view, strip, c.source_in.secs(), secs, pps);
                        }
                    } else if let Some(peaks) = self.waves.get(&c.media) {
                        paint_wave(&p, body, view, peaks, c.source_in.secs(), pps, WAVE);
                    }
                    let x = rect.left() + 1.0;
                    let stem = if above { [Pos2::new(x, rect.bottom() - 2.0), Pos2::new(x, rect.bottom() + 3.0)] } else { [Pos2::new(x, rect.top() - 3.0), Pos2::new(x, rect.top() + 2.0)] };
                    p.line_segment(stem, Stroke::new(2.0_f32, Color32::from_gray(200)));
                    if click.is_some_and(|pos| rect.contains(pos)) {
                        hit = Some(c.id);
                    }
                }

                // Transitions sit over their cuts, on top of the clips.
                let rows = [(tops[1], TRACKS[1].2), (tops[2], TRACKS[2].2)];
                let transition_hit = self.paint_transitions(&p, rows, x_of, click.filter(|_| resp.clicked()));
                let title_hit = self.paint_title_row(&p, title_row, x_of, click.filter(|_| resp.clicked() || resp.double_clicked()));
                // A transition dragged from the browser lands on the nearest cut.
                let time_at = |x: f32| Time::from_secs(((x - o.x) / pps).max(0.0) as f64);
                if resp.dnd_hover_payload::<transitions_ui::Dragged>().is_some() {
                    if let Some(pos) = ui.ctx().pointer_hover_pos() {
                        if let Some((_, cut)) = self.project.timeline.cut_near(time_at(pos.x)) {
                            self.paint_drop_target(&p, x_of(cut), tops[0], tops[3] + TRACKS[3].2);
                        }
                    }
                }
                if let Some(dropped) = resp.dnd_release_payload::<titles_ui::TitleDrag>() {
                    let at = ui.ctx().pointer_latest_pos().map_or(self.playhead, |pos| time_at(pos.x));
                    self.add_title_at(dropped.0, at);
                } else if let Some(dropped) = resp.dnd_release_payload::<transitions_ui::Dragged>() {
                    let at = ui.ctx().pointer_latest_pos().map_or(self.playhead, |pos| time_at(pos.x));
                    if let Some((clip, _)) = self.project.timeline.cut_near(at) {
                        self.apply_transition(clip, &dropped.0);
                    }
                } else if let Some(id) = section_hit {
                    self.jump_to_group(id, resp.double_clicked());
                } else if let Some(id) = title_hit {
                    self.select_title(id, resp.double_clicked());
                } else if let Some(id) = transition_hit {
                    self.t.selected = Some(id);
                    self.ti.selected = None;
                    self.selected = None;
                } else if let Some(pos) = click.filter(|_| self.trim_drag.is_none()) {
                    let secs = ((pos.x - o.x) / pps).clamp(0.0, total.max(0.0));
                    self.seek(Time::from_secs(secs as f64));
                    if resp.clicked() {
                        self.click_clip(hit, shift);
                        self.t.selected = None;
                        self.ti.selected = None;
                    }
                }

                // Markers along the bottom of the ruler.
                for mk in &self.project.timeline.markers {
                    let mx = x_of(mk.at);
                    let flag = [
                        Pos2::new(mx, ruler.bottom() - 10.0),
                        Pos2::new(mx + 6.0, ruler.bottom() - 6.0),
                        Pos2::new(mx, ruler.bottom()),
                    ];
                    p.add(egui::Shape::convex_polygon(flag.to_vec(), Color32::from_rgb(80, 200, 255), Stroke::NONE));
                }

                // Playhead: red line with a marker on the ruler.
                let x = x_of(self.playhead);
                p.line_segment([Pos2::new(x, o.y + 10.0), Pos2::new(x, resp.rect.max.y)], Stroke::new(1.5_f32, PLAYHEAD));
                p.add(egui::Shape::convex_polygon(
                    vec![
                        Pos2::new(x - 6.0, o.y + 2.0),
                        Pos2::new(x + 6.0, o.y + 2.0),
                        Pos2::new(x + 6.0, o.y + 10.0),
                        Pos2::new(x, o.y + 17.0),
                        Pos2::new(x - 6.0, o.y + 10.0),
                    ],
                    PLAYHEAD,
                    Stroke::NONE,
                ));

                if self.project.timeline.clips.is_empty() {
                    p.text(
                        Pos2::new(o.x + 16.0, tops[1] + TRACKS[1].2 * 0.5),
                        Align2::LEFT_CENTER,
                        "Double-click a clip in the media pool to start the timeline.",
                        FontId::proportional(12.5),
                        Color32::from_gray(105),
                    );
                }
            });
        });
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
            "{}{} — AntonCut",
            self.project.name,
            if self.dirty { " •" } else { "" }
        )));

        self.top_bar(ctx);
        self.bottom_bar(ctx);
        self.resolve_windows(ctx);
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
            Page::Script => self.script_page(ctx),
            Page::Captions => self.captions_page(ctx),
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
    if enabled && resp.hovered() {
        p.rect_filled(rect, 3.0, Color32::from_white_alpha(20));
    }
    let colour = if !enabled {
        Color32::from_gray(76)
    } else if on {
        ACCENT
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        Color32::from_gray(188)
    };
    let side = (rect.width().min(rect.height()) - 9.0).max(8.0);
    paint_icon(p, icon, Rect::from_center_size(rect.center(), Vec2::splat(side)), colour);
    let clicked = resp.clicked();
    resp.on_hover_text(tip);
    enabled && clicked
}

/// An icon button placed by the normal layout.
fn icon_btn(ui: &mut egui::Ui, icon: Icon, tip: &str, enabled: bool, on: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(26.0, 22.0), Sense::hover());
    icon_at(ui, rect, tip, icon, tip, enabled, on)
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
