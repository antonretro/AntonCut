//! Interactive Learn & Documentation Hub + low-poly 90s 3D Retro Buddy
//! assistant (animated at a stepped 6 fps retro frame rate with optional
//! synthesized chimes).

use crate::theme::*;
use crate::{accent, App, Page};
use eframe::egui::{self, Align2, Color32, Pos2, Rect, RichText, Stroke, StrokeKind, Vec2};

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GuideTarget {
    MediaPool,
    ElementsTab,
    FxTab,
    TitlesTab,
    BackgroundsTab,
    Timeline,
    Viewer,
    LookPage,
    SoundPage,
    ExportPage,
}

#[derive(Clone, Copy)]
pub(crate) struct DocSection {
    pub heading: &'static str,
    pub body: &'static str,
}

#[derive(Clone, Copy)]
pub(crate) struct DocTopic {
    pub id: &'static str,
    pub chapter: &'static str,
    pub category: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub sections: &'static [DocSection],
    pub pro_tip: &'static str,
    pub shortcut: Option<&'static str>,
    pub target: GuideTarget,
    pub buddy_tip: &'static str,
}

pub(crate) const TOPICS: &[DocTopic] = &[
    DocTopic {
        id: "getting_started",
        chapter: "01",
        category: "Getting Started",
        title: "Welcome & Quick Start Workflow",
        summary: "AntonCut is a fast native editor built around a gap-free Main track (V1) with floating Overlay (V2+), Audio (A2+), and Title tracks above and below it.",
        sections: &[
            DocSection {
                heading: "1. Import Your Footage",
                body: "Drag videos, images, or audio files directly from Windows Explorer into the Media Pool — or drop them straight onto the timeline to import and place them in one step.",
            },
            DocSection {
                heading: "2. Build the Storyline (Main V1)",
                body: "Your primary footage lives on Main (V1). Clips snap edge-to-edge automatically so you never leave accidental black gaps. Hovering before the first clip at 0:00 shows a bright + INSERT bar.",
            },
            DocSection {
                heading: "3. Stack Overlays, Titles & Audio",
                body: "Place B-roll, green-screen elements, and PNGs on Overlay 1 / 2 above Main, Title cards on the Title track, and music or SFX on Audio tracks below.",
            },
        ],
        pro_tip: "You can click \"Show me in Editor →\" below any chapter to jump right to that tool with Clappy pointing it out.",
        shortcut: Some("Space = Play / Pause  ·  J / K / L = Shuttle  ·  Ctrl+S = Save"),
        target: GuideTarget::MediaPool,
        buddy_tip: "Drop your main footage onto V1 first, then stack B-roll and Subscribe buttons on Overlay 1 above it!",
    },
    DocTopic {
        id: "timeline_tracks",
        chapter: "02",
        category: "Timeline & Editing",
        title: "Tracks, Vertical Lock, Splitting & Grouping",
        summary: "Precision timeline controls keep your overlays in sync when moving clips between tracks or editing multi-track sequences.",
        sections: &[
            DocSection {
                heading: "Cross-Track Vertical Alignment Lock",
                body: "When dragging a clip vertically between tracks (for example, lifting Main up to Overlay 1, or moving between Overlay 1 and Overlay 2), its horizontal timecode stays locked within 32 px so it doesn't drift. Drag farther left or right to unlock horizontal movement.",
            },
            DocSection {
                heading: "Lifting Main + Overlay Together",
                body: "Dragging a Main (V1) clip up onto Overlay automatically lifts any selected or linked Overlay companions up a lane with it, inserting a clean gap on V1 if it was the only clip.",
            },
            DocSection {
                heading: "Grouping, Linking & Multi-Delete",
                body: "Box-select across video, audio, and titles to move or delete them together. Press G to Group clips or Ctrl+Alt+L to Link/Glue items so moving one moves them all.",
            },
            DocSection {
                heading: "Blade, Trim & Freeze Frames",
                body: "Press B for the Blade tool (or Ctrl+B to split at the playhead). Press F on any clip to insert a 2-second Freeze Frame hold.",
            },
        ],
        pro_tip: "You can adjust the 32 px cross-track vertical lock distance anytime in Preferences → Timeline & Presets.",
        shortcut: Some("B = Blade  ·  Ctrl+B = Split  ·  F = Freeze  ·  G = Group  ·  Ctrl+Alt+L = Link"),
        target: GuideTarget::Timeline,
        buddy_tip: "Box-select clips across tracks and press Ctrl+Alt+L to glue them together, or Del to remove them all at once!",
    },
    DocTopic {
        id: "element_presets",
        chapter: "03",
        category: "Element Presets",
        title: "Reusable Element Presets & Preset Editor",
        summary: "Style a clip once (scale, corner position, Chroma Key, Drop Shadow, Color, Sound), save it as a reusable Element Preset, and edit all instances from one place.",
        sections: &[
            DocSection {
                heading: "Saving an Element Preset",
                body: "Configure any clip on the timeline — for example, a green-screen Subscribe button scaled down to the corner with Chroma Key and Drop Shadow. Right-click the clip (or click ★ in the Inspector header) → \"★ Save as Element Preset...\".",
            },
            DocSection {
                heading: "One-Click Reuse",
                body: "Open the Presets tab under Effects in the left panel. Your saved presets appear there. Click any card to drop a fully-configured copy onto Overlay 1 (V2) at the playhead.",
            },
            DocSection {
                heading: "Isolated Preset Editor (Sync All Instances)",
                body: "Click \u{E3B4} on any preset card (or right-click a linked clip → \"\u{E3B4} Edit Linked Preset\") to open the isolated Preset Editor. Adjust Motion, FX, Color, or Sound, then click \"\u{E182} Save & Update All Instances\" to update every copy across your timeline — or \"+ Save as New Preset\" to branch a new variant.",
            },
        ],
        pro_tip: "Element Presets are saved globally on disk, so presets you build in one video are ready in every future project.",
        shortcut: Some("Right-click clip → ★ Save as Element Preset..."),
        target: GuideTarget::ElementsTab,
        buddy_tip: "Save your Subscribe button once as an Element Preset! Click \u{E3B4} later to tweak it and every copy updates at once!",
    },
    DocTopic {
        id: "greenscreen_fx",
        chapter: "04",
        category: "Effects & Green Screen",
        title: "Chroma Key, Drop Shadow & FX Layers",
        summary: "Stack real-time GPU/FFmpeg effects in the Inspector's Effects tab, toggle each with its sliding pill switch, or apply effects across multiple tracks with an FX Adjustment Layer.",
        sections: &[
            DocSection {
                heading: "Green Screen (Chroma Key)",
                body: "Select your green-screen clip, open Inspector → Effects, and add Chroma Key. Adjust Amount to cleanly key the background while keeping bright whites crisp, and use Despill to remove green edge fringes.",
            },
            DocSection {
                heading: "Drop Shadow & Glow",
                body: "Add Drop Shadow after Chroma Key. Set Distance = 0 and Angle = 0, then increase Softness (blur radius) for a smooth uniform shadow or subtle glow around your overlay.",
            },
            DocSection {
                heading: "Attribute Presets & Defaults",
                body: "Click \"★ Default\" on any effect to save its starting sliders, or use \"★ Attribute Presets\" to save and reuse an entire stack of effects.",
            },
        ],
        pro_tip: "Use the smooth sliding pill switch on each effect card to A/B compare your effect on and off without losing its settings.",
        shortcut: Some("Inspector → Effects → + Add Effect"),
        target: GuideTarget::FxTab,
        buddy_tip: "Set Drop Shadow Distance to 0 and turn up Softness to get a clean ambient shadow or glow!",
    },
    DocTopic {
        id: "motion_titles",
        chapter: "05",
        category: "Motion, Titles & Backgrounds",
        title: "Corner PiP, Keyframes, Titles & Retro Backgrounds",
        summary: "Position and animate overlays right in the Viewer, build Title layers, and drop animated retro Crumpled Paper or Starburst backgrounds.",
        sections: &[
            DocSection {
                heading: "Direct Viewer Transform (PiP)",
                body: "Select any Overlay clip to show its bounding box directly on the Viewer. Drag corners to scale or drag inside to park it in any corner, or dial exact numbers in Inspector → Video.",
            },
            DocSection {
                heading: "Title Layers",
                body: "Open the Titles tab to add text presets onto the dedicated Title track above your overlays. Drag titles freely in time, trim their edges, and customize fonts and animation in the Inspector.",
            },
            DocSection {
                heading: "Crumpled Paper & Starburst Backgrounds",
                body: "Open Backgrounds or Elements for animated and still Crumpled Paper frames (1–8), Starbursts, and Gradients.",
            },
        ],
        pro_tip: "Combine a Crumpled Paper background on V1 with a Drop Shadowed PiP video on V2 for an instant retro creator look.",
        shortcut: Some("Ctrl+T = Cross Dissolve  ·  Titles / Backgrounds Tabs"),
        target: GuideTarget::TitlesTab,
        buddy_tip: "Select an overlay clip and drag its corners right on the video viewer to resize and park it in any corner!",
    },
    DocTopic {
        id: "viewer_chapters_export",
        chapter: "06",
        category: "Viewer, Markers & Export",
        title: "100% Scale, YouTube Fullscreen, Markers & Export",
        summary: "Inspect pixel-sharp detail at 100%/200%, watch in YouTube-style Fullscreen with chapter markers, and export ready-to-upload MP4s.",
        sections: &[
            DocSection {
                heading: "Viewer Scale & Preview Quality",
                body: "Use the Quality pill (Fast 540p / 720p / Full native resolution) and Scale pill (Fit / 50% / 100% / 200%) in the Viewer header — or right-click anywhere on the video — to inspect sharp edges without proxies.",
            },
            DocSection {
                heading: "YouTube-Style Fullscreen & Markers",
                body: "Press F11 (or click ⛶) for edge-to-edge Fullscreen with a YouTube-style red scrub bar and chapter ticks. On the timeline, markers show a bright blue vertical line — drag any marker pill to move it (hold Alt to place anywhere without snapping) or double-click to rename.",
            },
            DocSection {
                heading: "Exporting (Ship Page)",
                body: "Switch to Ship in the bottom bar to choose YouTube 1080p/4K presets, automatically include your timeline markers as YouTube Chapters, and render.",
            },
        ],
        pro_tip: "Your timeline markers automatically become clickable chapter ticks in Fullscreen Preview AND YouTube chapters on export.",
        shortcut: Some("F11 = Fullscreen  ·  Esc = Exit  ·  M = Add Marker"),
        target: GuideTarget::Viewer,
        buddy_tip: "Switch Quality to Full and hit F11 to watch your edit in YouTube-style fullscreen with your blue markers as chapters!",
    },
    DocTopic {
        id: "cutting_blade_bake",
        chapter: "07",
        category: "Cutting",
        title: "The Blade, Cutting at the Playhead & Bake",
        summary: "Three ways to cut: the Blade for cutting anywhere with the mouse, Ctrl+B for cutting exactly at the playhead, and Bake for flattening stacked clips onto one row.",
        sections: &[
            DocSection {
                heading: "The Blade (B)",
                body: "Press B. Over the timeline the mouse turns into a blade, and a red line shows where the cut will land. Click a clip to cut it there. The line snaps to clip edges, the playhead, and markers so a cut can land exactly on them. Press B again or Esc to put the blade away.",
            },
            DocSection {
                heading: "Cut at the Playhead (Ctrl+B)",
                body: "Park the playhead where you want the cut and press Ctrl+B. The selected clip is cut there; with nothing selected, the clip under the playhead on the main track is cut.",
            },
            DocSection {
                heading: "Bake to One Row",
                body: "Select two or more clips stacked on rows above or below the main track (Shift+click, or drag a box round them), right-click one and choose Bake to one row. Wherever one clip covers another, the hidden part is cut away, and what is left sits on the lowest of those rows, end to end. One Undo puts it all back.",
            },
            DocSection {
                heading: "When Not to Bake",
                body: "Bake goes by time only. If the clip on top lets the one underneath show through (a green-screen overlay, a faded clip, a small picture in a corner), the part underneath is still removed and the picture will change. Bake clips that fully cover what is below them.",
            },
        ],
        pro_tip: "Cut first with the Blade, then delete the pieces you don't want: nothing behind a clip is ever erased until you choose to remove it.",
        shortcut: Some("B = Blade  ·  Ctrl+B = Cut at Playhead  ·  Esc = Put Blade Away"),
        target: GuideTarget::Timeline,
        buddy_tip: "Press B and I'll hand you the blade. Click any clip to slice it right where the red line is!",
    },
    DocTopic {
        id: "rows_and_moving",
        chapter: "08",
        category: "Timeline",
        title: "Rows, Background Tracks & Moving Clips",
        summary: "The main track (V1) is the spine of the video. Rows above it lay over the picture; background rows (BG1, BG2) sit under it; sound rows sit below.",
        sections: &[
            DocSection {
                heading: "Dropping Files In",
                body: "Drag a video, picture or sound from a Windows folder onto the timeline and it is imported and placed there in one step. Drop it on the Media Pool instead and it is only imported, ready to use later.",
            },
            DocSection {
                heading: "Background Rows",
                body: "BG1 and BG2 sit under the main track and take backgrounds or any clip. More can be added from the track menus. Nothing on a background row can erase or push the clips above it.",
            },
            DocSection {
                heading: "Moving Several Clips at Once",
                body: "Select several clips, then drag any one of them. Dragged sideways they all shift in time together. Dragged to another row, every selected clip that shared the dragged clip's row moves to the new row with it; selected clips on other rows keep their rows.",
            },
        ],
        pro_tip: "A straight up-or-down drag changes the row and leaves the timing exactly as it was.",
        shortcut: Some("Shift+Click = Add to Selection  ·  Ctrl+A = Select Everything"),
        target: GuideTarget::Timeline,
        buddy_tip: "Select a few clips, grab one, and drag it to another row. Its neighbours come along for the ride!",
    },
    DocTopic {
        id: "captions_styles",
        chapter: "09",
        category: "Captions",
        title: "Captions & the 20 Caption Styles",
        summary: "AntonCut listens to your video, writes the words as captions, and lights up each word as it is spoken.",
        sections: &[
            DocSection {
                heading: "Making Captions",
                body: "Open the Captions page from the bottom bar and press Make captions. The words appear as a list you can read through and correct.",
            },
            DocSection {
                heading: "Picking a Style",
                body: "Use the style drop-down on the Captions page. There are 20: clean outlines, boxed and pill styles, heavy creator styles, pixel-font retro styles and the 3DS Phone look. Each has its own colour for the word being spoken.",
            },
            DocSection {
                heading: "In the Finished Video",
                body: "With captions switched on, they are burned into the exported video in the style you picked, so they show everywhere the video is played.",
            },
        ],
        pro_tip: "Pick the style before you fine-tune the wording: wide pixel fonts fit fewer words on a line than the outline styles.",
        shortcut: None,
        target: GuideTarget::Viewer,
        buddy_tip: "Try a few caption styles from the drop-down. The viewer shows each one straight away!",
    },
    DocTopic {
        id: "auto_crop",
        chapter: "10",
        category: "Clean-up",
        title: "Auto Crop: Removing Black Borders",
        summary: "Auto crop looks at a clip once, finds the black border on each side, and cuts it off.",
        sections: &[
            DocSection {
                heading: "Adding It",
                body: "Add Auto crop to a clip from the FX tab, under Clean-up. It measures the left, top, right and bottom borders separately, then tells you in the status bar how much it cut from each side.",
            },
            DocSection {
                heading: "Sides",
                body: "All sides is the usual choice. Top and bottom removes only letterbox bars and leaves the sides alone. Left and right removes only the side bars.",
            },
            DocSection {
                heading: "After Crop: Fill or Fit",
                body: "Fill the frame zooms the picture until the frame is full, which can trim a little off the picture if its shape differs from the frame. Fit, keep it all shows the whole picture and leaves empty space beside it instead.",
            },
        ],
        pro_tip: "Captures from consoles and capture cards usually want All sides and Fill. Wide films in a tall Short usually want Top and bottom and Fit.",
        shortcut: None,
        target: GuideTarget::FxTab,
        buddy_tip: "Black bars round your gameplay? Drop Auto crop on the clip and watch them disappear!",
    },
    DocTopic {
        id: "saving_recording",
        chapter: "11",
        category: "Saving & Recording",
        title: "Saving, Closing & Recording",
        summary: "Your work is saved for you as you go, AntonCut asks before closing with unsaved changes, and Record starts a recording without leaving the editor.",
        sections: &[
            DocSection {
                heading: "Saving",
                body: "Ctrl+S saves the project; Ctrl+Shift+S saves it under a new name. AntonCut also saves by itself a few moments after each change, unless you switch that off in Preferences.",
            },
            DocSection {
                heading: "Closing",
                body: "If you close the window while something is not yet saved, AntonCut asks: Save and close, Close without saving, or Cancel. With everything saved it simply closes.",
            },
            DocSection {
                heading: "Recording (F9)",
                body: "Press F9 or the Record button in the top bar. If AntonRecord is installed beside AntonCut or in your Downloads folder, it opens. Otherwise AntonCut's own small recorder starts, and F9 again stops it. The gear beside Record holds the small recorder's settings.",
            },
        ],
        pro_tip: "Because saving happens as you go, Close without saving only throws away the last few moments of changes, not the whole session.",
        shortcut: Some("Ctrl+S = Save  ·  Ctrl+Shift+S = Save As  ·  F9 = Record"),
        target: GuideTarget::Timeline,
        buddy_tip: "Don't worry about losing work. I save as you go, and I'll ask before you close with anything unsaved!",
    },
    DocTopic {
        id: "selecting",
        chapter: "12",
        category: "Timeline & Editing",
        title: "Selecting, Snapping & Quick Fixes",
        summary: "Pick exactly the clips you want, see what a drag snaps to, and take back any delete with one click.",
        sections: &[
            DocSection {
                heading: "Selecting clips",
                body: "Click a clip to select it. Shift+click another to select everything between them (on Main, or along one Overlay row). Ctrl+click adds or removes a single clip. Drag on empty timeline space to box-select across rows. With several clips selected, the Inspector changes all of them at once.",
            },
            DocSection {
                heading: "Snapping",
                body: "While you drag, a yellow line shows where the clip will land, with a label saying what it snapped to: Playhead, Clip edge, Title edge or Marker. N turns snapping on and off.",
            },
            DocSection {
                heading: "Undo from the note",
                body: "Deleting or removing something shows a note in the bottom-right corner with an Undo button. Ctrl+Z does the same.",
            },
            DocSection {
                heading: "Typing into a title",
                body: "Double-click a title on the viewer to type straight into it. Enter finishes, Shift+Enter starts a new line.",
            },
            DocSection {
                heading: "Finding any command",
                body: "Ctrl+K opens the command search: type a few letters (\"punch\", \"beat\", \"number\") and press Enter. Right-click menus show each command's shortcut on the right.",
            },
        ],
        pro_tip: "Ctrl+mouse wheel zooms the timeline around the pointer; it eases in smoothly, and clips glide into place after a ripple or an undo.",
        shortcut: Some("Shift+click = Range  ·  Ctrl+click = Add / remove  ·  Ctrl+K = Find a command  ·  N = Snapping"),
        target: GuideTarget::Timeline,
        buddy_tip: "Shift+click the first and last clip to grab everything in between!",
    },
    DocTopic {
        id: "rank_cards",
        chapter: "13",
        category: "Titles",
        title: "Lower-Third Cards & Top 10 Ranks",
        summary: "Rounded cards for game names: a rank badge on the left, the name, and a smaller line for the studio and year.",
        sections: &[
            DocSection {
                heading: "Adding a card",
                body: "Open Titles in the left panel and drag Switch Rank Card, Honorable Mention Card or Clean Lower Third onto the title row. Write the game name on the first line and the studio and year on the second.",
            },
            DocSection {
                heading: "Badge, tab and colours",
                body: "Select the card and open its Card settings: the badge text (#10), an optional tab above the card (HONORABLE MENTION), and the colours of the badge, card and subtitle. Honorable Mention cards have the tab and no badge.",
            },
            DocSection {
                heading: "Numbering a countdown",
                body: "Ctrl+K \"Number the rank cards\" (or Number all in the Card settings) numbers every card in timeline order, down to #1. Honourable mentions keep their tab. Move a game and number again.",
            },
            DocSection {
                heading: "Shadows",
                body: "New titles and cards have a soft drop shadow so they read on bright footage. Switch it off, or change its size and softness, in the title's settings.",
            },
        ],
        pro_tip: "Turn on the YT button over the viewer to check your cards sit clear of YouTube's play bar.",
        shortcut: Some("Ctrl+K = Number the rank cards"),
        target: GuideTarget::TitlesTab,
        buddy_tip: "Reordered your countdown? Number the rank cards fixes every badge in one go!",
    },
    DocTopic {
        id: "moves_beats",
        chapter: "14",
        category: "Motion",
        title: "Moves, Punch-ins & Beat Effects",
        summary: "One-click entrances and emphasis, and pictures that move with the music.",
        sections: &[
            DocSection {
                heading: "Entrances",
                body: "Right-click a clip and choose Move it: Bounce in, Whip in, Glitch in, Zoom punch, Pop in or Slide in. They are ordinary keyframes, so you can change them on the Motion page.",
            },
            DocSection {
                heading: "Punch in",
                body: "Put the playhead where something happens and choose Move it, Punch in at the playhead (or Ctrl+K \"Punch in\"). The picture zooms to 130% in a fraction of a second and stays there.",
            },
            DocSection {
                heading: "Pulse or Shake on the beat",
                body: "With a song on a sound row under the clip, choose Pulse on the beat (a small zoom on every beat) or Shake on the beat (a quick jolt). AntonCut finds the beat itself. Clips you have already animated by hand are left alone.",
            },
            DocSection {
                heading: "Word by word titles",
                body: "Give a title the Word by word animation and its words pop in one after another, in the preview and the export alike.",
            },
        ],
        pro_tip: "Pulse on the beat works best on a few big moments, not the whole video.",
        shortcut: Some("Right-click a clip → Move it  ·  Ctrl+K = Punch in / Pulse / Shake"),
        target: GuideTarget::Timeline,
        buddy_tip: "Try Pulse on the beat on your intro shots: they'll bump in time with the music!",
    },
    DocTopic {
        id: "preview_helpers",
        chapter: "15",
        category: "Viewer",
        title: "YouTube Guide & Hover Previews",
        summary: "See what YouTube will cover, and try things before you commit to them.",
        sections: &[
            DocSection {
                heading: "The YouTube guide",
                body: "The ▶ YT button over the viewer shows where YouTube's red play bar, controls, video title and your channel watermark sit, and the safe area for end screens. On a 9:16 video it shows the Shorts buttons and caption instead. It is only in the editor; it never goes into the export.",
            },
            DocSection {
                heading: "Scrubbing in the Media pool",
                body: "Move the pointer across a video's tile to look through it, with the time in the corner.",
            },
            DocSection {
                heading: "Trying an effect",
                body: "Select a clip, open Effects, and rest the pointer on an effect: after a moment the viewer shows the clip with it. Move away and it goes back. Double-click or drag to keep it.",
            },
            DocSection {
                heading: "Title previews",
                body: "Hover a title in the Titles tab to watch its animation play.",
            },
        ],
        pro_tip: "Keep the YT guide on while placing titles at the bottom of the frame.",
        shortcut: None,
        target: GuideTarget::Viewer,
        buddy_tip: "Turn on ▶ YT before you place lower thirds, so the play bar never hides them!",
    },
    DocTopic {
        id: "ai_packs",
        chapter: "16",
        category: "AI",
        title: "AI Packs, Footage Search & Voice Clean-up",
        summary: "Small AI models that run on this PC: nothing you edit is uploaded.",
        sections: &[
            DocSection {
                heading: "Installing packs",
                body: "Preferences → AI packs lists each model: what it does, its size, where it comes from and its licence. Click Install to download one; nothing downloads by itself.",
            },
            DocSection {
                heading: "Footage search",
                body: "On the Library page, describe a shot (\"racing karts\", \"a dark cave\") to find it in your videos. Each video is looked at once; searches afterwards take under a second.",
            },
            DocSection {
                heading: "Voice clean-up",
                body: "Turn up Noise removal on a voice clip's Sound settings. With the Voice clean-up pack, AntonCut makes a cleaned copy in the background that takes fans, hum, keyboard and game sound out from under your voice; the slider sets how much.",
            },
            DocSection {
                heading: "Sound events and speech",
                body: "Make a Short listens for laughs, cheers and explosions to pick the liveliest part, and the voice tools never cut inside a quiet word.",
            },
        ],
        pro_tip: "Exports always use the original files and the cleaned voice; the editing copies only speed up the preview.",
        shortcut: None,
        target: GuideTarget::SoundPage,
        buddy_tip: "Fan noise on your mic? Noise removal with the Voice clean-up pack sorts it out!",
    },
];

pub(crate) struct ActiveGuide {
    pub title: &'static str,
    pub tip: &'static str,
    pub area: &'static str,
    pub step_text: &'static str,
}

pub(crate) struct State {
    pub open: bool,
    pub filter: String,
    pub selected_id: &'static str,
    pub active_guide: Option<ActiveGuide>,
    buddy_tex: Option<egui::TextureHandle>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: false,
            filter: String::new(),
            selected_id: TOPICS[0].id,
            active_guide: None,
            buddy_tex: None,
        }
    }
}

impl App {
    /// Lazily load the 256×256 low-poly 90s 3D Retro Buddy 2×2 sprite sheet.
    pub(crate) fn retro_buddy_texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        self.learn.buddy_tex.get_or_insert_with(|| {
            let raw = include_bytes!("../assets/retro_buddy_sheet.rgba");
            let img = egui::ColorImage::from_rgba_unmultiplied([256, 256], raw);
            ctx.load_texture("retro_buddy_sheet", img, egui::TextureOptions::NEAREST)
        })
    }

    /// Draw the low-poly Retro Buddy animated at a chunky 6 fps stepped frame rate!
    pub(crate) fn paint_retro_buddy(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, size: f32) {
        let t = ctx.input(|i| i.time);
        // Authentic 90s MS Agent stepped 6 fps animation!
        let frame_idx = ((t * 6.0).floor() as usize) % 4;
        let col = (frame_idx % 2) as f32 * 0.5;
        let row = (frame_idx / 2) as f32 * 0.5;
        let uv = Rect::from_min_max(Pos2::new(col, row), Pos2::new(col + 0.5, row + 0.5));
        let tex_id = self.retro_buddy_texture(ctx).id();

        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 6.0, Color32::from_rgb(18, 18, 22));
        p.rect_stroke(rect, 6.0, Stroke::new(1.0_f32, accent().linear_multiply(0.65)), StrokeKind::Inside);
        let y_off = if frame_idx == 3 { -2.0 } else { 0.0 };
        let img_rect = rect.shrink(3.0).translate(Vec2::new(0.0, y_off));
        p.image(tex_id, img_rect, uv, Color32::WHITE);
        ctx.request_repaint_after(std::time::Duration::from_millis(166));
    }

    /// Jump straight to the live editor feature for a documentation topic and summon Retro Buddy!
    pub(crate) fn launch_doc_guide(&mut self, topic: &DocTopic) {
        self.learn.open = false;
        self.viewer_fullscreen = false;
        let area = match topic.target {
            GuideTarget::MediaPool => {
                self.page = Page::Edit;
                self.show_pool = true;
                self.scripts_browsing = false;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing, self.presets.browsing, self.c.browsing) =
                    (false, false, false, false, false, false, false);
                "pool"
            }
            GuideTarget::ElementsTab => {
                self.page = Page::Edit;
                self.show_pool = true;
                self.scripts_browsing = false;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing, self.presets.browsing, self.c.browsing) =
                    (false, false, false, false, true, false, false);
                "pool"
            }
            GuideTarget::FxTab => {
                self.page = Page::Edit;
                self.show_pool = true;
                self.scripts_browsing = false;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing, self.presets.browsing, self.c.browsing) =
                    (false, false, false, true, false, false, false);
                "pool"
            }
            GuideTarget::TitlesTab => {
                self.page = Page::Edit;
                self.show_pool = true;
                self.scripts_browsing = false;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing, self.presets.browsing, self.c.browsing) =
                    (false, true, false, false, false, false, false);
                "pool"
            }
            GuideTarget::BackgroundsTab => {
                self.page = Page::Edit;
                self.show_pool = true;
                self.scripts_browsing = false;
                (self.t.browsing, self.ti.browsing, self.bg.browsing, self.fx.browsing, self.el_browsing, self.presets.browsing, self.c.browsing) =
                    (false, false, true, false, false, false, false);
                "pool"
            }
            GuideTarget::Timeline => {
                self.page = Page::Edit;
                "timeline"
            }
            GuideTarget::Viewer => {
                self.page = Page::Edit;
                "viewer"
            }
            GuideTarget::LookPage => {
                self.page = Page::Look;
                "pages"
            }
            GuideTarget::SoundPage => {
                self.page = Page::Sound;
                "pages"
            }
            GuideTarget::ExportPage => {
                self.page = Page::Ship;
                "pages"
            }
        };
        self.learn.active_guide = Some(ActiveGuide {
            title: topic.title,
            tip: topic.buddy_tip,
            area,
            step_text: topic.sections.first().map_or("", |s| s.heading),
        });
        if !self.x.settings.hide_retro_buddy {
            retrocut_playback::audio::play_retro_chime("xp_ding", self.monitor_vol);
        }
    }

    /// Render the full Document-Style Interactive Learn & Documentation Hub.
    pub(crate) fn learn_window(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.learn.open = !self.learn.open;
        }
        let mut open = self.learn.open;
        if !open {
            return;
        }
        let mut jump_to: Option<DocTopic> = None;
        let mut start_tour = false;

        egui::Window::new("📘 AntonCut Documentation & Learning Center")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(880.0, 580.0))
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                // Top search & quick-tour toolbar
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Search Manual:").strong());
                    ui.add(egui::TextEdit::singleline(&mut self.learn.filter).hint_text("Search chapters, shortcuts, green screen, presets…").desired_width(280.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("🚀 Launch Guided Tour").clicked() {
                            start_tour = true;
                        }
                        if ui.button("⌨ Keyboard Shortcuts").clicked() {
                            self.h.keys = true;
                        }
                    });
                });
                ui.separator();

                let q = self.learn.filter.trim().to_lowercase();
                let filtered: Vec<&DocTopic> = TOPICS
                    .iter()
                    .filter(|t| {
                        q.is_empty()
                            || t.title.to_lowercase().contains(&q)
                            || t.category.to_lowercase().contains(&q)
                            || t.summary.to_lowercase().contains(&q)
                            || t.sections.iter().any(|s| s.heading.to_lowercase().contains(&q) || s.body.to_lowercase().contains(&q))
                    })
                    .collect();

                ui.horizontal_top(|ui| {
                    // Left Table of Contents sidebar
                    ui.vertical(|ui| {
                        ui.set_width(235.0);
                        ui.label(RichText::new("TABLE OF CONTENTS").small().strong().color(DIM));
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical().id_salt("learn_toc").max_height(490.0).show(ui, |ui| {
                            if filtered.is_empty() {
                                ui.label(RichText::new("No matching chapters.").color(DIM));
                            }
                            for topic in &filtered {
                                let selected = self.learn.selected_id == topic.id;
                                let label = format!("{} · {}", topic.chapter, topic.category);
                                if ui.selectable_label(selected, RichText::new(label).strong()).clicked() {
                                    self.learn.selected_id = topic.id;
                                }
                                ui.label(RichText::new(format!("   {}", topic.title)).small().color(if selected { TEXT } else { DIM }));
                                ui.add_space(6.0);
                            }
                        });
                    });

                    ui.separator();

                    // Right Document Reader pane
                    let current_pos = filtered
                        .iter()
                        .position(|t| t.id == self.learn.selected_id)
                        .unwrap_or(0);
                    if let Some(&topic) = filtered.get(current_pos) {
                        ui.vertical(|ui| {
                            ui.set_min_width(ui.available_width());
                            egui::ScrollArea::vertical().id_salt("learn_doc_body").max_height(490.0).show(ui, |ui| {
                                ui.label(RichText::new(format!("CHAPTER {}  ·  {}", topic.chapter, topic.category.to_uppercase())).small().strong().color(accent()));
                                ui.add_space(2.0);
                                ui.label(RichText::new(topic.title).size(22.0).strong().color(Color32::WHITE));
                                ui.add_space(6.0);
                                ui.label(RichText::new(topic.summary).size(13.5).color(TEXT));
                                ui.add_space(12.0);

                                for sec in topic.sections {
                                    egui::Frame::new()
                                        .fill(BG2)
                                        .stroke(Stroke::new(1.0_f32, LINE))
                                        .corner_radius(6.0)
                                        .inner_margin(12.0)
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(RichText::new(sec.heading).size(14.5).strong().color(Color32::WHITE));
                                            ui.add_space(4.0);
                                            ui.label(RichText::new(sec.body).color(TEXT));
                                        });
                                    ui.add_space(8.0);
                                }

                                // Pro Tip callout
                                egui::Frame::new()
                                    .fill(Color32::from_rgb(24, 34, 48))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)))
                                    .corner_radius(6.0)
                                    .inner_margin(10.0)
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(RichText::new("💡 PRO TIP").small().strong().color(Color32::from_rgb(125, 211, 252)));
                                        ui.label(RichText::new(topic.pro_tip).color(TEXT));
                                        if let Some(sc) = topic.shortcut {
                                            ui.add_space(4.0);
                                            ui.label(RichText::new(format!("Shortcuts: {sc}")).monospace().small().color(Color32::from_rgb(186, 230, 253)));
                                        }
                                    });

                                ui.add_space(12.0);

                                // Action footer: Show me in Editor + Prev / Next Chapter
                                ui.horizontal(|ui| {
                                    let show_btn = egui::Button::new(RichText::new("👁 Show me in Editor →").strong().color(Color32::WHITE))
                                        .fill(accent().linear_multiply(0.9));
                                    if ui.add(show_btn).clicked() {
                                        jump_to = Some(*topic);
                                    }
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if current_pos + 1 < filtered.len() {
                                            if ui.button("Next Chapter →").clicked() {
                                                self.learn.selected_id = filtered[current_pos + 1].id;
                                            }
                                        }
                                        if current_pos > 0 {
                                            if ui.button("← Previous").clicked() {
                                                self.learn.selected_id = filtered[current_pos - 1].id;
                                            }
                                        }
                                    });
                                });
                            });
                        });
                    }
                });
            });

        self.learn.open = open;
        if start_tour {
            self.learn.open = false;
            self.start_tour();
            if !self.x.settings.hide_retro_buddy {
                retrocut_playback::audio::play_retro_chime("xp_ding", self.monitor_vol);
            }
        } else if let Some(topic) = jump_to {
            self.launch_doc_guide(&topic);
        }
    }

    /// Render the live spotlight + Retro Buddy speech bubble when a doc guide is active.
    pub(crate) fn active_guide_overlay(&mut self, ctx: &egui::Context) {
        let Some(guide) = self.learn.active_guide.as_ref() else {
            return;
        };
        let title = guide.title;
        let tip = guide.tip;
        let step_text = guide.step_text;
        let target = self.h.areas.get(guide.area).copied();

        if let Some(rect) = target {
            let pulse = ((ctx.input(|i| i.time) * 3.5).sin() * 0.5 + 0.5) as f32;
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("guide_hl")));
            p.rect_stroke(
                rect.expand(2.0),
                4.0,
                Stroke::new(2.5_f32, accent().linear_multiply(0.65 + 0.35 * pulse)),
                StrokeKind::Outside,
            );
        }

        let mut close_guide = false;
        let mut reopen_docs = false;
        let screen = ctx.screen_rect();
        let pos = Pos2::new(screen.right() - 20.0, screen.bottom() - 64.0);
        egui::Area::new(egui::Id::new("retro_buddy_guide"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(24, 28, 40))
                    .stroke(Stroke::new(1.5_f32, Color32::from_rgb(100, 155, 240)))
                    .corner_radius(10.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.set_max_width(370.0);
                        ui.horizontal(|ui| {
                            if !self.x.settings.hide_retro_buddy {
                                self.paint_retro_buddy(ui, ctx, 76.0);
                            }
                            ui.vertical(|ui| {
                                ui.label(RichText::new(title).strong().color(Color32::WHITE));
                                ui.add_space(3.0);
                                ui.label(RichText::new(tip).color(TEXT));
                                if !step_text.is_empty() {
                                    ui.add_space(3.0);
                                    ui.label(RichText::new(step_text).small().color(DIM));
                                }
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui.button("📘 Back to Docs").clicked() {
                                        reopen_docs = true;
                                        close_guide = true;
                                    }
                                    if ui.button("Got it!").clicked() {
                                        close_guide = true;
                                    }
                                });
                            });
                        });
                    });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close_guide = true;
        }
        if close_guide {
            self.learn.active_guide = None;
            if reopen_docs {
                self.learn.open = true;
            }
        }
    }
}
