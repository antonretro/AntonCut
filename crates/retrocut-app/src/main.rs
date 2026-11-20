//! AntonCut desktop app (milestone 0): window, pages, library with drag and
//! drop import, format switcher and the magnetic timeline.
//!
//! Milestone 1 adds preview playback with sound (Space to play and pause).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autosave;
mod avatars_ui;
mod backgrounds_ui;
mod blocks_ui;
mod proxy_ui;
mod stabilization_ui;
mod fx_keys_ui;
mod my_elements_ui;
mod ready_ui;
mod voice_ui;
mod voice_editor_ui;
mod footage_picker_ui;
mod learn_ui;
mod presets_ui;
mod prompter_ui;
mod captions_ui;
mod capture_ui;
mod check_ui;
mod shot_check;
mod broll_fill;
mod render_cache;
mod commands;
mod cutting_ui;
mod edit_tools;
mod fonts;
mod fx_ui;
mod gpu_grade;
mod history_ui;
mod home;
mod ideas;
mod inspector_ui;
mod library;
mod look_ui;
mod mcp;
mod meters;
mod motion_ui;
mod live_motion_preview;
mod pages;
mod footage_download;
mod prefs_ui;
mod relink;
mod resolve_ui;
mod script_ui;
mod scripts_ui;
mod user_scripts;
mod sections;
mod title_shadow;
mod titles_ui;
mod timeline_ui;
mod transitions_ui;
mod updates;
mod settings;
mod sound_ui;
mod takes_ui;
mod sublayers;
mod tabs;
mod instances;
mod ai_fx;
mod theme;
mod toasts;
mod tracks;
mod windowless;

use eframe::egui::{self, Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};
use retrocut_core::{ClipId, EditError, Format, History, MediaId, MediaItem, Project, Time, Timeline};
use retrocut_media::thumbs;
use retrocut_playback::Player;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

// Colours live in `theme.rs`; re-exported here so every page can keep
// writing `crate::accent()` and friends.
pub(crate) use theme::{accent, BG0, BG1, BG2, CLIP_AUDIO, CLIP_STILL, CLIP_VIDEO, DIM, LINE, PLAYHEAD, TEXT, WAVE};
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

/// The six places along the bottom bar, in the order a video is made. Each
/// holds one or more pages; a place with several shows them as tabs along
/// its top (see `space_tabs`). Home is the house at the bar's right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Space {
    Plan,
    Media,
    Edit,
    Color,
    Audio,
    Export,
}

impl Space {
    const ALL: [Space; 6] = [Space::Plan, Space::Media, Space::Edit, Space::Color, Space::Audio, Space::Export];

    fn name(self) -> &'static str {
        match self {
            Space::Plan => "Plan",
            Space::Media => "Media",
            Space::Edit => "Edit",
            Space::Color => "Color",
            Space::Audio => "Audio",
            Space::Export => "Export",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Space::Plan => Icon::Group,
            Space::Media => Icon::Pool,
            Space::Edit => Icon::Edit,
            Space::Color => Icon::Look,
            Space::Audio => Icon::Sound,
            Space::Export => Icon::Ship,
        }
    }

    /// Its pages, with the names their tabs show.
    fn pages(self) -> &'static [(Page, &'static str)] {
        match self {
            Space::Plan => &[(Page::Ideas, "Ideas"), (Page::Script, "Script")],
            Space::Media => &[(Page::Library, "Library"), (Page::Cutting, "Cutting Board")],
            Space::Edit => &[(Page::Edit, "Timeline"), (Page::Captions, "Captions"), (Page::Motion, "Motion")],
            Space::Color => &[(Page::Look, "Color")],
            Space::Audio => &[(Page::Sound, "Audio")],
            Space::Export => &[(Page::Check, "Check"), (Page::Ship, "Export")],
        }
    }

    /// The place a page belongs to; Home belongs to none.
    fn of(page: Page) -> Option<Space> {
        Space::ALL.into_iter().find(|s| s.pages().iter().any(|(p, _)| *p == page))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum PreviewQuality {
    #[default]
    Fast,
    High,
    Full,
}

impl PreviewQuality {
    fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast",
            Self::High => "720p",
            Self::Full => "Full",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ViewerScale {
    Fit,
    Percent(f32),
}

impl Default for ViewerScale {
    fn default() -> Self {
        Self::Fit
    }
}

impl ViewerScale {
    fn label(self) -> String {
        match self {
            Self::Fit => "Fit".into(),
            Self::Percent(p) => format!("{:.0}%", p * 100.0),
        }
    }
}

type Probed = Result<MediaItem, (PathBuf, String)>;

struct App {
    project: Project,
    history: History<Timeline>,
    path: Option<PathBuf>,
    dirty: bool,
    /// When the project was last written (by Save or autosave), for the top bar.
    saved_at: Option<Instant>,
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
    frame_dt_ema: f32,
    last_dt: f32,
    player: Player,
    /// The frame on screen in the viewer.
    texture: Option<egui::TextureHandle>,
    viewer_frame_time: Option<Time>,
    /// Goes up on every timeline change, so the viewer knows to refresh.
    rev: u64,
    /// The (playhead, rev) the viewer last asked a frame for.
    shown: Option<(Time, u64)>,
    motion_preview: Option<live_motion_preview::Preview>,
    viewer_scopes_active: bool,
    /// Dev flags: `--timeline` puts imported files on the timeline,
    /// `--play` starts playback once they are in.
    auto_timeline: bool,
    auto_play: bool,
    /// Media pool panel shown on the Edit page.
    show_pool: bool,
    /// Inspector panel shown on the Edit page.
    show_inspector: bool,
    /// What the right-hand panel shows: 0 the Inspector, 1 Scopes.
    right_tab: u8,
    /// Timeline panel shown on the Edit page.
    show_timeline: bool,
    /// Bottom page switcher bar (Cut / Edit / Color / Audio / Deliver).
    /// Text typed in the media pool search box.
    lib_filter: String,
    /// The name typed for a new media pool folder, and a folder being renamed (old, new).
    lib_new_folder: String,
    /// Smart B-roll fill running in the background (see `broll_fill`).
    broll: broll_fill::State,
    /// Heavy shots rendered once for the preview (see `render_cache`).
    render_cache: render_cache::State,
    /// Tab was pressed (taken out of the input in `raw_input_hook`).
    tab_pressed: bool,
    lib_rename: Option<(String, String)>,
    /// Media pool layout: true = thumbnail grid, false = compact list.
    lib_grid: bool,
    /// True when the Elements library tab is active in the left panel.
    el_browsing: bool,
    /// True when the Scripts tab is open in the left panel.
    scripts_browsing: bool,
    /// The Scripts tab: your saved scripts and the New script window.
    scripts: scripts_ui::State,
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
    download: footage_download::State,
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
    /// Backgrounds tab (see `backgrounds_ui.rs`).
    bg: backgrounds_ui::State,
    /// Saved Element Presets and Isolated Preset Editor (see `presets_ui.rs`).
    presets: presets_ui::State,
    /// Saved blocks of clips (see `blocks_ui.rs`).
    blocks: blocks_ui::State,
    /// Whether ffmpeg and captions are installed (see `ready_ui.rs`).
    ready: ready_ui::State,
    /// Editing copies made in the background (see `proxy_ui.rs`).
    proxies: proxy_ui::State,
    stabilization: stabilization_ui::State,
    /// "Make my voice sound good" while it measures (see `voice_ui.rs`).
    voice: voice_ui::State,
    /// Your own reusable files (see `my_elements_ui.rs`).
    my_elements: my_elements_ui::State,
    av: avatars_ui::State,
    /// Interactive Learn & Documentation Hub + Retro Buddy (see `learn_ui.rs`).
    learn: learn_ui::State,
    preview_quality: PreviewQuality,
    viewer_scale: ViewerScale,
    viewer_fullscreen: bool,
    confirm_close: bool,
    /// File > Close Project asked for: shows the save prompt before going back to Home.
    confirm_close_project: bool,
    allow_close: bool,
    /// FX tab and effect edits (see `fx_ui.rs`).
    fx: fx_ui::State,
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
    /// Command search, Ctrl+K (see `commands.rs`).
    cmds: commands::State,
    /// Status messages popping up in the corner (see `toasts.rs`).
    toast: toasts::State,
    /// Edit ▸ History… is open (see `history_ui.rs`).
    history_open: bool,
    /// File ▸ Versions… is open (see `autosave.rs`).
    versions_open: bool,
    /// When the first save not yet kept as a version happened.
    version_since: Option<Instant>,
    /// Sound level under the viewer while playing (see `meters.rs`).
    meter: meters::Meter,
    /// Editor speaker monitoring volume (0.0..=1.0). Never affects export.
    monitor_vol: f32,
    /// Timeline skimming time when hovering over clips (like DaVinci Resolve).
    skim: Option<Time>,
    skim_paused_for_step: bool,
    splash: anton_ui::splash::SplashState,
    splash_steps: Vec<String>,
    /// The other open projects, and the clips last copied (see `tabs.rs`).
    tabs: tabs::State,
    /// Other AntonCut programs: one window per project, AI edits live.
    inst: instances::Hub,
    /// Made by `App::new` alone, with no window: no splash, tune or
    /// autosave. `start_up` turns it off.
    windowless: bool,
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
    // `AntonCut --picture out.png ...`: no window, one page saved as a picture.
    if std::env::args().any(|a| a == "--picture") {
        std::process::exit(windowless::run_cli(std::env::args().skip(1).collect()));
    }
    // `retrocut --mcp`: no window, an AI assistant drives the editor instead.
    if std::env::args().any(|a| a == "--mcp") {
        mcp::run();
        return Ok(());
    }
    // `AntonCut --cli <tool> [json-args]` or `AntonCut --tools`: run any AI
    // tool directly from a terminal or script, synced live with the open window.
    if std::env::args().any(|a| a == "--cli" || a == "--call" || a == "--tools") {
        std::process::exit(mcp::run_cli(std::env::args().skip(1).collect()));
    }
    // One window per project: a project already open in another AntonCut
    // window brings that window forward instead of opening a second copy.
    let mut args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if instances::hand_over(&instances::Registry::real(), &mut args) {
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
            .with_icon(egui::IconData {
                rgba: include_bytes!("../assets/antoncut.rgba").to_vec(),
                width: 64,
                height: 64,
            })
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size([900.0, 560.0])
            .with_drag_and_drop(true)
            // Window size and place, and panel widths, are remembered by
            // eframe in its own file (%APPDATA%\AntonCut\data), apart from
            // the app's settings.json.
            .with_app_id("AntonCut"),
        persist_window: true,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "AntonCut",
        options,
        Box::new(move |cc| {
            captions_ui::install_fonts(&cc.egui_ctx);
            if let Some(rgb) = settings::Settings::load().accent {
                theme::set_accent(rgb);
            }
            theme::apply(&cc.egui_ctx);
            // Ctrl + and Ctrl − zoom the timeline, not the whole window.
            cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
            let mut app = App::new(&cc.egui_ctx);
            app.start_up(&cc.egui_ctx, started);
            app.apply_args(args, &cc.egui_ctx);
            app.listen_for_windows(&cc.egui_ctx);
            if let Some(rs) = &cc.wgpu_render_state {
                app.lk.live.ready = gpu_grade::install(rs);
            }
            Ok(Box::new(app))
        }),
    )
}

impl App {
    /// The editor with nothing started: no sound device, no splash or
    /// start-up tune, settings at their defaults (not read from disk) and
    /// autosave off. Only the thumbnail worker thread runs. The windowless
    /// mode (`windowless.rs`) drives this; the real window calls `start_up`
    /// after it.
    pub(crate) fn new(ctx: &egui::Context) -> App {
        let (tx, rx) = channel();
        let epoch_live = Arc::new(AtomicU64::new(0));
        let (asset_tx, asset_rx) = asset_worker(ctx.clone(), epoch_live.clone());
        App {
            project: Project::default(),
            history: History::default(),
            path: None,
            dirty: false,
            saved_at: None,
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
            started: Instant::now(),
            first_frame_ms: None,
            frame_dt_ema: 1.0 / 60.0,
            last_dt: 1.0 / 60.0,
            // Silent until `start_up` opens the sound device.
            player: {
                let ctx = ctx.clone();
                Player::silent(Arc::new(move || ctx.request_repaint()))
            },
            texture: None,
            viewer_frame_time: None,
            rev: 0,
            shown: None,
            motion_preview: None,
            viewer_scopes_active: false,
            auto_timeline: false,
            auto_play: false,
            show_pool: true,
            // The right-hand panel is always there, as in a pro editor.
            show_inspector: true,
            right_tab: 0,
            show_timeline: true,
            lib_filter: String::new(),
            lib_new_folder: String::new(),
            broll: Default::default(),
            render_cache: Default::default(),
            tab_pressed: false,
            lib_rename: None,
            lib_grid: true,
            el_browsing: false,
            scripts_browsing: false,
            scripts: Default::default(),
            strips: HashMap::new(),
            waves: HashMap::new(),
            epoch: 0,
            epoch_live,
            asset_tx,
            asset_rx,
            x: pages::State::with_settings(settings::Settings { no_autosave: true, onboarded: true, seen_version: updates::VERSION.to_string(), no_update_check: true, ..Default::default() }),
            download: Default::default(),
            c: Default::default(),
            s: Default::default(),
            t: Default::default(),
            h: Default::default(),
            ti: Default::default(),
            bg: Default::default(),
        presets: Default::default(),
        blocks: Default::default(),
        ready: Default::default(),
        proxies: Default::default(),
        stabilization: Default::default(),
        voice: Default::default(),
        my_elements: Default::default(),
        av: Default::default(),
        learn: Default::default(),
        preview_quality: PreviewQuality::Fast,
        viewer_scale: ViewerScale::Fit,
        viewer_fullscreen: false,
        confirm_close: false,
        confirm_close_project: false,
        allow_close: false,
            fx: Default::default(),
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
            cmds: Default::default(),
            toast: Default::default(),
            history_open: false,
            versions_open: false,
            version_since: None,
            meter: Default::default(),
            monitor_vol: 1.0,
            skim: None,
            skim_paused_for_step: false,
            splash: Default::default(),
            splash_steps: splash_steps(),
            tabs: Default::default(),
            inst: Default::default(),
            windowless: true,
        }
    }

    /// What a real start does on top of `new`: the user's settings, the
    /// sound device, the splash, and tidying up after the last run.
    fn start_up(&mut self, ctx: &egui::Context, started: Instant) {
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
    fn apply_args(&mut self, mut args: Vec<PathBuf>, ctx: &egui::Context) {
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
        self.versions_open = flag("--versions");
        for (name, page) in [("--library", Page::Library), ("--ship", Page::Ship), ("--captions", Page::Captions), ("--look", Page::Look), ("--sound", Page::Sound), ("--motion", Page::Motion), ("--ideas", Page::Ideas), ("--cutting", Page::Cutting), ("--script", Page::Script), ("--check", Page::Check)] {
            if flag(name) {
                self.page = page;
            }
        }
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
        // Opened with nothing: start at Home, and on first run ask the setup questions.
        if plain || home {
            self.page = Page::Home;
            if !self.x.settings.onboarded {
                self.h.setup = Some(0);
            }
        }
        if setup {
            self.h.setup = Some(0);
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

    fn import(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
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
    fn open(&mut self, path: PathBuf) {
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
            }
            Err(e) => self.status = format!("Could not open {}: {e}", path.display()),
        }
    }

    /// Hide both side panels, or bring them back.
    fn toggle_focus_layout(&mut self) {
        let focused = !self.show_pool && !self.show_inspector;
        self.show_pool = focused;
        self.show_inspector = focused;
        self.status = if focused { "Side panels back (Tab hides them)".into() } else { "Focus layout: Tab brings the side panels back".into() };
    }

    fn save(&mut self, save_as: bool) {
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

    /// Run an edit. If it works it becomes one undo step; if not, the
    /// timeline is untouched and the reason shows in the status bar.
    fn edit<R>(&mut self, what: &str, f: impl FnOnce(&mut Timeline) -> Result<R, EditError>) -> Option<R> {
        self.stop_playback();
        let before = self.project.timeline.clone();
        match f(&mut self.project.timeline) {
            Ok(r) => {
                self.history.record_named(before, what);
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

    /// Older imports stored the still's trim limit as its source duration.
    /// Use the normal still length when placing a new copy of that media.
    fn placement_duration(m: &MediaItem) -> Time {
        if m.still && m.duration >= Time::from_secs(24.0 * 3600.0) {
            Time::from_secs(STILL_SECS)
        } else {
            m.duration
        }
    }

    fn media_len(m: &MediaItem) -> Time {
        // A still or a built-in background can be stretched as long as you like.
        if m.still || retrocut_media::background::is_generated(&m.path) || retrocut_core::effects::is_layer(&m.path) { Time::from_secs(24.0 * 3600.0) } else { m.duration }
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
            t.insert(index, m.id, &m.name, Time::ZERO, Self::placement_duration(&m), Self::media_len(&m))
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
        let safe_lane = if m.has_video { if retrocut_core::timeline::bg_row(lane).is_some() { lane } else { lane.max(1) } } else { lane.min(-1) };
        let new = self.edit("Connected clip on timeline", |t| {
            t.connect(span.id, offset, m.id, &m.name, Time::ZERO, Self::placement_duration(&m), safe_lane)
        });
        if new.is_some() {
            self.selected = new;
        }
    }

    /// What dropping `m` on the main track at `at` would do (see
    /// `tracks::main_drop`), with the free track above worked out.
    pub(crate) fn main_drop_at(&self, at: Time, m: &MediaItem, pps: f32) -> tracks::MainDrop {
        let tl = &self.project.timeline;
        if !m.has_video || !tl.span_at(at).is_some_and(|span| {
            let margin = Time::from_secs(tracks::insert_margin((span.end - span.start).secs(), pps));
            at - span.start > margin && span.end - at > margin
        }) {
            return tracks::MainDrop::Insert;
        }
        let taken: Vec<(i32, f64, f64)> = tl
            .connected
            .iter()
            .filter(|c| c.lane > 0)
            .filter_map(|c| tl.connected_start(c).map(|s| (c.lane, s.secs(), (s + c.duration).secs())))
            .collect();
        let lane = tracks::free_lane(&taken, at.secs(), (at + Self::placement_duration(m)).secs());
        tracks::MainDrop::Cover(lane)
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
        let mut range = self.selection();
        if let Some(tid) = self.ti.selected {
            if range.len() > 1 && !range.contains(&tid) {
                // Keep any concurrently selected title if multi-selecting
            } else if range.is_empty() {
                range.push(tid);
            }
        }
        self.tracks.multi.clear();
        if range.len() > 1 {
            self.selected = None;
            if self.ti.selected.is_some_and(|tid| range.contains(&tid)) {
                self.ti.selected = None;
            }
            self.edit(&format!("Deleted {} items", range.len()), |t| {
                // Delete titles and connected clips before storyline clips so re-anchoring never skips anything.
                for &id in &range {
                    if t.title(id).is_some() {
                        let _ = t.remove_title(id);
                    }
                }
                for &id in &range {
                    if t.connected.iter().any(|c| c.id == id) {
                        let _ = t.remove_connected(id);
                    }
                }
                for &id in &range {
                    if t.index_of(id).is_ok() {
                        let _ = t.remove_keep_unlinked(id);
                    }
                }
                Ok(())
            });
            self.playhead = self.playhead.min(self.project.timeline.duration());
            return;
        }
        let Some(id) = self.selected.take() else { return };
        self.edit("Deleted clip", |t| {
            t.remove_keep_unlinked(id)
                .map(|_| ())
                .or_else(|_| t.remove_connected(id).map(|_| ()))
                .or_else(|_| t.remove_title(id).map(|_| ()))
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

    /// Returns the main-track parent clip ID if `conn_id` is a detached audio clip
    /// that can be re-attached back onto `Main aud (A1)`.
    pub(crate) fn reattach_target_for(&self, conn_id: ClipId) -> Option<ClipId> {
        let tl = &self.project.timeline;
        let c = tl.connected.iter().find(|c| c.id == conn_id)?;
        if !retrocut_core::timeline::lane_is_sound(c.lane) {
            return None;
        }
        if let Ok(i) = tl.index_of(c.anchor) {
            let p = &tl.clips[i];
            if p.audio_detached && p.media == c.media {
                return Some(p.id);
            }
        }
        None
    }

    /// Re-attaches a detached connected audio clip back onto its parent clip on `Main aud (A1)`.
    pub(crate) fn reattach_audio_to_main(&mut self, conn_id: ClipId, parent_id: ClipId) {
        let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == conn_id).cloned() else {
            return;
        };
        let mut sound = c.sound;
        sound.mute = false;
        let ok = self.edit("Re-attached audio to A1", |t| {
            let i = t.index_of(parent_id)?;
            t.clips[i].audio_detached = false;
            t.clips[i].sound = sound;
            t.remove_connected(conn_id)?;
            Ok(())
        });
        if ok.is_some() {
            self.selected = Some(parent_id);
        }
    }

    pub(crate) fn detach_connected_audio(&mut self, id: ClipId, target_lane: Option<i32>, target_time: Option<Time>) {
        let Some(c) = self.project.timeline.connected.iter().find(|c| c.id == id).cloned() else {
            return;
        };
        if !retrocut_core::timeline::is_picture_lane(c.lane) || c.sound.mute || !self.project.media(c.media).is_some_and(|m| m.has_audio) {
            return;
        }
        let default_lane = self
            .sound_parts()
            .into_iter()
            .find(|(cid, _)| *cid == id)
            .map_or(-c.lane, |(_, r)| r);
        let lane = target_lane.unwrap_or(default_lane).min(-1);
        let new = self.edit("Unlinked audio from video", |t| {
            let orig = t.connected.iter_mut().find(|x| x.id == id).ok_or(EditError::NoSuchClip(id))?;
            let saved_sound = orig.sound.clone();
            orig.sound.mute = true;
            let aid = t.connect(
                c.anchor,
                c.offset,
                c.media,
                &format!("{} (Audio)", c.name),
                c.source_in,
                c.duration,
                lane,
            )?;
            if let Some(ac) = t.connected.iter_mut().find(|x| x.id == aid) {
                ac.sound = saved_sound;
            }
            if let Some(at) = target_time {
                t.move_connected(aid, at, Some(lane))?;
            }
            Ok(aid)
        });
        if new.is_some() {
            self.selected = new;
            self.status = "Unlinked audio onto its own track".into();
        }
    }

    pub(crate) fn delete_audio_only(&mut self, id: ClipId) {
        let targets = if self.tracks.multi.contains(&id) && self.tracks.multi.len() > 1 {
            self.tracks.multi.clone()
        } else {
            vec![id]
        };
        let has_audio: std::collections::HashSet<MediaId> = self
            .project
            .media
            .iter()
            .filter(|m| m.has_audio)
            .map(|m| m.id)
            .collect();
        let count = self.edit("Deleted clip audio", |t| {
            let mut n = 0usize;
            // Selected sound already on a row of its own goes entirely.
            let sound_only: Vec<ClipId> = t
                .connected
                .iter()
                .filter(|c| targets.contains(&c.id) && retrocut_core::timeline::lane_is_sound(c.lane))
                .map(|c| c.id)
                .collect();
            for cid in &sound_only {
                t.remove_connected(*cid)?;
                n += 1;
            }
            for cid in &targets {
                if let Ok(i) = t.index_of(*cid) {
                    let c = &mut t.clips[i];
                    if has_audio.contains(&c.media) && (!c.audio_detached || !c.sound.mute) {
                        c.audio_detached = true;
                        c.sound.mute = true;
                        n += 1;
                    }
                } else if let Some(c) = t.connected.iter_mut().find(|x| x.id == *cid) {
                    if retrocut_core::timeline::is_picture_lane(c.lane) && has_audio.contains(&c.media) && !c.sound.mute {
                        c.sound.mute = true;
                        n += 1;
                    }
                }
            }
            if n == 0 {
                return Err(EditError::NoSuchClip(id));
            }
            Ok(n)
        });
        match count {
            Some(1) => self.status = "Removed the audio from 1 clip".into(),
            Some(n) => self.status = format!("Removed the audio from {n} clips"),
            None => self.status = "None of the selected clips has sound left to remove.".into(),
        }
    }

    pub(crate) fn split(&mut self) {
        let at = self.playhead;
        if self.tracks.multi.len() > 1 {
            // Every selected clip under the playhead, on whatever row.
            let ids = self.tracks.multi.clone();
            let cut = self.edit("Cut the selected clips at the playhead", |t| {
                let mut n = 0;
                for &id in &ids {
                    if t.span_at(at).is_some_and(|s| s.id == id) && t.split_at(at).is_ok() {
                        n += 1;
                    } else if t.split_connected_at(id, at).is_ok() {
                        n += 1;
                    }
                }
                if n == 0 { Err(retrocut_core::EditError::NothingThere) } else { Ok(n) }
            });
            self.status = match cut {
                Some(n) => format!("Cut {n} selected clip{} at the playhead", if n == 1 { "" } else { "s" }),
                None => "None of the selected clips is under the playhead.".into(),
            };
            return;
        }
        self.split_clip_or_playhead(self.selected, at);
    }

    pub(crate) fn split_clip_or_playhead(&mut self, preferred: Option<ClipId>, at: Time) {
        // 1. If a specific connected clip is selected/clicked and spans `at`, split it.
        if let Some(id) = preferred {
            let on_conn = self
                .project
                .timeline
                .connected
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| self.project.timeline.connected_start(c).map(|s| s < at && at < s + c.duration))
                .unwrap_or(false);
            if on_conn {
                if let Some((_, right)) = self.edit("Split overlay clip", |t| t.split_connected_at(id, at)) {
                    self.selected = Some(right);
                }
                return;
            }
            // If a specific storyline clip is selected/clicked and spans `at`, split V1.
            let on_story = self
                .project
                .timeline
                .span_of(id)
                .map(|s| s.start < at && at < s.end)
                .unwrap_or(false);
            if on_story {
                if let Some((_, right)) = self.edit("Split at playhead", |t| t.split_at(at)) {
                    self.selected = Some(right);
                }
                return;
            }
        }
        // 2. Otherwise, if a visible V2+ video overlay covers `at`, split the topmost one if V1 is a background/still or nothing is selected.
        let top_conn = self
            .project
            .timeline
            .connected
            .iter()
            .filter(|c| retrocut_core::timeline::is_picture_lane(c.lane) && !self.track_hidden(tracks::Track::from_lane(c.lane)))
            .filter(|c| {
                self.project
                    .timeline
                    .connected_start(c)
                    .is_some_and(|s| s < at && at < s + c.duration)
            })
            .max_by_key(|c| c.lane)
            .map(|c| c.id);
        let v1_is_bg_or_still = self
            .project
            .timeline
            .span_at(at)
            .and_then(|s| self.project.timeline.clip(s.id))
            .and_then(|c| self.project.media(c.media))
            .is_some_and(|m| m.still || retrocut_media::background::is_generated(&m.path));
        if let Some(conn_id) = top_conn.filter(|_| v1_is_bg_or_still || self.project.timeline.span_at(at).is_none()) {
            if let Some((_, right)) = self.edit("Split overlay clip", |t| t.split_connected_at(conn_id, at)) {
                self.selected = Some(right);
            }
            return;
        }
        // 3. Fall back to splitting V1 (or any connected clip if V1 can't be split).
        if let Some((_, right)) = self.edit("Split at playhead", |t| {
            t.split_at(at).or_else(|e| {
                if let Some(cid) = top_conn {
                    t.split_connected_at(cid, at)
                } else {
                    Err(e)
                }
            })
        }) {
            self.selected = Some(right);
        }
    }

    /// Split the timeline at `[ra, rb]` and apply `speed` (e.g. 0.25 snail, 2.0/4.0 fire, -1.0 reverse)
    /// to every clip whose midpoint falls inside the highlighted range.
    pub(crate) fn retime_range(&mut self, ra: Time, rb: Time, speed: f32) {
        if rb <= ra + Time::from_secs(0.05) {
            return;
        }
        let label = if speed < 0.0 {
            format!("Reverse range ({:.2}×)", speed.abs())
        } else {
            format!("Retime range ({:.2}×)", speed)
        };
        let _ = self.edit(&label, |t| {
            for boundary in [ra, rb] {
                let _ = t.split_at(boundary);
                let conn_hits: Vec<ClipId> = t
                    .connected
                    .iter()
                    .filter_map(|c| {
                        let s = t.connected_start(c)?;
                        (s < boundary && boundary < s + c.duration).then_some(c.id)
                    })
                    .collect();
                for cid in conn_hits {
                    let _ = t.split_connected_at(cid, boundary);
                }
            }
            let mut target_ids: Vec<ClipId> = Vec::new();
            let mut cursor = Time::ZERO;
            for c in &t.clips {
                let mid = cursor + Time::from_secs(c.duration.secs() * 0.5);
                if mid >= ra && mid <= rb {
                    target_ids.push(c.id);
                }
                cursor += c.duration;
            }
            for c in &t.connected {
                if let Some(s) = t.connected_start(c) {
                    let mid = s + Time::from_secs(c.duration.secs() * 0.5);
                    if mid >= ra && mid <= rb {
                        target_ids.push(c.id);
                    }
                }
            }
            for cid in target_ids {
                if let Some(fx) = t.effects_mut(cid) {
                    if (speed - 1.0).abs() < 0.01 {
                        fx.retain(|e| e.kind != "speed");
                    } else if let Some(existing) = fx.iter_mut().find(|e| e.kind == "speed") {
                        existing.amount = speed;
                        existing.on = true;
                    } else {
                        fx.push(retrocut_core::Effect {
                            kind: "speed".into(),
                            amount: speed,
                            on: true,
                            ..Default::default()
                        });
                    }
                }
            }
            Ok(())
        });
        self.tracks.range = None;
        self.tracks.range_anchor = None;
        self.rev += 1;
        self.dirty = true;
        self.status = format!("Applied {label} from {} to {}", ra.timecode(), rb.timecode());
    }

    /// Freeze the frame at `ra` for the highlighted range duration `(rb - ra)`.
    pub(crate) fn freeze_range(&mut self, ra: Time, rb: Time) {
        let hold = (rb - ra).secs().max(0.2);
        self.freeze_frame_for_clip(self.selected, ra, hold);
        self.tracks.range = None;
        self.tracks.range_anchor = None;
    }

    pub(crate) fn insert_gap_at_playhead(&mut self, secs: f64) {
        let secs = secs.clamp(0.05, 3600.0);
        let dur = Time::from_secs(secs);
        let max_dur = Time::from_secs(24.0 * 3600.0);
        let gap_media = self.add_background(retrocut_media::background::Background::Color([0, 0, 0]));
        let at = self.playhead;
        let new_id = self.edit("Inserted gap (blank silence)", |t| {
            let idx = if t.clips.is_empty() || at >= t.storyline_duration() - Time::from_secs(0.005) {
                t.clips.len()
            } else if at <= Time::from_secs(0.005) {
                0
            } else {
                let spans = t.spans();
                if let Some(s) = spans.iter().find(|s| (s.start.secs() - at.secs()).abs() <= 0.005) {
                    s.index
                } else if let Some(s) = spans.iter().find(|s| (s.end.secs() - at.secs()).abs() <= 0.005) {
                    s.index + 1
                } else {
                    t.split_at(at)?;
                    t.spans()
                        .into_iter()
                        .find(|s| (s.start.secs() - at.secs()).abs() < 0.02)
                        .map_or(t.clips.len(), |s| s.index)
                }
            };
            t.insert(idx, gap_media, "Gap", Time::ZERO, dur, max_dur)
        });
        if new_id.is_some() {
            self.selected = new_id;
            self.status = format!("Inserted {secs:.1}s gap (black + silence) — drag its edge to resize");
        }
    }

    pub(crate) fn freeze_frame_at_playhead(&mut self, hold_secs: f64) {
        self.freeze_frame_for_clip(self.selected, self.playhead, hold_secs);
    }

    pub(crate) fn freeze_frame_for_clip(&mut self, preferred: Option<ClipId>, at: Time, hold_secs: f64) {
        let hold_secs = hold_secs.max(0.2);
        let hold_dur = Time::from_secs(hold_secs);
        let has_video = |m| self.project.media(m).is_some_and(|x| x.has_video);
        let tl = &self.project.timeline;

        // Resolve target video clip `(id, is_storyline, media_id, clip_name, tl_start, source_in, duration)`.
        let mut target: Option<(ClipId, bool, MediaId, String, Time, Time, Time)> = None;
        if let Some(id) = preferred {
            if let Some(c) = tl.connected.iter().find(|c| c.id == id && retrocut_core::timeline::is_picture_lane(c.lane) && has_video(c.media)) {
                if let Some(s) = tl.connected_start(c).filter(|&s| s <= at && at <= s + c.duration) {
                    target = Some((c.id, false, c.media, c.name.clone(), s, c.source_in, c.duration));
                }
            }
            if target.is_none() {
                if let Ok(sp) = tl.span_of(id) {
                    if let Some(c) = tl.clip(id).filter(|c| has_video(c.media)) {
                        if sp.start <= at && at <= sp.end {
                            target = Some((c.id, true, c.media, c.name.clone(), sp.start, c.source_in, c.duration));
                        }
                    }
                }
            }
        }
        if target.is_none() {
            let v1_is_bg_or_still = tl
                .span_at(at)
                .and_then(|s| tl.clip(s.id))
                .and_then(|c| self.project.media(c.media))
                .is_some_and(|m| m.still || retrocut_media::background::is_generated(&m.path));
            let top_conn = tl
                .connected
                .iter()
                .filter(|c| retrocut_core::timeline::is_picture_lane(c.lane) && has_video(c.media) && !self.track_hidden(tracks::Track::from_lane(c.lane)))
                .filter_map(|c| {
                    tl.connected_start(c)
                        .filter(|&s| s <= at && at <= s + c.duration)
                        .map(|s| (c, s))
                })
                .max_by_key(|(c, _)| c.lane);
            if let Some((c, s)) = top_conn.filter(|_| v1_is_bg_or_still || tl.span_at(at).is_none()) {
                target = Some((c.id, false, c.media, c.name.clone(), s, c.source_in, c.duration));
            }
        }
        if target.is_none() {
            let probe_t = if tl.duration() > Time::ZERO {
                at.min(tl.duration() - Time::from_frames(1, 600, 1))
            } else {
                at
            };
            if let Some(sp) = tl.span_at(probe_t) {
                if let Some(c) = tl.clip(sp.id).filter(|c| has_video(c.media)) {
                    target = Some((c.id, true, c.media, c.name.clone(), sp.start, c.source_in, c.duration));
                }
            }
        }

        let Some((target_id, is_story, orig_media_id, orig_name, tl_start, source_in, clip_dur)) = target else {
            self.status = "Put the playhead over a video clip to freeze a frame (F).".into();
            return;
        };
        let Some(media) = self.project.media(orig_media_id).cloned() else { return };
        let local_t = (at - tl_start).clamp(Time::ZERO, clip_dur);
        let src_time = source_in + local_t;

        let freeze_media_id = if media.still && !retrocut_media::background::is_generated(&media.path) {
            media.id
        } else {
            let dir = std::env::temp_dir().join("AntonCut-freezes");
            let _ = std::fs::create_dir_all(&dir);
            let out_path = dir.join(format!(
                "freeze_{}_{}_{}.png",
                target_id,
                (src_time.secs() * 1000.0).round() as u64,
                self.project.media.len() + 1
            ));
            let fmt = self.project.format().clone();
            let fps = (fmt.fps_num.max(1), fmt.fps_den.max(1));
            let mut cmd = retrocut_media::command("ffmpeg");
            cmd.args(["-y", "-v", "error", "-nostdin"]);
            if let Some(bg) = retrocut_media::background::parse(&media.path) {
                cmd.args(retrocut_media::background::input_args_with_speed(
                    bg,
                    (fmt.width, fmt.height),
                    fps,
                    0.2,
                    src_time.secs(),
                    1.0,
                ));
            } else {
                cmd.args([
                    "-ss".to_string(),
                    format!("{:.4}", src_time.secs().max(0.0)),
                    "-i".to_string(),
                    media.path.to_string_lossy().into_owned(),
                ]);
            }
            cmd.args(["-frames:v", "1"]).arg(&out_path);
            let ok = cmd
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success() && out_path.is_file());
            if !ok {
                self.status = "Could not capture the freeze frame with ffmpeg.".into();
                return;
            }
            let stem = std::path::Path::new(&orig_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&orig_name);
            let mid = self.project.add_media(MediaItem {
                id: 0,
                path: out_path,
                name: format!("❄ {stem} ({:.1}s)", src_time.secs()),
                duration: hold_dur,
                width: if media.width > 0 { media.width } else { fmt.width.max(1280) },
                height: if media.height > 0 { media.height } else { fmt.height.max(720) },
                fps: if media.fps > 0.0 { media.fps } else { 30.0 },
                has_video: true,
                has_audio: false,
                vfr: false,
                still: true,
                codec: "png".into(),
            });
            self.queue_assets(mid);
            mid
        };

        let freeze_label = format!("❄ {orig_name} (Freeze)");
        let created = self.edit(&format!("Freeze frame ({hold_secs:.1}s)"), |t| {
            let grade = t.grade(target_id).cloned().unwrap_or_default();
            let raw_motion = t.motion(target_id).cloned().unwrap_or_default();
            let motion = if !raw_motion.keys.is_empty() {
                retrocut_core::Motion { base: raw_motion.at(local_t.secs()), keys: Vec::new() }
            } else {
                raw_motion
            };
            let mut effects = t.effects(target_id).cloned().unwrap_or_default();
            effects.retain(|e| e.kind != "speed");

            if is_story {
                let sp = t.span_of(target_id)?;
                let eps = Time::from_secs(0.04);
                let ins_idx = if at > sp.start + eps && at < sp.end - eps {
                    let (left_id, _) = t.split_at(at)?;
                    t.index_of(left_id)? + 1
                } else if (at - sp.start).secs().abs() <= 0.04 {
                    sp.index
                } else {
                    sp.index + 1
                };
                let fid = t.insert(
                    ins_idx,
                    freeze_media_id,
                    &freeze_label,
                    Time::ZERO,
                    hold_dur,
                    Time::from_secs(3600.0),
                )?;
                if let Some(fc) = t.clips.get_mut(ins_idx) {
                    fc.grade = grade;
                    fc.motion = motion;
                    fc.effects = effects;
                }
                Ok(fid)
            } else {
                let (c_lane, c_anchor, c_dur) = t
                    .connected
                    .iter()
                    .find(|c| c.id == target_id)
                    .map(|c| (c.lane, c.anchor, c.duration))
                    .ok_or(EditError::NoSuchClip(target_id))?;
                let eps = Time::from_secs(0.04);
                let c_start = tl_start;
                if at > c_start + eps && at < c_start + c_dur - eps {
                    let _ = t.split_connected_at(target_id, at)?;
                }
                // Push overlay clips at or after `at` on the same lane right by `hold_dur` so the freeze slots in cleanly.
                let push_ids: Vec<ClipId> = t
                    .connected
                    .iter()
                    .filter(|c| c.lane == c_lane)
                    .filter_map(|c| t.connected_start(c).filter(|&s| s >= at - eps).map(|_| c.id))
                    .collect();
                for pid in push_ids {
                    if let Some(pc) = t.connected.iter_mut().find(|x| x.id == pid) {
                        pc.offset += hold_dur;
                    }
                }
                let spans = t.spans();
                let (anchor, offset) = spans
                    .iter()
                    .find(|s| at >= s.start && at < s.end)
                    .map(|s| (s.id, (at - s.start).max(Time::ZERO)))
                    .unwrap_or_else(|| {
                        let a_start = t.span_of(c_anchor).map_or(Time::ZERO, |s| s.start);
                        (c_anchor, (at - a_start).max(Time::ZERO))
                    });
                let fid = t.connect(anchor, offset, freeze_media_id, &freeze_label, Time::ZERO, hold_dur, c_lane)?;
                if let Some(fc) = t.connected.iter_mut().find(|x| x.id == fid) {
                    fc.grade = grade;
                    fc.motion = motion;
                    fc.effects = effects;
                }
                Ok(fid)
            }
        });
        if let Some(fid) = created {
            self.selected = Some(fid);
            self.tracks.multi = vec![fid];
            self.t.selected = None;
            self.ti.selected = None;
            self.status = format!("Inserted {hold_secs:.1}s freeze frame at {}", at.timecode());
        }
    }

    fn delete_range(&mut self, a: Time, b: Time) {
        if b <= a {
            return;
        }
        self.edit("Delete range", |t| {
            // Split and remove any connected clips in [a, b] first.
            let conn_ids: Vec<ClipId> = t.connected.iter().map(|c| c.id).collect();
            for cid in conn_ids {
                let _ = t.split_connected_at(cid, b);
                let _ = t.split_connected_at(cid, a);
            }
            let remove_conn: Vec<ClipId> = t
                .connected
                .iter()
                .filter(|c| {
                    t.connected_start(c)
                        .is_some_and(|s| s >= a && s + c.duration <= b)
                })
                .map(|c| c.id)
                .collect();
            for cid in remove_conn {
                let _ = t.remove_connected(cid);
            }
            let _ = t.split_at(b);
            let _ = t.split_at(a);
            // Clips that carry on after the range (the rest of a song, a
            // voiceover) were attached to footage inside it and would be
            // deleted with it. Attach them to the footage after it, so they
            // close up with everything else.
            let after: Vec<(ClipId, Time)> = t
                .connected
                .iter()
                .filter_map(|c| {
                    let s = t.connected_start(c)?;
                    (s >= b - Time::from_secs(1e-4)).then_some((c.id, s))
                })
                .collect();
            for (cid, s) in after {
                let _ = t.move_connected(cid, s, None);
            }
            let ids: Vec<_> = t
                .spans()
                .into_iter()
                .filter(|s| s.start >= a && s.end <= b)
                .map(|s| s.id)
                .collect();
            for id in ids {
                let _ = t.remove(id);
            }
            Ok(())
        });
        self.seek(a);
    }

    fn nudge(&mut self, by: isize) {
        let Some(id) = self.selected.or_else(|| self.ti.selected) else { return };
        // On the main track a clip swaps places with its neighbour.
        if let Ok(i) = self.project.timeline.index_of(id) {
            let to = i.saturating_add_signed(by);
            self.edit("Moved clip", |t| t.move_clip(id, to));
            return;
        }
        // Anywhere else (overlays, sound, backgrounds, titles) the selection
        // moves one frame at a time.
        let f = self.project.format();
        let frame = Time::from_frames(1, i64::from(f.fps_num.max(1)), i64::from(f.fps_den.max(1)));
        let step = |at: Time| if by < 0 { (at - frame).max(Time::ZERO) } else { at + frame };
        let ids = if self.tracks.multi.contains(&id) { self.tracks.multi.clone() } else { vec![id] };
        let name = if by < 0 { "Nudged a frame earlier" } else { "Nudged a frame later" };
        self.edit(name, |t| {
            for &cid in &ids {
                if let Some(start) = t.connected.iter().find(|c| c.id == cid).and_then(|c| t.connected_start(c)) {
                    t.move_connected(cid, step(start), None)?;
                } else if let Some(start) = t.title(cid).and_then(|ti| t.title_start(ti)) {
                    t.move_title(cid, step(start))?;
                }
            }
            Ok(())
        });
    }

    fn undo(&mut self) {
        self.stop_playback();
        let name = step_name(self.history.undo_name());
        if self.history.undo(&mut self.project.timeline) {
            self.rev += 1;
            self.status = format!("Undid: {name}. Redo (Ctrl+Y) puts it back.");
            self.dirty = true;
            self.selected = None;
        }
    }

    fn redo(&mut self) {
        self.stop_playback();
        let name = step_name(self.history.redo_name());
        if self.history.redo(&mut self.project.timeline) {
            self.rev += 1;
            self.status = format!("Redid: {name}.");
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
        if !self.x.settings.no_auto_proxies {
            self.proxies.ask(m);
        }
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
        self.reset_caption_job();
        self.epoch += 1;
        self.epoch_live.store(self.epoch, Relaxed);
        self.strips.clear();
        self.waves.clear();
        for m in &self.project.media {
            self.queue_assets(m.id);
        }
    }

    /// File > Close Project: asks to save first (or says everything is saved), shows
    /// "Saving…" then a green tick, then goes back to the Home page.
    fn close_project_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_close_project {
            return;
        }
        let saving_id = egui::Id::new("saving_close_project_at");
        let saving_at: Option<std::time::Instant> = ctx.data_mut(|d| d.get_temp(saving_id));
        let (mut go, mut save_and_go, mut stay) = (false, false, false);
        egui::Window::new("Close project?")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(320.0);
                if let Some(t0) = saving_at {
                    let elapsed = t0.elapsed().as_secs_f32();
                    ui.horizontal(|ui| {
                        if elapsed < 0.25 {
                            ui.spinner();
                            ui.label(egui::RichText::new("Saving…").strong().color(Color32::WHITE));
                        } else {
                            ui.label(egui::RichText::new("✓ Okay, everything has been saved.").strong().color(Color32::from_rgb(90, 220, 140)));
                        }
                    });
                    ctx.request_repaint();
                    if elapsed >= 0.75 {
                        go = true;
                    }
                    return;
                }
                if self.dirty {
                    ui.label("You have unsaved changes. Would you like to save before closing this project?");
                } else {
                    ui.label(if self.tabs.count() > 1 { "Everything is saved. Close this project? The other open projects stay open." } else { "Everything is saved. Close this project and go back to Home?" });
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if self.dirty {
                        let save_btn = egui::Button::new(egui::RichText::new("Save & Close").strong().color(Color32::WHITE)).fill(Color32::from_rgb(37, 99, 235));
                        if ui.add(save_btn).clicked() {
                            save_and_go = true;
                        }
                        if ui.button("Don't Save").clicked() {
                            go = true;
                        }
                    } else {
                        let close_btn = egui::Button::new(egui::RichText::new("Close Project").strong().color(Color32::WHITE)).fill(Color32::from_rgb(37, 99, 235));
                        if ui.add(close_btn).clicked() {
                            go = true;
                        }
                    }
                    if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        stay = true;
                    }
                });
            });
        if save_and_go {
            self.save(false);
            if self.dirty {
                // Saving was cancelled (no file name chosen): stay in the project.
                self.confirm_close_project = false;
            } else {
                ctx.data_mut(|d| d.insert_temp(saving_id, std::time::Instant::now()));
                ctx.request_repaint();
            }
        } else if go {
            ctx.data_mut(|d| d.remove::<std::time::Instant>(saving_id));
            self.confirm_close_project = false;
            self.close_tab();
        } else if stay {
            ctx.data_mut(|d| d.remove::<std::time::Instant>(saving_id));
            self.confirm_close_project = false;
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

    /// Start a new project. The one on screen stays open in its own tab.
    fn new_project(&mut self) {
        self.make_room();
        self.reset_project();
    }

    /// Put an empty project on screen in place of the one there.
    fn reset_project(&mut self) {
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
        self.tracks.multi.clear();
        self.version_since = None;
        self.playhead = Time::ZERO;
        self.shown = None;
        self.viewer_frame_time = None;
        self.rev += 1;
        self.status = "New project".into();
    }

    /// Pause, leaving the playhead where playback had got to.
    fn stop_playback(&mut self) {
        if let Some(at) = self.player.pause() {
            self.playhead = at;
            self.shown = None;
        }
    }

    /// The plan for the viewer: with the grades, unless the Look page's
    /// before / after is showing the original.
    fn view_plan(&self) -> retrocut_playback::Plan {
        self.view_plan_for(&self.project)
    }

    /// The preview's plan before any copies are swapped in: what the render
    /// cache names its shots by.
    pub(crate) fn preview_plan_raw(&self) -> retrocut_playback::Plan {
        self.raw_plan_for(&self.project)
    }

    fn raw_plan_for(&self, project: &Project) -> retrocut_playback::Plan {
        let mut plan = retrocut_playback::plan(project);
        let fmt = project.format();
        plan.size = match self.preview_quality {
            PreviewQuality::Fast => retrocut_playback::decode::fit(fmt.width, fmt.height, retrocut_playback::PREVIEW_MAX),
            PreviewQuality::High => retrocut_playback::decode::fit_inside(fmt.width, fmt.height, (1280, 720)),
            PreviewQuality::Full => (fmt.width.max(16), fmt.height.max(16)),
        };
        plan
    }

    fn view_plan_for(&self, project: &Project) -> retrocut_playback::Plan {
        let mut plan = self.raw_plan_for(project);
        // Heavy shots already rendered play as they are (see render_cache).
        if !self.lk.compare && self.lk.live_target.is_none() {
            self.use_render_cache(&mut plan);
        }
        let use_proxy = self.preview_quality == PreviewQuality::Fast;
        let live_span = self.lk.live_target.map(|(_, a, b)| (a, b));
        // `len` is how long the segment plays, to find a chunk copy of a long
        // capture that holds all of it (see proxy_ui).
        let swap_proxy = |s: &mut retrocut_playback::VideoSource, len: f64| {
            if use_proxy && !s.still {
                if let Some(proxy) = retrocut_media::cache::existing_proxy(&s.path) {
                    s.path = proxy;
                } else {
                    let speed = s.effects.iter().find(|e| e.on && e.kind == "speed").map_or(1.0, |e| (e.amount as f64).abs());
                    let from = s.source_in.secs();
                    let chunk = retrocut_media::cache::chunk_for(from, from + len * speed)
                        .and_then(|k| Some((k, retrocut_media::cache::existing_chunk_proxy(&s.path, k)?)));
                    if let Some((k, proxy)) = chunk {
                        s.path = proxy;
                        s.source_in = s.source_in - Time::from_secs(k as f64 * retrocut_media::cache::CHUNK_STEP);
                    }
                }
            }
            if self.lk.compare {
                s.grade = None;
            }
        };
        for seg in &mut plan.video {
            let is_live = live_span.is_some_and(|(a, b)| seg.start >= a && seg.end <= b);
            let len = (seg.end - seg.start).secs();
            if let Some(s) = &mut seg.source {
                swap_proxy(s, len);
                if is_live {
                    s.grade = None;
                }
            }
            if let Some(to) = seg.blend.as_mut().and_then(|b| b.to.as_mut()) {
                swap_proxy(to, len);
            }
            for o in &mut seg.overlays {
                swap_proxy(&mut o.src, len);
                if let Some(to) = o.blend.as_mut().and_then(|b| b.to.as_mut()) {
                    swap_proxy(&mut to.src, len);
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
        let mut plan = self.view_plan();
        if self.preview_quality == PreviewQuality::Fast
            && plan.video.iter().any(|segment| segment.layered() || segment.blend.is_some())
        {
            plan.size = retrocut_playback::decode::fit(plan.size.0, plan.size.1, (768, 432));
        }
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
        let scopes_active = self.page == Page::Look || (self.page == Page::Edit && self.show_inspector && self.right_tab == 1);
        if scopes_active != self.viewer_scopes_active {
            self.viewer_scopes_active = scopes_active;
            self.shown = None;
            self.lk.scope = None;
            self.lk.live.frame = None;
        }
        let prev_live = self.lk.live_target;
        self.update_live_target();
        if self.lk.live_target != prev_live {
            self.shown = None;
        }
        self.collect_motion_preview(ctx);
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
        } else {
            let display_time = self.skim.unwrap_or(self.playhead);
            let dragging = ctx.input(|i| i.pointer.primary_down())
                && (self.motion_edit_pending() || self.fx_edit_pending() || self.look_edit_pending());
            if !dragging && self.shown != Some((display_time, self.rev)) {
                self.shown = Some((display_time, self.rev));
                let plan = self.view_plan();
                self.player.show(&plan, display_time);
            }
        }
        self.collect_assets(ctx);
        self.collect_borders();
        self.collect_transition_previews(ctx);
        self.settle_title_edits(ctx);
        self.settle_look_edits(ctx);
        self.settle_fx_edits(ctx);
        self.settle_sound_edits(ctx);
        self.settle_motion_edits(ctx);
        self.background(ctx);
        if let Some(frame) = self.player.poll().filter(|frame| {
            self.player.is_playing() || self.shown == Some((frame.time, self.rev))
        }) {
            self.viewer_frame_time = Some(frame.time);
            if frame.is_blank() {
                self.texture = None;
                self.lk.scope = None;
                self.lk.live.frame = None;
            } else {
                if scopes_active {
                    self.lk.live.set_frame(frame.time, frame.width, frame.height, &frame.rgba);
                    let cb = self.live_callback();
                    self.lk.scope = look_ui::ScopeData::from_rgba_params(
                        frame.width,
                        frame.height,
                        &frame.rgba,
                        cb.as_ref().map(|c| &c.params),
                    );
                }
                let image = egui::ColorImage::from_rgba_unmultiplied(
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
                cmd && i.key_pressed(Key::B),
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
        // Tab: focus layout. The side panels go, so the viewer and the
        // timeline get the whole window; Tab again brings them back.
        // Used up here, so it doesn't also move the keyboard focus to a button.
        // Tab is taken out of the input before egui sees it (see
        // `raw_input_hook`), so it doesn't also move the keyboard focus.
        if std::mem::take(&mut self.tab_pressed) {
            self.toggle_focus_layout();
        }
        if ctx.input(|i| (!i.modifiers.command && !i.modifiers.alt && i.key_pressed(Key::F12)) || (self.viewer_fullscreen && i.key_pressed(Key::Escape))) {
            self.viewer_fullscreen = !self.viewer_fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.viewer_fullscreen));
        }
        if !self.viewer_fullscreen && ctx.input(|i| i.key_pressed(Key::F11)) {
            let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Comma)) {
            self.h.prefs = true;
        }
        if self.page == Page::Look && ctx.input(|i| i.key_pressed(Key::Backslash)) {
            self.lk.compare = !self.lk.compare;
            self.rev += 1;
        }
        let (group, link, fit, transition, copy_attrs, paste_attrs, insert_gap) = ctx.input(|i| {
            let m = i.modifiers;
            (
                !m.command && !m.alt && i.key_pressed(Key::G),
                m.command && m.alt && i.key_pressed(Key::L),
                m.shift && !m.command && i.key_pressed(Key::Z),
                m.command && !m.shift && i.key_pressed(Key::T),
                m.command && m.alt && i.key_pressed(Key::C),
                m.command && m.alt && i.key_pressed(Key::V),
                m.alt && !m.command && !m.shift && i.key_pressed(Key::W),
            )
        });
        // Ctrl+C / Ctrl+V reach the app as Copy and Paste events, not keys.
        // With Alt held they are Copy / Paste Attributes, handled below.
        let (copy_clips, paste_text, cut_clips) = ctx.input(|i| {
            let plain = !i.modifiers.alt;
            let copy = plain && i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let cut = plain && i.events.iter().any(|e| matches!(e, egui::Event::Cut));
            let paste = i.events.iter().find_map(|e| match e {
                egui::Event::Paste(text) if plain => Some(text.clone()),
                _ => None,
            });
            (copy || cut, paste, cut)
        });
        if copy_clips {
            self.copy_clips(ctx);
        }
        // Ctrl+X: what was just copied leaves the timeline.
        if cut_clips && !self.selection().is_empty() {
            self.delete_selected();
            self.status = "Cut: Ctrl+V puts it back at the playhead.".into();
        }
        if let Some(text) = paste_text {
            // Text from somewhere else is not clips: nothing to do with it.
            if let Some(board) = retrocut_core::Clipboard::from_text(&text) {
                self.paste_clips(&board);
            }
        }
        if copy_attrs {
            if let Some(id) = self.selected.or_else(|| self.look_target()) {
                self.copy_attributes(id);
            }
        }
        if paste_attrs {
            self.paste_attributes(self.selected);
        }
        if transition {
            self.add_default_transition();
        }
        if insert_gap {
            self.insert_gap_at_playhead(1.0);
        }
        if group {
            self.group_selection();
        }
        if link {
            // With several clips selected it glues them (as the menu and the
            // Learn page say); with one, it links or unlinks its sound.
            let ids = self.selection();
            if ids.len() >= 2 {
                self.edit("Linked selected clips", |t| {
                    t.link_selection(&ids);
                    Ok(())
                });
                self.status = format!("Linked {} items — moving any of them moves them together", ids.len());
            } else {
                self.toggle_link();
            }
        }
        if fit {
            self.zoom_to_fit();
        }
        // Ctrl + / Ctrl − zoom the timeline around the playhead. "+" comes in
        // as Equals or Plus depending on the keyboard layout. egui's own
        // Ctrl +/− UI zoom is turned off at start so the two don't fight.
        let (zoom_in, zoom_out, snap) = ctx.input(|i| {
            let m = i.modifiers;
            (
                m.command && (i.key_pressed(Key::Equals) || i.key_pressed(Key::Plus)),
                m.command && i.key_pressed(Key::Minus),
                !m.command && !m.alt && !m.shift && i.key_pressed(Key::N),
            )
        });
        if zoom_in {
            self.zoom_timeline(1.25, None);
        }
        if zoom_out {
            self.zoom_timeline(1.0 / 1.25, None);
        }
        if snap {
            self.toggle_snapping();
        }
        if del {
            // A range marked with I and O is deleted only with the Range tool,
            // or when nothing else is selected: a clip picked afterwards is
            // what the person means to delete.
            let picked = !self.selection().is_empty() || self.ti.selected.is_some() || self.t.selected.is_some();
            let range = self.tracks.range.filter(|_| self.tool == edit_tools::EditTool::Range || !picked);
            if let Some((ra, rb)) = range {
                self.tracks.range = None;
                self.delete_range(ra, rb);
            } else if !self.delete_selected_title() && !self.delete_selected_transition() {
                self.delete_selected();
            }
        }
        if split {
            self.split();
        }
        // B alone picks the Blade tool; B again (or Esc) puts it away.
        let (b, esc) = ctx.input(|i| (!i.modifiers.command && !i.modifiers.alt && i.key_pressed(Key::B), i.key_pressed(Key::Escape)));
        if b && self.tool != edit_tools::EditTool::Blade {
            self.tool = edit_tools::EditTool::Blade;
            self.status = "Blade (B) — click a clip to cut it there. B again or Esc to finish; Ctrl+B cuts at the playhead".into();
        } else if (b || esc) && self.tool == edit_tools::EditTool::Blade {
            self.tool = edit_tools::EditTool::Select;
            self.status = "Selection mode (A)".into();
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
        let (tool_a, tool_t, tool_r, tool_p, key_f, alt_g, key_j, key_k, key_l, key_i, key_o, clear_io, key_m, trim_s, trim_e, sel_v, sel_y, step_l, step_r, step_fl, step_fr) = ctx.input(|i| {
            let m = i.modifiers;
            let bare = !m.command && !m.alt && !m.shift;
            (
                bare && i.key_pressed(Key::A),
                bare && i.key_pressed(Key::T),
                bare && i.key_pressed(Key::R),
                bare && i.key_pressed(Key::P),
                bare && i.key_pressed(Key::F),
                m.alt && !m.command && i.key_pressed(Key::G),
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
        // Ctrl+A: every clip and title on the timeline (not while typing in a text box).
        if !ctx.wants_keyboard_input() && ctx.input(|i| i.modifiers.command && !i.modifiers.shift && !i.modifiers.alt && i.key_pressed(Key::A)) {
            self.select_all_clips();
        }
        if tool_a {
            self.tool = edit_tools::EditTool::Select;
            self.status = "Selection mode (A)".into();
        }
        if tool_t {
            self.tool = edit_tools::EditTool::Trim;
            self.status = "Trim Edit mode (T) — drag edges to Ripple, cuts to Roll, Alt+drag to Slip, Shift+Alt+drag to Slide".into();
        }
        if tool_r {
            self.tool = edit_tools::EditTool::Range;
            self.status = "Range Selection mode (R) — drag a range, then press Delete to ripple-cut".into();
        }
        if tool_p {
            self.tool = edit_tools::EditTool::Position;
            self.status = "Position mode (P) — drag storyline clips to any time leaving Gap Clips behind".into();
        }
        if key_f {
            self.freeze_frame_at_playhead(2.0);
        }
        if alt_g {
            self.compound_selection();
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
            if let (Some(a), Some(b)) = (self.mark_in, self.mark_out) {
                if b > a {
                    self.tracks.range = Some((a, b));
                }
            }
            self.status = format!("Marked In at {}", self.playhead.timecode());
        }
        if key_o {
            self.mark_out = Some(self.playhead);
            if let (Some(a), Some(b)) = (self.mark_in, self.mark_out) {
                if b > a {
                    self.tracks.range = Some((a, b));
                }
            }
            self.status = format!("Marked Out at {}", self.playhead.timecode());
        }
        if clear_io {
            self.mark_in = None;
            self.mark_out = None;
            self.tracks.range = None;
            self.tracks.range_anchor = None;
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

    /// The Timeline menu: edits that aren't needed every minute, so the
    /// toolbar under the viewer stays short.
    fn timeline_menu_bar(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("Timeline", |ui| {
            let lib = self.lib_selected;
            if ui.add_enabled(lib.is_some(), egui::Button::new("Add the picked media at the end")).clicked() {
                self.append_media(lib.unwrap_or_default());
                ui.close_menu();
            }
            if ui.add_enabled(lib.is_some(), egui::Button::new("Add the picked media at the playhead")).clicked() {
                self.connect_media(lib.unwrap_or_default());
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Freeze frame at the playhead   F").clicked() {
                self.freeze_frame_at_playhead(2.0);
                ui.close_menu();
            }
            if ui.button("Insert gap / blank silence (0.5s)")
                .on_hover_text("Inserts 0.5s of black video and silence at the playhead, pushing later clips down")
                .clicked()
            {
                self.insert_gap_at_playhead(0.5);
                ui.close_menu();
            }
            if ui.button("Insert gap / blank silence (1s)   Alt+W")
                .on_hover_text("Inserts 1s of black video and silence at the playhead, pushing later clips down")
                .clicked()
            {
                self.insert_gap_at_playhead(1.0);
                ui.close_menu();
            }
            if ui.button("Add marker   M").clicked() {
                self.add_marker_at_playhead();
                ui.close_menu();
            }
            if ui.button(commands::with_keys("Add a cross dissolve", commands::Cmd::CrossDissolve)).clicked() {
                self.add_default_transition();
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Group into a section   G").clicked() {
                self.group_selection();
                ui.close_menu();
            }
            if ui.button("Compound clip   Alt+G").clicked() {
                self.compound_selection();
                ui.close_menu();
            }
            ui.separator();
            let has_end = self.project.timeline.export_end.is_some();
            if ui.button(if has_end { "Clear the export end" } else { "Set the export end at the playhead" }).on_hover_text("Clips past this line are kept as scratch and left out of the export").clicked() {
                let ph = self.playhead;
                self.edit(if has_end { "Cleared the export end" } else { "Set the export end" }, |t| {
                    t.export_end = if has_end { None } else { Some(ph) };
                    Ok(())
                });
                ui.close_menu();
            }
            if ui.button("Lift the main track up a row").on_hover_text("Moves V1 up to V2 (and V2 to V3...) so a background can go underneath").clicked() {
                let bg_media = self.add_background(retrocut_media::background::Background::Color([0, 0, 0]));
                self.edit("Lifted video layers up (V1 → V2)", |t| t.shift_video_up(bg_media).map(|_| ()));
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Move the clip earlier   Alt+←").clicked() {
                self.nudge(-1);
                ui.close_menu();
            }
            if ui.button("Move the clip later   Alt+→").clicked() {
                self.nudge(1);
                ui.close_menu();
            }
        });
    }

    fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("AntonCut project", &["acproj", "rcproj"]).pick_file() {
            self.open(p);
        }
    }

    // ---- panels ----------------------------------------------------------

    fn file_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.menu_button("File", |ui| {
            if ui.button("New project…").on_hover_text("Pick a format and name on Home").clicked() {
                self.page = Page::Home;
                self.status = "New project: pick a format on the left.".into();
                ui.close_menu();
            }
            if ui.button(commands::with_keys("Open…", commands::Cmd::Open)).clicked() {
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
            if ui.button("Close Project").clicked() {
                self.confirm_close_project = true;
                ui.close_menu();
            }
            if ui.button(commands::with_keys("Save", commands::Cmd::Save)).clicked() {
                ui.close_menu();
                self.save(false);
            }
            if ui.button(commands::with_keys("Save as…", commands::Cmd::SaveAs)).clicked() {
                ui.close_menu();
                self.save(true);
            }
            if ui.button("Exit AntonCut").clicked() {
                self.confirm_close = true;
                ui.close_menu();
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
            ui.separator();
            if ui.button("Versions…").on_hover_text("Copies kept every 10 minutes of editing; open an older one").clicked() {
                ui.close_menu();
                self.versions_open = true;
            }
        });
        ui.menu_button("Edit", |ui| {
            let undo_tip = format!("Takes back: {}", step_name(self.history.undo_name()));
            if ui.add_enabled(self.history.can_undo(), egui::Button::new(commands::with_keys("Undo", commands::Cmd::Undo))).on_hover_text(undo_tip).clicked() {
                self.undo();
                ui.close_menu();
            }
            let redo_tip = format!("Puts back: {}", step_name(self.history.redo_name()));
            if ui.add_enabled(self.history.can_redo(), egui::Button::new(commands::with_keys("Redo", commands::Cmd::Redo))).on_hover_text(redo_tip).clicked() {
                self.redo();
                ui.close_menu();
            }
            if ui.button("History…").on_hover_text("Every undo step by name; click one to go back to it").clicked() {
                self.history_open = true;
                ui.close_menu();
            }
            ui.separator();
            if ui.add_enabled(self.selected.is_some(), egui::Button::new("Copy clip   Ctrl+C")).on_hover_text("Copy the selected clips, to paste here or in another open project").clicked() {
                self.copy_clips(ui.ctx());
                ui.close_menu();
            }
            if ui.add_enabled(self.tabs.board.is_some(), egui::Button::new("Paste clip   Ctrl+V")).on_hover_text("Paste at the playhead on a free row. Nothing under it is changed").clicked() {
                self.paste_last_copy();
                ui.close_menu();
            }
            if ui.add_enabled(self.selected.is_some(), egui::Button::new("Copy Attributes   Ctrl+Alt+C")).on_hover_text("Copy Motion, Colour Look, Effects and Sound from the selected clip").clicked() {
                if let Some(id) = self.selected {
                    self.copy_attributes(id);
                }
                ui.close_menu();
            }
            let paste_attr_label = match &self.lk.copied_attrs {
                Some(a) => format!("Paste Attributes (from \"{}\")   Ctrl+Alt+V", a.from_name),
                None => "Paste Attributes   Ctrl+Alt+V".into(),
            };
            if ui.add_enabled(self.lk.copied_attrs.is_some() && self.selected.is_some(), egui::Button::new(paste_attr_label)).on_hover_text("Apply copied Motion, Colour, Effects and Sound to the selected clip(s)").clicked() {
                self.paste_attributes(self.selected);
                ui.close_menu();
            }
            if ui.add_enabled(self.selected.is_some(), egui::Button::new(commands::with_keys("Delete the selected clip", commands::Cmd::Delete))).clicked() {
                self.delete_selected();
                ui.close_menu();
            }
            if ui.button(commands::with_keys("Add a cross dissolve", commands::Cmd::CrossDissolve)).clicked() {
                self.add_default_transition();
                ui.close_menu();
            }
            if ui.button(commands::with_keys("Add a marker", commands::Cmd::Marker)).on_hover_text("A marker is also a YouTube chapter").clicked() {
                self.add_marker_at_playhead();
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Add a video track").on_hover_text("One more empty row above the main track, until the project is closed").clicked() {
                self.add_track(true);
                ui.close_menu();
            }
            if ui.button("Add a background track").on_hover_text("One more row under the main track for backgrounds or any clip").clicked() {
                self.add_bg_track();
            }
            if ui.button("Add an audio track").on_hover_text("One more empty row below the main audio, until the project is closed").clicked() {
                self.add_track(false);
                ui.close_menu();
            }
            ui.separator();
            if ui.button("Generate 720p Fast Proxies").on_hover_text("Creates instant-seek 720p all-intra proxies for smooth scrubbing; exports always use the full-resolution originals").clicked() {
                let paths: Vec<PathBuf> = self.project.media.iter().filter(|m| m.has_video && !m.still && !retrocut_media::background::is_generated(&m.path)).map(|m| m.path.clone()).collect();
                let count = paths.len();
                if count == 0 {
                    self.status = "No video clips to build proxies for.".into();
                } else {
                    std::thread::spawn(move || {
                        for p in paths {
                            let _ = retrocut_media::cache::make_proxy(&p);
                        }
                    });
                    self.status = format!("Building 720p fast proxies for {count} clip(s) in the background…");
                }
                ui.close_menu();
            }
            if ui.button("Compact & Clean Cache").on_hover_text("Removes unused/stale cache files and enforces the 512 MB disk cap").clicked() {
                let stats = retrocut_media::cache::compact_cache(retrocut_media::cache::DEFAULT_CACHE_CAP_BYTES);
                self.status = format!(
                    "Cache compacted: removed {} file(s) ({:.1} MB freed, {:.1} MB in use)",
                    stats.deleted_files,
                    stats.freed_bytes as f64 / (1024.0 * 1024.0),
                    stats.remaining_bytes as f64 / (1024.0 * 1024.0),
                );
                ui.close_menu();
            }
            ui.separator();
            if ui.button(commands::with_keys("Preferences…", commands::Cmd::Preferences)).clicked() {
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
            if ui
                .checkbox(&mut self.tracks.show_bg, "Background rows (BG1, BG2)")
                .on_hover_text("Rows under the main track for backdrops and blurred backgrounds. Hidden while nothing is on them; they show by themselves when something is.")
                .clicked()
            {
                ui.close_menu();
            }
        });
        ui.menu_button("Window", |ui| {
            ui.label(egui::RichText::new("Workspace Panels & Tabs").small().color(DIM));
            ui.separator();
            if ui.checkbox(&mut self.show_pool, "Media Pool & Left Tabs").clicked() {
                ui.close_menu();
            }
            if ui.checkbox(&mut self.show_inspector, "Inspector (Video / Color / FX / Audio)").clicked() {
                ui.close_menu();
            }
            if ui.checkbox(&mut self.show_timeline, "Timeline").clicked() {
                ui.close_menu();
            }
            if ui.checkbox(&mut self.s.show, "Sections Panel").clicked() {
                ui.close_menu();
            }
            ui.separator();
            let focused = !self.show_pool && !self.show_inspector;
            if ui.selectable_label(focused, "Focus layout: viewer and timeline only (Tab)").clicked() {
                self.toggle_focus_layout();
                ui.close_menu();
            }
            if ui.checkbox(&mut self.viewer_fullscreen, "Fullscreen Viewer (F12)").clicked() {
                ui.close_menu();
            }
            if ui.button("Reset Workspace Layout").clicked() {
                self.show_pool = true;
                self.show_inspector = true;
                self.show_timeline = true;
                self.viewer_fullscreen = false;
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
                // Flat menus and buttons, like a pro editor's menu bar: no box
                // until the pointer is over one. Buttons with their own colour
                // (Record) keep it.
                let w = &mut ui.style_mut().visuals.widgets;
                w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                w.inactive.bg_fill = Color32::TRANSPARENT;
                w.inactive.bg_stroke = Stroke::NONE;
                self.file_menu(ui, ctx);
                self.timeline_menu_bar(ui);
                self.help_menu(ui);
                if ui.button("📘 Documentation").on_hover_text("How to use AntonCut: guides for every part of the editor (F1)").clicked() {
                    self.learn.open = true;
                }
                let (search, _) = ui.allocate_exact_size(Vec2::new(26.0, 20.0), Sense::hover());
                if icon_at(ui, search, "command-search", Icon::Search, &format!("Search every command   {}", commands::SEARCH_KEYS), true, self.cmds.open) {
                    self.cmds.show();
                }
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
                // No separate gear: the recorder will be its own app
                // (AntonRecord). Its settings are a right-click away.
                let rec_btn = ui.add(btn).on_hover_text(commands::with_keys(
                    "Start / stop low-lag GPU game & mic recording. Right-click for recorder settings.",
                    commands::Cmd::Record,
                ));
                if rec_btn.clicked() {
                    self.toggle_game_recording();
                }
                rec_btn.context_menu(|ui| {
                    if ui.button("Recorder settings…").clicked() {
                        self.cap.open = true;
                        ui.close_menu();
                    }
                });
                self.ai_button(ui);
                let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let fmt = self.project.format().clone();
                    ui.label(egui::RichText::new(format!("{}×{}", fmt.width, fmt.height)).size(11.0).color(DIM))
                        .on_hover_text("Timeline output resolution");
                    egui::ComboBox::from_id_salt("format").selected_text(fmt.name.clone()).width(124.0).show_ui(ui, |ui| {
                        for (i, f) in self.project.formats.iter().enumerate() {
                            let label = format!("{}   {}×{}", f.name, f.width, f.height);
                            ui.selectable_value(&mut self.project.active_format, i, label);
                        }
                    });
                    ui.label(egui::RichText::new("Format").color(DIM));
                    ui.separator();
                    self.fps_menu(ui);
                    if self.player.is_playing() {
                        let live_fps = (1.0 / self.frame_dt_ema.max(0.004)).round() as u32;
                        let lagging = self.last_dt > 0.085 || live_fps < 20;
                        let colour = if lagging { Color32::from_rgb(245, 165, 65) } else { Color32::from_rgb(120, 210, 140) };
                        ui.label(egui::RichText::new(format!("{live_fps} UI fps")).size(11.0).color(colour))
                            .on_hover_text("Interface redraw rate during playback. The project frame rate is shown next to it.");
                    } else {
                        ui.label(egui::RichText::new("Paused").size(11.0).color(DIM));
                    }
                    ui.separator();
                    self.backdrop_menu(ui);
                });
                self.h.areas.insert("format", right.response.rect);
            });
            ui.painter().text(
                bar.center(),
                Align2::CENTER_CENTER,
                &self.project.name,
                FontId::proportional(12.5),
                TEXT,
            );
            // Whether the work is on disk: autosave writes a few seconds
            // after a change, so this mostly says it is.
            let name_w = ui.fonts(|f| f.layout_no_wrap(self.project.name.clone(), FontId::proportional(12.5), TEXT).size().x);
            let (state, colour) = if self.dirty {
                ("Not saved yet: saving in a moment".to_string(), Color32::from_rgb(235, 200, 70))
            } else if let Some(at) = self.saved_at {
                let s = at.elapsed().as_secs();
                let when = if s < 60 { "just now".to_string() } else if s < 3600 { format!("{} min ago", s / 60) } else { format!("{} h ago", s / 3600) };
                (format!("Saved {when}"), DIM)
            } else if self.path.is_some() {
                ("Saved".to_string(), DIM)
            } else {
                ("Not saved to a file yet".to_string(), DIM)
            };
            ui.painter().text(
                bar.center() + Vec2::new(name_w / 2.0 + 12.0, 0.0),
                Align2::LEFT_CENTER,
                state,
                FontId::proportional(10.5),
                colour,
            );
            if self.saved_at.is_some() {
                ctx.request_repaint_after(std::time::Duration::from_secs(30));
            }
        });
    }

    /// The pages of the place on screen, as tabs along its top, when it has
    /// more than one (Plan: Ideas and Script; Edit: Timeline, Captions and
    /// Motion...).
    fn space_tabs(&mut self, ctx: &egui::Context) {
        if self.viewer_fullscreen {
            return;
        }
        let Some(space) = Space::of(self.page) else { return };
        if space.pages().len() < 2 {
            return;
        }
        egui::TopBottomPanel::top("space-tabs").exact_height(30.0).frame(egui::Frame::new().fill(BG2).inner_margin(egui::Margin::symmetric(10, 0))).show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (page, name) in space.pages() {
                    let on = self.page == *page;
                    let text = egui::RichText::new(*name).size(12.5).color(if on { Color32::WHITE } else { DIM });
                    let resp = ui.add(egui::Button::new(text).fill(if on { accent().linear_multiply(0.2) } else { Color32::TRANSPARENT }).stroke(egui::Stroke::NONE).corner_radius(4.0).min_size(Vec2::new(0.0, 22.0)));
                    if on {
                        let r = resp.rect;
                        ui.painter().rect_filled(Rect::from_min_size(Pos2::new(r.left() + 6.0, r.bottom() + 1.0), Vec2::new(r.width() - 12.0, 2.0)), 1.0, accent());
                    }
                    if resp.clicked() {
                        self.page = *page;
                    }
                }
            });
        });
    }

    /// Page switcher along the bottom, centred, with the status on the left.
    fn bottom_bar(&mut self, ctx: &egui::Context) {
        let pages = egui::TopBottomPanel::bottom("pages").exact_height(48.0).frame(egui::Frame::new().fill(BG2)).show(ctx, |ui| {
            let bar = ui.max_rect();
            ui.allocate_rect(bar, Sense::hover());
            let p = ui.painter().clone();
            p.line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0_f32, LINE));

            // Six places, centred; the status on the left, Home on the right.
            let count = Space::ALL.len() as f32;
            let tab = ((bar.width() - 320.0) / count).clamp(64.0, 108.0);
            let total_tabs_w = tab * count;
            let x0 = (bar.center().x - total_tabs_w * 0.5).max(bar.left() + 8.0);

            if x0 - bar.left() > 140.0 {
                let status = if self.pending > 0 { format!("Loading media ({} left)…", self.pending) } else { self.status.clone() };
                p.with_clip_rect(Rect::from_min_max(bar.min, Pos2::new(x0 - 12.0, bar.max.y))).text(
                    bar.left_center() + Vec2::new(12.0, 0.0),
                    Align2::LEFT_CENTER,
                    status,
                    FontId::proportional(11.5),
                    DIM,
                );
            }
            // Home, at the far right.
            let home = Rect::from_center_size(Pos2::new(bar.right() - 26.0, bar.center().y), Vec2::new(36.0, 36.0));
            let home_resp = ui.interact(home, ui.id().with("home-button"), Sense::click());
            let home_on = self.page == Page::Home;
            if home_resp.hovered() || home_on {
                p.rect_filled(home, 4.0, if home_on { accent().linear_multiply(0.18) } else { theme::HOVER });
            }
            paint_icon(&p, Icon::Home, Rect::from_center_size(home.center(), Vec2::splat(16.0)), if home_on { accent() } else { TEXT });
            if home_resp.on_hover_text("Home: your projects").clicked() {
                self.page = Page::Home;
            }
            if bar.right() - (x0 + total_tabs_w) > 190.0 {
                let version_label = match self.first_frame_ms {
                    Some(ms) => format!("v{} ({}) · opened in {ms} ms", updates::VERSION, env!("ANTONCUT_BUILD_STAMP")),
                    None => format!("v{} ({})", updates::VERSION, env!("ANTONCUT_BUILD_STAMP")),
                };
                p.text(
                    home.left_center() - Vec2::new(10.0, 0.0),
                    Align2::RIGHT_CENTER,
                    version_label,
                    FontId::proportional(11.0),
                    Color32::from_gray(90),
                );
            }

            let here = Space::of(self.page);
            // Each place remembers the page last used in it.
            if let Some(space) = here {
                ctx.data_mut(|d| d.insert_temp(egui::Id::new(("space-last", space.name())), self.page));
            }
            if let Some(active_idx) = here.and_then(|h| Space::ALL.iter().position(|s| *s == h)) {
                let anim_idx = ctx.animate_value_with_time(ui.id().with("page_slide_idx"), active_idx as f32, 0.18);
                let slide_tile = Rect::from_min_size(Pos2::new(x0 + anim_idx * tab, bar.top()), Vec2::new(tab, bar.height())).shrink2(Vec2::new(3.0, 0.0));
                p.rect_filled(slide_tile, 3.0, accent().linear_multiply(0.11));
                p.rect_filled(Rect::from_min_size(Pos2::new(slide_tile.left() + 8.0, slide_tile.bottom() - 3.0), Vec2::new(slide_tile.width() - 16.0, 2.5)), 1.0, accent());
            }

            for (i, space) in Space::ALL.into_iter().enumerate() {
                let rect = Rect::from_min_size(Pos2::new(x0 + i as f32 * tab, bar.top()), Vec2::new(tab, bar.height()));
                let resp = ui.interact(rect, ui.id().with(("space", i)), Sense::click());
                let on = here == Some(space);
                let active_t = ctx.animate_bool_with_time(ui.id().with(("page_on", i)), on, 0.16);
                let hover_t = ctx.animate_bool_with_time(ui.id().with(("page_hov", i)), resp.hovered() && !on, 0.14);
                if hover_t > 0.01 {
                    p.rect_filled(rect.shrink2(Vec2::new(3.0, 0.0)), 3.0, theme::HOVER.linear_multiply(hover_t));
                }
                let base_col = DIM.lerp_to_gamma(TEXT, hover_t);
                let colour = base_col.lerp_to_gamma(Color32::WHITE, active_t);
                let icon_col = base_col.lerp_to_gamma(accent(), active_t);
                let icon = Rect::from_center_size(rect.center() - Vec2::new(0.0, 7.0), Vec2::splat(14.0));
                paint_icon(&p, space.icon(), icon, icon_col);
                p.text(rect.center() + Vec2::new(0.0, 12.0), Align2::CENTER_CENTER, space.name(), FontId::proportional(11.0), colour);
                if resp.clicked() && !on {
                    let last = ctx.data(|d| d.get_temp::<Page>(egui::Id::new(("space-last", space.name()))));
                    self.page = last.unwrap_or(space.pages()[0].0);
                }
                let inside: Vec<&str> = space.pages().iter().map(|(_, n)| *n).collect();
                resp.on_hover_text(inside.join(" · "));
            }
        });
        self.h.areas.insert("pages", pages.response.rect);
    }

    /// Elements tab: avatars, your own files (like green screens), and saved blocks.
    fn elements_browser(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let head = strip(ui, crate::theme::HEADER_H, BG2);
        crate::theme::panel_title(ui.painter(), head, "Elements");
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.label(egui::RichText::new("Blank Space / Silence (Gap)").color(TEXT).strong());
                ui.horizontal(|ui| {
                    for (label, secs) in [("+ 0.5s", 0.5), ("+ 1s", 1.0), ("+ 2s", 2.0)] {
                        if ui
                            .small_button(label)
                            .on_hover_text("Insert black video + silence at the playhead and ripple everything later")
                            .clicked()
                        {
                            self.insert_gap_at_playhead(secs);
                        }
                    }
                });
                ui.label(egui::RichText::new("Alt+W · black + silence on main track (drag edge to resize)").small().color(DIM));
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                // Avatars, your own files (like green screens), and blocks of several clips.
                self.avatar_section(ui);
                self.my_elements_section(ui, ctx);
                self.blocks_section(ui);
            });
        });
    }

    /// Presets tab: reusable Element Presets (keyed, resized & styled clips synced across instances).
    fn presets_browser(&mut self, ui: &mut egui::Ui) {
        let head = strip(ui, crate::theme::HEADER_H, BG2);
        crate::theme::panel_title(ui.painter(), head, "Presets");
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            let avail = ui.available_width();
            let spacing = 6.0;
            let cols = ((avail + spacing) / 110.0).floor().max(2.0);
            let card_w = if avail >= 165.0 { ((avail - spacing * (cols - 1.0)) / cols).clamp(76.0, 144.0) } else { avail.max(80.0) };
            let thumb_h = (card_w * 0.56).clamp(46.0, 74.0);
            let card_h = thumb_h + 20.0;

            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Saved Element Presets").color(TEXT).strong());
                    if let Some(sel_id) = self.selected {
                        if self.project.timeline.clips.iter().any(|c| c.id == sel_id)
                            || self.project.timeline.connected.iter().any(|c| c.id == sel_id)
                        {
                            if ui.small_button("★ Save Selected").on_hover_text("Save the selected clip (with all its scale, position, key, shadow, color & audio) as a reusable Element Preset").clicked() {
                                self.open_save_preset_modal(sel_id);
                            }
                        }
                    }
                });
                ui.add_space(4.0);
                if self.presets.presets.is_empty() {
                    ui.label(egui::RichText::new("Key out, resize or style any clip on the timeline, then click ★ Save Selected above or right-click the clip → \"★ Save as Element Preset...\"").small().color(DIM));
                } else {
                    let presets_snapshot = self.presets.presets.clone();
                    let mut insert_id: Option<String> = None;
                    let mut edit_id: Option<String> = None;
                    let mut delete_id: Option<String> = None;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(spacing);
                        for preset in &presets_snapshot {
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                            let p = ui.painter();
                            let thumb = Rect::from_min_size(rect.min, Vec2::new(card_w, thumb_h));
                            p.rect_filled(thumb, 4.0, Color32::from_rgb(36, 28, 56));
                            let fx_count = preset.effects.iter().filter(|e| e.on).count();
                            let badge = if fx_count > 0 {
                                format!("★ {} FX", fx_count)
                            } else {
                                "★ PRESET".to_string()
                            };
                            p.text(thumb.center(), Align2::CENTER_CENTER, badge, FontId::proportional(10.5), Color32::from_rgb(206, 178, 255));
                            p.rect_stroke(thumb, 4.0, Stroke::new(if resp.hovered() { 1.5_f32 } else { 1.0_f32 }, if resp.hovered() { accent() } else { Color32::from_rgb(112, 82, 185) }), StrokeKind::Inside);

                            // Small "✎" edit button in top-right of thumbnail
                            let edit_rect = Rect::from_min_size(Pos2::new(thumb.right() - 22.0, thumb.top() + 4.0), Vec2::new(18.0, 16.0));
                            let edit_resp = ui.interact(edit_rect, ui.id().with(("edit_preset_btn", &preset.id)), Sense::click());
                            p.rect_filled(edit_rect, 3.0, if edit_resp.hovered() { Color32::from_rgb(112, 82, 185) } else { Color32::from_rgba_unmultiplied(15, 15, 22, 200) });
                            p.text(edit_rect.center(), Align2::CENTER_CENTER, "✎", FontId::proportional(10.0), Color32::WHITE);

                            p.with_clip_rect(rect).text(Pos2::new(rect.left() + 2.0, thumb.bottom() + 3.0), Align2::LEFT_TOP, &preset.name, FontId::proportional(10.5), TEXT);
                            if edit_resp.on_hover_text("Open in Preset Editor (updates all instances when saved)").clicked() {
                                edit_id = Some(preset.id.clone());
                            } else if resp.clone().on_hover_text("Click to add preset onto V2 at playhead • Right-click to Edit/Delete").clicked() {
                                insert_id = Some(preset.id.clone());
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Add at Playhead").clicked() {
                                    insert_id = Some(preset.id.clone());
                                    ui.close_menu();
                                }
                                if ui.button("✎ Edit Preset (Sync All Instances)").clicked() {
                                    edit_id = Some(preset.id.clone());
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button("Delete Preset").clicked() {
                                    delete_id = Some(preset.id.clone());
                                    ui.close_menu();
                                }
                            });
                        }
                    });
                    if let Some(pid) = insert_id {
                        self.insert_element_preset(&pid, self.playhead, None);
                    }
                    if let Some(pid) = edit_id {
                        self.enter_preset_editor(&pid);
                    }
                    if let Some(pid) = delete_id {
                        self.delete_element_preset(&pid);
                    }
                }
                ui.add_space(10.0);
            });
        });
    }

    /// Media pool: a searchable grid of everything imported.
    fn media_pool(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut act: Option<FolderAct> = None;
        let mut voice_drop: Option<MediaId> = None;
        let head = strip(ui, crate::theme::HEADER_H, BG2);
        crate::theme::panel_title(ui.painter(), head, "Media Pool");
        let import = Rect::from_min_size(Pos2::new(head.right() - 30.0, head.top() + 2.0), Vec2::new(26.0, 22.0));
        if icon_at(ui, import, "import", Icon::Import, "Import media", true, false) {
            self.pick_files(ctx);
        }
        ui.horizontal_wrapped(|ui| {
            ui.menu_button("🎵 + Music", |ui| {
                for (name, file, bytes) in my_elements_ui::BUILT_IN_MUSIC {
                    if ui.button(*name).on_hover_text("Put it on a sound row at the playhead").clicked() {
                        if let Some(path) = my_elements_ui::built_in_file(file, bytes) {
                            self.add_file_at_playhead(name, path, ctx);
                        }
                        ui.close_menu();
                    }
                }
            });
            ui.menu_button("🔊 + Retro SFX", |ui| {
                for &(kind, label) in retrocut_playback::audio::RETRO_SFX {
                    if ui.button(label).clicked() {
                        let wav_path = std::env::temp_dir().join("antoncut_sfx").join(format!("{kind}.wav"));
                        if let Some(id) = self.project.media.iter().find(|m| m.path == wav_path).map(|m| m.id) {
                            if !wav_path.exists() {
                                let _ = retrocut_playback::audio::write_retro_sfx_wav(kind, &wav_path);
                            }
                            self.lib_selected = Some(id);
                            self.connect_media_at(id, self.playhead, -1);
                        } else if retrocut_playback::audio::write_retro_sfx_wav(kind, &wav_path).is_ok() {
                            let samples = retrocut_playback::audio::synth_retro_sfx(kind, 48_000);
                            let secs = (samples.len() / 2) as f64 / 48_000.0;
                            let id = self.project.add_media(MediaItem {
                                id: 0,
                                path: wav_path,
                                name: label.to_string(),
                                duration: Time::from_secs(secs),
                                width: 0,
                                height: 0,
                                fps: 0.0,
                                has_video: false,
                                has_audio: true,
                                vfr: false,
                                still: false,
                                codec: "pcm_s16le".into(),
                            });
                            self.queue_assets(id);
                            self.lib_selected = Some(id);
                            self.dirty = true;
                            self.connect_media_at(id, self.playhead, -1);
                        }
                        ui.close_menu();
                    }
                }
            });
        });
        self.missing_bar(ui, ctx);
        let (mut append, mut select) = (None, None);
        egui::Frame::new().inner_margin(8.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                let btn_w = 56.0;
                let search_w = (ui.available_width() - btn_w - 20.0).max(40.0);
                ui.add(egui::TextEdit::singleline(&mut self.lib_filter).hint_text("Search").desired_width(search_w));
                let mode_label = if self.lib_grid { "⊞ Grid" } else { "☰ List" };
                let tip = if self.lib_grid {
                    "Showing visual thumbnail grid. Click to switch to compact list"
                } else {
                    "Showing compact list. Click to switch to visual thumbnail grid"
                };
                if ui.add_sized([btn_w, 22.0], egui::Button::new(egui::RichText::new(mode_label).small())).on_hover_text(tip).clicked() {
                    self.lib_grid = !self.lib_grid;
                }
            });
            ui.add_space(4.0);
            if self.project.media.is_empty() {
                ui.label(egui::RichText::new("Drop files anywhere to import.\nThen drag a clip onto the timeline, or double-click it to add it at the end.").color(DIM));
            }
            let filter = self.lib_filter.to_lowercase();
            // Folders: the user's own (right-click a file, or drop it on a
            // folder), else automatic: videos by the folder they are in on
            // disk (one per game), then Pictures, Sound and Backgrounds.
            let media = self.project.media.clone();
            let user_folders = self.project.media_folders.clone();
            let folder_of = |m: &MediaItem| -> (u8, String) {
                match user_folders.get(&m.id) {
                    Some(name) => (0, name.clone()),
                    None => tracks::auto_folder(tracks::pool_group(m.still, m.has_video, &m.path), &m.path),
                }
            };
            let mut folders: Vec<((u8, String), Vec<&MediaItem>)> = Vec::new();
            for m in media.iter().filter(|m| m.name.to_lowercase().contains(&filter)) {
                let (rank, name) = folder_of(m);
                match folders.iter_mut().find(|(k, _)| k.1 == name) {
                    Some((k, items)) => {
                        k.0 = k.0.min(rank);
                        items.push(m);
                    }
                    None => folders.push(((rank, name), vec![m])),
                }
            }
            folders.sort_by(|a, b| (a.0 .0, a.0 .1.to_lowercase()).cmp(&(b.0 .0, b.0 .1.to_lowercase())));
            let mut names: Vec<String> = user_folders.values().cloned().collect();
            names.sort_by_key(|n| n.to_lowercase());
            names.dedup();
            let searching = !filter.is_empty();
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for ((_, folder), items) in &folders {
                    let open_id = egui::Id::new(("pool-folder-open", folder.as_str()));
                    let open = searching || ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(true);
                    ui.add_space(2.0);
                    let head = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let renaming = self.lib_rename.as_ref().is_some_and(|(old, _)| old == folder);
                            if renaming {
                                if let Some((_, new)) = self.lib_rename.as_mut() {
                                    let r = ui.add(egui::TextEdit::singleline(new).desired_width(140.0));
                                    r.request_focus();
                                }
                                if ui.input(|i| i.key_pressed(Key::Enter)) {
                                    let new = self.lib_rename.as_ref().map(|r| r.1.trim().to_string()).unwrap_or_default();
                                    if !new.is_empty() {
                                        act = Some(FolderAct::Rename(folder.clone(), new));
                                    }
                                    self.lib_rename = None;
                                } else if ui.input(|i| i.key_pressed(Key::Escape)) {
                                    self.lib_rename = None;
                                }
                                None
                            } else {
                                // The arrow is drawn: the font has no ▾ / ▸.
                                let (arrow, _) = ui.allocate_exact_size(Vec2::new(9.0, 12.0), Sense::hover());
                                let c = arrow.center();
                                let pts = if open {
                                    vec![c + Vec2::new(-4.0, -2.0), c + Vec2::new(4.0, -2.0), c + Vec2::new(0.0, 3.0)]
                                } else {
                                    vec![c + Vec2::new(-2.0, -4.0), c + Vec2::new(3.0, 0.0), c + Vec2::new(-2.0, 4.0)]
                                };
                                ui.painter().add(egui::Shape::convex_polygon(pts, DIM, Stroke::NONE));
                                let r = ui.add(
                                    egui::Label::new(egui::RichText::new(folder.as_str()).size(theme::FONT_SMALL).strong().color(TEXT))
                                        .sense(Sense::click()),
                                );
                                ui.label(egui::RichText::new(items.len().to_string()).size(theme::FONT_SMALL).color(DIM));
                                Some(r)
                            }
                        })
                        .inner;
                    if let Some(r) = head {
                        if r.clicked() {
                            ui.data_mut(|d| d.insert_temp(open_id, !open));
                        }
                        // Drop a file on a folder's name to put it there.
                        if let Some(drag) = r.dnd_release_payload::<tracks::MediaDrag>() {
                            act = Some(FolderAct::Put(drag.0, Some(folder.clone())));
                        }
                        if r.dnd_hover_payload::<tracks::MediaDrag>().is_some() {
                            ui.painter().rect_stroke(r.rect.expand(2.0), 3.0, Stroke::new(1.5_f32, accent()), StrokeKind::Outside);
                        }
                        let is_users = names.contains(folder);
                        let tip = if is_users {
                            "Click to fold. Right-click to rename or remove. Drop files here to add them."
                        } else {
                            "An automatic folder. Click to fold; drop files here to keep them in a folder of this name."
                        };
                        r.on_hover_text(tip).context_menu(|ui| {
                            if ui.button("Rename…").clicked() {
                                self.lib_rename = Some((folder.clone(), folder.clone()));
                                ui.close_menu();
                            }
                            if is_users && ui.button("Remove folder (files stay)").clicked() {
                                act = Some(FolderAct::Remove(folder.clone()));
                                ui.close_menu();
                            }
                        });
                    }
                    if !open {
                        ui.add_space(4.0);
                        continue;
                    }
                    ui.add_space(4.0);
                    let avail = (ui.available_width() - 14.0).max(80.0);
                    let spacing = 6.0;
                    let cols = ((avail + spacing) / 110.0).floor().max(2.0);
                    let tile_w = if avail >= 165.0 { ((avail - spacing * (cols - 1.0)) / cols).clamp(76.0, 144.0) } else { avail.max(80.0) };
                    let thumb_h = (tile_w * 0.56).clamp(48.0, 78.0);
                    let tile_h = thumb_h + 22.0;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = if self.lib_grid { Vec2::splat(spacing) } else { Vec2::new(0.0, 4.0) };
                        for m in items {
                            let (tint, icon) = if m.still {
                                (CLIP_STILL, Icon::Picture)
                            } else if m.has_video {
                                (CLIP_VIDEO, Icon::Film)
                            } else {
                                (CLIP_AUDIO, Icon::Wave)
                            };
                            let poster = self.strips.get(&m.id).and_then(|s| s.iter().flatten().next());
                            let on = self.lib_selected == Some(m.id);
                            let resp = if self.lib_grid {
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(tile_w, tile_h), Sense::click_and_drag());
                                let p = ui.painter();
                                let thumb = Rect::from_min_size(rect.min, Vec2::new(rect.width(), thumb_h));
                                p.rect_filled(thumb, 3.0, tint.linear_multiply(0.22));
                                if let Some(tex) = poster {
                                    paint_cover(p, tex, thumb.shrink(1.0));
                                } else if let (false, Some(peaks)) = (m.has_video, self.waves.get(&m.id)) {
                                    let body = thumb.shrink2(Vec2::new(6.0, 8.0));
                                    let pps = body.width() / (m.duration.secs() as f32).max(0.01);
                                    paint_wave(p, body, body, peaks, 0.0, pps, tint.linear_multiply(1.5));
                                } else {
                                    paint_icon(p, icon, Rect::from_center_size(thumb.center(), Vec2::splat(24.0)), tint.linear_multiply(1.3));
                                }
                                let edge = if on { Stroke::new(2.0_f32, accent()) } else if resp.hovered() { Stroke::new(1.0_f32, Color32::from_gray(120)) } else { Stroke::new(1.0_f32, LINE) };
                                p.rect_stroke(thumb, 3.0, edge, StrokeKind::Inside);
                                p.rect_filled(
                                    Rect::from_min_max(thumb.right_bottom() - Vec2::new(57.0, 18.0), thumb.right_bottom() - Vec2::new(2.0, 2.0)),
                                    2.0,
                                    Color32::from_black_alpha(165),
                                );
                                p.text(thumb.right_bottom() - Vec2::new(5.0, 4.0), Align2::RIGHT_BOTTOM, m.duration.timecode(), FontId::monospace(10.0), Color32::WHITE);
                                if self.x.is_missing(m.id) {
                                    p.rect_filled(thumb, 3.0, Color32::from_rgba_unmultiplied(110, 18, 18, 215));
                                    p.text(thumb.center(), Align2::CENTER_CENTER, "MISSING", FontId::proportional(11.0), Color32::WHITE);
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
                                resp
                            } else {
                                let row_w = avail.max(120.0);
                                let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 38.0), Sense::click_and_drag());
                                let p = ui.painter();
                                let row_bg = if on { BG2 } else if resp.hovered() { BG1 } else { Color32::TRANSPARENT };
                                if row_bg != Color32::TRANSPARENT {
                                    p.rect_filled(rect, 3.0, row_bg);
                                }
                                if on {
                                    p.rect_stroke(rect, 3.0, Stroke::new(1.5_f32, accent()), StrokeKind::Inside);
                                }
                                let thumb = Rect::from_min_size(rect.min + Vec2::new(4.0, 4.0), Vec2::new(48.0, 30.0));
                                p.rect_filled(thumb, 2.0, tint.linear_multiply(0.22));
                                if let Some(tex) = poster {
                                    paint_cover(p, tex, thumb.shrink(1.0));
                                } else if let (false, Some(peaks)) = (m.has_video, self.waves.get(&m.id)) {
                                    let body = thumb.shrink2(Vec2::new(3.0, 4.0));
                                    let pps = body.width() / (m.duration.secs() as f32).max(0.01);
                                    paint_wave(p, body, body, peaks, 0.0, pps, tint.linear_multiply(1.5));
                                } else {
                                    paint_icon(p, icon, Rect::from_center_size(thumb.center(), Vec2::splat(16.0)), tint.linear_multiply(1.3));
                                }
                                if self.x.is_missing(m.id) {
                                    p.rect_filled(thumb, 2.0, Color32::from_rgba_unmultiplied(110, 18, 18, 215));
                                }
                                let text_rect = Rect::from_min_max(Pos2::new(thumb.right() + 8.0, rect.top() + 3.0), Pos2::new(rect.right() - 58.0, rect.bottom() - 3.0));
                                p.with_clip_rect(text_rect).text(
                                    text_rect.left_top(),
                                    Align2::LEFT_TOP,
                                    &m.name,
                                    FontId::proportional(11.5),
                                    if on { Color32::WHITE } else { TEXT },
                                );
                                let sub = if m.has_video && !m.still {
                                    format!("{}×{} · {:.0}fps", m.width, m.height, m.fps)
                                } else if m.still {
                                    format!("{}×{} · Image", m.width, m.height)
                                } else {
                                    m.codec.clone()
                                };
                                p.with_clip_rect(text_rect).text(
                                    Pos2::new(text_rect.left(), text_rect.top() + 16.0),
                                    Align2::LEFT_TOP,
                                    sub,
                                    FontId::proportional(9.5),
                                    DIM,
                                );
                                p.text(Pos2::new(rect.right() - 6.0, rect.center().y), Align2::RIGHT_CENTER, m.duration.timecode(), FontId::monospace(10.0), DIM);
                                resp
                            };
                            // Where the tile is, for the windowless tests that replay drags.
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("media-tile", m.id)), resp.rect));
                            if resp.drag_started() {
                                resp.dnd_set_drag_payload(tracks::MediaDrag(m.id));
                            }
                            if resp.dragged() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                                if let Some(pos) = ui.ctx().pointer_interact_pos() {
                                    let ghost = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("media-drag")));
                                    let card = Rect::from_min_size(pos + Vec2::new(14.0, 10.0), Vec2::new(124.0, 70.0));
                                    ghost.rect_filled(card.expand(1.0), 5.0, Color32::from_black_alpha(140));
                                    ghost.rect_filled(card, 4.0, tint.linear_multiply(0.35));
                                    if let Some(tex) = poster {
                                        paint_cover(&ghost, tex, card.shrink(2.0));
                                    } else {
                                        paint_icon(&ghost, icon, Rect::from_center_size(card.center(), Vec2::splat(26.0)), tint.linear_multiply(1.3));
                                    }
                                    ghost.rect_stroke(card, 4.0, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
                                    let label = Rect::from_min_max(Pos2::new(card.left(), card.bottom() - 18.0), card.right_bottom());
                                    ghost.rect_filled(label, 0.0, Color32::from_black_alpha(170));
                                    ghost.with_clip_rect(label).text(label.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, &m.name, FontId::proportional(11.0), Color32::WHITE);
                                }
                            }
                            if resp.clicked() {
                                select = Some(m.id);
                            }
                            if resp.double_clicked() {
                                append = Some(m.id);
                            }
                            let mid = m.id;
                            let is_sound = !m.has_video;
                            resp.context_menu(|ui| {
                                if is_sound
                                    && ui
                                        .button("Drop in as the voiceover")
                                        .on_hover_text("Cuts this recording into the script's sections (where each heading's first words are said), puts each part in its section and fits the sections to the voice. Transcribe it first (Captions).")
                                        .clicked()
                                {
                                    voice_drop = Some(mid);
                                    ui.close_menu();
                                }
                                ui.menu_button("Move to folder", |ui| {
                                    ui.set_min_width(180.0);
                                    for n in &names {
                                        if ui.button(n).clicked() {
                                            act = Some(FolderAct::Put(mid, Some(n.clone())));
                                            ui.close_menu();
                                        }
                                    }
                                    if !names.is_empty() {
                                        ui.separator();
                                    }
                                    ui.horizontal(|ui| {
                                        let r = ui.add(egui::TextEdit::singleline(&mut self.lib_new_folder).hint_text("New folder").desired_width(120.0));
                                        let go = ui.button("Add").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                                        let name = self.lib_new_folder.trim().to_string();
                                        if go && !name.is_empty() {
                                            act = Some(FolderAct::Put(mid, Some(name)));
                                            self.lib_new_folder.clear();
                                            ui.close_menu();
                                        }
                                    });
                                    if user_folders.contains_key(&mid) && ui.button("Back to its automatic folder").clicked() {
                                        act = Some(FolderAct::Put(mid, None));
                                        ui.close_menu();
                                    }
                                });
                            });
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
                    ui.add_space(10.0);
                }
            });
        });
        if let Some(id) = select {
            self.lib_selected = Some(id);
        }
        if let Some(id) = append {
            self.append_media(id);
        }
        self.apply_folder_act(act);
        if let Some(id) = voice_drop {
            self.drop_in_voice(id);
        }
    }

    /// The media pool's "Drop in as the voiceover" (see `voice_drop`).
    fn drop_in_voice(&mut self, id: MediaId) {
        let Some(words) = self.project.transcripts.get(&id).cloned() else {
            self.status = "Transcribe the recording first (Captions page), so its words can be matched to the script.".into();
            return;
        };
        let parts = retrocut_core::voice_drop::find_parts(&words, &self.project.script);
        if parts.is_empty() {
            self.status = "None of the script's sections were found in this recording. Is the right script in the Script page?".into();
            return;
        }
        let name = self.project.media(id).map(|m| m.name.clone()).unwrap_or_default();
        let sound_only: Vec<MediaId> = self.project.media.iter().filter(|m| !m.has_video).map(|m| m.id).collect();
        let done = self.edit("Dropped in the voiceover", |t| t.drop_in_voice(id, &name, &parts, Time::from_secs(1.0), Time::from_secs(1.0), &|m| sound_only.contains(&m)));
        if let Some(d) = done {
            let mut s = format!("Put {} part(s) of the voiceover in their sections and fitted them. Trim retakes, then right-click a section > Fill with footage so the shots cover its new length.", d.placed.len());
            if !d.no_section.is_empty() {
                s += &format!(" No section for: {}.", d.no_section.join(", "));
            }
            if !d.had_voice.is_empty() {
                s += &format!(" Already had a voice: {}.", d.had_voice.join(", "));
            }
            self.status = s;
        }
    }

    /// Carry out what a media pool folder menu or drop asked for.
    fn apply_folder_act(&mut self, act: Option<FolderAct>) {
        match act {
            Some(FolderAct::Put(id, Some(name))) => {
                self.project.media_folders.insert(id, name.clone());
                self.status = format!("Moved to the \"{name}\" folder");
                self.dirty = true;
            }
            Some(FolderAct::Put(id, None)) => {
                self.project.media_folders.remove(&id);
                self.dirty = true;
            }
            Some(FolderAct::Rename(old, new)) => {
                // An automatic folder renamed becomes the user's: its files are put in it.
                let ids: Vec<MediaId> = self
                    .project
                    .media
                    .iter()
                    .filter(|m| match self.project.media_folders.get(&m.id) {
                        Some(n) => *n == old,
                        None => tracks::auto_folder(tracks::pool_group(m.still, m.has_video, &m.path), &m.path).1 == old,
                    })
                    .map(|m| m.id)
                    .collect();
                for id in ids {
                    self.project.media_folders.insert(id, new.clone());
                }
                self.status = format!("Renamed the folder to \"{new}\"");
                self.dirty = true;
            }
            Some(FolderAct::Remove(name)) => {
                self.project.media_folders.retain(|_, n| *n != name);
                self.status = format!("Removed the \"{name}\" folder; its files are back in their automatic folders");
                self.dirty = true;
            }
            None => {}
        }
    }

    /// Viewer: a title strip, the picture, and transport controls under it.
    fn viewer(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let f = self.project.format().clone();
        let tl = &self.project.timeline;
        let under = tl.span_at(self.playhead).and_then(|s| tl.clip(s.id)).map(|c| c.name.clone());


        if !self.viewer_fullscreen {
            let head = strip(ui, 24.0, BG1);
            let p = ui.painter().clone();
            p.text(head.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, under.unwrap_or_else(|| "Timeline".into()), FontId::proportional(11.5), TEXT);
            // Right-aligned viewer controls: Format · Quality · Scale · Fullscreen
            let fs_btn = Rect::from_min_size(Pos2::new(head.right() - 30.0, head.top() + 2.0), Vec2::new(24.0, 20.0));
            let scale_btn = Rect::from_min_size(Pos2::new(fs_btn.left() - 52.0, head.top() + 2.0), Vec2::new(48.0, 20.0));
            let qual_btn = Rect::from_min_size(Pos2::new(scale_btn.left() - 54.0, head.top() + 2.0), Vec2::new(50.0, 20.0));
            p.text(
                Pos2::new(qual_btn.left() - 10.0, head.center().y),
                Align2::RIGHT_CENTER,
                format!("{}  ·  {}×{}{}", f.name, f.width, f.height, if self.player.has_audio() { "" } else { "  ·  no sound" }),
                FontId::proportional(11.0),
                DIM,
            );
            // Quality pill
            let q_resp = ui.interact(qual_btn, ui.id().with("viewer_qual"), Sense::click());
            p.rect_filled(qual_btn, 3.0, if self.preview_quality != PreviewQuality::Fast { accent().linear_multiply(0.22) } else if q_resp.hovered() { theme::HOVER } else { BG2 });
            p.rect_stroke(qual_btn, 3.0, Stroke::new(1.0_f32, if self.preview_quality != PreviewQuality::Fast { accent() } else { LINE }), StrokeKind::Inside);
            p.text(qual_btn.center(), Align2::CENTER_CENTER, self.preview_quality.label(), FontId::proportional(10.0), TEXT);
            if q_resp.on_hover_text("Preview resolution: click to cycle Fast (540p) → 720p → Full (native)").clicked() {
                self.preview_quality = match self.preview_quality {
                    PreviewQuality::Fast => PreviewQuality::High,
                    PreviewQuality::High => PreviewQuality::Full,
                    PreviewQuality::Full => PreviewQuality::Fast,
                };
                self.rev += 1;
                self.status = format!("Preview quality: {}", self.preview_quality.label());
            }
            // Scale pill
            let s_resp = ui.interact(scale_btn, ui.id().with("viewer_scale"), Sense::click());
            p.rect_filled(scale_btn, 3.0, if self.viewer_scale != ViewerScale::Fit { accent().linear_multiply(0.22) } else if s_resp.hovered() { theme::HOVER } else { BG2 });
            p.rect_stroke(scale_btn, 3.0, Stroke::new(1.0_f32, if self.viewer_scale != ViewerScale::Fit { accent() } else { LINE }), StrokeKind::Inside);
            p.text(scale_btn.center(), Align2::CENTER_CENTER, self.viewer_scale.label(), FontId::proportional(10.0), TEXT);
            if s_resp.on_hover_text("Viewer zoom scale: click to cycle Fit → 50% → 100% → 200%").clicked() {
                self.viewer_scale = match self.viewer_scale {
                    ViewerScale::Fit => ViewerScale::Percent(0.5),
                    ViewerScale::Percent(x) if (x - 0.5).abs() < 0.05 => ViewerScale::Percent(1.0),
                    ViewerScale::Percent(x) if (x - 1.0).abs() < 0.05 => ViewerScale::Percent(2.0),
                    _ => ViewerScale::Fit,
                };
            }
            // Fullscreen pill
            let fs_resp = ui.interact(fs_btn, ui.id().with("viewer_fs"), Sense::click());
            p.rect_filled(fs_btn, 3.0, if fs_resp.hovered() { theme::HOVER } else { BG2 });
            p.rect_stroke(fs_btn, 3.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
            p.text(fs_btn.center(), Align2::CENTER_CENTER, "⛶", FontId::proportional(11.5), TEXT);
            if fs_resp.on_hover_text("Toggle Fullscreen Preview (F12 or Esc to exit)").clicked() {
                self.viewer_fullscreen = true;
            }
        }

        let bottom_reserve = if self.viewer_fullscreen { 0.0 } else { 36.0 };
        let (area, area_resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), (ui.available_height() - bottom_reserve).max(40.0)), Sense::click());
        let p = ui.painter().clone();
        area_resp.context_menu(|ui| {
            ui.label(egui::RichText::new("Viewer Scale").small().color(DIM));
            if ui.selectable_label(self.viewer_scale == ViewerScale::Fit, "Fit to Window").clicked() {
                self.viewer_scale = ViewerScale::Fit;
                ui.close_menu();
            }
            for (label, pct) in [("50%", 0.5_f32), ("100% (1:1 Pixels)", 1.0), ("200%", 2.0)] {
                if ui.selectable_label(self.viewer_scale == ViewerScale::Percent(pct), label).clicked() {
                    self.viewer_scale = ViewerScale::Percent(pct);
                    ui.close_menu();
                }
            }
            ui.separator();
            ui.label(egui::RichText::new("Preview Resolution").small().color(DIM));
            for (q, label) in [
                (PreviewQuality::Fast, "Fast (Proxy / 540p)"),
                (PreviewQuality::High, "High (720p)"),
                (PreviewQuality::Full, "Full (Native 1080p+)"),
            ] {
                if ui.selectable_label(self.preview_quality == q, label).clicked() {
                    self.preview_quality = q;
                    self.rev += 1;
                    ui.close_menu();
                }
            }
            ui.separator();
            if ui.button(if self.viewer_fullscreen { "Exit Fullscreen   Esc" } else { "⛶ Fullscreen Preview   F12" }).clicked() {
                self.viewer_fullscreen = !self.viewer_fullscreen;
                ui.close_menu();
            }
        });
        p.rect_filled(area, 0.0, BG0);
        let avail = area.shrink(10.0);
        let (w, h) = match self.viewer_scale {
            ViewerScale::Fit => {
                if avail.width() / avail.height() > f.aspect() {
                    (avail.height() * f.aspect(), avail.height())
                } else {
                    (avail.width(), avail.width() / f.aspect())
                }
            }
            ViewerScale::Percent(pct) => (f.width as f32 * pct, f.height as f32 * pct),
        };
        let canvas = Rect::from_center_size(avail.center(), Vec2::new(w, h));
        let p = p.with_clip_rect(area);
        p.rect_filled(canvas, 0.0, Color32::BLACK);
        let has_backdrop = if let Some(tex) = self.x.backdrop_texture() {
            paint_cover(&p, tex, canvas);
            true
        } else {
            false
        };
        self.lk.picture = None;
        let live_cb = self.live_callback();
        if self.paint_motion_preview(&p, canvas) {
            self.lk.picture = Some(canvas);
        } else {
            match (&self.texture, live_cb) {
                (Some(tex), Some(cb)) => {
                    let size = tex.size_vec2();
                    let scale = (canvas.width() / size.x).min(canvas.height() / size.y);
                    let rect = Rect::from_center_size(canvas.center(), size * scale);
                    self.lk.picture = Some(rect);
                    p.add(eframe::egui_wgpu::Callback::new_paint_callback(rect, cb));
                }
                (Some(tex), None) => {
                    // Fit the frame inside the canvas, keeping its shape.
                    let size = tex.size_vec2();
                    let scale = (canvas.width() / size.x).min(canvas.height() / size.y);
                    let rect = Rect::from_center_size(canvas.center(), size * scale);
                    self.lk.picture = Some(rect);
                    p.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                (None, _) if has_backdrop && !self.project.timeline.clips.is_empty() => {}
                (None, _) => {
                    let text = if self.project.timeline.clips.is_empty() { "Add a clip to the timeline" } else { "No picture here" };
                    p.text(canvas.center(), Align2::CENTER_CENTER, text, FontId::proportional(16.0), Color32::from_gray(110));
                }
            }
        }
        self.paint_avatars(&p, canvas);
        self.mo.canvas = Some(canvas);
        match self.page {
            Page::Look => self.mask_on_canvas(ui),
            Page::Motion => self.motion_on_canvas(ui),
            Page::Edit => {
                if !self.player.is_playing() && self.ti.selected.is_none() {
                    if let Some(sel_id) = self.selected {
                        let is_overlay = self
                            .project
                            .timeline
                            .connected
                            .iter()
                            .any(|c| c.id == sel_id && retrocut_core::timeline::is_picture_lane(c.lane));
                        let has_motion = self
                            .project
                            .timeline
                            .motion(sel_id)
                            .is_some_and(|m| !m.is_identity());
                        if is_overlay || has_motion {
                            self.motion_on_canvas(ui);
                        }
                    }
                }
                self.titles_on_canvas(ui, canvas);
            }
            _ => self.titles_on_canvas(ui, canvas),
        }
        self.draw_captions(&p, canvas);
        // A caption style from the Captions tab, dropped on the picture.
        let drop = ui.interact(canvas, egui::Id::new("viewer-caption-drop"), Sense::hover());
        if drop.dnd_hover_payload::<captions_ui::StyleDrag>().is_some() {
            p.rect_stroke(canvas.shrink(2.0), 4.0, Stroke::new(2.0_f32, accent()), StrokeKind::Inside);
        }
        if let Some(dropped) = drop.dnd_release_payload::<captions_ui::StyleDrag>() {
            self.use_caption_style(dropped.0, None);
        }

        if self.viewer_fullscreen {
            // YouTube-style click-to-play/pause & double-click-to-exit on the video canvas.
            if area_resp.double_clicked() {
                self.viewer_fullscreen = false;
            } else if area_resp.clicked() {
                self.toggle_play();
            }

            let total = self.project.timeline.duration().secs().max(0.001);
            let bar_h = 66.0;
            let yt_area = Rect::from_min_max(Pos2::new(area.left(), area.bottom() - bar_h), area.max);
            let fg = ui.painter().clone();
            fg.rect_filled(yt_area, 0.0, Color32::from_rgba_unmultiplied(8, 8, 12, 205));

            // Scrub bar (YouTube red progress bar with chapter marker ticks)
            let pad = 16.0;
            let scrub_hit = Rect::from_min_size(Pos2::new(yt_area.left() + pad, yt_area.top() + 4.0), Vec2::new((yt_area.width() - pad * 2.0).max(40.0), 18.0));
            let scrub_resp = ui.interact(scrub_hit, ui.id().with("yt_scrub"), Sense::click_and_drag());
            let track_h = if scrub_resp.hovered() || scrub_resp.dragged() { 6.0 } else { 4.0 };
            let track = Rect::from_center_size(scrub_hit.center(), Vec2::new(scrub_hit.width(), track_h));
            fg.rect_filled(track, 2.0, Color32::from_rgba_unmultiplied(255, 255, 255, 65));

            let frac = (self.playhead.secs() / total).clamp(0.0, 1.0) as f32;
            let fill_w = track.width() * frac;
            if fill_w > 0.0 {
                let fill = Rect::from_min_size(track.min, Vec2::new(fill_w, track_h));
                fg.rect_filled(fill, 2.0, Color32::from_rgb(255, 24, 24));
            }

            // Chapter / Marker ticks along the YouTube scrub bar
            let mut markers = self.project.timeline.markers.clone();
            markers.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
            for m in &markers {
                let mf = (m.at.secs() / total).clamp(0.0, 1.0) as f32;
                let mx = track.left() + track.width() * mf;
                fg.line_segment(
                    [Pos2::new(mx, track.top() - 2.0), Pos2::new(mx, track.bottom() + 2.0)],
                    Stroke::new(2.0_f32, Color32::from_rgb(18, 18, 22)),
                );
                fg.circle_filled(Pos2::new(mx, track.top() - 4.0), 2.5, Color32::from_rgb(56, 189, 248));
            }

            let knob_x = track.left() + fill_w;
            let knob_r = if scrub_resp.hovered() || scrub_resp.dragged() { 6.5 } else { 4.5 };
            fg.circle_filled(Pos2::new(knob_x, track.center().y), knob_r, Color32::from_rgb(255, 24, 24));

            // Hover chapter + timestamp preview tooltip
            if let Some(hp) = scrub_resp.hover_pos() {
                let hf = ((hp.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0) as f64;
                let ht = Time::from_secs(hf * total);
                let chapter = markers.iter().rfind(|m| m.at <= ht).map(|m| m.name.as_str());
                let label = match chapter {
                    Some(ch) if !ch.is_empty() => format!("{ch}  ·  {}", ht.timecode()),
                    _ => ht.timecode(),
                };
                let tw = (label.len() as f32 * 6.8 + 16.0).max(58.0);
                let tip_x = if track.width() > tw {
                    hp.x.clamp(track.left() + tw * 0.5, track.right() - tw * 0.5)
                } else {
                    track.center().x
                };
                let tip_r = Rect::from_center_size(Pos2::new(tip_x, track.top() - 18.0), Vec2::new(tw, 22.0));
                fg.rect_filled(tip_r, 4.0, Color32::from_rgba_unmultiplied(15, 15, 20, 235));
                fg.text(tip_r.center(), Align2::CENTER_CENTER, label, FontId::proportional(11.0), Color32::WHITE);
            }
            if scrub_resp.clicked() || scrub_resp.dragged() {
                if let Some(pp) = scrub_resp.interact_pointer_pos() {
                    let sf = ((pp.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0) as f64;
                    self.seek(Time::from_secs(sf * total));
                }
            }

            // Bottom control row
            let row = Rect::from_min_max(Pos2::new(yt_area.left() + pad, yt_area.top() + 24.0), Pos2::new(yt_area.right() - pad, yt_area.bottom() - 4.0));
            let playing = self.player.is_playing();
            let play_r = Rect::from_min_size(Pos2::new(row.left(), row.center().y - 13.0), Vec2::new(30.0, 26.0));
            if icon_at(ui, play_r, "yt_play", if playing { Icon::Pause } else { Icon::Play }, "Play / Pause (Space)", true, playing) {
                self.toggle_play();
            }

            // Volume slider
            let vol_r = Rect::from_min_size(Pos2::new(play_r.right() + 10.0, row.center().y - 10.0), Vec2::new(82.0, 20.0));
            let mut pct = (self.monitor_vol * 100.0).round();
            let mut v_resp = None;
            ui.scope_builder(egui::UiBuilder::new().max_rect(vol_r), |ui| {
                ui.spacing_mut().slider_width = 68.0;
                v_resp = Some(ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).show_value(false)));
            });
            if v_resp.is_some_and(|r| r.changed()) {
                self.monitor_vol = (pct / 100.0).clamp(0.0, 1.0);
                self.player.set_monitor_volume(self.monitor_vol);
            }

            // Timecode + active chapter name
            let active_ch = markers.iter().rfind(|m| m.at <= self.playhead).map(|m| m.name.as_str()).filter(|s| !s.is_empty());
            let tc_text = match active_ch {
                Some(ch) => format!("{} / {}   •   {ch}", self.playhead.timecode(), self.project.timeline.duration().timecode()),
                None => format!("{} / {}", self.playhead.timecode(), self.project.timeline.duration().timecode()),
            };
            fg.text(Pos2::new(vol_r.right() + 12.0, row.center().y), Align2::LEFT_CENTER, tc_text, FontId::proportional(12.0), Color32::WHITE);

            // Right-side Quality · Scale · Exit Fullscreen pills
            let exit_r = Rect::from_min_size(Pos2::new(row.right() - 108.0, row.center().y - 11.0), Vec2::new(108.0, 22.0));
            let sc_r = Rect::from_min_size(Pos2::new(exit_r.left() - 56.0, row.center().y - 11.0), Vec2::new(50.0, 22.0));
            let q_r = Rect::from_min_size(Pos2::new(sc_r.left() - 56.0, row.center().y - 11.0), Vec2::new(50.0, 22.0));

            let q_resp = ui.interact(q_r, ui.id().with("yt_qual"), Sense::click());
            fg.rect_filled(q_r, 3.0, if q_resp.hovered() { Color32::from_rgba_unmultiplied(255, 255, 255, 35) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 18) });
            fg.text(q_r.center(), Align2::CENTER_CENTER, self.preview_quality.label(), FontId::proportional(10.5), Color32::WHITE);
            if q_resp.clicked() {
                self.preview_quality = match self.preview_quality {
                    PreviewQuality::Fast => PreviewQuality::High,
                    PreviewQuality::High => PreviewQuality::Full,
                    PreviewQuality::Full => PreviewQuality::Fast,
                };
                self.rev += 1;
            }

            let sc_resp = ui.interact(sc_r, ui.id().with("yt_scale"), Sense::click());
            fg.rect_filled(sc_r, 3.0, if sc_resp.hovered() { Color32::from_rgba_unmultiplied(255, 255, 255, 35) } else { Color32::from_rgba_unmultiplied(255, 255, 255, 18) });
            fg.text(sc_r.center(), Align2::CENTER_CENTER, self.viewer_scale.label(), FontId::proportional(10.5), Color32::WHITE);
            if sc_resp.clicked() {
                self.viewer_scale = match self.viewer_scale {
                    ViewerScale::Fit => ViewerScale::Percent(0.5),
                    ViewerScale::Percent(x) if (x - 0.5).abs() < 0.05 => ViewerScale::Percent(1.0),
                    ViewerScale::Percent(x) if (x - 1.0).abs() < 0.05 => ViewerScale::Percent(2.0),
                    _ => ViewerScale::Fit,
                };
            }

            let ex_resp = ui.interact(exit_r, ui.id().with("yt_exit"), Sense::click());
            fg.rect_filled(exit_r, 3.0, if ex_resp.hovered() { accent() } else { Color32::from_rgba_unmultiplied(255, 255, 255, 24) });
            fg.text(exit_r.center(), Align2::CENTER_CENTER, "✕ Exit Fullscreen", FontId::proportional(11.0), Color32::WHITE);
            if ex_resp.clicked() {
                self.viewer_fullscreen = false;
            }
            return;
        }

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
        use commands::{with_keys, Cmd};
        if icon_at(ui, button(-1.0), "start", Icon::ToStart, &with_keys("Go to start", Cmd::ToStart), true, false) {
            self.seek(Time::ZERO);
        }
        let playing = self.player.is_playing();
        if icon_at(ui, button(0.0), "play", if playing { Icon::Pause } else { Icon::Play }, &with_keys("Play / pause", Cmd::PlayPause), true, playing) {
            self.toggle_play();
        }
        if icon_at(ui, button(1.0), "end", Icon::ToEnd, &with_keys("Go to end", Cmd::ToEnd), true, false) {
            self.seek(self.project.timeline.duration());
        }
        // Sound level + editor monitor volume, right of the buttons.
        let meter = Rect::from_min_size(Pos2::new(button(1.0).right() + 14.0, bar.center().y - 5.0), Vec2::new(110.0, 10.0));
        if meter.right() < bar.right() - 210.0 {
            self.meter.paint(&p, meter);
            ui.interact(meter.expand(3.0), ui.id().with("level-meter"), Sense::hover()).on_hover_text(self.meter.tip());
            let vol_rect = Rect::from_min_size(Pos2::new(meter.right() + 14.0, bar.center().y - 10.0), Vec2::new(92.0, 20.0));
            let mut pct = (self.monitor_vol * 100.0).round();
            let mut resp = None;
            ui.scope_builder(egui::UiBuilder::new().max_rect(vol_rect), |ui| {
                ui.spacing_mut().slider_width = 72.0;
                resp = Some(
                    ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).show_value(false))
                        .on_hover_text(format!("Editor speaker volume: {pct:.0}%\nOnly turns down your preview speakers — never changes clip audio or exports")),
                );
            });
            if resp.is_some_and(|r| r.changed()) {
                self.monitor_vol = (pct / 100.0).clamp(0.0, 1.0);
                self.player.set_monitor_volume(self.monitor_vol);
            }
        }
    }

    /// Once a frame: take in the sound level played since the last frame.
    fn update_meter(&mut self, ctx: &egui::Context) {
        let peaks = self.player.take_peaks();
        self.meter.update(peaks, ctx.input(|i| i.time));
        if self.meter.busy() {
            ctx.request_repaint();
        }
    }

    /// How loud to play the start-up tune, from Preferences.
    pub(crate) fn startup_gain(&self) -> f32 {
        match self.x.settings.startup_sound {
            // About a third as loud (some 10 dB down).
            1 => 0.32,
            2 => 1.0,
            _ => 0.0,
        }
    }

    fn replay_startup_splash(&mut self) {
        self.splash.replay();
        retrocut_playback::audio::play_startup_jingle(self.startup_gain());
    }

    fn splash_overlay(&mut self, ctx: &egui::Context) {
        self.splash.show(ctx, &anton_ui::splash::Splash {
            app: "Cut",
            tagline: "Video editor",
            version: env!("CARGO_PKG_VERSION"),
            accent: Color32::from_rgb(230, 0, 18),
            card_rgba: include_bytes!("../assets/antonsuite-splash.rgba"),
            symbol_rgba: include_bytes!("../assets/antonsuite-splash-symbol.rgba"),
            steps: &self.splash_steps,
        });
    }

}

/// An undo step's name for messages, "an edit" when it has none.
fn step_name(name: Option<&str>) -> String {
    match name {
        Some(n) if !n.trim().is_empty() => n.trim().trim_end_matches('.').to_string(),
        _ => "the last edit".into(),
    }
}

/// Where the mouse is in the window while files are dragged in from outside.
/// Windows sends the window no mouse moves during such a drag, so egui's own
/// pointer is stale (wherever the mouse last was); ask Windows instead.
fn file_drag_pos(ctx: &egui::Context) -> Option<Pos2> {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Point {
            x: i32,
            y: i32,
        }
        #[link(name = "user32")]
        extern "system" {
            fn GetCursorPos(p: *mut Point) -> i32;
        }
        let mut p = Point { x: 0, y: 0 };
        // SAFETY: GetCursorPos only writes the two integers of the struct it is given.
        let ok = unsafe { GetCursorPos(&mut p) } != 0;
        let inner = ctx.input(|i| i.viewport().inner_rect);
        if let (true, Some(inner)) = (ok, inner) {
            let ppp = ctx.pixels_per_point();
            return Some(Pos2::new(p.x as f32 / ppp - inner.min.x, p.y as f32 / ppp - inner.min.y));
        }
    }
    ctx.input(|i| i.pointer.latest_pos())
}

/// What the splash's loading line flicks through, in start-up order. Every
/// name is something this build really has, so the line is never made up.
fn splash_steps() -> Vec<String> {
    let mut steps = vec!["Reading preferences".to_string(), "Loading interface fonts".to_string(), "Loading caption fonts".to_string()];
    steps.extend(retrocut_core::effects::EFFECTS.iter().map(|(_, name, _, _)| format!("Loading effect: {name}")));
    steps.extend(retrocut_core::titles::presets().iter().map(|(_, name, _, _)| format!("Loading title: {name}")));
    steps.extend(["Preparing the preview player", "Scanning the media library", "Restoring the editor workspace"].map(String::from));
    steps
}

impl eframe::App for App {
    /// A bare Tab (not while typing) is the focus layout key: it is taken
    /// out here, before egui would use it to move the keyboard focus.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let before = raw_input.events.len();
        raw_input.events.retain(|e| !matches!(e, egui::Event::Key { key: Key::Tab, pressed: true, modifiers, .. } if modifiers.is_none()));
        if raw_input.events.len() < before {
            self.tab_pressed = true;
        }
        raw_input.events.retain(|e| !matches!(e, egui::Event::Key { key: Key::Tab, pressed: false, modifiers, .. } if modifiers.is_none()));
    }

    fn on_exit(&mut self) {
        // Never leave ffmpeg writing a half file after the window closes.
        self.x.stop_export();
        // "Don't save" was chosen in the closing question: leave the files as they are.
        if autosave::exit_discards() {
            return;
        }
        // Nothing is lost on closing: the last changes are written now.
        self.save_now();
        // The projects in the other tabs too, each to its own file.
        self.tabs.save_parked(&mut self.autosave_backed_up);
        // And a version is kept if anything was saved since the last one.
        if self.version_since.is_some() {
            self.keep_version();
        }
        self.tabs.keep_versions();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }
}

impl App {
    /// One frame of the whole editor. Needs no window, so the windowless
    /// mode can run it to take pictures and replay drags in tests.
    pub(crate) fn ui(&mut self, ctx: &egui::Context) {
        self.trim_avatar_texture_cache();
        self.avatar_builder(ctx);
        if self.first_frame_ms.is_none() {
            self.first_frame_ms = Some(self.started.elapsed().as_millis());
            if !self.windowless {
                self.replay_startup_splash();
            }
        }
        let dt = ctx.input(|i| i.unstable_dt);
        if !self.player.is_playing() {
            self.frame_dt_ema = 1.0 / 60.0;
            self.last_dt = 1.0 / 60.0;
        } else if dt > 0.001 && dt < 0.35 {
            self.last_dt = dt;
            self.frame_dt_ema = self.frame_dt_ema * 0.85 + dt * 0.15;
        }
        self.collect_imports();
        self.collect_proxies();
        self.poll_broll_fill();
        self.tend_render_cache();
        self.collect_stabilization();
        self.collect_voice(ctx);
        self.voice_editor_window(ctx);
        self.footage_picker_window(ctx);
        self.prompter_window(ctx);
        self.collect_my_elements(ctx);
        self.refresh_captions();
        self.collect_footage_download(ctx);
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            if self.page == Page::Home {
                // Footage dropped on Home: open the project it belongs to, or start one.
                match dropped.iter().find(|p| is_project_file(p)) {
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
                self.auto_timeline = true;
            } else if file_drag_pos(ctx).is_some_and(|pos| self.tracks.lanes_view.is_some_and(|r| pos.y >= r.top() - 60.0)) {
                self.auto_timeline = true;
            }
            self.import(dropped.into_iter().filter(|p| !is_project_file(p)).collect(), ctx);
        }
        // Before the other keys, so Ctrl+K and the arrows in the box aren't
        // taken by them.
        self.command_search(ctx);
        self.shortcuts(ctx);
        self.tick(ctx);
        self.update_meter(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{}{} — AntonCut v{} ({})",
            self.project.name,
            if self.dirty { " •" } else { "" },
            updates::VERSION,
            env!("ANTONCUT_BUILD_STAMP"),
        )));

        if !self.viewer_fullscreen {
            self.top_bar(ctx);
            self.tab_bar(ctx);
            if self.presets.editor.is_some() {
                egui::TopBottomPanel::top("preset_editor_banner")
                    .frame(egui::Frame::new().fill(BG1))
                    .show(ctx, |ui| self.preset_editor_banner(ui));
            }
            if self.pending > 0 {
                egui::TopBottomPanel::top("media_loading")
                    .frame(egui::Frame::new().fill(BG1).inner_margin(egui::Margin::symmetric(12, 6)))
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(egui::RichText::new(format!("Loading media & waveforms ({} remaining) — please wait…", self.pending)).color(TEXT).strong());
                            ui.add(egui::ProgressBar::new(0.5).animate(true).desired_width(180.0));
                        });
                    });
            }
            self.bottom_bar(ctx);
        }
        self.save_preset_modal_ui(ctx);
        self.resolve_windows(ctx);
        self.caption_clip_window(ctx);
        self.capture_windows(ctx);
        self.space_tabs(ctx);
        let flat = |fill: Color32| egui::Frame::new().fill(fill);
        match self.page {
            Page::Edit => {
                if !self.viewer_fullscreen && self.show_pool {
                    let pool = egui::SidePanel::left("pool")
                        .frame(flat(BG1))
                        .default_width(290.0)
                        .width_range(160.0..=560.0)
                        .show(ctx, |ui| {
                            self.left_tabs(ui);
                            if self.scripts_browsing {
                                self.scripts_browser(ui);
                            } else if self.t.browsing {
                                self.transitions_browser(ui);
                            } else if self.ti.browsing {
                                self.titles_browser(ui);
                            } else if self.bg.browsing {
                                self.backgrounds_browser(ui);
                            } else if self.fx.browsing {
                                self.fx_browser(ui);
                            } else if self.el_browsing {
                                self.elements_browser(ui, ctx);
                            } else if self.presets.browsing {
                                self.presets_browser(ui);
                            } else if self.c.browsing {
                                self.captions_browser(ui);
                            } else {
                                self.media_pool(ui, ctx);
                            }
                        });
                    self.h.areas.insert("pool", pool.response.rect);
                }
                ctx.style_mut(|s| {
                    s.spacing.scroll = egui::style::ScrollStyle::solid();
                });
                if !self.viewer_fullscreen && self.show_inspector {
                    egui::SidePanel::right("inspector")
                        .frame(flat(BG1))
                        .default_width(340.0)
                        .width_range(220.0..=560.0)
                        .show(ctx, |ui| self.right_panel(ui));
                }
                if !self.viewer_fullscreen && self.s.show {
                    egui::SidePanel::right("sections")
                        .frame(flat(BG1))
                        .default_width(250.0)
                        .width_range(140.0..=450.0)
                        .show(ctx, |ui| self.sections_panel(ui));
                }
                if !self.viewer_fullscreen && self.show_timeline {
                    let timeline = egui::TopBottomPanel::bottom("timeline")
                        .frame(flat(BG0))
                        .resizable(true)
                        .default_height(300.0)
                        .min_height(220.0)
                        .show(ctx, |ui| self.timeline(ui));
                    self.h.areas.insert("timeline", timeline.response.rect);
                }
                let viewer = egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| self.viewer(ui));
                self.h.areas.insert("viewer", viewer.response.rect);
            }
            Page::Look => {
                // Laid out like a colour page in a pro editor: the grading
                // tools across the bottom, a slim timeline above them, and the
                // viewer with its scope side by side on top.
                egui::TopBottomPanel::bottom("grading")
                    .frame(flat(BG1))
                    .resizable(true)
                    .default_height(330.0)
                    .min_height(240.0)
                    .show(ctx, |ui| {
                        if self.player.is_playing() {
                            ui.disable();
                        }
                        self.grading_panel(ui);
                    });
                egui::TopBottomPanel::bottom("timeline")
                    .frame(flat(BG0))
                    .resizable(true)
                    .default_height(170.0)
                    .min_height(120.0)
                    .show(ctx, |ui| self.timeline(ui));
                egui::SidePanel::right("look-scope")
                    .frame(flat(BG1))
                    .default_width(420.0)
                    .width_range(260.0..=640.0)
                    .show(ctx, |ui| {
                        egui::Frame::new().inner_margin(10.0).show(ui, |ui| {
                            ui.label(egui::RichText::new("RGB Parade").color(TEXT).strong());
                            ui.add_space(6.0);
                            let h = (ui.available_height() - 40.0).clamp(120.0, 420.0);
                            Self::paint_rgb_parade_sized(ui, self.lk.scope.as_ref(), h);
                        });
                    });
                egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| self.viewer(ui));
            }
            Page::Motion => {
                egui::SidePanel::right("motion")
                    .frame(flat(BG1))
                    .default_width(340.0)
                    .width_range(300.0..=500.0)
                    .show(ctx, |ui| {
                        if self.player.is_playing() {
                            ui.disable();
                        }
                        self.motion_inspector(ui);
                    });
                egui::TopBottomPanel::bottom("timeline")
                    .frame(flat(BG0))
                    .resizable(true)
                    .default_height(240.0)
                    .min_height(180.0)
                    .show(ctx, |ui| self.motion_dope_sheet(ui));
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
                    .show(ctx, |ui| {
                        if self.player.is_playing() {
                            ui.disable();
                        }
                        self.sound_inspector(ui);
                    });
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
        self.learn_window(ctx);
        self.active_guide_overlay(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = true;
        }
        self.close_project_dialog(ctx);
        self.transition_props_window(ctx);
        if self.confirm_close {
            let mut close_now = false;
            let mut save_and_close = false;
            let mut stay = false;
            // In any open project, not only the one on screen.
            let unsaved = self.dirty || self.tabs.any_dirty();
            let saving_id = egui::Id::new("saving_exit_at");
            let saving_at: Option<std::time::Instant> = ctx.data_mut(|d| d.get_temp(saving_id));
            egui::Window::new("Exit AntonCut?")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_min_width(320.0);
                    if let Some(t0) = saving_at {
                        let elapsed = t0.elapsed().as_secs_f32();
                        ui.horizontal(|ui| {
                            if elapsed < 0.25 {
                                ui.spinner();
                                ui.label(egui::RichText::new("Saving…").strong().color(Color32::WHITE));
                            } else {
                                ui.label(egui::RichText::new("✓ Okay, everything has been saved.").strong().color(Color32::from_rgb(90, 220, 140)));
                            }
                        });
                        ctx.request_repaint();
                        if elapsed >= 0.75 {
                            close_now = true;
                        }
                        return;
                    }
                    if self.presets.editor.is_some() {
                        ui.label("You are currently in the Preset Editor. Closing now will discard unapplied preset edits.");
                    } else if unsaved {
                        ui.label("You have unsaved changes. Would you like to save before exiting?");
                    } else {
                        ui.label("Okay, everything has been saved. Would you like to exit AntonCut?");
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if unsaved {
                            let save_btn = egui::Button::new(egui::RichText::new("Save & Exit").strong().color(Color32::WHITE))
                                .fill(Color32::from_rgb(37, 99, 235));
                            if ui.add(save_btn).clicked() {
                                save_and_close = true;
                            }
                            if ui.button("Don't Save").clicked() {
                                close_now = true;
                            }
                        } else {
                            let exit_btn = egui::Button::new(egui::RichText::new("Exit AntonCut").strong().color(Color32::WHITE))
                                .fill(Color32::from_rgb(37, 99, 235));
                            if ui.add(exit_btn).clicked() {
                                close_now = true;
                            }
                        }
                        if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            stay = true;
                        }
                    });
                });
            if save_and_close {
                if self.dirty {
                    self.save(false);
                }
                for problem in self.tabs.save_parked(&mut self.autosave_backed_up) {
                    self.status = problem;
                }
                ctx.data_mut(|d| d.insert_temp(saving_id, std::time::Instant::now()));
                ctx.request_repaint();
            } else if close_now {
                ctx.data_mut(|d| d.remove::<std::time::Instant>(saving_id));
                self.confirm_close = false;
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if stay {
                ctx.data_mut(|d| d.remove::<std::time::Instant>(saving_id));
                self.confirm_close = false;
            }
        }
        self.history_window(ctx);
        self.versions_window(ctx);
        self.footage_download_window(ctx);
        self.autosave(ctx);
        self.exit_confirm(ctx);
        self.setup_window(ctx);
        self.tour_overlay(ctx);
        self.splash_overlay(ctx);

        // A hint while files are dragged over the window.
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen = ctx.screen_rect();
            let over_tl = self.page == Page::Edit
                && file_drag_pos(ctx).is_some_and(|pos| self.tracks.lanes_view.is_some_and(|r| pos.y >= r.top() - 60.0));
            let msg = if self.page == Page::Home || over_tl {
                "Drop onto Timeline to import & add"
            } else {
                "Drop into Media Pool to import"
            };
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop")));
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(170));
            p.text(screen.center(), Align2::CENTER_CENTER, msg, FontId::proportional(30.0), Color32::WHITE);
        }
        // Last, so a message set anywhere this frame shows straight away.
        self.toasts(ctx);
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
    Search,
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
        Icon::Search => {
            // A magnifying glass.
            p.circle_stroke(at(0.42, 0.42), r.width() * 0.3, s);
            p.line_segment([at(0.64, 0.64), at(0.94, 0.94)], Stroke::new(2.0_f32, c));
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
        accent()
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        theme::ICON
    };
    let side = (rect.width().min(rect.height()) - 8.0).max(8.0);
    paint_icon(p, icon, Rect::from_center_size(rect.center(), Vec2::splat(side)), colour);
    let clicked = resp.clicked();
    // "Split at the playhead (Ctrl+B)" reads "Split at the playhead   Ctrl+B", like the menus.
    resp.on_hover_text(commands::menu_style_tip(tip));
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
        p.rect_filled(rect, radius, accent().linear_multiply(0.45));
        p.rect_stroke(rect, radius, Stroke::new(1.0_f32, accent().linear_multiply(0.8)), StrokeKind::Inside);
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

/// Thumbnails made per video file, spread evenly along its length: about one
/// every 4 seconds, at least 12 and at most 60, so a trim doesn't jump far.
const THUMBS_MIN: usize = 12;
const THUMBS_MAX: usize = 60;
fn thumbs_for(secs: f64) -> usize {
    ((secs / 4.0).ceil() as usize).clamp(THUMBS_MIN, THUMBS_MAX)
}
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
        // Two passes. First every file gets its first picture (one quick
        // seek each), so the media pool fills in within seconds. Only then
        // the slow work, file by file: the waveform (reads the whole sound,
        // minutes for a long capture on a slow drive) and the rest of the
        // strip. New files that arrive meanwhile get their picture first.
        let mut first: std::collections::VecDeque<AssetJob> = Default::default();
        let mut rest: std::collections::VecDeque<AssetJob> = Default::default();
        let thumb = |job: &AssetJob, index: usize| {
            let count = if job.still { 1 } else { thumbs_for(job.secs) };
            let size = thumbs::thumb_size(job.size.0, job.size.1, THUMB_HEIGHT);
            let at = (index as f64 + 0.5) / count as f64 * job.secs;
            if let Some(rgba) = thumbs::thumbnail(&job.path, job.still, at, size) {
                tx.send(Asset::Thumb { epoch: job.epoch, id: job.id, index, count, size, rgba }).ok();
                ctx.request_repaint();
            }
        };
        loop {
            // Wait for work only when there is none queued.
            if first.is_empty() && rest.is_empty() {
                match job_rx.recv() {
                    Ok(job) => first.push_back(job),
                    Err(_) => break,
                }
            }
            first.extend(job_rx.try_iter());
            let stale = |job: &AssetJob| live.load(Relaxed) != job.epoch;
            if let Some(mut job) = first.pop_front() {
                if !stale(&job) {
                    if job.has_video {
                        thumb(&job, 0);
                    }
                    // A waveform saved on an earlier run is quick to read: show it now.
                    if job.has_audio && retrocut_media::cache::waveform_path(&job.path).is_some_and(|p| p.is_file()) {
                        if let Some(peaks) = thumbs::cached_waveform(&job.path) {
                            tx.send(Asset::Wave { epoch: job.epoch, id: job.id, peaks }).ok();
                            ctx.request_repaint();
                            job.has_audio = false;
                        }
                    }
                    rest.push_back(job);
                }
                continue;
            }
            let Some(job) = rest.pop_front() else { continue };
            if job.has_audio && !stale(&job) {
                if let Some(peaks) = thumbs::cached_waveform(&job.path) {
                    tx.send(Asset::Wave { epoch: job.epoch, id: job.id, peaks }).ok();
                    ctx.request_repaint();
                }
            }
            if job.has_video && !job.still {
                for index in 1..thumbs_for(job.secs) {
                    if stale(&job) {
                        break;
                    }
                    // A newly imported file's first picture goes ahead of this strip.
                    first.extend(job_rx.try_iter());
                    if let Some(new) = first.pop_front() {
                        if !stale(&new) {
                            if new.has_video {
                                thumb(&new, 0);
                            }
                            rest.push_back(new);
                        }
                    }
                    thumb(&job, index);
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
    // The tile grid is tied to the footage, not to the clip's left edge: trimming the front
    // of a clip uncovers or hides tiles without sliding the ones that stay.
    let shift = ((source_in * pps as f64) % w as f64) as f32;
    let origin = body.left() - shift;
    let mut x = origin + ((visible.left() - origin) / w).floor() * w;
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

fn is_project_file(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("acproj") || e.eq_ignore_ascii_case("rcproj"))
}

/// What a media pool folder menu or drop asked for.
enum FolderAct {
    Put(MediaId, Option<String>),
    Rename(String, String),
    Remove(String),
}
