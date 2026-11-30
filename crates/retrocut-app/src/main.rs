//! AntonCut desktop app (milestone 0): window, pages, library with drag and
//! drop import, format switcher and the magnetic timeline.
//!
//! Milestone 1 adds preview playback with sound (Space to play and pause).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autosave;
mod upload_ui;
mod thumbnail_ui;
mod sponsor_ui;
mod avatars_ui;
mod backgrounds_ui;
mod blocks_ui;
mod proxy_ui;
mod stabilization_ui;
mod footage_fix;
mod fx_keys_ui;
mod my_elements_ui;
mod ready_ui;
mod voice_ui;
mod voice_takes;
mod second_screen;
mod view_memory;
mod repeats;
mod edge_glow;
mod push;
mod bar_slider;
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
mod media_pool_ui;
mod menus_ui;
mod keys_ui;
mod chrome_ui;
mod viewer_ui;
mod project_io;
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
mod crash_recovery;
mod timeline_marks;
mod tracking_ui;
mod multicam_ui;
mod split_screen_ui;
mod auto_top10;
mod clean_ui;
mod resolve_send;
mod dynamic_ui;
mod packs_ui;
mod plan_ui;
mod shorts_ui;
mod shot_search_ui;
mod beats_ui;
mod timeline_paint;
mod timeline_ui;
mod transitions_ui;
mod updates;
mod phone_inbox;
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
mod perf;
mod perf_drive;
mod perf_probe;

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
    Calendar,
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
    const ALL: [(Page, &'static str, &'static str); 13] = [
        (Page::Home, "Home", ""),
        (Page::Calendar, "Calendar", ""),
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
            Page::Calendar => Icon::Group,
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
            Space::Plan => &[(Page::Calendar, "Calendar"), (Page::Ideas, "Ideas"), (Page::Script, "Script")],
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
    /// Imports are probed side by side but go in in the order they were
    /// given: each gets a number, and one that finishes early waits for
    /// the ones before it.
    tx: Sender<(u64, Probed)>,
    rx: Receiver<(u64, Probed)>,
    import_given: u64,
    import_next: u64,
    import_waiting: std::collections::BTreeMap<u64, Probed>,
    started: Instant,
    first_frame_ms: Option<u128>,
    frame_dt_ema: f32,
    last_dt: f32,
    player: Player,
    /// The frame on screen in the viewer.
    texture: Option<egui::TextureHandle>,
    viewer_frame_time: Option<Time>,
    /// When the viewer last asked for a picture, and how long the last one took to come.
    viewer_asked: Option<std::time::Instant>,
    viewer_ms: Option<f32>,
    /// The preview plan of the project as it is at `rev`, shared by the
    /// viewer and the render cache (each built its own: 2 x 16-70 ms a change).
    plan_memo: std::cell::RefCell<Option<((u64, PreviewQuality, usize), retrocut_playback::Plan)>>,
    /// Ctrl+Shift+F: the frame-time readout.
    show_perf: bool,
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
    /// Show where YouTube's player controls (or the Shorts buttons) sit over the video.
    yt_guide: bool,
    /// The TikTok (1) or Reels (2) guide over the picture, 0 for none (see `viewer_ui.rs`).
    phone_guide: u8,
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
    /// The Thumbnail window (see `thumbnail_ui.rs`).
    thumb: thumbnail_ui::State,
    /// The Sponsors window (see `sponsor_ui.rs`).
    sponsor: sponsor_ui::State,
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
    /// The "where you were" note for crash recovery (`crash_recovery.rs`).
    crash: crash_recovery::State,
    /// Motion tracking (`tracking_ui.rs`).
    trk: tracking_ui::State,
    /// Multicam: lining up by sound, and the Cams angle keys (`multicam_ui.rs`).
    cams: multicam_ui::State,
    /// Make a Short (`shorts_ui.rs`).
    shorts: shorts_ui::State,
    shots: shot_search_ui::State,
    packs: packs_ui::State,
    cleaned: clean_ui::State,
    resolve_send: Option<resolve_send::Running>,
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
    // An AntonRecord recording opens as its AntonCut project (made the first time).
    for a in &mut args {
        if a.extension().is_some_and(|e| e.eq_ignore_ascii_case("antonrecord")) {
            match mcp::project_from_recording(a) {
                Ok(p) => *a = p,
                Err(e) => eprintln!("could not open recording {}: {e}", a.display()),
            }
        }
    }
    if instances::hand_over(&instances::Registry::real(), &mut args) {
        return Ok(());
    }
    // A crash leaves a report the next start can point at.
    crash_recovery::install_panic_report();
    // The log: what happened, and the last words of a crash that skips the report.
    retrocut_media::debug_log::start(&settings::Settings::file().parent().map(|d| d.join("sessions")).unwrap_or_default(), &format!("AntonCut {} started", env!("CARGO_PKG_VERSION")));
    let drive = perf_drive::wanted();
    if drive {
        // A speed test: never touch his settings or window place.
        settings::read_only();
    }
    let mut options = eframe::NativeOptions {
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
        wgpu_options: gpu_setup(settings::Settings::load().graphics),
        ..Default::default()
    };
    if drive {
        // Off-screen and without taking the focus, so it never gets in his way.
        options.persist_window = false;
        options.viewport = options.viewport.with_position([-2600.0, 40.0]).with_inner_size([1920.0, 1040.0]).with_active(false);
    }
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
                let _ = GPU_IN_USE.set(gpu_name(&rs.adapter.get_info()));
                app.lk.live.ready = gpu_grade::install(rs);
            }
            Ok(Box::new(app))
        }),
    )
}

/// Picks the graphics card and API. Vulkan first: wgpu 24's DirectX 12
/// backend has a fixed 2,048-sampler heap and every egui texture's bind
/// group takes one, so a big project's thumbnails crashed the app
/// ("Not enough memory left" at texture 2048). DirectX 12 stays as the
/// fallback for machines without a Vulkan card. `WGPU_BACKEND` overrides. A discrete card beats a built-in
/// or virtual one either way.
/// The graphics API and card the window is drawn with, for Preferences.
pub(crate) static GPU_IN_USE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn gpu_name(i: &eframe::egui_wgpu::wgpu::AdapterInfo) -> String {
    use eframe::egui_wgpu::wgpu::Backend;
    let api = match i.backend {
        Backend::Vulkan => "Vulkan",
        Backend::Dx12 => "DirectX 12",
        Backend::Gl => "OpenGL",
        _ => "Other",
    };
    format!("{api} on {}", i.name)
}

/// `choice` is Preferences → Graphics (`Settings::graphics`).
fn gpu_setup(choice: u8) -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{wgpu, WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
    let mut new = WgpuSetupCreateNew::default();
    if wgpu::Backends::from_env().is_some() {
        // Set by hand for testing: leave it.
    } else if choice == 1 {
        new.instance_descriptor.backends = wgpu::Backends::VULKAN | wgpu::Backends::DX12;
    } else if choice == 2 {
        new.instance_descriptor.backends = wgpu::Backends::DX12;
    } else {
        // With both asked for, wgpu lists only the DirectX 12 adapters here,
        // so look for a real Vulkan card on its own first.
        let probe = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::VULKAN, ..Default::default() });
        let vulkan = probe.enumerate_adapters(wgpu::Backends::VULKAN).iter().any(|a| {
            matches!(a.get_info().device_type, wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu)
        });
        new.instance_descriptor.backends = if vulkan { wgpu::Backends::VULKAN } else { wgpu::Backends::DX12 };
    }
    new.native_adapter_selector = Some(std::sync::Arc::new(|adapters: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
        let score = |a: &wgpu::Adapter| {
            let i = a.get_info();
            let api = if i.backend == wgpu::Backend::Vulkan { 2 } else { 1 };
            let kind = match i.device_type {
                wgpu::DeviceType::DiscreteGpu => 3,
                wgpu::DeviceType::IntegratedGpu => 2,
                wgpu::DeviceType::Cpu => 0,
                _ => 1,
            };
            kind * 10 + api
        };
        adapters
            .iter()
            .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
            .max_by_key(|a| score(a))
            .cloned()
            .ok_or_else(|| "No graphics card can draw to this window".to_string())
    }));
    WgpuConfiguration { wgpu_setup: WgpuSetup::CreateNew(new), ..Default::default() }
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
            import_given: 0,
            import_next: 0,
            import_waiting: Default::default(),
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
            viewer_asked: None,
            viewer_ms: None,
            plan_memo: Default::default(),
            show_perf: false,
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
        yt_guide: false,
        phone_guide: 0,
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
            thumb: Default::default(),
            sponsor: Default::default(),
            versions_open: false,
            version_since: None,
            meter: Default::default(),
            monitor_vol: 1.0,
            skim: None,
            skim_paused_for_step: false,
            splash: Default::default(),
            splash_steps: splash_steps(),
            tabs: Default::default(),
            crash: Default::default(),
            trk: Default::default(),
            cams: Default::default(),
            shorts: Default::default(),
            shots: Default::default(),
            packs: Default::default(),
            cleaned: Default::default(),
            resolve_send: None,
            inst: Default::default(),
            windowless: true,
        }
    }

    /// Run an edit. If it works it becomes one undo step; if not, the
    /// timeline is untouched and the reason shows in the status bar.
    pub(crate) fn edit<R>(&mut self, what: &str, f: impl FnOnce(&mut Timeline) -> Result<R, EditError>) -> Option<R> {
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

    /// The black picture used for placeholders, added to the project if needed.
    pub(crate) fn black_media(&mut self) -> Option<MediaId> {
        if let Some(m) = self.project.media.iter().find(|m| m.path.to_string_lossy() == "antoncut-bg:color/000000") {
            return Some(m.id);
        }
        let bg = crate::backgrounds_ui::from_kind("black", None, None)?;
        let f = self.project.format();
        let fps = f.fps_num.max(1) as f64 / f.fps_den.max(1) as f64;
        Some(self.project.add_media(crate::backgrounds_ui::media_item(bg, (f.width, f.height), fps)))
    }

    /// Moves voice clips off the main track onto A2 (Voice); see
    /// `Timeline::sound_to_row`. One undo step.
    pub(crate) fn sound_to_voice_row(&mut self, ids: &[retrocut_core::timeline::ClipId]) {
        let Some(black) = self.black_media() else { return };
        if let Some(n) = self.edit("Moved voice to the Voice row", |t| t.sound_to_row(ids, black, -1)) {
            self.status = format!("Moved {n} voice clip{} to the Voice row (A2). Black placeholders keep their place on the main track.", if n == 1 { "" } else { "s" });
        }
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
        let overwrite = !self.x.settings.stack_clips;
        let new = self.edit("Connected clip on timeline", |t| {
            let id = t.connect(span.id, offset, m.id, &m.name, Time::ZERO, Self::placement_duration(&m), safe_lane)?;
            if overwrite {
                t.overwrite_under(id, &[])?;
            }
            Ok(id)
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

    /// Delete with markers selected: the markers go, with any clips and
    /// titles selected alongside them, as one undo step.
    fn delete_selected_markers(&mut self) {
        let marks = std::mem::take(&mut self.tracks.markers);
        let items: Vec<ClipId> = if self.tracks.multi.is_empty() { self.selected.into_iter().collect() } else { std::mem::take(&mut self.tracks.multi) };
        if !items.is_empty() {
            self.selected = None;
            if self.ti.selected.is_some_and(|tid| items.contains(&tid)) {
                self.ti.selected = None;
            }
        }
        let what = match (marks.len(), items.len()) {
            (1, 0) => "Deleted marker".to_string(),
            (m, 0) => format!("Deleted {m} markers"),
            (m, n) => format!("Deleted {m} marker{} and {n} item{}", if m == 1 { "" } else { "s" }, if n == 1 { "" } else { "s" }),
        };
        self.edit(&what, |t| {
            t.markers.retain(|m| !marks.contains(&m.id));
            for &id in &items {
                if t.title(id).is_some() {
                    let _ = t.remove_title(id);
                }
            }
            for &id in &items {
                if t.connected.iter().any(|c| c.id == id) {
                    let _ = t.remove_connected(id);
                }
            }
            for &id in &items {
                if t.index_of(id).is_ok() {
                    let _ = t.remove_keep_unlinked(id);
                }
            }
            Ok(())
        });
        self.playhead = self.playhead.min(self.project.timeline.duration());
        self.status = format!("{what}. Ctrl+Z brings it back.");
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

    pub(crate) fn undo(&mut self) {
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
    /// Every minute, a line in the log with the memory in use, and each new
    /// status message, so a crash leaves a trail.
    fn log_tick(&mut self, ctx: &egui::Context) {
        if self.windowless {
            return;
        }
        let id = egui::Id::new("log-last");
        let now = ctx.input(|i| i.time);
        let last = ctx.data(|d| d.get_temp::<f64>(id));
        let status_id = egui::Id::new("log-status");
        let seen = ctx.data(|d| d.get_temp::<String>(status_id));
        if seen.as_deref() != Some(self.status.as_str()) && !self.status.is_empty() {
            retrocut_media::debug_log::line(&format!("status: {}", self.status));
            let s = self.status.clone();
            ctx.data_mut(|d| d.insert_temp(status_id, s));
        }
        if last.is_none_or(|t| now - t >= 60.0) {
            ctx.data_mut(|d| d.insert_temp(id, now));
            let mem = retrocut_media::debug_log::memory_mb().map_or("?".into(), |m| format!("{m} MB"));
            retrocut_media::debug_log::line(&format!("memory {mem}, {} clips", self.project.timeline.clips.len() + self.project.timeline.connected.len()));
        }
        self.low_resources_guard(ctx, now);
    }

    /// Every few seconds: when the computer runs low on memory, or the
    /// system drive (where Windows keeps its swap file) or the project's
    /// drive runs low on space, save the project at once and say so, before
    /// anything can crash. Warns again at most every two minutes.
    fn low_resources_guard(&mut self, ctx: &egui::Context, now: f64) {
        const LOW_MEMORY_MB: u64 = 1200;
        const LOW_DISK_MB: u64 = 5000;
        let check_id = egui::Id::new("low-res-check");
        if ctx.data(|d| d.get_temp::<f64>(check_id)).is_some_and(|t| now - t < 5.0) {
            return;
        }
        ctx.data_mut(|d| d.insert_temp(check_id, now));
        use retrocut_media::debug_log::{free_disk_mb, free_memory_mb};
        let system = std::path::PathBuf::from(std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + "\\");
        let mut problems = Vec::new();
        if let Some(mb) = free_memory_mb().filter(|&mb| mb < LOW_MEMORY_MB) {
            problems.push(format!("memory ({mb} MB left; close other programs)"));
        }
        if let Some(mb) = free_disk_mb(&system).filter(|&mb| mb < LOW_DISK_MB) {
            problems.push(format!("space on {} ({:.1} GB left)", system.display(), mb as f64 / 1024.0));
        }
        if let Some(dir) = self.path.as_deref().and_then(|p| p.parent()) {
            let same = dir.to_string_lossy().get(..2).map(str::to_lowercase) == system.to_string_lossy().get(..2).map(str::to_lowercase);
            if !same {
                if let Some(mb) = free_disk_mb(dir).filter(|&mb| mb < LOW_DISK_MB) {
                    problems.push(format!("space on the project's drive ({:.1} GB left)", mb as f64 / 1024.0));
                }
            }
        }
        if problems.is_empty() {
            return;
        }
        let warned_id = egui::Id::new("low-res-warned");
        if ctx.data(|d| d.get_temp::<f64>(warned_id)).is_some_and(|t| now - t < 120.0) {
            return;
        }
        ctx.data_mut(|d| d.insert_temp(warned_id, now));
        self.save_now();
        let msg = format!("Running low on {}. Your project is saved, so nothing is lost if Windows gives out.", problems.join(" and "));
        retrocut_media::debug_log::line(&msg);
        self.status = msg;
    }

    /// Quiet mode while a voice recording runs: playback stops, background
    /// jobs wait and helper programs drop to the lowest priority, so the fans
    /// stay calm and out of the mic. Everything carries on when it stops.
    fn quiet_mode(&mut self, ctx: &egui::Context) {
        let recording = self.vo.rec.is_some() || self.vo.prompter.as_ref().is_some_and(|p| p.is_recording());
        if retrocut_media::quiet::set(recording) && recording {
            self.stop_playback();
        }
        if recording {
            retrocut_media::quiet::keep_low();
            egui::Area::new(egui::Id::new("quiet-mode-note"))
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-14.0, -40.0))
                .interactable(false)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::new().fill(egui::Color32::from_black_alpha(200)).corner_radius(6.0).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                        ui.label(egui::RichText::new("🔇 Quiet mode: background work paused while you record").small().color(egui::Color32::from_gray(220)));
                    });
                });
        }
    }

    fn stop_playback(&mut self) {
        if let Some(at) = self.player.pause() {
            self.playhead = at;
            self.shown = None;
        }
    }

    /// The plan for the viewer: with the grades, unless the Look page's
    /// before / after is showing the original.
    fn view_plan(&self) -> retrocut_playback::Plan {
        // Trying an effect from the Effects tab on the selected clip.
        if let (Some(kind), Some(id)) = (self.fx.trying, self.selected) {
            let mut p = self.project.clone();
            if let Some(list) = p.timeline.effects_mut(id) {
                list.push(retrocut_core::effects::Effect::new(kind));
                return self.view_plan_for(&p);
            }
        }
        self.view_plan_for(&self.project)
    }

    /// The preview's plan before any copies are swapped in: what the render
    /// cache names its shots by.
    pub(crate) fn preview_plan_raw(&self) -> retrocut_playback::Plan {
        self.memo_plan()
    }

    /// The raw plan of the project at this `rev`, built once.
    fn memo_plan(&self) -> retrocut_playback::Plan {
        let key = (self.rev, self.preview_quality, self.project.active_format);
        if let Some((k, plan)) = self.plan_memo.borrow().as_ref() {
            if *k == key {
                return plan.clone();
            }
        }
        let plan = self.raw_plan_for(&self.project);
        *self.plan_memo.borrow_mut() = Some((key, plan.clone()));
        plan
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
        self.view_plan_from(self.raw_plan_for(project))
    }

    /// The viewer's plan while paused: from the plan shared with the render
    /// cache. Only for the paused picture, which already follows `rev`.
    fn paused_view_plan(&self) -> retrocut_playback::Plan {
        if self.fx.trying.is_some() && self.selected.is_some() {
            return self.view_plan();
        }
        let plan = {
            let _s = perf::span("vp: plan");
            self.memo_plan()
        };
        self.view_plan_from(plan)
    }

    fn view_plan_from(&self, mut plan: retrocut_playback::Plan) -> retrocut_playback::Plan {
        // Heavy shots already rendered play as they are (see render_cache).
        if !self.lk.compare && self.lk.live_target.is_none() {
            let _s = perf::span("vp: render cache");
            self.use_render_cache(&mut plan);
        }
        let _s = perf::span("vp: proxies");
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
        let Some(plan) = self.play_plan() else { return };
        if self.playhead >= plan.duration {
            self.playhead = Time::ZERO;
        }
        self.player.play(plan, self.playhead);
    }

    /// While playing, an edit to the timeline (a clip made longer, moved,
    /// trimmed...) is picked up where it is playing once the mouse lets go,
    /// without stopping: as in Resolve. Settings changed in the panels wait.
    fn follow_edits_while_playing(&mut self, ctx: &egui::Context) {
        let id = egui::Id::new("playing-rev");
        if !self.player.is_playing() {
            ctx.data_mut(|d| d.remove::<u64>(id));
            return;
        }
        let seen = ctx.data(|d| d.get_temp::<u64>(id));
        if seen.is_none() {
            ctx.data_mut(|d| d.insert_temp(id, self.rev));
            return;
        }
        let dragging = self.trim_drag.is_some() || self.tracks.drag.is_some() || self.tracks.story_drag.is_some() || ctx.input(|i| i.pointer.primary_down());
        if seen != Some(self.rev) && !dragging {
            ctx.data_mut(|d| d.insert_temp(id, self.rev));
            if let Some(plan) = self.play_plan() {
                let at = self.player.position();
                if at < plan.duration {
                    self.player.play(plan, at);
                }
            }
        }
    }

    /// What playback plays: the timeline as it is now.
    fn play_plan(&mut self) -> Option<retrocut_playback::Plan> {
        let mut plan = self.view_plan();
        if self.preview_quality == PreviewQuality::Fast
            && plan.video.iter().any(|segment| segment.layered() || segment.blend.is_some())
        {
            plan.size = retrocut_playback::decode::fit(plan.size.0, plan.size.1, (768, 432));
        }
        if plan.duration <= Time::ZERO {
            self.status = "Nothing to play yet.".into();
            return None;
        }
        Some(plan)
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
                let plan = {
                    let _s = perf::span("view plan");
                    self.paused_view_plan()
                };
                let _s = perf::span("player.show");
                self.player.show(&plan, display_time);
                self.viewer_asked = Some(std::time::Instant::now());
            }
        }
        {
            let _s = perf::span("assets");
            self.collect_assets(ctx);
            self.collect_borders();
            self.collect_transition_previews(ctx);
        }
        {
            let _s = perf::span("settle edits");
            self.settle_title_edits(ctx);
            self.settle_look_edits(ctx);
            self.settle_fx_edits(ctx);
            self.settle_sound_edits(ctx);
            self.settle_motion_edits(ctx);
        }
        {
            let _s = perf::span("background()");
            self.background(ctx);
        }
        let _poll_span = perf::span("poll+upload");
        if let Some(frame) = self.player.poll().filter(|frame| {
            self.player.is_playing() || self.shown == Some((frame.time, self.rev))
        }) {
            self.viewer_frame_time = Some(frame.time);
            if let Some(t) = self.viewer_asked.take() {
                self.viewer_ms = Some(t.elapsed().as_secs_f32() * 1000.0);
            }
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
        if perf_drive::wanted() {
            perf_drive::before_frame(self, ctx, raw_input);
        }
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
        // Where you were, for next time this project opens.
        self.remember_view();
        // A normal close: the next start shouldn't think it crashed.
        self.clear_crash_note();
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

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        perf::frame_begin();
        self.ui(ctx);
        let cpu_ms = frame.info().cpu_usage.unwrap_or(0.0) * 1000.0;
        let ui_ms = perf::frame_end(cpu_ms);
        if perf_drive::wanted() {
            perf_drive::after_frame(ui_ms, cpu_ms);
        }
    }
}

impl App {
    /// One frame of the whole editor. Needs no window, so the windowless
    /// mode can run it to take pictures and replay drags in tests.
    pub(crate) fn ui(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(Key::F)) {
            self.show_perf = !self.show_perf;
        }
        let collect_span = perf::span("background jobs");
        self.quiet_mode(ctx);
        self.log_tick(ctx);
        self.follow_edits_while_playing(ctx);
        self.poll_auto_level(ctx);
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
        {
            let _s = perf::span("collect imports");
            self.collect_imports();
        }
        self.collect_proxies();
        self.collect_cleaned();
        self.collect_resolve_send(ctx);
        self.take_auto_colour_request(ctx);
        self.poll_broll_fill();
        // Auto Top 10: the next section waiting for footage.
        self.next_queued_fill(ctx);
        {
            let _s = perf::span("render cache");
            self.tend_render_cache();
        }
        self.tend_crash_note();
        self.collect_tracking();
        self.collect_sync();
        self.collect_short();
        self.collect_shots(ctx);
        self.cam_keys(ctx);
        self.tracking_window(ctx);
        self.collect_stabilization();
        {
            let _s = perf::span("collect voice");
            self.collect_voice(ctx);
        }
        self.voice_editor_window(ctx);
        self.footage_picker_window(ctx);
        self.prompter_window(ctx);
        self.collect_my_elements(ctx);
        {
            let _s = perf::span("captions refresh");
            self.refresh_captions();
        }
        self.collect_footage_download(ctx);
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() && self.page == Page::Calendar {
            // On the Calendar: a thumbnail or project for the card on show.
            self.plan_dropped(&dropped);
        } else if !dropped.is_empty() {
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
        drop(collect_span);
        {
            let _s = perf::span("keys");
            self.command_search(ctx);
            self.shortcuts(ctx);
        }
        {
            let _s = perf::span("tick (viewer)");
            self.tick(ctx);
        }
        self.update_meter(ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{}{} — AntonCut v{} ({})",
            self.project.name,
            if self.dirty { " •" } else { "" },
            updates::VERSION,
            env!("ANTONCUT_BUILD_STAMP"),
        )));

        let bars_span = perf::span("bars");
        if !self.viewer_fullscreen {
            {
                let _s = perf::span("top bar");
                self.top_bar(ctx);
            }
            {
                let _s = perf::span("tab bar");
                self.tab_bar(ctx);
            }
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
            let _s = perf::span("bottom bar");
            self.bottom_bar(ctx);
        }
        drop(bars_span);
        self.save_preset_modal_ui(ctx);
        self.resolve_windows(ctx);
        self.caption_clip_window(ctx);
        self.capture_windows(ctx);
        self.space_tabs(ctx);
        let flat = |fill: Color32| egui::Frame::new().fill(fill);
        match self.page {
            Page::Edit => {
                // Full-width timeline: laid out before the side panels, so it
                // takes the whole bottom and they stop above it.
                let wide = self.x.settings.wide_timeline && !self.viewer_fullscreen && self.show_timeline && !crate::second_screen::is_on(ctx);
                if wide {
                    let timeline = egui::TopBottomPanel::bottom("timeline")
                        .frame(flat(BG0))
                        .resizable(true)
                        .default_height(300.0)
                        .min_height(220.0)
                        .show(ctx, |ui| {
                            let _s = perf::span("timeline");
                            self.timeline(ui)
                        });
                    self.h.areas.insert("timeline", timeline.response.rect);
                }
                if !self.viewer_fullscreen && self.show_pool {
                    let pool = egui::SidePanel::left("pool")
                        .frame(flat(BG1))
                        .default_width(290.0)
                        .width_range(160.0..=560.0)
                        .show(ctx, |ui| {
                            let _s = perf::span("media pool");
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
                        .show(ctx, |ui| {
                            let _s = perf::span("inspector");
                            self.right_panel(ui)
                        });
                }
                if !self.viewer_fullscreen && self.s.show {
                    egui::SidePanel::right("sections")
                        .frame(flat(BG1))
                        .default_width(250.0)
                        .width_range(140.0..=450.0)
                        .show(ctx, |ui| self.sections_panel(ui));
                }
                // With the viewer on a second screen, the timeline takes the
                // viewer's place here (close that window to bring it back).
                if crate::second_screen::is_on(ctx) && !self.viewer_fullscreen {
                    self.second_screen(ctx);
                    let timeline = egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| {
                        let _s = perf::span("timeline");
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new("The viewer is on its own window (second screen).").small().color(DIM));
                            if ui.small_button("⧉ Bring the viewer back").on_hover_text("Closes the second-screen window and puts the viewer back here (also View > Viewer on second screen)").clicked() {
                                crate::second_screen::set(ui.ctx(), false);
                            }
                        });
                        self.timeline(ui)
                    });
                    self.h.areas.insert("timeline", timeline.response.rect);
                } else {
                    if !wide && !self.viewer_fullscreen && self.show_timeline {
                        let timeline = egui::TopBottomPanel::bottom("timeline")
                            .frame(flat(BG0))
                            .resizable(true)
                            .default_height(300.0)
                            .min_height(220.0)
                            .show(ctx, |ui| {
                                let _s = perf::span("timeline");
                                self.timeline(ui)
                            });
                        self.h.areas.insert("timeline", timeline.response.rect);
                    }
                    let viewer = egui::CentralPanel::default().frame(flat(BG0)).show(ctx, |ui| {
                        let _s = perf::span("viewer");
                        self.viewer(ui)
                    });
                    self.h.areas.insert("viewer", viewer.response.rect);
                }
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
            Page::Calendar => self.calendar_page(ctx),
            Page::Ideas => self.ideas_page(ctx),
            Page::Library => self.library_page(ctx),
            Page::Cutting => self.cutting_page(ctx),
            Page::Script => self.script_page(ctx),
            Page::Captions => self.captions_page(ctx),
            Page::Check => self.check_page(ctx),
            Page::Ship => {
                self.upload_panel(ctx);
                egui::CentralPanel::default().frame(flat(BG1)).show(ctx, |ui| self.ship_page(ui, ctx));
            }
        }

        let rest_span = perf::span("windows");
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
        self.thumbnail_window(ctx);
        self.sponsors_window(ctx);
        self.footage_download_window(ctx);
        self.autosave(ctx);
        self.phone_inbox_tick(ctx);
        self.exit_confirm(ctx);
        self.setup_window(ctx);
        self.tour_overlay(ctx);
        self.splash_overlay(ctx);
        drop(rest_span);
        if self.show_perf {
            perf::overlay(ctx, self.viewer_ms);
        }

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
            if let Some(rgba) = thumbs::cached_thumbnail(&job.path, job.still, at, size) {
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
            // Not while recording a voice: wait until it stops.
            retrocut_media::quiet::wait();
            first.extend(job_rx.try_iter());
            // Waveforms saved on an earlier run are a quick read: show them all
            // straight away, before any picture is made.
            for job in first.iter_mut().filter(|j| j.has_audio && live.load(Relaxed) == j.epoch) {
                if retrocut_media::cache::waveform_path(&job.path).is_some_and(|p| p.is_file()) {
                    if let Some(peaks) = thumbs::cached_waveform(&job.path) {
                        tx.send(Asset::Wave { epoch: job.epoch, id: job.id, peaks }).ok();
                        ctx.request_repaint();
                        job.has_audio = false;
                    }
                }
            }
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
                    // Sound-only files (voice recordings) go first: their
                    // waveform is quick and the Voice editor waits on it.
                    if job.has_video {
                        rest.push_back(job);
                    } else {
                        rest.push_front(job);
                    }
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
                    if let Some(mut new) = first.pop_front() {
                        if !stale(&new) {
                            if new.has_video {
                                thumb(&new, 0);
                            } else if new.has_audio {
                                // A new recording's waveform doesn't wait for this strip.
                                if let Some(peaks) = thumbs::cached_waveform(&new.path) {
                                    tx.send(Asset::Wave { epoch: new.epoch, id: new.id, peaks }).ok();
                                    ctx.request_repaint();
                                }
                                new.has_audio = false;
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
/// `level`: the clip's sound settings, so the wave shrinks when the clip is
/// turned down and slopes with its fades (as it will be heard).
fn paint_wave(p: &egui::Painter, body: Rect, view: Rect, peaks: &[f32], source_in: f64, pps: f32, colour: Color32, level: Option<&retrocut_core::Sound>) {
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
            let mut peak = peaks[a..b].iter().fold(0f32, |m, v| m.max(*v));
            if let Some(snd) = level {
                let t = (x - body.left()) / pps;
                let len = body.width() / pps;
                let mut k = snd.gain();
                if snd.fade_in > 0.0 {
                    k *= (t / snd.fade_in).clamp(0.0, 1.0);
                }
                if snd.fade_out > 0.0 {
                    k *= ((len - t) / snd.fade_out).clamp(0.0, 1.0);
                }
                peak = (peak * k).min(1.0);
            }
            let h = (peak.sqrt() * half).max(0.5);
            p.line_segment([Pos2::new(x + 0.5, mid - h), Pos2::new(x + 0.5, mid + h)], Stroke::new(1.0_f32, colour));
        }
        x += 1.0;
    }
}

/// Draws a texture so it fills `rect`, cropping the edges that don't fit.
pub(crate) fn paint_cover(p: &egui::Painter, tex: &egui::TextureHandle, rect: Rect) {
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
