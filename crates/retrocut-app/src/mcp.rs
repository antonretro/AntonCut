//! `retrocut --mcp`: a Model Context Protocol server on stdin/stdout, so an
//! AI assistant can build and change edits.
//!
//! It works on project files. When an AntonCut window has the project open,
//! each tool works on the window's copy (unsaved changes included) and the
//! change goes straight back into that window as one undo step; the file is
//! never written behind its back (see `instances.rs`). With no window open,
//! the project is saved after every change (once it has a file), and read
//! again first if something else changed the file. All times are in seconds.

use crate::instances::{Registry, Window, LONG};
use crate::library;
use crate::settings::Settings;
use retrocut_core::{Project, Time};
use retrocut_playback::export::{export, Encoder, ExportJob};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The AntonCut window that has the project open, and the fingerprint of
/// the copy it gave, so it can tell whether it changed in the meantime.
struct Link {
    window: Window,
    path: PathBuf,
    base: String,
    /// The project as the window gave it.
    given: Project,
}

struct Server {
    project: Project,
    path: Option<PathBuf>,
    /// Set for the length of one tool call when a window has the project.
    window: Option<Link>,
    /// The file's time when it was last read or written here.
    stamp: Option<SystemTime>,
    windows: Registry,
    /// The AI app on the other end ("claude-code", "codex-mcp-client"), from
    /// `initialize`; shown in the window's AI button.
    client: String,
    /// What the tool being run does, in words, for the window to show.
    label: String,
    /// The file the `export` tool last made, and the project as it was
    /// then, so `quality_check` knows whether that file is up to date.
    last_export: Option<(PathBuf, Project)>,
}

#[path = "mcp_more.rs"]
mod more;

/// (name, what it does, arguments as "name:type" with `?` for optional)
const TOOLS: &[(&str, &str, &[&str])] = &[
    ("drop_in_voice", "Voice drop-in: cut one long voiceover recording (media_id, already transcribed: use transcribe first) into the script's sections by finding where each # heading's first words are said, put each part on the voice row (A3) of its section a second in, and make each section as long as its voice. Headings are matched to sections by rank (\"10. X\" goes in \"#10 ...\") or name. Sections that already have a voice are left alone. One undo step.", &["media_id:number"]),
    ("fill_offline", "Fill the offline clips of a section (their files are missing) with good moments from `paths` (that game's videos in the library): each offline clip keeps its place, length, row, motion and effects; only its footage changes. Moments are picked like fill_section (no black, menus or still frames). Slow: looks at the footage.", &["section:string", "paths:strings"]),
    ("fill_section", "Fill a section (group_id from list_timeline's sections) with good moments from the videos in a media pool folder (folder: its name as the pool shows it, usually the game's folder on disk, e.g. \"Metroid Dread\"): about a shot every 3 s, quick cuts mixed with holds, picked for brightness, detail and movement (no black, menus or still frames). They go on V2 over the section, replacing what is there; one undo step. Slow: it looks at the footage (about a minute).", &["group_id:number", "folder:string"]),
    ("show_as_4_3", "For an old console game (GameCube, Wii, N64, SNES...) captured stretched to fill 16:9: crops its black border, brings the picture back to its true 4:3 shape filling the height (a copy on the row above), and turns the clip itself into the blurred, zoomed background. One undo step. Returns the copy's clip id.", &["clip_id:number"]),
    ("batch", "Run several tools in one go, in order, on one copy of the project: calls is an array of {\"tool\": name, \"args\": {...}}. In an open AntonCut window they land as ONE undo step, and if any step fails nothing is kept (the error says which step). Much quicker than one call per edit. Reads (list_timeline, project_info...) can be steps too; batch can't hold another batch.", &["calls:objects"]),
    ("new_project", "Start an empty project. Give a path to save it straight away (.acproj).", &["name?:string", "path?:string"]),
    ("open_project", "Open an .acproj or .rcproj project file.", &["path:string"]),
    ("open_resolve_project", "Open a DaVinci Resolve project (by name, or a Project.db path) as a new AntonCut project, read-only. Leave out the timeline to get the biggest one. Returns what matched and what was drawn differently or skipped. Give path to save it as .acproj.", &["project:string", "timeline?:string", "path?:string"]),
    ("list_resolve_projects", "The DaVinci Resolve projects on this PC, with their timelines when a name filter is given.", &["filter?:string"]),
    ("save_project", "Save the project. A path is needed the first time.", &["path?:string"]),
    ("project_info", "Name, file, formats, backdrop, imported media (with ids) and timeline length.", &[]),
    ("list_recent", "Recently opened projects, newest first.", &[]),
    ("link_library_folder", "Link an existing local folder for media search. Files stay in place.", &["path:string"]),
    ("search_library", "Footage in the linked library folders, newest first. Query matches folder and file names.", &["query?:string", "limit?:number"]),
    ("index_footage", "Let footage search look at the library videos whose folder or file name contains `filter` (all when left out), so find_shots can search them. About 7 s per new video; videos already looked at are skipped. `folder` looks in that folder instead of the linked ones. Returns how many are ready.", &["filter?:string", "folder?:string"]),
    ("find_shots", "Find moments in library videos by describing what is on screen (\"racing karts\", \"a dark cave\", \"a boss fight\", \"a menu screen\"), best first: path, seconds, score (0.2 weak, 0.3 strong). Only videos already looked at by index_footage; `filter` narrows by folder or file name, `folder` looks in that folder instead of the linked ones. Runs on this PC.", &["query:string", "filter?:string", "folder?:string", "limit?:number"]),
    ("import_media", "Import video, audio or image files into the project. Returns their media ids.", &["paths:array"]),
    ("list_timeline", "Every clip on the timeline with its id, position and source range.", &[]),
    ("add_avatar", "Add a built-in avatar at timeline time at. x/y are fractional frame coordinates and scale is relative to frame height. speech accepts consecutive start/end pairs in seconds relative to the avatar, so different characters can respond to different lines in a shared transcript. Eyes: Friendly, Relaxed, Creepy Stare. Expression: smile or neutral.", &["look:string", "at:number", "duration?:number", "x?:number", "y?:number", "scale?:number", "eyes?:string", "expression?:string", "flip?:boolean", "speak?:boolean", "speech?:numbers"]),
    ("append_clip", "Add media to the main storyline. At the end, or at `index`. Optional source range.", &["media_id:number", "index?:number", "source_in?:number", "duration?:number"]),
    ("connect_clip", "Attach media at a timeline time: video above the storyline (b-roll), audio below (music, voiceover). lane sets the track row (1 = V2, 2 = V3..., -1 = A2, -2 = A3...). linked=true locks it to the clip's picture: it is trimmed and split with it (for voice recorded with the clip).", &["media_id:number", "at:number", "source_in?:number", "duration?:number", "lane?:number", "linked?:boolean"]),
    ("list_transition_kinds", "Every transition look, by id and name, grouped (dissolves, pushes and slides, wipes, shapes, blinds, zooms).", &[]),
    ("add_transition", "Put a transition on a cut: the cut after `after_clip_id`, or the cut nearest time `at`. kind defaults to \"fade\" (cross dissolve), duration to 1 s. It is centred on the cut; the timeline keeps its length. audio=false leaves the sound as a hard cut.", &["after_clip_id?:number", "at?:number", "kind?:string", "duration?:number", "audio?:boolean"]),
    ("remove_transition", "Remove a transition (ids are in list_timeline).", &["transition_id:number"]),
    ("list_title_presets", "Ready-made title looks (basic, big, lower third, Top 10 number, boxed, chapter card, subscribe, retro pixel, typewriter) and the fonts installed for titles.", &[]),
    ("add_title", "Add a title at timeline time `at` (it rides along with the clip there). preset is one of list_title_presets; text uses \\n for a smaller second line. lane is the title layer row (1 = T1, 2 = T2...; default packs automatically). badge sets the card's left badge text (e.g. \"#10\", \"HM\").", &["text:string", "at:number", "duration?:number", "preset?:string", "lane?:number", "badge?:string", "card?:boolean", "badge_colour?:string", "card_colour?:string", "sub_colour?:string"]),
    ("edit_title", "Change a title. place: top-left, top, top-right, left, center, right, bottom-left, bottom, bottom-right. animation: none, fade, pop, slide up, slide left, typewriter. colour, outline, badge_colour, card_colour and sub_colour are #RRGGBB. size is a % of the frame's shorter side. lane moves it to title layer T1, T2... (1, 2...). card=true turns on rounded lower-third card styling; badge sets its left badge text. gradient=true fills the letters top to bottom from gradient_top to gradient_bottom (#RRGGBB; default the text colour to a darker shade of it), false goes back to one colour.", &["title_id:number", "text?:string", "preset?:string", "font?:string", "size?:number", "colour?:string", "outline?:string", "gradient?:boolean", "gradient_top?:string", "gradient_bottom?:string", "boxed?:boolean", "card?:boolean", "badge?:string", "badge_colour?:string", "card_colour?:string", "sub_colour?:string", "place?:string", "x?:number", "y?:number", "anchor?:number", "shadow?:boolean", "animation?:string", "anim_secs?:number", "impact?:string", "impact_travel?:number", "impact_secs?:number", "impact_bounce?:number", "duration?:number", "at?:number", "lane?:number"]),
    ("remove_title", "Delete a title.", &["title_id:number"]),
    ("set_look", "Colour grade and retro look of one or more video clips (storyline or connected); the viewer and export both show it. Only the values given change. Pass clip_id, clip_ids (array), or all=true. look: a quick colour look (Warm, Cool, Punchy, Faded, Teal & orange, Night); retro: CRT TV, Game Boy, Arcade, VHS tape, Old film, Black & white, or none. exposure in stops (-2..2); contrast, saturation, temperature, tint -1..1; shadows/midtones/highlights are colour-wheel points [x, y] inside the unit circle (angle 0 = red, 120 = green, 240 = blue); lut: a .cube file (empty string removes it); palette: full, mono, sepia, gameboy, 8bit; pixel_rows 0 (off) or 60..480; scanlines, vignette, grain 0..1. curve_master / curve_red / curve_green / curve_blue: points \"x/y x/y ...\" from 0 to 1 (\"\" = straight). range: reds, yellows, greens, cyans, blues or magentas, changed by range_hue (-180..180 degrees), range_saturation and range_lightness (-1..1). mask: oval, box or none, limiting the colour part to a shape; mask_center [x, y] and mask_size [half width, half height] as shares of the picture, mask_feather 0..1, mask_invert grades the outside. reset=true clears the look first. all=true does it to every video clip.", &["clip_id?:number", "clip_ids?:numbers", "all?:boolean", "reset?:boolean", "look?:string", "retro?:string", "exposure?:number", "contrast?:number", "saturation?:number", "temperature?:number", "tint?:number", "shadows?:numbers", "midtones?:numbers", "highlights?:numbers", "curve_master?:string", "curve_red?:string", "curve_green?:string", "curve_blue?:string", "range?:string", "range_hue?:number", "range_saturation?:number", "range_lightness?:number", "mask?:string", "mask_center?:numbers", "mask_size?:numbers", "mask_feather?:number", "mask_invert?:boolean", "lut?:string", "palette?:string", "pixel_rows?:number", "scanlines?:number", "vignette?:number", "grain?:number"]),
    ("list_effects", "Every effect (the FX tab), by id and name, grouped (blur & sharpen, retro, colour, distort, glitch, clean-up), with what it does.", &[]),
    ("add_effect", "Add an effect to the end of one or more video clips' effect lists (storyline or connected). Pass clip_id or clip_ids (array). effect is an id or name from list_effects, e.g. crt, glitch, blur, \"Soft glow\". amount 0..1 (how strong; each effect has its own usual strength). The viewer and export both show it; effects run in list order after the look.", &["clip_id?:number", "clip_ids?:numbers", "effect:string", "amount?:number"]),
    ("auto_frame", "Auto-frame top-down footage: finds the lit phone / 3DS screen in each clip's source range (sampled at 4 fps), smooths its path heavily and writes slow eased position keyframes (about one per 1.2 s) so the device stays near the middle but the shot still looks hand-held. Never shows the picture's edges: a clip at scale 1 is zoomed to 1.15 for room. Replaces the clip's existing keyframes (other motion properties are kept). strength 0..1 (default 0.6) is how far it follows. size: keep (default), small, medium or large zooms so the device fills about 45%, 56% or 66% of the frame height, and on 9:16 never wider than 70% so it stays clear of the Shorts/Reels/TikTok buttons. Undo-able. Pass clip_id or clip_ids.", &["clip_id?:number", "clip_ids?:numbers", "strength?:number", "size?:string"]),
    ("match_tone", "Match the colour of several clips: measures each clip's desk/background colour (ignoring very bright pixels such as a lit white phone screen, which turn the phone's auto white balance orange) and sets each clip's look exposure, temperature and tint so they match reference_clip_id (default: the first of clip_ids). The reference clip is left as it is. Per clip, not keyframed.", &["clip_ids:numbers", "reference_clip_id?:number"]),
    ("stabilize_clip", "Stabilize a real video clip by making a new source copy and replacing only that clip. Original remains available through Undo. Two-pass analysis by default; quick uses single-pass deshake. smoothing 1..120 frames, shakiness 1..10, accuracy 1..15, auto_zoom hides moving edges. Can take several minutes; preview and export both use the result.", &["clip_id:number", "smoothing?:number", "shakiness?:number", "accuracy?:number", "auto_zoom?:boolean", "quick?:boolean"]),
    ("edit_effect", "Change an effect by name or index. amount 0..1, on toggles it. key_at adds/updates a clip-local strength keyframe; ease: linear, ease in, ease out, ease in out, hold, or bezier [x1,y1,x2,y2]. remove_key_at deletes a nearby key; clear_keys freezes the strength. Keyframes use a wet/dry blend. Special compositing and timing effects cannot be keyframed.", &["clip_id:number", "effect?:string", "index?:number", "amount?:number", "on?:boolean", "key_at?:number", "ease?:string", "bezier?:numbers", "remove_key_at?:number", "clear_keys?:boolean"]),
    ("remove_effect", "Remove an effect from a video clip (by effect id/name, index, or all=true to clear all effects on that clip).", &["clip_id:number", "effect?:string", "index?:number", "all?:boolean"]),
    ("set_sound", "One or more clips' sound (storyline or connected): pass clip_id, clip_ids (array), or all=true. volume_db (-60..12), mute, fade_in / fade_out in seconds, denoise 0..1 (background noise removal), voice (clean up a voice: cuts rumble, evens out levels), bass / treble in dB (-12..12), duck (dip this clip, e.g. music, while other sound plays). Only the values given change; reset=true clears it first. all=true does it to every clip with sound. The preview and the export use the same mixer.", &["clip_id?:number", "clip_ids?:numbers", "all?:boolean", "reset?:boolean", "volume_db?:number", "mute?:boolean", "fade_in?:number", "fade_out?:number", "denoise?:number", "voice?:boolean", "bass?:number", "treble?:number", "duck?:boolean"]),
    ("set_mix", "The mixer. track is a lane (0 = main audio, -1 = voice (A2), -2 = music (A3), -3 ..., 1 ... = overlay sound) with track_db (-60..12), track_mute and track_solo, and the track's own EQ and compressor (on every clip in it): track_fx preset (Flat, Voice, Music under voice, Game sound) and/or track_low / track_mid / track_high in dB (-12..12; 120 Hz shelf, 1 kHz bell, 6 kHz shelf) and track_comp 0 (off)..1 (strong). master_db (-30..12); duck_db: how far ducked clips dip (3..30); loudness: off, web (-14 LUFS, YouTube), podcast (-16), tv (-23) - the export is brought to it. measure=true measures the mix now and reports LUFS and true peak.", &["track?:number", "track_db?:number", "track_mute?:boolean", "track_solo?:boolean", "track_fx?:string", "track_low?:number", "track_mid?:number", "track_high?:number", "track_comp?:number", "master_db?:number", "duck_db?:number", "loudness?:string", "measure?:boolean"]),
    ("track_point", "Motion tracking: follow one point of a video clip from `from` (seconds from the clip's start) to the clip's end, then make something move with it as keyframes. x / y: the point, as shares of the clip's own picture (0..1 from the left / top); pick a sharp detail (a corner, a letter), not a plain area. follow: \"new_title\" (a title placed at the point), \"title:<id>\" or \"clip:<id>\" (an overlay clip). One undo step. Returns how long it was followed and how many frames were lost.", &["clip_id:number", "from:number", "x:number", "y:number", "follow:string"]),
    ("sync_by_sound", "Multicam: line clips up by their sound. clip_ids[0] stays where it is (usually the main track clip); the others (overlay clips: a face cam, a second recording, an external mic) slide so their sound matches it. Searches 5 minutes either way of where each sits. One undo step. Returns how far each moved and how sure the match is (0..1).", &["clip_ids:numbers"]),
    ("switch_angle", "Multicam: from `at` (seconds on the timeline) show angle `angle`: 1 = the main track, 2 = the lowest overlay video clip on screen there, 3 the next ... (hold opacity keyframes on the overlay angles, nothing is cut).", &["at:number", "angle:number"]),
    ("split_screen", "Split screen: several pieces of gameplay on screen at once, each filling its part. The pieces are the main track clip (clip_id, or the main clip under it) and the video clips stacked above it on overlay rows, lowest first; missing pieces are copies of the main clip from later in its footage (new overlay rows, sound muted). layout: 2 (side by side), 2v (stacked), 3 (columns), 1+2 (one big, two small), 4 (2x2). gap: thin black lines between them (default true). One undo step.", &["clip_id:number", "layout:string", "gap?:boolean"]),
    ("hear_moments", "Listen to a video or sound file for big moments: laughing, cheering, shouting, screaming, applause, a crowd, an explosion, a crash (Google's YAMNet, on this PC). Returns the clearest moments (seconds into the file, what, how sure 0..1) and how much of it is talk. For picking highlights and Shorts. from/to in seconds narrow it (to 0 = the end).", &["path:string", "from?:number", "to?:number"]),
    ("music_beats", "The tempo, beats and bars of a sound clip (a song), on the timeline: bpm, beat times in seconds, and the times bars start. For cutting on the beat.", &["clip_id:number"]),
    ("cut_to_beat", "Cut to the beat: move the cuts between these main track clips (in order; the last one's end stays) onto the nearest beat of the music, within half a beat, keeping each clip at least 0.4 s. music_clip_id: the song (default: the sound-only clip under them). Later clips move with it. One undo step.", &["clip_ids:numbers", "music_clip_id?:number"]),
    ("ease_keyframes", "The Ease button: give every keyframe (picture motion and effects) on these clips the Smooth ease, a soft start and a soft landing towards the next keyframe. One undo step.", &["clip_ids:numbers"]),
    ("set_motion", "Move, size, turn, fade or crop a video clip, and animate it with keyframes. A clip with motion is drawn over what is below it, so a connected clip with motion is picture-in-picture. preset: Top left, Top right, Bottom left, Bottom right, Ken Burns zoom, Slide in from left, Pop in, Fade in, Spin in, Reset. x / y: centre from the middle of the frame as a share of it (-0.5 = left / top edge); scale 1 = fit the frame; stretch makes the height that many times the width's scale (e.g. 1.333 with scale 0.75 turns a picture squashed to 16:9 back into 4:3); rotation in degrees clockwise; opacity 0..1; crop [left, top, right, bottom] shares. With key_at (seconds from the clip's start) the values go into a keyframe there (ease: linear, ease in, ease out, ease in & out, hold, or bezier [x1, y1, x2, y2] - how it moves on to the next keyframe); without, into the keyframe at the start if animated, else the still picture. remove_key_at deletes a keyframe; clear_keys removes them all.", &["clip_id:number", "preset?:string", "x?:number", "y?:number", "scale?:number", "stretch?:number", "rotation?:number", "opacity?:number", "crop?:numbers", "key_at?:number", "ease?:string", "bezier?:numbers", "remove_key_at?:number", "clear_keys?:boolean"]),
    ("link_clip", "Link or unlink a connected clip to its clip's picture.", &["clip_id:number", "linked?:boolean"]),
    ("bring_section", "Bring a section in from another project (e.g. last year's Top 10 imported from Resolve): the clips, cuts, motion, looks, effects and music it has from `from` to `to` seconds replace the footage of section `section` here (a section name or group id). The section's titles stay; voice recordings in the old part are left out. A section that is one main-track clip takes the old part's length. One undo step.", &["from_project:string", "from:number", "to:number", "section:string"]),
    ("group_clips", "Group storyline clips into a named section (Intro, #3, Outro). Sections stay open and can be moved as one.", &["clip_ids:numbers", "name?:string"]),
    ("build_top10", "Build the Top 10 template at the end of the storyline: one section per # heading of the project script (\"# 10. Metroid Dread\", \"# Intro\"), each with a footage slot clip, a number card title for ranked entries and a chapter marker. With no headings, a 10-entry script is written first. Record or place each section's voiceover inside it (sound rows), lay footage over the slot, then call fit_sections_to_voice.", &[]),
    ("missing_from_recording", "Compare the script with what was said in the captioned recordings on the timeline (transcribe first). Returns, per # section, the sentences not found yet (missing) and the ones said badly, with words dropped or changed in every take (redo, with the missed words). Sections may be recorded in any order.", &[]),
    ("fit_sections_to_voice", "Make every section as long as the voice (sound-row clips) starting inside it, plus a short tail, by moving the end of its last clip. Later sections move; nothing is cut. Sections with no voice are left alone.", &["tail?:number"]),
    ("rename_group", "Rename a section.", &["group_id:number", "name:string"]),
    ("move_group", "Move a whole section so it starts at storyline position `index` (counted without the section's own clips).", &["group_id:number", "index:number"]),
    ("ungroup", "Remove a section label. Its clips stay.", &["group_id:number"]),
    ("delete_group", "Delete a section and every clip in it. Later clips close up.", &["group_id:number"]),
    ("split_at", "Cut the storyline clip at a timeline time.", &["time:number"]),
    ("trim_clip", "Trim a storyline or connected clip. start_delta > 0 cuts from the front; end_delta < 0 cuts from the end. Storyline clips ripple later clips; connected clips trim in place. A voice clip whose new end would cut off a word (the soft S, F or X) is lengthened to where the sound stops, if its row has room; exact=true cuts exactly where asked.", &["clip_id:number", "start_delta?:number", "end_delta?:number", "exact?:boolean"]),
    ("delete_clip", "Delete one or more clips (pass clip_id or clip_ids array). Later storyline clips close the space.", &["clip_id?:number", "clip_ids?:numbers"]),
    ("move_clip", "Move a storyline clip to a new position (0 = first), or move a connected clip to timeline time `at` and/or track `lane` (1 = V2, 2 = V3..., -1 = A2...).", &["clip_id:number", "index?:number", "at?:number", "lane?:number"]),
    ("set_format", "Switch the output format by name, e.g. \"Shorts 9:16\".", &["name:string"]),
    ("set_backdrop", "What shows behind footage that doesn't fill the frame: a picture (path), or kind \"anton-retro\" (the moving pattern) or \"blurred-clip\" (the clip itself, blurred). Leave both out to clear it.", &["path?:string", "kind?:string"]),
    ("add_background", "Add a built-in background to the end of the storyline (or above the storyline at time `at`). kind: anton-retro (the moving antonretro.com pattern; size 400-3000, default 1200), one of the abstract moving looks aurora (warm flowing gradient), glass (teal and blue flowing gradient), orbs (glowing balls on dark), ribbons (neon wave bands), prism (turning wireframe shape) or dotwave (rolling field of dots), which fit any format and repeat seamlessly every 24 s, or black, white, red (Anton Retro red), or colour with colour=#RRGGBB. duration defaults to 10 s and can be anything. Returns the clip id and media id.", &["kind:string", "colour?:string", "size?:number", "duration?:number", "at?:number"]),
    ("list_scripts", "The Scripts tab: built-in one-click scripts (Intro fade, Outro fade, Short infinite loop, Music under voice ...) and the user's own, with what each does.", &[]),
    ("run_script", "Run a script from list_scripts on the whole project, by id or name, e.g. intro_fade (0.5 s black, picture fades in, music at 0.25 s, voice at 0.5 s). impact_entrance works on title_ids, or the titles showing at time `at`. One undo step.", &["name:string", "title_ids?:numbers", "clip_ids?:numbers", "at?:number"]),
    ("save_script", "Save a new script for the Scripts tab. steps: a list of {\"script\": id} or {\"tool\": name, \"args\": {...}} using these tools; avoid ids that differ between projects. Ask the user before saving.", &["name:string", "about?:string", "steps:array"]),
    ("set_frame_rate", "Set the timeline frame rate: 23.976, 24, 25, 29.97, 30, 50, 59.94 or 60.", &["fps:number"]),
    ("relink_missing", "Search this PC for footage that was moved and link it back. Only files whose length and size match are linked. Looks next to the project, in the library folders, where the files used to be and in the user's folders; everywhere=true searches every drive too, which can take minutes.", &["everywhere?:boolean"]),
    ("transcribe", "Make word-timed captions for a recording (runs on this PC; a 20-minute voice takes about a minute on a graphics card). media_id (one recording) or media_ids (several): just those. With neither: only the voice clips on the timeline (clips marked as voice, or voice recordings by name), never game footage or music unless all=true. Files already done are skipped unless again=true. The open AntonCut window shows how far it is.", &["media_id?:number", "media_ids?:array", "all?:boolean", "again?:boolean"]),
    ("voice_off_main_track", "Move voice (sound-only clips) off the main track onto a sound row: each such main-track clip becomes a black placeholder of the same length (so the video above it and everything after stays exactly where it is) and its sound goes on `lane` (default -1 = A2, Voice) at the same time, with its volume and fades. clip_ids: just these; default every sound-only main-track clip. One undo step.", &["clip_ids?:array", "lane?:number"]),
    ("gaps", "Do the clips touch? For every row above or below the main track, lists where two clips almost meet but don't: a gap or an overlap under `max` seconds (default 0.5), as row, time and size. Empty means every clip on every row either touches the next one exactly or has a real gap.", &["max?:number"]),
    ("close_tiny_gaps", "Close every gap under `max` seconds (default 0.5) between clips on each row by sliding the later clip back to meet the earlier one. Bigger gaps stay. One undo step.", &["max?:number"]),
    ("tighten", "Tighten & close up, as in the timeline menu: takes the silence at the ends of the voice clips and the gaps between them out of the whole video, keeping `pad` seconds (default 0.15) of room around the sound. The gameplay and graphics above move up with the voice so everything stays lined up; sound effects (short clips on other sound rows) move with the moment they sat on; a music bed stays whole and just ends with its section. clip_ids: just these voice clips; default every clip on the voice rows (rows holding a transcribed recording, else A2). One undo step.", &["clip_ids?:array", "pad?:number"]),
    ("set_track", "Name a timeline row (track: its short name, V1, V2, A1, A2, A3, ...) or clear the name (name \"\" brings back the usual one), and optionally lock or hide it.", &["track:string", "name?:string", "locked?:boolean", "hidden?:boolean"]),
    ("recording_words", "Read one transcribed recording (media_id) as phrases split at pauses: each with start and end in seconds OF THE RECORDING and its text. from/to limit it to part of the recording. Use this (not list_timeline or list_captions) to pick takes: decide by meaning which phrases to keep, the LAST full version of each line, rewordings included, then call voice_from_takes.", &["media_id:number", "from?:number", "to?:number"]),
    ("voice_from_takes", "The AI take picker: lay out the kept takes of a recording (media_id) on the timeline. sections: array of {clip_id: the section's storyline clip (list_timeline or project_info), takes: [{from, to, join?}]} with from/to in seconds of the recording (from recording_words) and join=true when a take carries on the sentence before it. Each section's voice starts lead_in seconds (default 1) into its section on its own voice row (lane, default -2), cuts land in the quietest spot near the word edges (never inside a word), gaps are 0.5 s between sentences and 0.15 s inside one, and a section shorter than its voice is lengthened to fit. Replaces any clips of that recording already in those sections on that row. One undo step in the open window.", &["media_id:number", "sections:array", "lane?:number"]),
    ("list_captions", "The caption lines as they will show, with times. They follow the edit automatically.", &[]),
    ("set_captions", "Show or hide captions on the video and pick the style: outline, box or rounded. gradient turns on a top-to-bottom gradient fill (gradient_top and gradient_bottom are hex colours like #FFF078). exit is how a caption leaves when nothing follows it straight away: cut (default), fade, pop or drop.", &["show?:boolean", "style?:string", "gradient?:boolean", "gradient_top?:string", "gradient_bottom?:string", "exit?:string"]),
    ("edit_caption", "Fix the words of one caption line (index from list_captions).", &["index:number", "text:string"]),
    ("send_to_resolve", "Make a folder for DaVinci Resolve inside `folder`: the timeline as FCPXML (Resolve: File > Import > Timeline) with every row of clips, zoom/position/rotation/crop/opacity keyframes, volume and fades, speed, transitions and markers; every title rendered as a see-through ProRes 4444 clip on the top row; the captions as .srt; and a READ ME listing what Resolve can't take (effects, looks). Returns the folder.", &["folder:string"]),
    ("export_subtitles", "Save the captions as a .srt or .vtt subtitle file (42 letters a line, 2 lines).", &["path:string"]),
    ("get_script", "Read the project's script text from the Script tab.", &[]),
    ("three_ds_layout", "Show a two-screen 3DS recording (both screens stacked, 400x480, or side by side, 720x240, any size) in a layout: stacked (top over bottom, as big as fits), top (top screen only, zoomed) or side (top left, bottom right, same height). When the bottom screen needs a place of its own it is a copy of the clip (same moment, sound off) on the row above; choosing again replaces it. One undo step.", &["clip_id:number", "layout:string"]),
    ("sponsors", "The saved sponsors (name, read, logo, link, description line, lower third), saved once and put into any video with add_sponsor_block.", &[]),
    ("save_sponsor", "Save a sponsor for every video (replaces one with the same name; fields left out are kept): name, read (what is said; it goes into the script), logo (picture path), link, line (for the description), lower (the lower third's words; default the name over the link).", &["name:string", "read?:string", "logo?:string", "link?:string", "line?:string", "lower?:string"]),
    ("add_sponsor_block", "Put a saved sponsor into this video as its own section \"Sponsor: Name\" at the section edge nearest `at` (seconds): a placeholder as long as the read, a chapter marker, the logo in the top right corner and the lower third. What comes after moves later; nothing is cut. Its read goes into the script before the next section's heading, its link and line into the upload text if empty.", &["name:string", "at:number"]),
    ("three_shorts", "3 Shorts from this video: picks strong moments of the finished video (a list video's top-ranked sections first, else its sections or stretches with the most talk; intro, outro, sponsor and honourable mentions left out), each 15 to 58 s ending in a pause, and saves each as a 9:16 draft project (footage centred over its blurred copy, captions on) in a Shorts folder beside the project. Nothing is exported. count defaults to 3. Returns the picks and files.", &["count?:number"]),
    ("upload_text", "The YouTube upload text made from the project: title, description draft (summary, sponsor line with link, chapters), chapters (one per section in order, 0:00 first, M:SS, each 10 s or longer) and tags (under 500 characters). Give any of title, summary, sponsor_line, sponsor_link, tags (extra, comma separated) to change what is kept in the project first.", &["title?:string", "summary?:string", "sponsor_line?:string", "sponsor_link?:string", "tags?:string"]),
    ("thumbnail", "Make the YouTube thumbnail as a 1280x720 PNG: the video's frame at `time` (seconds; default the one kept in the project, else 0), big outlined `text` (1 to 3 words; a word a line when long, \n for your own lines), an optional second picture `image` (a PNG path; it goes on the other side). side: left, centre or right; colour: white, yellow, red or green; font: Gilroy Black, Arial Black or Impact; titles: keep the video's own titles. What is given is kept in the project for the Thumbnail window. Returns the picture.", &["path:string", "text?:string", "time?:number", "image?:string", "side?:string", "colour?:string", "font?:string", "caps?:boolean", "titles?:boolean"]),
    ("plan", "The Plan calendar (Plan > Calendar): every video and Short with its release date (YYYY-MM-DD), hours, steps (done or not), stage and id, in date order. Use it to say what to make next.", &[]),
    ("plan_add", "Put a video or Short on the Plan calendar. date is YYYY-MM-DD. steps (list of strings) default to the usual ones for a video or Short; hours to 6 for a video, 0.5 for a Short. Returns its id.", &["title:string", "date:string", "short?:boolean", "hours?:number", "notes?:string", "steps?:array"]),
    ("plan_update", "Change something on the Plan calendar by id: date, title, hours, notes, steps (replaces them), tick (step number from 0, toggles it), published=true (it's out), remove=true (take it off the calendar; the idea stays on the Ideas board), thumb (path of its thumbnail picture), project (path of its .acproj, for the Go buttons).", &["id:number", "date?:string", "title?:string", "hours?:number", "notes?:string", "steps?:array", "tick?:number", "published?:boolean", "remove?:boolean", "thumb?:string", "project?:string", "seconds?:number"]),
    ("set_script", "Replace the project's script text in the Script tab (markdown headings `#` and `[notes]` are supported).", &["text:string"]),
    ("render_frame", "Render the finished frame at a time (`time` in seconds, or exact `frame` number) to a PNG and return it, to check an edit by eye. full=true renders at native project resolution instead of half size.", &["time?:number", "frame?:number", "path?:string", "full?:boolean"]),
    ("viewer_control", "Inspect or control the open AntonCut window: read its active project, playhead time/frame, selected clips/title, and preview quality, or seek to `time` (seconds) or exact `frame`, toggle `play` (true/false), switch preview `quality` (\"fast\", \"high\" / \"720p\", \"full\" / \"1080p\"), or trigger `undo` / `redo`. second_screen=true opens the viewer in a window of its own for another monitor (false closes it).", &["time?:number", "frame?:number", "play?:boolean", "quality?:string", "undo?:boolean", "redo?:boolean", "second_screen?:boolean"]),
    ("add_marker", "Add a timeline marker / chapter at `at` seconds (or `frame`). color is 0..5. Returns the marker id and YouTube chapter list.", &["at?:number", "frame?:number", "name:string", "color?:number"]),
    ("remove_marker", "Remove a timeline marker by `marker_id`, or `all=true` to clear all markers.", &["marker_id?:number", "all?:boolean"]),
    ("export_chapters", "Return the timeline's markers formatted as YouTube chapter timestamps (`0:00 Intro`).", &[]),
    ("create_graphic", "Generate a custom transparent PNG graphic/banner (or run a custom Pillow/Python drawing `script` that writes to `OUT_PATH`), import it into the project, and optionally place it as an overlay at timeline time `at` with an entrance animation (`preset`: \"Slide in from left\", \"Pop in\", \"Fade in\", \"Top left\", \"Bottom left\", etc.). Built-in styles (`style`): \"metacritic\" (Critics badge + Players badge + title + subtitle), \"switch_banner\" (Nintendo Switch red/white lower third with rank badge), \"pill_banner\" (glass pill banner with accent stripe). Or pass `script` (Python/Pillow code using `OUT_PATH`, `WIDTH`, `HEIGHT`) so Claude/ChatGPT can design any custom graphic from scratch!", &["name?:string", "style?:string", "title?:string", "subtitle?:string", "rank?:string", "critics?:string", "players?:string", "accent?:string", "script?:string", "at?:number", "duration?:number", "lane?:number", "preset?:string", "x?:number", "y?:number", "scale?:number"]),
    ("export_for_phones", "Export for YouTube Shorts, TikTok and Instagram Reels: one clean 1080x1920 video (captions burned in and lifted clear of the apps' buttons, sound at -14 LUFS, no watermark) saved as \"<project> - Shorts.mp4\", \" - TikTok.mp4\" and \" - Reels.mp4\" in `folder` (default: beside the project). The project itself is not changed.", &["folder?:string"]),
    ("export", "Render the timeline to an .mp4 in the active format. encoder: the fastest this PC has by default (the graphics card's), or \"x264\" for the processor's.", &["path:string", "encoder?:string"]),
    ("quality_check", "Check the whole video for problems: use it when asked for a quality check, a review, or before shipping. Returns JSON: a summary line, counts by severity, and a problem list. Each problem has its time (seconds and m:ss), a stable kind, severity (serious / warning / info), one plain sentence, and where possible a fix with the exact tool call (tool + arguments) that applies it. Edit checks (always): media offline, things past the end, stretches with no voice longer than voice_gap_secs (default 3, from the transcript), long talking with no pause, sections much shorter or longer than the rest, sections missing the transition or title card most other sections have, no intro, no end screen, empty titles, text off the edge, outside the safe area or (9:16) under the Shorts/TikTok buttons, speech with no caption, voice clips that end while a word is still sounding (a cut-off S, F or X), clips above +6 dB, no loudness target. render=true also checks the finished video (black or frozen picture, silence, loudness and true peak, length and frame count): it exports to export_path first when given, else checks the file the export tool last made if the edit hasn't changed since, else renders a temporary file. Also returns every title's and caption line's text with its time, so you can check spelling yourself (fix with edit_title / edit_caption). Show the user the problems and ask before applying any fix; info items are often fine on purpose.", &["render?:boolean", "export_path?:string", "voice_gap_secs?:number"]),
    ("get_clip", "Everything about one clip (storyline or connected): its media, start/end/source range, track, section, linked clips, transitions and titles on it, and its full look (grade), sound, motion with keyframes and effects. clip_id from list_timeline.", &["clip_id:number"]),
    ("undo", "Undo the last step(s) in the open AntonCut window (the same as Ctrl+Z; an AI edit is one step). steps defaults to 1. Needs the project on screen in a window.", &["steps?:number"]),
    ("redo", "Redo step(s) that were undone in the open AntonCut window (Ctrl+Y). steps defaults to 1.", &["steps?:number"]),
    ("undo_history", "The open window's undo history: every step's name in order, how many are done now, and what Undo / Redo would do next.", &[]),
    ("undo_to", "Jump the open window's history so exactly `done` steps are done (undo_history shows the numbers): undoes or redoes as needed.", &["done:number"]),
    ("duplicate_clips", "Copy clips (clip_ids from list_timeline, any row) and paste them with the earliest at timeline time `at` (default: where they were). They go on free rows, so nothing under them is moved, trimmed or deleted. Returns the new clip ids. Effects, look, sound and motion come along.", &["clip_ids:numbers", "at?:number"]),
    ("ripple_delete_range", "Take the stretch from..to (seconds) out of the video and close the gap, across as many storyline clips as it covers: picture rows and voice lose that stretch too, a music bed (ducking sound) stays whole unless keep_music=false. One undo step.", &["from:number", "to:number", "keep_music?:boolean"]),
    ("razor", "Cut at many timeline times in one go (the razor). Without clip_id, every storyline clip at each time is cut; with a connected clip_id only that clip is cut (the later pieces keep being cut). Times on a clip's edge or over nothing are skipped and listed.", &["times:numbers", "clip_id?:number"]),
    ("copy_attributes", "Copy Look, Motion, Sound and/or FX from one clip onto other clips (Copy / Paste Attributes). what: any of look, motion, sound, effects (default all). Only those parts change.", &["from_clip_id:number", "to_clip_ids:numbers", "what?:array"]),
    ("slip_clip", "Slip: show an earlier or later part of the file in a clip without moving or resizing it. delta in seconds (negative = earlier). Storyline or connected clip.", &["clip_id:number", "delta:number"]),
    ("rename_clip", "Rename a clip on the timeline (not its media file).", &["clip_id:number", "name:string"]),
    ("make_compound", "Collapse a run of storyline clips into a compound clip (every clip between the first and last given). Opens like a section.", &["clip_ids:numbers", "name?:string"]),
    ("list_tracks", "Every row in use: V1, V2.., BG rows, A1, A2.., title rows, with its name, locked/hidden, clip count, and mixer volume/mute/solo. Use set_track and set_mix to change them.", &[]),
    ("list_markers", "Timeline markers with id, time, name and colour, in time order.", &[]),
    ("edit_marker", "Change a marker (marker_id from list_markers): name, at (seconds) and/or color 0..5.", &["marker_id:number", "name?:string", "at?:number", "color?:number"]),
    ("get_title", "One title in full: text, timing, row and its whole look (font, size, colours, outline, card, badge, animation, impact). title_id from list_timeline.", &["title_id:number"]),
    ("get_captions_style", "The caption settings in full as stored: shown, style, animation, size, position, shadow, custom look, rules.", &[]),
    ("rename_project", "Give the project a new name.", &["name:string"]),
    ("add_format", "Add an output format (name, width, height; same frame rate as the project) and optionally switch to it (use=true).", &["name:string", "width:number", "height:number", "use?:boolean"]),
    ("set_export_end", "Set the export end line at `at` seconds (clips past it stay on the timeline but are not exported), or clear=true to remove it.", &["at?:number", "clear?:boolean"]),
    ("list_export_presets", "What the export can do: every format (size, fps), the encoders on this PC (and the default), loudness targets, and the Shorts/Reels/TikTok preset. Use with set_format, set_mix and export.", &[]),
    ("rename_media", "Rename a file in the media pool (the project's name for it, not the file on disk).", &["media_id:number", "name:string"]),
    ("remove_media", "Take imported media out of the project (the file on disk is never touched). media_id, or unused=true for every file no clip uses. Media still on the timeline is refused.", &["media_id?:number", "unused?:boolean"]),
    ("relink_media", "Point one media item at another file (moved or renamed footage). The clips keep their place. Reports if the length differs.", &["media_id:number", "path:string"]),
    ("move_media_to_folder", "Put media pool items into a pool folder by name (folder \"\" returns them to their automatic folder).", &["media_ids:numbers", "folder:string"]),
];

pub fn run() {
    retrocut_playback::export::clean_leftovers();
    let mut server = Server::new(Registry::real());
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = msg.get("id").cloned() else { continue }; // a notification
        let reply = match msg["method"].as_str().unwrap_or("") {
            "initialize" => Ok({
                server.client = msg["params"]["clientInfo"]["name"].as_str().unwrap_or("").to_string();
                server.tell_windows("hello");
                json!({
                "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or("2024-11-05"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "retrocut", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "AntonCut video editor. Times are seconds. import_media gives media ids; clips on the timeline have their own clip ids (see list_timeline). The timeline is magnetic: there are never gaps.",
            })
            }),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": TOOLS.iter().map(schema).collect::<Vec<_>>() })),
            "tools/call" => {
                let name = msg["params"]["name"].as_str().unwrap_or("").to_string();
                Ok(match server.call_synced(&name, &msg["params"]["arguments"]) {
                    Ok(content) => json!({ "content": content }),
                    Err(why) => json!({ "content": [{ "type": "text", "text": why }], "isError": true }),
                })
            }
            other => Err(json!({ "code": -32601, "message": format!("unknown method {other}") })),
        };
        let msg = match reply {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        };
        if writeln!(out, "{msg}").and_then(|_| out.flush()).is_err() {
            break;
        }
    }
    // The AI app closed its end: the windows stop showing it as connected.
    server.tell_windows("bye");
}

/// Run a single MCP tool from the command line (`AntonCut --cli <tool> [json]`,
/// `AntonCut --cli --project <file.acproj> <tool> [json]`, or `AntonCut --tools`).
/// Automatically syncs with the open AntonCut window if the project is open there.
pub fn run_cli(args: Vec<String>) -> i32 {
    retrocut_playback::export::clean_leftovers();
    let mut server = Server::new(Registry::real());
    server.client = std::env::var("ANTONCUT_AI").unwrap_or_else(|_| "claude-code".into());
    let mut idx = 0;
    let mut tool_name: Option<String> = None;
    let mut json_arg: Option<String> = None;
    while idx < args.len() {
        match args[idx].as_str() {
            "--tools" => {
                let list: Vec<Value> = TOOLS.iter().map(schema).collect();
                println!("{}", serde_json::to_string_pretty(&list).unwrap_or_default());
                return 0;
            }
            "--cli" | "--call" => {
                idx += 1;
            }
            "--project" | "-p" if idx + 1 < args.len() => {
                server.path = Some(PathBuf::from(&args[idx + 1]));
                idx += 2;
            }
            "--ai" if idx + 1 < args.len() => {
                server.client = args[idx + 1].clone();
                idx += 2;
            }
            s if tool_name.is_none() => {
                tool_name = Some(s.to_string());
                idx += 1;
            }
            s if json_arg.is_none() => {
                json_arg = Some(s.to_string());
                idx += 1;
            }
            _ => {
                idx += 1;
            }
        }
    }
    let Some(name) = tool_name else {
        let names: Vec<&str> = TOOLS.iter().map(|t| t.0).collect();
        eprintln!("Usage: AntonCut --cli [--project <file.acproj>] <tool> ['{{\"arg\":val}}']\n       AntonCut --tools\nAvailable tools ({}): {}", names.len(), names.join(", "));
        return 2;
    };
    let parsed_args: Value = match json_arg.as_deref() {
        None | Some("") => json!({}),
        Some(raw) => match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("Invalid JSON arguments for {name}: {e}");
                return 2;
            }
        },
    };
    if let Some(p) = server.path.clone() {
        if server.windows.owner_of(&p).is_none() {
            if let Ok(proj) = Project::load(&p) {
                server.project = proj;
                server.stamp = modified(&p);
            }
        }
    }
    match server.call_synced(&name, &parsed_args) {
        Ok(content) => {
            if let Some(arr) = content.as_array() {
                for item in arr {
                    if let Some(t) = item["text"].as_str() {
                        println!("{t}");
                    } else {
                        println!("{}", serde_json::to_string_pretty(item).unwrap_or_default());
                    }
                }
            } else {
                println!("{}", serde_json::to_string_pretty(&content).unwrap_or_default());
            }
            0
        }
        Err(why) => {
            eprintln!("Error: {why}");
            1
        }
    }
}

fn schema(tool: &(&str, &str, &[&str])) -> Value {
    let (mut props, mut required) = (serde_json::Map::new(), Vec::new());
    for arg in tool.2 {
        let (name, kind) = arg.split_once(':').unwrap();
        let (name, optional) = match name.strip_suffix('?') {
            Some(n) => (n, true),
            None => (name, false),
        };
        let mut prop = json!({ "type": kind });
        if kind == "array" {
            prop["items"] = json!({ "type": "string" });
        }
        if kind == "objects" {
            prop = json!({ "type": "array", "items": { "type": "object", "properties": { "tool": { "type": "string" }, "args": { "type": "object" } }, "required": ["tool"] } });
        }
        if kind == "numbers" {
            prop = json!({ "type": "array", "items": { "type": "number" } });
        }
        props.insert(name.into(), prop);
        if !optional {
            required.push(name);
        }
    }
    json!({ "name": tool.0, "description": tool.1, "inputSchema": { "type": "object", "properties": props, "required": required } })
}

fn text(value: Value) -> Result<Value, String> {
    let s = match value {
        Value::String(s) => s,
        v => serde_json::to_string_pretty(&v).unwrap_or_default(),
    };
    Ok(json!([{ "type": "text", "text": s }]))
}

fn num(args: &Value, key: &str) -> Result<f64, String> {
    args[key].as_f64().ok_or_else(|| format!("`{key}` (a number) is required"))
}

fn id(args: &Value, key: &str) -> Result<u64, String> {
    args[key].as_u64().ok_or_else(|| format!("`{key}` (a whole number) is required"))
}

/// Accepts either `clip_ids: [1, 2, ...]` or `clip_id: 1`, deduplicating while
/// preserving order.
fn target_clip_ids(args: &Value) -> Result<Vec<u64>, String> {
    if let Some(arr) = args["clip_ids"].as_array() {
        let mut out = Vec::with_capacity(arr.len());
        for v in arr {
            let cid = v.as_u64().ok_or_else(|| "`clip_ids` must be an array of whole numbers".to_string())?;
            if !out.contains(&cid) {
                out.push(cid);
            }
        }
        if out.is_empty() {
            return Err("`clip_ids` must not be empty".into());
        }
        return Ok(out);
    }
    Ok(vec![id(args, "clip_id")?])
}

fn string(args: &Value, key: &str) -> Result<String, String> {
    args[key].as_str().map(str::to_string).ok_or_else(|| format!("`{key}` (text) is required"))
}

fn secs(t: Time) -> f64 {
    (t.secs() * 1000.0).round() / 1000.0
}

/// A clip's effects for list_timeline, in the order they run.
fn effects_json(effects: &[retrocut_core::Effect]) -> Value {
    effects
        .iter()
        .map(|e| json!({ "effect": e.kind, "name": e.name(), "amount": (e.amount * 100.0).round() / 100.0, "on": e.on, "keys": e.keys.iter().map(|k| json!({"at": k.at.secs(), "amount": k.amount, "ease": k.ease})).collect::<Vec<_>>() }))
        .collect()
}

/// Builds the Python/Pillow script for `create_graphic`: either runs a custom
/// AI-written drawing script (with `OUT_PATH`, `WIDTH`, `HEIGHT`, `ARGS` defined),
/// or draws one of the built-in broadcast templates (`metacritic`, `switch_banner`,
/// `pill_banner`).
pub(crate) fn build_graphic_python(a: &Value, out_png: &Path, (w, h): (u32, u32)) -> String {
    let out_str = out_png.to_string_lossy().replace('\\', "/");
    let args_json = serde_json::to_string(a).unwrap_or_else(|_| "{}".into());
    let header = format!(
        "import json\nfrom PIL import Image, ImageDraw, ImageFont, ImageFilter\n\
         OUT_PATH = {out_str:?}\nWIDTH = {w}\nHEIGHT = {h}\nARGS = json.loads({args_json:?})\n"
    );
    if let Some(custom) = a["script"].as_str().filter(|s| !s.trim().is_empty()) {
        return format!("{header}\n{custom}\n");
    }
    let body = r##"
def load_font(names, size):
    for n in names:
        for p in [f"C:/Windows/Fonts/{n}", f"C:/Users/Anthony/AppData/Local/Microsoft/Windows/Fonts/{n}"]:
            try:
                return ImageFont.truetype(p, int(size))
            except Exception:
                pass
    return ImageFont.load_default()

def hex_rgb(s, default=(230, 0, 18)):
    if not s:
        return default
    s = s.lstrip('#')
    if len(s) == 6:
        try:
            return (int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16))
        except Exception:
            pass
    return default

img = Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 0))
shadow = Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 0))
sdraw = ImageDraw.Draw(shadow)
draw = ImageDraw.Draw(img)

style = (ARGS.get("style") or "switch_banner").lower()
title = ARGS.get("title") or ARGS.get("name") or "NINTENDO SWITCH"
subtitle = ARGS.get("subtitle") or ""
rank = ARGS.get("rank") or ""
critics = str(ARGS.get("critics") or "")
players = str(ARGS.get("players") or "")
accent = hex_rgb(ARGS.get("accent"), (230, 0, 18))

f_title = load_font(["LEMONMILK-Bold.otf", "Poppins-Black.ttf", "arialbd.ttf", "segoeuib.ttf"], HEIGHT * 0.044)
f_sub = load_font(["OpenSans-ExtraBold.ttf", "segoeuib.ttf", "arialbd.ttf"], HEIGHT * 0.025)
f_rank = load_font(["LEMONMILK-BoldItalic.otf", "LEMONMILK-Bold.otf", "arialbd.ttf"], HEIGHT * 0.055)
f_score = load_font(["LEMONMILK-Bold.otf", "arialbd.ttf"], HEIGHT * 0.036)
f_label = load_font(["segoeuib.ttf", "arialbd.ttf"], HEIGHT * 0.017)

bx = int(WIDTH * 0.05)
by = int(HEIGHT * 0.77)
bh = int(HEIGHT * 0.13)
pad_x = 34

tb_t = draw.textbbox((0, 0), title, font=f_title)
th_t = tb_t[3] - tb_t[1]
tw_t = tb_t[2] - tb_t[0]
tb_s = draw.textbbox((0, 0), subtitle, font=f_sub) if subtitle else (0, 0, 0, 0)
th_s = (tb_s[3] - tb_s[1]) if subtitle else 0
tw_s = (tb_s[2] - tb_s[0]) if subtitle else 0
text_w = max(tw_t, tw_s)

if rank:
    rb = draw.textbbox((0, 0), rank, font=f_rank)
    rw = max(int(bh * 1.05), (rb[2] - rb[0]) + 48)
else:
    rw = 14

badges_n = (1 if critics else 0) + (1 if players else 0)
badge_gap = 14
badge_w = int(HEIGHT * 0.115)
badges_total_w = (badges_n * badge_w + (badges_n - 1) * badge_gap + pad_x) if badges_n > 0 else 0
bw = rw + pad_x + text_w + pad_x + badges_total_w

sdraw.rounded_rectangle([bx + 6, by + 10, bx + bw + 6, by + bh + 10], radius=22, fill=(0, 0, 0, 165))
shadow = shadow.filter(ImageFilter.GaussianBlur(12))
img = Image.alpha_composite(img, shadow)
draw = ImageDraw.Draw(img)

draw.rounded_rectangle([bx, by, bx + bw, by + bh], radius=22, fill=(18, 20, 28, 238), outline=(255, 255, 255, 45), width=2)

if rank:
    draw.rounded_rectangle([bx, by, bx + rw, by + bh], radius=22, fill=(*accent, 255))
    draw.rectangle([bx + rw - 22, by, bx + rw, by + bh], fill=(*accent, 255))
    rb = draw.textbbox((0, 0), rank, font=f_rank)
    rx_txt = bx + (rw - (rb[2] - rb[0])) / 2 - rb[0]
    ry_txt = by + (bh - (rb[3] - rb[1])) / 2 - rb[1]
    draw.text((rx_txt, ry_txt), rank, font=f_rank, fill=(255, 255, 255, 255))
else:
    draw.rounded_rectangle([bx, by, bx + rw, by + bh], radius=7, fill=(*accent, 255))

tx = bx + rw + pad_x
if subtitle:
    line_gap = int(bh * 0.10)
    block_h = th_t + line_gap + th_s
    top_y = by + (bh - block_h) / 2
    draw.text((tx - tb_t[0], top_y - tb_t[1]), title, font=f_title, fill=(255, 255, 255, 255))
    draw.text((tx - tb_s[0], top_y + th_t + line_gap - tb_s[1]), subtitle, font=f_sub, fill=(200, 210, 228, 255))
else:
    draw.text((tx - tb_t[0], by + (bh - th_t) / 2 - tb_t[1]), title, font=f_title, fill=(255, 255, 255, 255))

rx = bx + bw - pad_x
for (label_txt, val, col) in [("PLAYERS", players, (46, 184, 114)), ("CRITICS", critics, (255, 204, 51))]:
    if not val:
        continue
    cw = badge_w
    ch = int(bh * 0.76)
    cx = rx - cw
    cy = by + (bh - ch) // 2
    draw.rounded_rectangle([cx, cy, cx + cw, cy + ch], radius=14, fill=(*col, 245))
    vb = draw.textbbox((0, 0), val, font=f_score)
    lb = draw.textbbox((0, 0), label_txt, font=f_label)
    vh = vb[3] - vb[1]
    lh = lb[3] - lb[1]
    bgap = int(ch * 0.11)
    btop = cy + (ch - (vh + bgap + lh)) / 2
    draw.text((cx + (cw - (vb[2] - vb[0])) / 2 - vb[0], btop - vb[1]), val, font=f_score, fill=(18, 20, 24, 255))
    draw.text((cx + (cw - (lb[2] - lb[0])) / 2 - lb[0], btop + vh + bgap - lb[1]), label_txt, font=f_label, fill=(18, 20, 24, 220))
    rx = cx - badge_gap

img.save(OUT_PATH, "PNG")
"##;
    format!("{header}\n{body}\n")
}

/// An effect's id from its id or name ("crt", "CRT TV", "soft glow").
fn effect_kind(word: &str) -> Option<&'static str> {
    let key = |s: &str| s.to_lowercase().replace(['&', '-', '_', ' '], "");
    retrocut_core::effects::EFFECTS.iter().find(|e| key(e.0) == key(word) || key(e.1) == key(word)).map(|e| e.0)
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// What a tool call is doing, in a few words, for the window to show.
fn label(tool: &str, a: &Value, project: &Project) -> String {
    let media = |key: &str| a[key].as_u64().and_then(|id| project.media(id)).map(|m| m.name.clone()).unwrap_or_default();
    let clip = |key: &str| {
        let id = a[key].as_u64().unwrap_or(u64::MAX);
        let tl = &project.timeline;
        tl.clips.iter().find(|c| c.id == id).map(|c| c.name.clone()).or_else(|| tl.connected.iter().find(|c| c.id == id).map(|c| c.name.clone())).unwrap_or_default()
    };
    let at = |key: &str| a[key].as_f64().map(|t| format!("{}:{:02}", (t / 60.0) as u32, (t % 60.0) as u32)).unwrap_or_default();
    let with = |what: &str, detail: String| if detail.is_empty() { what.to_string() } else { format!("{what}: {detail}") };
    match tool {
        "add_title" => with("Adding title", a["text"].as_str().unwrap_or("").lines().next().unwrap_or("").to_string()),
        "edit_title" => "Changing a title".into(),
        "remove_title" => "Removing a title".into(),
        "append_clip" | "connect_clip" => with("Adding clip", media("media_id")),
        "add_background" => with("Adding background", a["kind"].as_str().unwrap_or("").to_string()),
        "split_at" => with("Cutting at", at("time")),
        "trim_clip" => with("Trimming", clip("clip_id")),
        "delete_clip" => with("Deleting", clip("clip_id")),
        "move_clip" => with("Moving", clip("clip_id")),
        "add_transition" => with("Adding transition", a["kind"].as_str().unwrap_or("fade").to_string()),
        "set_look" => "Changing the look".into(),
        "add_effect" => with("Adding effect", a["effect"].as_str().unwrap_or("").to_string()),
        "set_sound" | "set_mix" => "Changing the sound".into(),
        "set_motion" => with("Animating", clip("clip_id")),
        "auto_frame" => "Framing the footage".into(),
        "match_tone" => "Matching the tone".into(),
        "import_media" => "Importing media".into(),
        "index_footage" => "Looking at the footage".into(),
        "hear_moments" => "Listening for big moments".into(),
        "find_shots" => with("Finding shots", a["query"].as_str().unwrap_or("").to_string()),
        "transcribe" => "Listening to the voice".into(),
        "recording_words" => "Reading the recording".into(),
        "voice_from_takes" => "Picking the takes".into(),
        "set_script" => "Writing the script".into(),
        "export" => "Exporting".into(),
        "render_frame" => "Looking at a frame".into(),
        "quality_check" => "Checking the video".into(),
        other if other.starts_with("list_") || other.starts_with("get_") || other == "project_info" => "Reading the project".into(),
        other => {
            let words = other.replace('_', " ");
            let mut c = words.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

impl Server {
    fn new(windows: Registry) -> Server {
        Server { project: Project::default(), path: None, window: None, stamp: None, windows, client: String::new(), label: String::new(), last_export: None }
    }

    /// Tell every AntonCut window that this AI came or went. In the
    /// background: a window that is gone can take a moment to find out.
    fn tell_windows(&self, state: &'static str) {
        let (windows, client) = (self.windows.clone(), self.client.clone());
        let job = std::thread::spawn(move || {
            for w in windows.windows() {
                w.ask(json!({ "op": "ai", "state": state, "ai": client }), crate::instances::SHORT).ok();
            }
        });
        // Saying goodbye must finish before this program ends.
        if state == "bye" {
            job.join().ok();
        }
    }

    /// One tool call, on the copy of the project the user sees.
    fn call_synced(&mut self, name: &str, a: &Value) -> Result<Value, String> {
        check_args(name, a)?;
        self.label = label(name, a, &self.project);
        self.sync()?;
        let result = if name == "batch" { self.batch(a) } else { self.call(name, a) };
        let handed = if result.is_ok() { self.hand_back(name) } else { Ok(false) };
        // Nothing handed over (a read, or it failed): the window stops showing it busy.
        if let (Some(link), Ok(false) | Err(_)) = (&self.window, &handed) {
            link.window.ask(json!({ "op": "ai", "state": "idle", "ai": self.client }), crate::instances::SHORT).ok();
        }
        self.window = None;
        handed?;
        result
    }

    /// Before a tool runs: take the project from the window that has it
    /// open, or read the file again if something else changed it. If no project
    /// path was chosen yet, attach to the active project in the open window.
    fn sync(&mut self) -> Result<(), String> {
        self.window = None;
        if self.path.is_none() {
            if let Some(w) = self.windows.windows().into_iter().next() {
                if let Ok(st) = w.ask(json!({ "op": "state", "path": "", "ai": self.client }), crate::instances::SHORT) {
                    if let Some(p) = st["path"].as_str().filter(|s| !s.is_empty()) {
                        self.path = Some(PathBuf::from(p));
                    }
                }
            }
        }
        let Some(path) = self.path.clone() else { return Ok(()) };
        if let Some(window) = self.windows.owner_of(&path) {
            let got = window.ask(json!({ "op": "get", "path": path, "ai": self.client, "label": self.label }), LONG).map_err(|e| format!("The project is open in AntonCut, but {e}. Try again in a moment."))?;
            let project = serde_json::from_value(got["project"].clone()).map_err(|e| format!("could not read the project from the AntonCut window: {e}"))?;
            let base = got["base"].as_str().unwrap_or("").to_string();
            self.project.clone_from(&project);
            self.window = Some(Link { window, path, base, given: project });
        } else if modified(&path) != self.stamp {
            if let Ok(p) = Project::load(&path) {
                self.project = p;
                self.stamp = modified(&path);
            }
        }
        Ok(())
    }

    /// The window that has the project open, if this tool call is linked to it.
    fn linked(&self) -> Option<&Link> {
        self.window.as_ref().filter(|l| self.path.as_ref() == Some(&l.path))
    }

    /// After a tool ran: give the change to the window, as one undo step.
    /// True when something was handed over.
    fn hand_back(&mut self, tool: &str) -> Result<bool, String> {
        let Some(link) = self.linked() else { return Ok(false) };
        let save = tool == "save_project";
        if self.project == link.given && !save {
            return Ok(false);
        }
        let what = format!("AI: {}", tool.replace('_', " "));
        let msg = json!({ "op": "apply", "path": link.path, "base": link.base, "project": self.project, "what": what, "save": save, "ai": self.client, "label": self.label });
        link.window.ask(msg, LONG).map(|_| true)
    }

    /// A path to start a new project in must not be a project open in a window.
    fn not_open_elsewhere(&self, path: Option<&str>) -> Result<(), String> {
        match path {
            Some(p) if self.windows.owner_of(Path::new(p)).is_some() => Err("that project is open in an AntonCut window: use open_project to edit it, or pick another file".into()),
            _ => Ok(()),
        }
    }

    /// How much longer a connected voice clip must be so its end doesn't cut
    /// off a word (the S of "updates"), if the quality check says it does and
    /// its row has room before the next clip. None: fine as it is.
    fn word_tail_room(&self, clip: retrocut_core::ClipId) -> Option<f64> {
        let tl = &self.project.timeline;
        let c = tl.connected.iter().find(|c| c.id == clip)?;
        let end = (tl.connected_start(c)? + c.duration).secs();
        let add = crate::check_ui::clipped_words(&self.project, &Default::default())
            .into_iter()
            .filter(|p| (p.at - end).abs() < 0.01)
            .find_map(|p| p.fix?.tool.filter(|(_, a)| a["clip_id"].as_u64() == Some(clip)).and_then(|(_, a)| a["end_delta"].as_f64()))?;
        let next = tl.connected.iter().filter(|o| o.id != clip && o.lane == c.lane).filter_map(|o| tl.connected_start(o)).map(|s| s.secs()).filter(|s| *s > end - 0.001).fold(f64::INFINITY, f64::min);
        (end + add <= next + 1e-6).then_some(add)
    }

    /// Save after a change. With a window open, the window does that.
    fn changed(&mut self, what: impl Into<String>) -> Result<Value, String> {
        let mut what = what.into();
        if self.linked().is_none() {
            match &self.path {
                Some(path) => {
                    self.project.save(path).map_err(|e| e.to_string())?;
                    self.stamp = modified(path);
                }
                None => what += " (not saved yet: call save_project with a path)",
            }
        }
        text(Value::String(what))
    }

    /// The `batch` tool: every step on this one copy; all or nothing.
    fn batch(&mut self, a: &Value) -> Result<Value, String> {
        let calls = parse_batch_calls(&a["calls"])?;
        let before = self.project.clone();
        let mut said = Vec::new();
        for (i, (tool, args)) in calls.iter().enumerate() {
            let (tool, args) = (tool.as_str(), args);
            let step = check_args(tool, args).and_then(|_| if tool == "batch" { Err("a batch can't hold another batch".into()) } else { self.call(tool, args) });
            match step {
                Ok(v) => said.push(format!("{}. {tool}: {}", i + 1, v[0]["text"].as_str().map_or_else(|| v.to_string(), str::to_string))),
                Err(why) => {
                    self.project = before;
                    return Err(format!("step {} ({tool}) failed, so nothing was changed: {why}", i + 1));
                }
            }
        }
        text(Value::String(said.join("\n")))
    }

    fn edit<R>(&mut self, f: impl FnOnce(&mut retrocut_core::Timeline) -> Result<R, retrocut_core::EditError>) -> Result<R, String> {
        let before = self.project.timeline.clone();
        f(&mut self.project.timeline).map_err(|e| {
            self.project.timeline = before;
            e.to_string()
        })
    }

    fn timeline(&self) -> Value {
        let tl = &self.project.timeline;
        let clips: Vec<Value> = tl
            .spans()
            .iter()
            .map(|s| {
                let c = &tl.clips[s.index];
                let mut v = json!({ "clip_id": c.id, "index": s.index, "name": c.name, "media_id": c.media,
                        "start": secs(s.start), "end": secs(s.end), "source_in": secs(c.source_in) });
                if !c.grade.is_neutral() {
                    v["look"] = serde_json::to_value(&c.grade).unwrap_or_default();
                }
                if !c.effects.is_empty() {
                    v["effects"] = effects_json(&c.effects);
                }
                if !c.motion.is_identity() {
                    v["motion"] = serde_json::to_value(&c.motion).unwrap_or_default();
                }
                if !c.sound.is_neutral() {
                    v["sound"] = serde_json::to_value(&c.sound).unwrap_or_default();
                }
                v
            })
            .collect();
        let connected: Vec<Value> = tl
            .connected
            .iter()
            .filter_map(|c| {
                let start = tl.connected_start(c)?;
                let mut v = json!({ "clip_id": c.id, "name": c.name, "media_id": c.media, "attached_to": c.anchor,
                             "start": secs(start), "end": secs(start + c.duration), "source_in": secs(c.source_in),
                             "lane": c.lane, "layer": if retrocut_core::timeline::is_picture_lane(c.lane) { "video above" } else { "audio below" }, "linked": c.linked });
                if !c.grade.is_neutral() {
                    v["look"] = serde_json::to_value(&c.grade).unwrap_or_default();
                }
                if !c.effects.is_empty() {
                    v["effects"] = effects_json(&c.effects);
                }
                if !c.motion.is_identity() {
                    v["motion"] = serde_json::to_value(&c.motion).unwrap_or_default();
                }
                if !c.sound.is_neutral() {
                    v["sound"] = serde_json::to_value(&c.sound).unwrap_or_default();
                }
                Some(v)
            })
            .collect();
        let groups: Vec<Value> = tl
            .groups_in_order()
            .iter()
            .map(|(g, s)| json!({ "group_id": g.id, "name": g.name, "start": secs(s.start), "end": secs(s.end), "first_index": s.first, "last_index": s.last, "clip_ids": g.clips }))
            .collect();
        let transitions: Vec<Value> = tl
            .transition_windows()
            .iter()
            .filter_map(|w| {
                let t = tl.transition(w.id)?;
                Some(json!({ "transition_id": t.id, "kind": t.kind, "name": retrocut_core::transitions::name_of(&t.kind), "after_clip_id": t.after,
                             "start": secs(w.start), "cut": secs(w.cut), "end": secs(w.end), "audio": t.audio }))
            })
            .collect();
        let titles: Vec<Value> = tl
            .titles
            .iter()
            .filter_map(|t| {
                let start = tl.title_start(t)?;
                Some(json!({ "title_id": t.id, "text": t.text, "start": secs(start), "end": secs(start + t.duration), "lane": t.lane, "font": t.look.font,
                             "size": (t.look.size * 1000.0).round() / 10.0, "animation": t.look.anim.name() }))
            })
            .collect();
        let markers: Vec<Value> = tl
            .markers
            .iter()
            .map(|m| json!({ "marker_id": m.id, "at": secs(m.at), "name": m.name, "color": m.color }))
            .collect();
        json!({ "duration": secs(tl.duration()), "storyline": clips, "connected": connected, "sections": groups, "transitions": transitions, "titles": titles, "markers": markers })
    }

    fn captions(&self) -> Value {
        let lines: Vec<Value> = retrocut_core::captions::lines(&self.project)
            .iter()
            .enumerate()
            .map(|(i, l)| json!({ "index": i, "start": secs(l.start), "end": secs(l.end), "text": l.text() }))
            .collect();
        json!({ "shown": self.project.captions.show, "style": self.project.captions.style.name(), "lines": lines })
    }

    /// Render the timeline to `out` with x264, as the `export` tool does.
    fn render_to(&self, out: PathBuf) -> Result<retrocut_playback::export::Report, String> {
        let f = self.project.format();
        let job = ExportJob {
            plan: retrocut_playback::plan(&self.project),
            size: (f.width, f.height),
            backdrop: self.project.backdrop.clone(),
            captions: retrocut_core::captions::script(&self.project, (f.width, f.height), &crate::fonts::ass_info),
            overlay_from: Time::ZERO,
            out,
            encoder: Encoder::X264,
        };
        export(&job, |_, _| true)
    }

    /// The `quality_check` tool: every problem found, shaped so an
    /// assistant can show them and apply the fixes, plus all the text on
    /// screen so it can check the spelling itself.
    fn quality_check(&mut self, a: &Value) -> Result<Value, String> {
        use retrocut_core::review::{self, CheckOptions, Severity};
        use retrocut_playback::quality;
        let r3 = |x: f64| (x * 1000.0).round() / 1000.0;
        let opts = CheckOptions { voice_gap: a["voice_gap_secs"].as_f64().unwrap_or(CheckOptions::default().voice_gap).max(0.5), ..Default::default() };
        let exists = |p: &std::path::Path| p.exists() || retrocut_media::background::is_generated(p) || retrocut_core::effects::is_layer(p);
        let mut problems = review::problems_with(&self.project, &exists, &opts);
        problems.extend(crate::check_ui::clipped_words(&self.project, &Default::default()));

        let mut render = Value::Null;
        if a["render"].as_bool() == Some(true) && !self.project.timeline.clips.is_empty() {
            let plan = retrocut_playback::plan(&self.project);
            quality::merge(&mut problems, quality::offline(&plan));
            // Which file: one exported now, the last export if the edit is
            // the same, or a temporary render that is deleted afterwards.
            let up_to_date = self.last_export.as_ref().filter(|(path, then)| *then == self.project && path.is_file()).map(|(path, _)| path.clone());
            let (file, temporary, source) = match (a["export_path"].as_str(), up_to_date) {
                (Some(p), _) => {
                    let report = self.render_to(PathBuf::from(p))?;
                    self.last_export = Some((report.path.clone(), self.project.clone()));
                    (report.path, false, "exported now")
                }
                (None, Some(path)) => (path, false, "the last export"),
                (None, None) => {
                    let tmp = std::env::temp_dir().join(format!("antoncut-quality-{}.mp4", std::process::id()));
                    (self.render_to(tmp)?.path, true, "a temporary render, deleted after the check")
                }
            };
            let target = self.project.timeline.mix.loudness.lufs().unwrap_or(-14.0);
            let checked = quality::check_file(&file, Some(&plan), target, |_| true);
            if temporary {
                std::fs::remove_file(&file).ok();
            }
            let checked = checked?;
            render = json!({
                "file": if temporary { Value::Null } else { json!(file) }, "source": source,
                "checked_in_secs": (checked.took * 10.0).round() / 10.0, "length": r3(checked.seconds), "frames": checked.frames,
                "loudness_lufs": checked.found.loudness, "true_peak_dbtp": checked.found.peak,
            });
            quality::merge(&mut problems, checked.problems);
        }

        let item = |p: &review::Problem| {
            let mut v = json!({ "at": r3(p.at), "at_clock": review::clock(p.at), "kind": p.kind, "severity": p.severity.name(), "text": p.text });
            if let Some(e) = p.end {
                v["end"] = json!(r3(e));
                v["end_clock"] = json!(review::clock(e));
            }
            if let Some(f) = &p.fix {
                v["fix"] = match &f.tool {
                    Some((tool, args)) => json!({ "does": f.text, "tool": tool, "arguments": args }),
                    None => json!({ "does": f.text }),
                };
            }
            v
        };
        let count = |s: Severity| problems.iter().filter(|p| p.severity == s).count();
        let (serious, warning, info) = (count(Severity::Serious), count(Severity::Warning), count(Severity::Info));
        let tl = &self.project.timeline;
        let length = tl.duration().secs();
        let format = self.project.format().name.clone();
        let summary = if problems.is_empty() {
            format!("No problems found in the {} video ({format}).", review::clock(length))
        } else {
            format!("{} problem(s) in the {} video ({format}): {serious} serious, {warning} warning(s), {info} info.", problems.len(), review::clock(length))
        };
        let titles: Vec<Value> = tl
            .titles
            .iter()
            .filter_map(|t| {
                let start = tl.title_start(t)?.secs();
                Some(json!({ "title_id": t.id, "at": r3(start), "at_clock": review::clock(start), "end": r3(start + t.duration.secs()), "text": t.text }))
            })
            .collect();
        let captions: Vec<Value> = retrocut_core::captions::lines(&self.project)
            .iter()
            .enumerate()
            .map(|(i, l)| json!({ "index": i, "at": r3(l.start.secs()), "at_clock": review::clock(l.start.secs()), "text": l.text() }))
            .collect();
        Ok(json!({
            "summary": summary,
            "counts": { "serious": serious, "warning": warning, "info": info },
            "video": { "length": r3(length), "length_clock": review::clock(length), "format": format, "captions_shown": self.project.captions.show },
            "render": render,
            "problems": problems.iter().map(item).collect::<Vec<_>>(),
            "titles": titles,
            "captions": captions,
            "next_steps": "Tell the user the problems (serious first) in plain words and ask which to fix before changing anything. Apply a fix with its tool and arguments. Read the titles and captions for spelling and wording; fix them with edit_title (title_id, text) or edit_caption (index, text).",
        }))
    }

    fn call(&mut self, name: &str, a: &Value) -> Result<Value, String> {
        match name {
            n if more::NAMES.contains(&n) => self.more(n, a),
            "drop_in_voice" => {
                let id = a["media_id"].as_u64().ok_or("media_id is needed")?;
                let words = self.project.transcripts.get(&id).ok_or("that recording hasn't been transcribed yet: run transcribe first")?.clone();
                let parts = retrocut_core::voice_drop::find_parts(&words, &self.project.script);
                if parts.is_empty() {
                    return Err("none of the script's sections were found in the recording (is it the right script?)".into());
                }
                let name = self.project.media(id).map(|m| m.name.clone()).unwrap_or_default();
                let sound_only: Vec<retrocut_core::MediaId> = self.project.media.iter().filter(|m| !m.has_video).map(|m| m.id).collect();
                let done = self.edit(|t| t.drop_in_voice(id, &name, &parts, Time::from_secs(1.0), Time::from_secs(1.0), &|m| sound_only.contains(&m)))?;
                let placed: Vec<String> = done.placed.iter().map(|(h, _)| h.clone()).collect();
                text(json!({ "placed": placed, "no_section_for": done.no_section, "already_had_voice": done.had_voice,
                    "said": format!("Put {} part(s) of the recording in their sections and fitted them", placed.len()) }))
            }
            "track_point" => {
                let clip = a["clip_id"].as_u64().ok_or("clip_id is needed")?;
                let from = a["from"].as_f64().ok_or("from is needed")?;
                let (x, y) = (a["x"].as_f64().ok_or("x is needed")? as f32, a["y"].as_f64().ok_or("y is needed")? as f32);
                let follower = match a["follow"].as_str().unwrap_or("new_title") {
                    "new_title" => crate::tracking_ui::Follower::NewTitle,
                    f if f.starts_with("title:") => crate::tracking_ui::Follower::Title(f[6..].parse().map_err(|_| "follow: title:<id>")?),
                    f if f.starts_with("clip:") => crate::tracking_ui::Follower::Clip(f[5..].parse().map_err(|_| "follow: clip:<id>")?),
                    _ => return Err("follow is new_title, title:<id> or clip:<id>".into()),
                };
                let (start, _) = crate::tracking_ui::span(&self.project, clip).ok_or("no such clip")?;
                let track = crate::tracking_ui::track_blocking(&self.project, clip, start + Time::from_secs(from.max(0.0)), [x, y])?;
                let plan = crate::tracking_ui::plan_follow(&self.project, &track, follower)?;
                let keys = plan.keys();
                let made = self.edit(|t| plan.apply(t))?;
                let (frames, lost) = (track.points.len(), track.points.iter().filter(|p| p.lost).count());
                let secs = frames as f64 / crate::tracking_ui::FPS;
                text(json!({ "seconds": secs, "frames": frames, "lost_frames": lost, "keyframes": keys, "title_id": made,
                    "said": format!("Followed the point for {secs:.1} s ({lost} frames lost); {keys} keyframes") }))
            }
            "sync_by_sound" => {
                let ids: Vec<u64> = a["clip_ids"].as_array().ok_or("`clip_ids` (a list of clip ids, the first stays put) is required")?.iter().filter_map(Value::as_u64).collect();
                let (reference, others) = ids.split_first().filter(|(_, o)| !o.is_empty()).ok_or("give at least two clip ids")?;
                let done = crate::multicam_ui::sync_blocking(&self.project, *reference, others)?;
                let moves: Vec<(u64, Time)> = done.iter().filter_map(|(id, r)| r.as_ref().ok().map(|(at, _)| (*id, *at))).collect();
                let report: Vec<Value> = done
                    .iter()
                    .map(|(id, r)| match r {
                        Ok((at, sure)) => {
                            let was = crate::tracking_ui::span(&self.project, *id).map_or(0.0, |s| s.0.secs());
                            json!({ "clip_id": id, "start": at.secs(), "moved_by": at.secs() - was, "sure": sure })
                        }
                        Err(e) => json!({ "clip_id": id, "error": e }),
                    })
                    .collect();
                if !moves.is_empty() {
                    self.edit(|t| {
                        for (id, at) in &moves {
                            t.move_connected(*id, *at, None)?;
                        }
                        Ok(())
                    })?;
                }
                text(json!({ "clips": report, "said": format!("Lined up {} of {} clip(s) by sound", moves.len(), others.len()) }))
            }
            "switch_angle" => {
                let at = Time::from_secs(a["at"].as_f64().ok_or("at is needed")?.max(0.0));
                let n = a["angle"].as_u64().ok_or("angle is needed")? as usize;
                let angles = crate::multicam_ui::angles_at(&self.project, at);
                if angles.is_empty() {
                    return Err("no overlay video clip on screen there, so there is only one angle".into());
                }
                let list: Vec<(u64, Time, Time)> = angles.iter().map(|x| (x.0, x.1, x.2)).collect();
                let keyed = self.edit(|t| t.switch_angle(&list, at, n)).map_err(|e| format!("{e} (angles here: 1 to {})", angles.len() + 1))?;
                let name = if n == 1 { "the main track".to_string() } else { angles[n - 2].3.clone() };
                text(json!({ "keyed": keyed, "said": format!("Angle {n} ({name}) from {:.2} s", at.secs()) }))
            }
            "split_screen" => {
                let id = a["clip_id"].as_u64().ok_or("clip_id is needed")?;
                let name = a["layout"].as_str().ok_or("layout is needed")?;
                let layout = retrocut_core::split_screen::Layout::from_name(name).ok_or(format!("unknown layout {name} (2, 2v, 3, 1+2, 4)"))?;
                let gap = if a["gap"].as_bool() == Some(false) { 0.0 } else { crate::split_screen_ui::GAP };
                let split = crate::split_screen_ui::plan(&self.project, id, layout, gap)?;
                let copies = split.copies();
                let placed = self.edit(|t| split.apply(t))?;
                text(json!({ "pieces": placed, "copies_made": copies, "said": format!("Split screen with {placed} pieces ({copies} copied)") }))
            }
            "hear_moments" => {
                if !retrocut_media::sound_events::available() {
                    return Err("Hearing moments needs the YAMNet model (models/yamnet) and onnxruntime.dll.".into());
                }
                let path = PathBuf::from(a["path"].as_str().ok_or("`path` is required")?);
                let from = a["from"].as_f64().unwrap_or(0.0);
                let h = retrocut_media::sound_events::listen(&path, from, a["to"].as_f64().unwrap_or(0.0)).ok_or("couldn't listen to that file")?;
                let mut top = h.top.clone();
                top.sort_by(|x, y| y.2.total_cmp(&x.2));
                top.truncate(40);
                top.sort_by(|x, y| x.0.total_cmp(&y.0));
                let talk = if h.speech.is_empty() { 0.0 } else { h.speech.iter().filter(|s| **s > 0.5).count() as f64 / h.speech.len() as f64 };
                text(json!({
                    "moments": top.iter().map(|(t, what, sure)| json!({ "seconds": ((from + t) * 100.0).round() / 100.0, "what": what, "sure": (*sure as f64 * 100.0).round() / 100.0 })).collect::<Vec<_>>(),
                    "talk_share": (talk * 100.0).round() / 100.0,
                    "listened_secs": (h.events.len() as f64 * h.hop as f64).round(),
                }))
            }
            "music_beats" => {
                let id = a["clip_id"].as_u64().ok_or("clip_id is needed")?;
                let b = crate::beats_ui::clip_beats(&self.project, id).ok_or("no steady beat found in that clip (or it has no sound)")?;
                let bars: Vec<f64> = b.bars.iter().filter_map(|i| b.beats.get(*i).copied()).collect();
                text(json!({ "bpm": (b.bpm * 10.0).round() / 10.0, "beats": b.beats.iter().map(|t| (t * 1000.0).round() / 1000.0).collect::<Vec<_>>(), "bars": bars.iter().map(|t| (t * 1000.0).round() / 1000.0).collect::<Vec<_>>() }))
            }
            "cut_to_beat" => {
                let ids: Vec<u64> = a["clip_ids"].as_array().ok_or("`clip_ids` is required")?.iter().filter_map(Value::as_u64).collect();
                let spans: Vec<(f64, f64)> = ids.iter().filter_map(|id| self.project.timeline.span_of(*id).ok().map(|s| (s.start.secs(), s.end.secs()))).collect();
                let (lo, hi) = (spans.iter().map(|s| s.0).fold(f64::MAX, f64::min), spans.iter().map(|s| s.1).fold(0.0, f64::max));
                let music = match a["music_clip_id"].as_u64() {
                    Some(m) => m,
                    None => crate::beats_ui::music_under(&self.project, lo, hi).ok_or("no music under those clips")?,
                };
                let b = crate::beats_ui::clip_beats(&self.project, music).ok_or("no steady beat found in the music")?;
                let n = self.edit(|t| t.cut_to_beats(&ids, &b.beats, 0.4))?;
                text(json!({ "moved": n, "bpm": b.bpm, "said": format!("Moved {n} cut(s) onto the beat ({:.0} BPM)", b.bpm) }))
            }
            "ease_keyframes" => {
                let clips: Vec<u64> = a["clip_ids"].as_array().ok_or("`clip_ids` (a list of clip ids) is required")?.iter().filter_map(Value::as_u64).collect();
                let keys = self.project.timeline.keys_of(&clips);
                if keys.is_empty() {
                    return Err("those clips have no keyframes".into());
                }
                let changed = self.edit(|t| t.ease_keys(&keys, retrocut_core::Ease::SMOOTH))?;
                text(json!({ "keyframes": keys.len(), "changed": changed, "said": format!("Smoothed {changed} of {} keyframe(s)", keys.len()) }))
            }
            "fill_offline" => {
                let want = string(a, "section")?;
                let gid = self
                    .project
                    .timeline
                    .groups
                    .iter()
                    .find(|g| g.name.eq_ignore_ascii_case(&want))
                    .or_else(|| self.project.timeline.groups.iter().find(|g| g.name.to_lowercase().contains(&want.to_lowercase())))
                    .map(|g| g.id)
                    .ok_or(format!("no section called \"{want}\""))?;
                let span = self.project.timeline.group_span(gid).ok_or("empty section")?;
                let tl = &self.project.timeline;
                let offline: Vec<(retrocut_core::ClipId, Time)> = tl
                    .connected
                    .iter()
                    .filter(|c| retrocut_core::timeline::is_picture_lane(c.lane))
                    .filter(|c| tl.connected_start(c).is_some_and(|s| s >= span.start && s < span.end))
                    .filter(|c| self.project.media(c.media).is_some_and(|m| m.has_video && !m.path.is_file() && !retrocut_media::background::is_generated(&m.path)))
                    .map(|c| (c.id, c.duration))
                    .collect();
                if offline.is_empty() {
                    return text(json!({ "filled": 0, "said": "No offline clips in that section" }));
                }
                let mut files: Vec<(PathBuf, retrocut_core::MediaId, f64)> = Vec::new();
                for p in a["paths"].as_array().ok_or("`paths` (that game's videos) is required")?.iter().filter_map(Value::as_str) {
                    if let Ok(item) = crate::media_item(p.into()) {
                        if item.has_video && !item.still && item.duration.secs() > 20.0 {
                            let (path, len) = (item.path.clone(), item.duration.secs());
                            let id = self.project.add_media(item);
                            files.push((path, id, len));
                        }
                    }
                }
                if files.is_empty() {
                    return Err("none of `paths` is a video longer than 20 s".into());
                }
                files.sort_by(|x, y| y.2.total_cmp(&x.2));
                files.truncate(6);
                let shots = crate::broll_fill::pick_shots(&files, offline.len());
                if shots.is_empty() {
                    return Err("no good moments found in those videos".into());
                }
                let lens: std::collections::HashMap<retrocut_core::MediaId, (Time, String)> =
                    self.project.media.iter().map(|m| (m.id, (m.duration, m.name.clone()))).collect();
                let mut filled = 0;
                self.edit(|t| {
                    for (k, (id, dur)) in offline.iter().enumerate() {
                        let (media, from) = shots[k % shots.len()];
                        let Some((len, name)) = lens.get(&media) else { continue };
                        let from = Time::from_secs(from).min((*len - *dur).max(Time::ZERO));
                        if let Some(c) = t.connected.iter_mut().find(|c| c.id == *id) {
                            c.media = media;
                            c.source_in = from;
                            c.name = name.clone();
                            filled += 1;
                        }
                    }
                    Ok(())
                })?;
                self.changed(json!({ "filled": filled, "offline_left": offline.len() - filled }).to_string())
            }
            "fill_section" => {
                let gid = a["group_id"].as_u64().ok_or("group_id is needed")?;
                let folder = a["folder"].as_str().ok_or("folder is needed")?;
                let (files, need) = crate::broll_fill::fill_job(&self.project, gid, folder).ok_or(format!("no section {gid}, or no video over 30 s in the folder \"{folder}\""))?;
                let shots = crate::broll_fill::pick_shots(&files, need);
                if shots.is_empty() {
                    return Err(format!("no good moments found in \"{folder}\" (all dark, flat or still)"));
                }
                let names: Vec<(retrocut_core::MediaId, String, Time)> = self.project.media.iter().map(|m| (m.id, m.name.clone(), m.duration)).collect();
                let put = self.edit(|t| crate::broll_fill::apply_fill(t, gid, &shots, &names))?;
                text(json!({ "shots": put, "said": format!("Filled the section with {put} shots from {folder}") }))
            }
            "show_as_4_3" => {
                let id = a["clip_id"].as_u64().ok_or("clip_id is needed")?;
                let job = crate::tracks::game_43_job(&self.project, id).ok_or(format!("no video clip {id}"))?;
                let copy = self.edit(|t| crate::tracks::apply_game_43(t, id, &job))?;
                text(json!({ "copy_clip_id": copy, "said": "Shown as a 4:3 game on blur: the copy is the sharp picture, the clip itself the blurred background." }))
            }
            "new_project" => {
                self.not_open_elsewhere(a["path"].as_str())?;
                self.project = Project::default();
                self.path = a["path"].as_str().map(PathBuf::from);
                if let Some(n) = a["name"].as_str() {
                    self.project.name = n.into();
                } else if let Some(stem) = self.path.as_ref().and_then(|p| p.file_stem()) {
                    self.project.name = stem.to_string_lossy().into_owned();
                }
                self.changed(format!("New project \"{}\"", self.project.name))
            }
            "open_project" => {
                let path = PathBuf::from(string(a, "path")?);
                self.project = Project::load(&path).map_err(|e| e.to_string())?;
                self.stamp = modified(&path);
                self.path = Some(path);
                // Open in a window: work on what the user sees there.
                self.sync()?;
                text(self.timeline())
            }
            "open_resolve_project" => {
                self.not_open_elsewhere(a["path"].as_str())?;
                let (project, report) = crate::resolve_ui::import(&string(a, "project")?, a["timeline"].as_str())?;
                self.project = project;
                self.path = a["path"].as_str().map(PathBuf::from);
                self.changed(format!("Opened Resolve project \"{}\".\n{report}", self.project.name))
            }
            "list_resolve_projects" => {
                let filter = a["filter"].as_str().unwrap_or("").to_lowercase();
                let list: Vec<Value> = retrocut_import::list_projects()
                    .into_iter()
                    .filter(|(n, _)| n.to_lowercase().contains(&filter))
                    .map(|(n, db)| {
                        let timelines = if filter.is_empty() { Value::Null } else { json!(retrocut_import::timelines(&db).unwrap_or_default()) };
                        json!({ "name": n, "timelines": timelines })
                    })
                    .collect();
                text(json!(list))
            }
            "save_project" => {
                if let Some(p) = a["path"].as_str() {
                    self.path = Some(p.into());
                }
                let path = self.path.clone().ok_or("give a path the first time")?;
                // Open in a window: it saves, after taking in this copy.
                if self.linked().is_none() {
                    self.project.save(&path).map_err(|e| e.to_string())?;
                    self.stamp = modified(&path);
                }
                let mut settings = Settings::load();
                settings.add_recent(&path);
                settings.save();
                text(json!(format!("Saved {}", path.display())))
            }
            "project_info" => {
                let p = &self.project;
                let media: Vec<Value> = p
                    .media
                    .iter()
                    .map(|m| {
                        json!({ "media_id": m.id, "name": m.name, "path": m.path, "duration": secs(m.duration),
                                "size": format!("{}x{}", m.width, m.height), "video": m.has_video, "audio": m.has_audio, "still": m.still })
                    })
                    .collect();
                text(json!({
                    "name": p.name, "file": self.path, "format": p.format().name,
                    "formats": p.formats.iter().map(|f| format!("{} ({}x{})", f.name, f.width, f.height)).collect::<Vec<_>>(),
                    "backdrop": p.backdrop, "duration": secs(p.timeline.duration()), "media": media,
                }))
            }
            "list_recent" => text(json!(Settings::load().recent)),
            "link_library_folder" => {
                let path = PathBuf::from(string(a, "path")?);
                if !path.is_absolute() || !path.is_dir() {
                    return Err("Give the absolute path of an existing folder.".into());
                }
                let resolved = path.canonicalize().map_err(|error| error.to_string())?;
                let mut settings = Settings::load();
                if !settings.libraries.iter().any(|folder| folder.canonicalize().ok().as_ref() == Some(&resolved)) {
                    settings.libraries.push(path);
                    settings.save();
                }
                text(json!(Settings::load().libraries))
            }
            "search_library" => {
                let settings = Settings::load();
                let query = a["query"].as_str().unwrap_or("").to_lowercase();
                let limit = a["limit"].as_u64().unwrap_or(40) as usize;
                let now = std::time::SystemTime::now();
                let files: Vec<Value> = library::scan(&settings.libraries)
                    .iter()
                    .filter(|f| f.key.contains(&query))
                    .take(limit)
                    .map(|f| json!({ "path": f.path, "size": library::size_text(f.size), "changed": library::age_text(f.modified, now) }))
                    .collect();
                text(json!({ "folders": settings.libraries, "backdrops": settings.backdrops, "files": files }))
            }
            "index_footage" | "find_shots" => {
                if !retrocut_media::clip_search::available() {
                    return Err("Footage search needs the CLIP pack (models/clip-b32 with the text model) and onnxruntime.dll.".into());
                }
                let filter = a["filter"].as_str().unwrap_or("").to_lowercase();
                let folders = match a["folder"].as_str() {
                    Some(f) => vec![PathBuf::from(f)],
                    None => Settings::load().libraries,
                };
                let mut files: Vec<std::path::PathBuf> =
                    library::scan(&folders).into_iter().filter(|f| f.kind == library::Kind::Video && f.key.contains(&filter)).map(|f| f.path).collect();
                files.extend(self.project.media.iter().filter(|m| m.has_video && !m.still && m.path.to_string_lossy().to_lowercase().contains(&filter)).map(|m| m.path.clone()));
                files.sort();
                files.dedup();
                if name == "index_footage" {
                    let ready = retrocut_media::clip_search::index(&files, |_, _| {}).ok_or("Footage search couldn't run")?;
                    text(json!({ "videos": files.len(), "ready": ready }))
                } else {
                    let query = a["query"].as_str().ok_or("`query` is required")?;
                    let limit = a["limit"].as_u64().unwrap_or(12) as usize;
                    let hits = retrocut_media::clip_search::search(&files, query, limit).ok_or("Footage search couldn't run")?;
                    text(json!(hits.iter().map(|h| json!({ "path": h.path, "seconds": h.secs, "score": h.score })).collect::<Vec<_>>()))
                }
            }
            "import_media" => {
                let paths = a["paths"].as_array().ok_or("`paths` (a list of file paths) is required")?;
                let mut done = Vec::new();
                for p in paths.iter().filter_map(Value::as_str) {
                    match crate::media_item(p.into()) {
                        Ok(item) => {
                            let (name, duration) = (item.name.clone(), secs(item.duration));
                            let media_id = self.project.add_media(item);
                            done.push(json!({ "media_id": media_id, "name": name, "duration": duration }));
                        }
                        Err((_, why)) => done.push(json!({ "path": p, "error": why })),
                    }
                }
                self.changed("Imported")?;
                text(json!(done))
            }
            "list_timeline" => text(self.timeline()),
            "add_avatar" => {
                use retrocut_core::avatars::{Expression, Eyes, Look};
                let choice = string(a, "look")?;
                let look = Look::CHARACTERS.iter().flat_map(|family| {
                    std::iter::once(family).chain(family.styles())
                }).copied().find(|look| {
                    look.name().eq_ignore_ascii_case(&choice)
                        || serde_json::to_value(look).ok().and_then(|v| v.as_str().map(str::to_owned))
                            .is_some_and(|s| s.eq_ignore_ascii_case(&choice))
                }).ok_or("unknown avatar look")?;
                let at = Time::from_secs(num(a, "at")?);
                let end = self.project.timeline.duration();
                if at < Time::ZERO || at >= end {
                    return Err("avatar start must fall within the timeline".into());
                }
                let duration = a["duration"].as_f64().map(Time::from_secs)
                    .unwrap_or(Time::from_secs(5.0)).min(end - at);
                if duration <= Time::ZERO {
                    return Err("avatar duration must be positive".into());
                }
                let eyes = if let Some(name) = a["eyes"].as_str() {
                    Eyes::ALL.into_iter().find(|eyes| eyes.name().eq_ignore_ascii_case(name))
                        .ok_or("unknown eye style")?
                } else {
                    Eyes::Friendly
                };
                let expression = match a["expression"].as_str().unwrap_or("smile").to_ascii_lowercase().as_str() {
                    "smile" => Expression::Smile,
                    "neutral" => Expression::Neutral,
                    _ => return Err("unknown expression: use smile or neutral".into()),
                };
                let mut windows = Vec::new();
                if let Some(cues) = a["speech"].as_array() {
                    for pair in cues.chunks(2) {
                        let [start, stop] = pair else { return Err("speech needs start/end pairs".into()) };
                        let start = Time::from_secs(start.as_f64().ok_or("speech needs seconds")?);
                        let stop = Time::from_secs(stop.as_f64().ok_or("speech needs seconds")?);
                        if start < Time::ZERO || stop <= start || stop > duration {
                            return Err("speech window falls outside the avatar clip".into());
                        }
                        windows.push([start, stop]);
                    }
                }
                let id = self.edit(|timeline| {
                    let id = timeline.add_avatar(at, look)?;
                    let mut clip = timeline.avatars.last().expect("added avatar").clone();
                    clip.duration = duration;
                    clip.position = [
                        a["x"].as_f64().unwrap_or(f64::from(clip.position[0])).clamp(0.0, 1.0) as f32,
                        a["y"].as_f64().unwrap_or(f64::from(clip.position[1])).clamp(0.0, 1.0) as f32,
                    ];
                    clip.scale = a["scale"].as_f64().unwrap_or(f64::from(clip.scale)).clamp(0.08, 1.25) as f32;
                    clip.flip = a["flip"].as_bool().unwrap_or(false);
                    clip.speak = a["speak"].as_bool().unwrap_or(true);
                    clip.speech_windows = windows;
                    clip.eyes = eyes;
                    clip.expression = expression;
                    timeline.update_avatar(clip, at)?;
                    Ok(id)
                })?;
                self.changed(format!("Added avatar {}", look.name()))?;
                text(json!({ "avatar_id": id, "look": look.name() }))
            }
            "append_clip" | "connect_clip" => {
                let m = self.project.media(id(a, "media_id")?).cloned().ok_or("no media with that id (see project_info)")?;
                let source_in = Time::from_secs(a["source_in"].as_f64().unwrap_or(0.0));
                let length = if m.still || retrocut_media::background::is_generated(&m.path) || retrocut_core::effects::is_layer(&m.path) { Time::from_secs(24.0 * 3600.0) } else { m.duration };
                let duration = match a["duration"].as_f64() {
                    Some(d) => Time::from_secs(d),
                    None => (m.duration - source_in).min(crate::App::placement_duration(&m)),
                };
                if source_in < Time::ZERO || source_in + duration > length {
                    return Err(format!("that range runs past the end of the file ({} s long)", secs(m.duration)));
                }
                let clip_id = if name == "append_clip" {
                    let index = a["index"].as_u64().map_or(usize::MAX, |i| i as usize);
                    self.edit(|t| t.insert(index, m.id, &m.name, source_in, duration, length))?
                } else {
                    let at = Time::from_secs(num(a, "at")?);
                    let span = self.project.timeline.span_at(at).ok_or("no storyline clip at that time to attach to")?;
                    let default_lane = if m.has_video { 1 } else { -1 };
                    let lane = a["lane"].as_i64().map(|l| l as i32).filter(|&l| l != 0).unwrap_or(default_lane);
                    let linked = a["linked"].as_bool().unwrap_or(false);
                    self.edit(|t| {
                        let id = t.connect(span.id, at - span.start, m.id, &m.name, source_in, duration, lane)?;
                        t.set_linked(id, linked).map(|()| id)
                    })?
                };
                self.changed(format!("Added \"{}\" as clip {clip_id}", m.name))
            }
            "add_background" => {
                let size = a["size"].as_u64().map(|s| s as u32);
                let bg = crate::backgrounds_ui::from_kind(&string(a, "kind")?, a["colour"].as_str(), size)
                    .ok_or("unknown kind: use anton-retro, aurora, glass, orbs, ribbons, prism, dotwave, black, white, red, or colour with colour=#RRGGBB")?;
                let f = self.project.format();
                let fps = f.fps_num.max(1) as f64 / f.fps_den.max(1) as f64;
                let media_id = self.project.add_media(crate::backgrounds_ui::media_item(bg, (f.width, f.height), fps));
                let duration = Time::from_secs(a["duration"].as_f64().unwrap_or(crate::backgrounds_ui::DEFAULT_SECS).max(0.1));
                let forever = Time::from_secs(24.0 * 3600.0);
                let name = bg.name();
                let clip_id = match a["at"].as_f64() {
                    Some(at) => {
                        let at = Time::from_secs(at);
                        let span = self.project.timeline.span_at(at).ok_or("no storyline clip at that time to attach to")?;
                        self.edit(|t| t.connect(span.id, at - span.start, media_id, &name, Time::ZERO, duration, 1))?
                    }
                    None => self.edit(|t| t.insert(usize::MAX, media_id, &name, Time::ZERO, duration, forever))?,
                };
                self.changed(format!("Added {name} as clip {clip_id} (media {media_id})"))
            }
            "split_at" => {
                let at = Time::from_secs(num(a, "time")?);
                let (left, right) = self.edit(|t| t.split_at(at))?;
                self.changed(format!("Split into clips {left} and {right}"))
            }
            "trim_clip" => {
                let clip = id(a, "clip_id")?;
                let (front, back) = (a["start_delta"].as_f64().unwrap_or(0.0), a["end_delta"].as_f64().unwrap_or(0.0));
                let is_conn = self.project.timeline.connected.iter().any(|c| c.id == clip);
                let max_len = self.project.timeline.connected.iter().find(|c| c.id == clip)
                    .and_then(|c| self.project.media(c.media))
                    .map(|m| if m.still || retrocut_media::background::is_generated(&m.path) || retrocut_core::effects::is_layer(&m.path) { Time::from_secs(24.0 * 3600.0) } else { m.duration })
                    .unwrap_or(Time::from_secs(24.0 * 3600.0));
                self.edit(|t| {
                    if is_conn {
                        if front != 0.0 {
                            t.trim_connected_start(clip, Time::from_secs(front))?;
                        }
                        if back != 0.0 {
                            t.trim_connected_end(clip, Time::from_secs(back), max_len)?;
                        }
                    } else {
                        if front != 0.0 {
                            t.trim_start(clip, Time::from_secs(front))?;
                        }
                        if back != 0.0 {
                            t.trim_end(clip, Time::from_secs(back))?;
                        }
                    }
                    Ok(())
                })?;
                // A voice clip's new end must not cut off the end of a word
                // (the soft S of "updates"): lengthen it to where the sound
                // really stops, if the row has room. exact=true keeps the cut.
                if is_conn && back != 0.0 && !a["exact"].as_bool().unwrap_or(false) {
                    if let Some(add) = self.word_tail_room(clip) {
                        self.edit(|t| t.trim_connected_end(clip, Time::from_secs(add), max_len).map(|_| ()))?;
                        return self.changed(format!("Trimmed, plus {add:.2} s so the end of the word isn't cut off (pass exact=true to cut exactly)"));
                    }
                }
                self.changed("Trimmed")
            }
            "delete_clip" => {
                let ids = target_clip_ids(a)?;
                self.edit(|t| {
                    for clip in &ids {
                        t.remove(*clip).map(|_| ()).or_else(|_| t.remove_connected(*clip).map(|_| ()))?;
                    }
                    Ok(())
                })?;
                if ids.len() == 1 {
                    self.changed("Deleted")
                } else {
                    self.changed(format!("Deleted {} clip(s)", ids.len()))
                }
            }
            "move_clip" => {
                let clip = id(a, "clip_id")?;
                let is_conn = self.project.timeline.connected.iter().any(|c| c.id == clip);
                if is_conn {
                    let cur_start = self.project.timeline.connected.iter().find(|c| c.id == clip).and_then(|c| self.project.timeline.connected_start(c)).ok_or("no such connected clip")?;
                    let at = a["at"].as_f64().map(Time::from_secs).unwrap_or(cur_start);
                    let lane = a["lane"].as_i64().map(|l| l as i32);
                    self.edit(|t| t.move_connected(clip, at, lane))?;
                } else {
                    let index = id(a, "index")? as usize;
                    self.edit(|t| t.move_clip(clip, index))?;
                }
                self.changed("Moved")
            }
            "set_format" => {
                let want = string(a, "name")?.to_lowercase();
                let i = self.project.formats.iter().position(|f| f.name.to_lowercase().contains(&want)).ok_or("no format with that name (see project_info)")?;
                self.project.active_format = i;
                self.changed(format!("Format is now {}", self.project.formats[i].name))
            }
            "set_backdrop" => {
                use retrocut_media::background::{Background, BLURRED_CLIP, DEFAULT_SIZE};
                self.project.backdrop = match (a["kind"].as_str(), a["path"].as_str()) {
                    (Some("anton-retro"), _) => Some(Background::AntonRetro { size: DEFAULT_SIZE }.path()),
                    (Some("blurred-clip"), _) => Some(BLURRED_CLIP.into()),
                    (Some("none"), _) => None,
                    (Some(k), _) => return Err(format!("unknown backdrop kind {k}: use anton-retro, blurred-clip or none")),
                    (None, Some(p)) if !std::path::Path::new(p).is_file() => return Err(format!("{p} is not a file")),
                    (None, Some(p)) => Some(p.into()),
                    (None, None) => None,
                };
                self.changed("Backdrop set")
            }
            "render_frame" => {
                let plan = retrocut_playback::plan(&self.project);
                let f = self.project.format();
                let raw_t = if let Some(fr) = a["frame"].as_i64() {
                    Time::from_frames(fr.max(0), f.fps_num.max(1) as i64, f.fps_den.max(1) as i64)
                } else {
                    Time::from_secs(num(a, "time")?)
                };
                let t = raw_t.min(plan.duration - plan.frame()).max(Time::ZERO);
                // One frame, keeping its place inside any transition.
                let one = plan.frame_at(t).ok_or("the timeline is empty")?;
                let out = match a["path"].as_str() {
                    Some(p) => PathBuf::from(p),
                    None => std::env::temp_dir().join(format!("retrocut-frame-{}.png", std::process::id())),
                };
                // Half size by default to keep replies small; full=true renders native size.
                let size = if a["full"].as_bool() == Some(true) {
                    (f.width.max(2) / 2 * 2, f.height.max(2) / 2 * 2)
                } else {
                    (f.width / 4 * 2, f.height / 4 * 2)
                };
                let job = ExportJob {
                    plan: one,
                    size,
                    backdrop: self.project.backdrop.clone(),
                    captions: retrocut_core::captions::script(&self.project, size, &crate::fonts::ass_info),
                    overlay_from: t,
                    out: out.clone(),
                    encoder: Encoder::X264,
                };
                export(&job, |_, _| true)?;
                let png = std::fs::read(&out).map_err(|e| e.to_string())?;
                if a["path"].is_null() {
                    std::fs::remove_file(&out).ok();
                }
                Ok(json!([
                    { "type": "text", "text": format!("Frame at {} s ({})", secs(t), f.name) },
                    { "type": "image", "data": base64(&png), "mimeType": "image/png" },
                ]))
            }
            "export" => {
                let out = PathBuf::from(string(a, "path")?);
                crate::clean_ui::clean_now(&self.project);
                let f = self.project.format();
                let job = ExportJob {
                    plan: retrocut_playback::plan(&self.project),
                    size: (f.width, f.height),
                    backdrop: self.project.backdrop.clone(),
                    captions: retrocut_core::captions::script(&self.project, (f.width, f.height), &crate::fonts::ass_info),
                    overlay_from: Time::ZERO,
                    out: out.clone(),
                    encoder: match a["encoder"].as_str() {
                        Some("x264") => Encoder::X264,
                        Some("nvenc") => Encoder::Nvenc,
                        _ => retrocut_playback::hw::system_profile().fastest_h264(),
                    },
                };
                let report = export(&job, |_, _| true)?;
                self.last_export = Some((report.path.clone(), self.project.clone()));
                text(json!(format!("Exported and checked {} ({}; {})", report.path.display(), report.summary(), f.name)))
            }
            "export_for_phones" => {
                let dir = match a["folder"].as_str() {
                    Some(d) => PathBuf::from(d),
                    None => self.path.as_deref().and_then(Path::parent).map(Path::to_path_buf).ok_or("give a folder (the project isn't saved yet)")?,
                };
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                crate::clean_ui::clean_now(&self.project);
                let proj = crate::pages::phone_project(&self.project);
                let f = proj.format();
                let job = ExportJob {
                    plan: retrocut_playback::plan(&proj),
                    size: (f.width, f.height),
                    backdrop: proj.backdrop.clone(),
                    captions: retrocut_core::captions::script(&proj, (f.width, f.height), &crate::fonts::ass_info),
                    overlay_from: Time::ZERO,
                    out: crate::pages::phone_file(&dir, &self.project.name),
                    encoder: retrocut_playback::hw::system_profile().fastest_h264(),
                };
                let report = export(&job, |_, _| true)?;
                let files = crate::pages::copy_for_platforms(&report.path)?;
                let secs = proj.timeline.effective_duration().secs();
                text(json!({ "folder": dir, "files": files, "seconds": secs, "too_long_for": retrocut_core::platforms::too_long_for(secs), "checked": report.summary() }))
            }
            "quality_check" => text(self.quality_check(a)?),
            "list_transition_kinds" => {
                let kinds: Vec<Value> = retrocut_core::transitions::KINDS.iter().map(|(id, name, group)| json!({ "kind": id, "name": name, "group": group })).collect();
                text(json!(kinds))
            }
            "add_transition" => {
                let kind = a["kind"].as_str().unwrap_or(retrocut_core::transitions::DEFAULT_KIND).to_string();
                if !retrocut_core::transitions::is_kind(&kind) {
                    return Err(format!("unknown transition {kind} (see list_transition_kinds)"));
                }
                let clip = match (a["after_clip_id"].as_u64(), a["at"].as_f64()) {
                    (Some(c), _) => c,
                    (None, Some(at)) => self.project.timeline.cut_near(Time::from_secs(at)).ok_or("there is no cut yet (need two clips)")?.0,
                    _ => return Err("give after_clip_id or at".into()),
                };
                let len = Time::from_secs(a["duration"].as_f64().unwrap_or(retrocut_core::transitions::DEFAULT_SECS));
                let audio = a["audio"].as_bool().unwrap_or(true);
                let tid = self.edit(|t| {
                    let id = t.set_transition(clip, &kind, len)?;
                    if let Some(x) = t.transitions.iter_mut().find(|x| x.id == id) {
                        x.audio = audio;
                    }
                    Ok(id)
                })?;
                self.changed(format!("Added {} (transition {tid})", retrocut_core::transitions::name_of(&kind)))
            }
            "remove_transition" => {
                let tid = id(a, "transition_id")?;
                self.edit(|t| t.remove_transition(tid).map(|_| ()))?;
                self.changed("Removed transition")
            }
            "list_title_presets" => {
                let presets: Vec<Value> = retrocut_core::titles::presets().iter().map(|(id, name, text, _)| json!({ "preset": id, "name": name, "example_text": text })).collect();
                let fonts: Vec<&str> = crate::fonts::list().iter().map(|f| f.name).collect();
                text(json!({ "presets": presets, "fonts": fonts }))
            }
            "add_title" => {
                let preset = a["preset"].as_str().unwrap_or("basic");
                let (_, mut look) = retrocut_core::titles::preset(preset).ok_or("unknown preset (see list_title_presets)")?;
                apply_card_title_args(a, &mut look)?;
                let (body, at) = (string(a, "text")?, Time::from_secs(num(a, "at")?));
                let len = Time::from_secs(a["duration"].as_f64().unwrap_or(retrocut_core::titles::DEFAULT_SECS));
                let lane = a["lane"].as_u64().map(|n| (n as usize).max(1));
                let more = retrocut_core::titles::preset_companions(preset);
                let tid = self.edit(|t| {
                    let tid = t.add_title(at, len, &body, look)?;
                    if let Some(l) = lane {
                        let _ = t.update_title(tid, |x| x.lane = Some(l));
                    }
                    for (i, (text, look)) in more.into_iter().enumerate() {
                        let cid = t.add_title(at, len, text, look)?;
                        if let Some(l) = lane {
                            let _ = t.update_title(cid, |x| x.lane = Some(l + i + 1));
                        }
                    }
                    Ok(tid)
                })?;
                self.changed(format!("Added title {tid}"))
            }
            "edit_title" => {
                let tid = id(a, "title_id")?;
                let (fill, outline) = (hex_rgb_arg(a, "colour")?, hex_rgb_arg(a, "outline")?);
                let (grad_top, grad_bottom) = (hex_rgb_arg(a, "gradient_top")?, hex_rgb_arg(a, "gradient_bottom")?);
                let preset = match a["preset"].as_str() {
                    Some(p) => Some(retrocut_core::titles::preset(p).ok_or("unknown preset")?.1),
                    None => None,
                };
                if let Some(f) = a["font"].as_str() {
                    if crate::fonts::find(f).is_none() {
                        return Err(format!("font {f} is not installed (see list_title_presets)"));
                    }
                }
                let place = match a["place"].as_str() {
                    None => None,
                    Some(p) => Some(match p.to_lowercase().replace(['_', ' '], "-").as_str() {
                        "top-left" => (7, [0.06, 0.08]),
                        "top" => (8, [0.5, 0.08]),
                        "top-right" => (9, [0.94, 0.08]),
                        "left" => (4, [0.06, 0.5]),
                        "center" | "centre" | "middle" => (5, [0.5, 0.5]),
                        "right" => (6, [0.94, 0.5]),
                        "bottom-left" | "lower-left" => (1, [0.06, 0.92]),
                        "bottom" => (2, [0.5, 0.92]),
                        "bottom-right" | "lower-right" => (3, [0.94, 0.92]),
                        _ => return Err("place is top-left, top, top-right, left, center, right, bottom-left, bottom or bottom-right".into()),
                    }),
                };
                let anim = match a["animation"].as_str() {
                    None => None,
                    Some(n) => Some(retrocut_core::Anim::ALL.into_iter().find(|x| x.name().eq_ignore_ascii_case(n)).ok_or("animation is none, fade, pop, slide up or typewriter")?),
                };
                let mut check_card = retrocut_core::titles::TitleLook::default();
                apply_card_title_args(a, &mut check_card)?;
                self.edit(|t| {
                    t.update_title(tid, |x| {
                        if let Some(p) = preset {
                            x.look = p;
                        }
                        if let Some(s) = a["text"].as_str() {
                            x.text = s.to_string();
                        }
                        if let Some(f) = a["font"].as_str() {
                            x.look.font = f.to_string();
                        }
                        if let Some(sz) = a["size"].as_f64() {
                            x.look.size = (sz as f32 / 100.0).clamp(0.01, 0.4);
                        }
                        if let Some(c) = fill {
                            x.look.fill = c;
                        }
                        if let Some(c) = outline {
                            x.look.outline = c;
                        }
                        // Gradient: on/off, and either colour on its own
                        // changes (or turns on) the gradient.
                        let on = a["gradient"].as_bool().unwrap_or(x.look.gradient.is_some() || grad_top.is_some() || grad_bottom.is_some());
                        x.look.gradient = on.then(|| {
                            let (t0, b0) = x.look.gradient.unwrap_or((x.look.fill, x.look.fill.map(|c| (c as f32 * 0.55) as u8)));
                            (grad_top.unwrap_or(t0), grad_bottom.unwrap_or(b0))
                        });
                        if let Some(b) = a["boxed"].as_bool() {
                            x.look.boxed = b;
                            if b {
                                x.look.card = None;
                            }
                        }
                        let _ = apply_card_title_args(a, &mut x.look);
                        if let Some((anchor, pos)) = place {
                            (x.look.anchor, x.look.pos) = (anchor, pos);
                        }
                        // Free placement: x and y are fractions of the frame (0..1),
                        // anchor the point of the text put there (numpad 1..9).
                        if let Some(v) = a["x"].as_f64() {
                            x.look.pos[0] = (v as f32).clamp(-0.5, 1.5);
                        }
                        if let Some(v) = a["y"].as_f64() {
                            x.look.pos[1] = (v as f32).clamp(-0.5, 1.5);
                        }
                        if let Some(n) = a["anchor"].as_u64().filter(|n| (1..=9).contains(n)) {
                            x.look.anchor = n as u8;
                        }
                        if let Some(b) = a["shadow"].as_bool() {
                            x.look.shadow = b;
                            if !b {
                                x.look.outline_size = 0.0;
                            }
                        }
                        if let Some(an) = anim {
                            x.look.anim = an;
                        }
                        // How long the in animation takes (a quick fade or pop is 0.15-0.25 s).
                        if let Some(v) = a["anim_secs"].as_f64() {
                            x.look.anim_secs = (v as f32).clamp(0.0, 3.0);
                        }
                        // Impact entrance: "above" or "below" (falls or shoots in, hits,
                        // bounces, settles), or "none". Distance is a share of the frame's
                        // height, bounce 0 to 1. Made as keyframes, so it stays editable.
                        if let Some(side) = a["impact"].as_str() {
                            x.look.impact = match side {
                                "above" | "top" => Some(retrocut_core::titles::Impact { from_above: true, travel: 0.45, secs: 0.7, bounce: 0.8 }),
                                "below" | "bottom" => Some(retrocut_core::titles::Impact { from_above: false, travel: 0.45, secs: 0.7, bounce: 0.8 }),
                                _ => None,
                            };
                        }
                        if let Some(i) = x.look.impact.as_mut() {
                            if let Some(v) = a["impact_travel"].as_f64() {
                                i.travel = v as f32;
                            }
                            if let Some(v) = a["impact_secs"].as_f64() {
                                i.secs = v as f32;
                            }
                            if let Some(v) = a["impact_bounce"].as_f64() {
                                i.bounce = v as f32;
                            }
                        }
                        if a["impact"].is_string() || a["impact_travel"].is_number() || a["impact_secs"].is_number() || a["impact_bounce"].is_number() {
                            x.look.keys = x.look.impact.map(|i| i.keys()).unwrap_or_default();
                            if x.look.impact.is_some() {
                                x.look.anim = retrocut_core::Anim::None;
                            }
                        }
                        if let Some(d) = a["duration"].as_f64() {
                            x.duration = Time::from_secs(d);
                        }
                        if let Some(l) = a["lane"].as_u64() {
                            x.lane = if l == 0 { None } else { Some(l as usize) };
                        }
                    })?;
                    if let Some(at) = a["at"].as_f64() {
                        t.move_title(tid, Time::from_secs(at))?;
                    }
                    Ok(())
                })?;
                self.changed("Title changed")
            }
            "remove_title" => {
                let tid = id(a, "title_id")?;
                self.edit(|t| t.remove_title(tid).map(|_| ()))?;
                self.changed("Removed title")
            }
            "list_effects" => {
                let all: Vec<Value> = retrocut_core::effects::EFFECTS.iter().map(|(id, name, group, hint)| json!({ "effect": id, "name": name, "group": group, "does": hint })).collect();
                text(json!(all))
            }
            "add_effect" => {
                let ids = target_clip_ids(a)?;
                let word = string(a, "effect")?;
                let kind = effect_kind(&word).ok_or(format!("unknown effect {word} (see list_effects)"))?;
                let tl = &self.project.timeline;
                for &clip in &ids {
                    let media = tl.clip(clip).map(|c| (c.media, true)).or_else(|| tl.connected.iter().find(|c| c.id == clip).map(|c| (c.media, retrocut_core::timeline::is_picture_lane(c.lane))));
                    let Some((media, picture_lane)) = media else { return Err(format!("no clip {clip}")) };
                    if !picture_lane || !self.project.media(media).is_some_and(|m| m.has_video) {
                        return Err("effects go on clips with a picture (video, pictures, backgrounds)".into());
                    }
                }
                let mut fx = retrocut_core::Effect::new(kind);
                if let Some(amount) = a["amount"].as_f64() {
                    fx.amount = amount.clamp(0.0, 1.0) as f32;
                }
                let name = fx.name();
                self.edit(|t| {
                    for &clip in &ids {
                        t.effects_mut(clip).ok_or(retrocut_core::EditError::NoSuchClip(clip))?.push(fx.clone());
                    }
                    Ok(())
                })?;
                if ids.len() == 1 {
                    self.changed(format!("Added {name} to clip {}", ids[0]))
                } else {
                    self.changed(format!("Added {name} to {} clip(s)", ids.len()))
                }
            }
            "auto_frame" => {
                let ids = target_clip_ids(a)?;
                let strength = a["strength"].as_f64().unwrap_or(0.6).clamp(0.0, 1.0) as f32;
                let size = match a["size"].as_str() {
                    Some(s) => crate::footage_fix::DeviceSize::parse(s).ok_or(format!("size must be keep, small, medium or large, not {s}"))?,
                    None => crate::footage_fix::DeviceSize::Keep,
                };
                let new = crate::footage_fix::auto_frame_many(&self.project, &ids, strength, size)?;
                self.edit(|t| {
                    for (cid, m) in new {
                        *t.motion_mut(cid).ok_or(retrocut_core::EditError::NoSuchClip(cid))? = m;
                    }
                    Ok(())
                })?;
                self.changed(format!("Auto-framed {} clip(s)", ids.len()))
            }
            "match_tone" => {
                let ids = target_clip_ids(a)?;
                let reference = a["reference_clip_id"].as_u64().unwrap_or(ids[0]);
                let grades = crate::footage_fix::tone_matched(&self.project, &ids, reference)?;
                let n = grades.len();
                self.edit(|t| {
                    for (cid, g) in grades {
                        *t.grade_mut(cid).ok_or(retrocut_core::EditError::NoSuchClip(cid))? = g;
                    }
                    Ok(())
                })?;
                self.changed(format!("Matched the tone of {n} clip(s) to clip {reference}"))
            }
            "stabilize_clip" => {
                let clip = id(a,"clip_id")?;
                let source = self.project.timeline.clip(clip).map(|c| (c.media,c.source_in,c.duration))
                    .or_else(|| self.project.timeline.connected.iter().find(|c| c.id == clip).map(|c| (c.media,c.source_in,c.duration))).ok_or("No such clip")?;
                let item = self.project.media(source.0).filter(|m| m.has_video && !m.still && m.path.is_file()).ok_or("Select a real video clip to stabilize")?;
                let copy = crate::stabilization_ui::stabilized_copy(item.path.clone(),clip,source.1,source.2,crate::stabilization_ui::clip_speed(&self.project,clip),
                    a["smoothing"].as_u64().unwrap_or(30).min(120) as u32,
                    a["shakiness"].as_u64().unwrap_or(5).min(10) as u32,
                    a["accuracy"].as_u64().unwrap_or(9).min(15) as u32,
                    a["auto_zoom"].as_bool().unwrap_or(true),a["quick"].as_bool().unwrap_or(false))?;
                let media_duration = copy.duration;
                let media = crate::stabilization_ui::register_copy(&mut self.project,source.0,source.1,source.2,copy);
                self.edit(|timeline| {
                    if let Some(c) = timeline.clips.iter_mut().find(|c| c.id == clip) { c.media = media; c.source_in = Time::ZERO; c.media_duration = media_duration; }
                    else if let Some(c) = timeline.connected.iter_mut().find(|c| c.id == clip) { c.media = media; c.source_in = Time::ZERO; }
                    Ok(())
                })?;
                self.changed(format!("Stabilized clip {clip}; original preserved"))
            }
            "edit_effect" => {
                let clip = id(a, "clip_id")?;
                let kind = a["effect"].as_str().and_then(effect_kind);
                let idx = a["index"].as_u64().map(|i| i as usize);
                let amount = a["amount"].as_f64().map(|v| v.clamp(0.0, 1.0) as f32);
                let on = a["on"].as_bool();
                let key_at = a["key_at"].as_f64().map(Time::from_secs);
                let remove_at = a["remove_key_at"].as_f64().map(Time::from_secs);
                let clear = a["clear_keys"].as_bool().unwrap_or(false);
                let ease = if let Some(points) = a["bezier"].as_array() {
                    let values: Vec<f32> = points.iter().filter_map(|v| v.as_f64()).map(|v| v as f32).collect();
                    if values.len() != 4 || values.iter().any(|v| !v.is_finite() || !(0.0..=1.0).contains(v)) { return Err("bezier must contain four numbers from 0 to 1".into()); }
                    retrocut_core::Ease::Bezier([values[0], values[1], values[2], values[3]])
                } else {
                    match a["ease"].as_str().unwrap_or("ease in out").to_lowercase().replace(['&','-','_'], " ").split_whitespace().collect::<Vec<_>>().join(" ").as_str() {
                        "linear" => retrocut_core::Ease::Linear,
                        "ease in" | "in" => retrocut_core::Ease::EaseIn,
                        "ease out" | "out" => retrocut_core::Ease::EaseOut,
                        "ease in out" | "in out" | "ease" => retrocut_core::Ease::EaseInOut,
                        "hold" => retrocut_core::Ease::Hold,
                        _ => return Err("Unknown effect easing".into()),
                    }
                };
                if key_at.is_some_and(|t| t < Time::ZERO) { return Err("key_at must be nonnegative".into()); }
                let can_key = self.project.timeline.effects(clip).and_then(|list| idx.and_then(|i| list.get(i)).or_else(|| kind.and_then(|k| list.iter().rev().find(|e| e.kind == k))).or_else(|| if idx.is_none() && kind.is_none() { list.last() } else { None })).is_some_and(|e| e.supports_keys());
                if key_at.is_some() && !can_key { return Err("This effect does not support strength keyframes".into()); }
                self.edit(|t| {
                    let list = t.effects_mut(clip).ok_or(retrocut_core::EditError::NoSuchClip(clip))?;
                    let fx = if let Some(i) = idx {
                        list.get_mut(i)
                    } else if let Some(k) = kind {
                        list.iter_mut().rev().find(|e| e.kind == k)
                    } else {
                        list.last_mut()
                    };
                    let Some(fx) = fx else { return Err(retrocut_core::EditError::NothingThere) };
                    if clear { fx.amount = fx.amount_at(key_at.unwrap_or(Time::ZERO)); fx.keys.clear(); }
                    if let Some(at) = remove_at {
                        if let Some(time) = fx.keys.iter().find(|k| (k.at - at).secs().abs() <= 0.04).map(|k| k.at) { fx.remove_key(time); }
                    }
                    if let Some(at) = key_at {
                        let value = amount.unwrap_or_else(|| fx.amount_at(at));
                        if fx.keys.is_empty() && at > Time::ZERO { fx.set_key(Time::ZERO, fx.amount, ease); }
                        fx.set_key(at, value, ease);
                    } else if let Some(amt) = amount {
                        if fx.keys.is_empty() { fx.amount = amt; }
                        else { fx.set_key(Time::ZERO, amt, ease); }
                    }
                    if let Some(b) = on {
                        fx.on = b;
                    }
                    Ok(())
                })?;
                self.changed(format!("Updated effect on clip {clip}"))
            }
            "remove_effect" => {
                let clip = id(a, "clip_id")?;
                let all = a["all"].as_bool() == Some(true);
                let kind = a["effect"].as_str().and_then(effect_kind);
                let idx = a["index"].as_u64().map(|i| i as usize);
                self.edit(|t| {
                    let list = t.effects_mut(clip).ok_or(retrocut_core::EditError::NoSuchClip(clip))?;
                    if all {
                        list.clear();
                    } else if let Some(i) = idx {
                        if i >= list.len() {
                            return Err(retrocut_core::EditError::NothingThere);
                        }
                        list.remove(i);
                    } else if let Some(k) = kind {
                        let Some(pos) = list.iter().rposition(|e| e.kind == k) else {
                            return Err(retrocut_core::EditError::NothingThere);
                        };
                        list.remove(pos);
                    } else {
                        return Err(retrocut_core::EditError::NothingThere);
                    }
                    Ok(())
                })?;
                self.changed(format!("Removed effect from clip {clip}"))
            }
            "viewer_control" => {
                let has_cmd = a.get("time").is_some()
                    || a.get("frame").is_some()
                    || a.get("play").is_some()
                    || a.get("quality").is_some()
                    || a.get("undo").is_some()
                    || a.get("redo").is_some()
                    || a.get("second_screen").is_some();
                let target_win = self.path.as_ref().and_then(|p| self.windows.owner_of(p)).or_else(|| self.windows.windows().into_iter().next());
                let Some(w) = target_win else {
                    return Err("no open AntonCut window found".into());
                };
                let path_str = self.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                let msg = if has_cmd {
                    json!({
                        "op": "control",
                        "path": path_str,
                        "ai": self.client,
                        "seek": a["time"],
                        "frame": a["frame"],
                        "play": a["play"],
                        "quality": a["quality"],
                        "undo": a["undo"],
                        "redo": a["redo"],
                        "second_screen": a["second_screen"],
                    })
                } else {
                    json!({ "op": "state", "path": path_str, "ai": self.client })
                };
                let reply = w.ask(msg, crate::instances::SHORT)?;
                text(reply)
            }
            "add_marker" => {
                let title = string(a, "name")?;
                let f = self.project.format();
                let at = if let Some(fr) = a["frame"].as_i64() {
                    Time::from_frames(fr.max(0), f.fps_num.max(1) as i64, f.fps_den.max(1) as i64)
                } else {
                    Time::from_secs(num(a, "at")?)
                };
                let color = a["color"].as_u64().unwrap_or(0).min(5) as u8;
                let mid = self.edit(|t| Ok(t.add_marker(at, &title, color)))?;
                self.changed(format!("Added marker {mid} ({title})"))
            }
            "remove_marker" => {
                let all = a["all"].as_bool() == Some(true);
                let mid = a["marker_id"].as_u64();
                self.edit(|t| {
                    if all {
                        t.markers.clear();
                        Ok(())
                    } else if let Some(id) = mid {
                        if t.remove_marker(id) {
                            Ok(())
                        } else {
                            Err(retrocut_core::EditError::NoSuchClip(id))
                        }
                    } else {
                        Err(retrocut_core::EditError::NothingThere)
                    }
                })?;
                self.changed("Removed marker")
            }
            "export_chapters" => {
                text(json!({
                    "chapters": self.project.timeline.youtube_chapters(),
                    "count": self.project.timeline.markers.len(),
                }))
            }
            "create_graphic" => {
                let f = self.project.format();
                let (w, h) = (f.width.max(64), f.height.max(64));
                let raw_name = a["name"].as_str().or_else(|| a["title"].as_str()).unwrap_or("Custom Graphic");
                let safe: String = raw_name
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                    .collect();
                let base_dir = self
                    .path
                    .as_ref()
                    .and_then(|p| p.parent().map(|d| d.join("graphics")))
                    .unwrap_or_else(|| std::env::temp_dir().join("antoncut_graphics"));
                std::fs::create_dir_all(&base_dir).map_err(|e| e.to_string())?;
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                let out_png = base_dir.join(format!("{safe}_{stamp}.png"));
                let py_script = build_graphic_python(a, &out_png, (w, h));
                let py_file = std::env::temp_dir().join(format!("antoncut_gen_{}.py", std::process::id()));
                std::fs::write(&py_file, py_script).map_err(|e| e.to_string())?;
                let output = retrocut_media::command("python")
                    .arg("-I")
                    .arg(&py_file)
                    .output()
                    .map_err(|e| format!("failed to run python for graphic generation: {e}"))?;
                let _ = std::fs::remove_file(&py_file);
                if !output.status.success() || !out_png.is_file() {
                    let err = String::from_utf8_lossy(&output.stderr);
                    return Err(format!("create_graphic script failed: {err}"));
                }
                let mut item = crate::media_item(out_png.clone()).map_err(|(_, e)| e)?;
                item.name = raw_name.to_string();
                let media_id = self.project.add_media(item);
                let mut clip_id = None;
                if let Some(at_s) = a["at"].as_f64() {
                    let at = Time::from_secs(at_s.max(0.0));
                    let dur = Time::from_secs(a["duration"].as_f64().unwrap_or(4.0).max(0.1));
                    let lane = a["lane"].as_i64().map(|l| l as i32).filter(|&l| l != 0).unwrap_or(2);
                    let span = self
                        .project
                        .timeline
                        .span_at(at)
                        .or_else(|| self.project.timeline.spans().last().copied())
                        .ok_or("no storyline clip on timeline to attach graphic to")?;
                    let cid = self.edit(|t| {
                        let id = t.connect(span.id, (at - span.start).max(Time::ZERO), media_id, raw_name, Time::ZERO, dur, lane)?;
                        if let Some(m) = t.motion_mut(id) {
                            if let Some(p) = a["preset"].as_str() {
                                if let Some(pm) = retrocut_core::motion::Motion::preset(p, dur) {
                                    *m = pm;
                                }
                            }
                            if let Some(x) = a["x"].as_f64() {
                                m.base.pos[0] = x as f32;
                            }
                            if let Some(y) = a["y"].as_f64() {
                                m.base.pos[1] = y as f32;
                            }
                            if let Some(sc) = a["scale"].as_f64() {
                                m.base.scale = (sc as f32).max(0.02);
                            }
                        }
                        Ok(id)
                    })?;
                    clip_id = Some(cid);
                }
                self.changed(format!("Created graphic \"{raw_name}\" (media {media_id}{})", clip_id.map_or(String::new(), |c| format!(", clip {c}"))))?;
                text(json!({
                    "path": out_png,
                    "media_id": media_id,
                    "clip_id": clip_id,
                }))
            }
            "set_look" => {
                use retrocut_core::{Grade, Palette};
                let f = |k: &str, lo: f64, hi: f64| a[k].as_f64().map(|v| v.clamp(lo, hi) as f32);
                let point = |k: &str| -> Result<Option<[f32; 2]>, String> {
                    let Some(v) = a[k].as_array() else { return Ok(None) };
                    let xs: Vec<f32> = v.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect();
                    let [x, y] = xs[..] else { return Err(format!("`{k}` must be [x, y]")) };
                    let len = (x * x + y * y).sqrt();
                    Ok(Some(if len > 1.0 { [x / len, y / len] } else { [x, y] }))
                };
                let key = |s: &str| s.to_lowercase().replace(['&', '-', '_', ' '], "");
                let look = match a["look"].as_str() {
                    None => None,
                    Some(n) => Some(crate::look_ui::colour_looks().into_iter().find(|(x, _)| key(x) == key(n)).ok_or(format!("unknown look {n}"))?.1),
                };
                let retro = match a["retro"].as_str() {
                    None => None,
                    Some(n) if key(n) == "none" => Some(Grade::default()),
                    Some(n) => Some(Grade::retro_presets().into_iter().find(|(x, _)| key(x) == key(n)).ok_or(format!("unknown retro look {n}"))?.1),
                };
                let palette = match a["palette"].as_str() {
                    None => None,
                    Some(p) => Some(match key(p).as_str() {
                        "full" | "fullcolour" | "fullcolor" => Palette::Full,
                        "mono" | "bw" | "blackwhite" | "blackandwhite" => Palette::Mono,
                        "sepia" => Palette::Sepia,
                        "gameboy" => Palette::GameBoy,
                        "8bit" | "eightbit" => Palette::EightBit,
                        _ => return Err(format!("unknown palette {p}")),
                    }),
                };
                let lut = match a["lut"].as_str() {
                    None => None,
                    Some("") => Some(None),
                    Some(p) => {
                        let text = std::fs::read_to_string(p).map_err(|e| format!("could not read {p}: {e}"))?;
                        if !text.contains("LUT_3D_SIZE") || p.contains('\'') {
                            return Err("lut must be a 3D .cube file with no ' in its path".into());
                        }
                        Some(Some(PathBuf::from(p)))
                    }
                };
                let (sh, mi, hi) = (point("shadows")?, point("midtones")?, point("highlights")?);
                let mut curves: Vec<(usize, Vec<[f32; 2]>)> = Vec::new();
                for (i, k) in ["curve_master", "curve_red", "curve_green", "curve_blue"].iter().enumerate() {
                    let Some(text) = a[*k].as_str() else { continue };
                    let mut pts = Vec::new();
                    for pair in text.split_whitespace() {
                        let (x, y) = pair.split_once('/').ok_or(format!("`{k}` points look like 0.5/0.6"))?;
                        let (x, y): (f32, f32) = (x.parse().map_err(|_| format!("bad number in {k}"))?, y.parse().map_err(|_| format!("bad number in {k}"))?);
                        pts.push([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]);
                    }
                    curves.push((i, pts));
                }
                let range = match a["range"].as_str() {
                    None => None,
                    Some(r) => Some(retrocut_core::grade::RANGES.iter().position(|(_, name, _)| key(name) == key(r) || key(name).trim_end_matches('s') == key(r)).ok_or(format!("unknown range {r}"))?),
                };
                let mask_shape = match a["mask"].as_str() {
                    None => None,
                    Some(m) => Some(match key(m).as_str() {
                        "none" | "off" | "" => None,
                        "oval" | "circle" | "ellipse" => Some(retrocut_core::grade::MaskShape::Oval),
                        "box" | "rectangle" | "rect" => Some(retrocut_core::grade::MaskShape::Box),
                        _ => return Err(format!("unknown mask {m}")),
                    }),
                };
                let (mc, ms) = (point("mask_center")?, a["mask_size"].as_array().map(|v| v.iter().filter_map(|x| x.as_f64()).map(|x| (x as f32).clamp(0.02, 1.0)).collect::<Vec<f32>>()));
                let apply = |g: &mut Grade| {
                    if a["reset"].as_bool() == Some(true) {
                        *g = Grade::default();
                    }
                    if let Some(l) = &look {
                        let mut n = l.clone();
                        n.take_retro(g);
                        n.lut = g.lut.take();
                        *g = n;
                    }
                    if let Some(r) = &retro {
                        g.take_retro(r);
                    }
                    if let Some(v) = f("exposure", -2.0, 2.0) { g.exposure = v; }
                    if let Some(v) = f("contrast", -1.0, 1.0) { g.contrast = v; }
                    if let Some(v) = f("saturation", -1.0, 1.0) { g.saturation = v; }
                    if let Some(v) = f("temperature", -1.0, 1.0) { g.temperature = v; }
                    if let Some(v) = f("tint", -1.0, 1.0) { g.tint = v; }
                    if let Some(p) = sh { g.shadows = p; }
                    if let Some(p) = mi { g.midtones = p; }
                    if let Some(p) = hi { g.highlights = p; }
                    if let Some(l) = &lut { g.lut = l.clone(); }
                    for (i, pts) in &curves {
                        *g.curves.channel_mut(*i) = pts.clone();
                    }
                    if let Some(i) = range {
                        if let Some(v) = f("range_hue", -180.0, 180.0) { g.ranges[i][0] = v / 180.0; }
                        if let Some(v) = f("range_saturation", -1.0, 1.0) { g.ranges[i][1] = v; }
                        if let Some(v) = f("range_lightness", -1.0, 1.0) { g.ranges[i][2] = v; }
                    }
                    if let Some(shape) = mask_shape {
                        g.mask = shape.map(|s| retrocut_core::grade::Mask { shape: s, ..g.mask.clone().unwrap_or_default() });
                    }
                    if let Some(m) = &mut g.mask {
                        if let Some(c) = mc { m.center = [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0)]; }
                        if let Some(s) = ms.as_ref().filter(|s| s.len() == 2) { m.size = [s[0], s[1]]; }
                        if let Some(v) = f("mask_feather", 0.0, 1.0) { m.feather = v; }
                        if let Some(v) = a["mask_invert"].as_bool() { m.invert = v; }
                    }
                    if let Some(p) = palette { g.palette = p; }
                    if let Some(v) = a["pixel_rows"].as_u64() { g.pixel_rows = if v == 0 { 0 } else { v.clamp(60, 480) as u32 }; }
                    if let Some(v) = f("scanlines", 0.0, 1.0) { g.scanlines = v; }
                    if let Some(v) = f("vignette", 0.0, 1.0) { g.vignette = v; }
                    if let Some(v) = f("grain", 0.0, 1.0) { g.grain = v; }
                };
                let ids: Vec<u64> = if a["all"].as_bool() == Some(true) {
                    let p = &self.project;
                    let video = |m| p.media(m).is_some_and(|x| x.has_video);
                    p.timeline.clips.iter().filter(|c| video(c.media)).map(|c| c.id).chain(p.timeline.connected.iter().filter(|c| retrocut_core::timeline::is_picture_lane(c.lane) && video(c.media)).map(|c| c.id)).collect()
                } else {
                    target_clip_ids(a)?
                };
                if ids.is_empty() {
                    return Err("there are no video clips".into());
                }
                self.edit(|t| {
                    for i in &ids {
                        apply(t.grade_mut(*i).ok_or(retrocut_core::EditError::NoSuchClip(*i))?);
                    }
                    Ok(())
                })?;
                let g = self.project.timeline.grade(ids[0]).cloned().unwrap_or_default();
                let what = if g.is_neutral() { "no look".to_string() } else { serde_json::to_string(&g).unwrap_or_default() };
                self.changed(&format!("Set the look on {} clip(s): {what}", ids.len()))
            }
            "set_sound" => {
                let f = |k: &str, lo: f64, hi: f64| a[k].as_f64().map(|v| v.clamp(lo, hi) as f32);
                let apply = |s: &mut retrocut_core::Sound| {
                    if a["reset"].as_bool() == Some(true) {
                        *s = Default::default();
                    }
                    if let Some(v) = f("volume_db", -60.0, 12.0) { s.gain_db = v; }
                    if let Some(v) = a["mute"].as_bool() { s.mute = v; }
                    if let Some(v) = f("fade_in", 0.0, 600.0) { s.fade_in = v; }
                    if let Some(v) = f("fade_out", 0.0, 600.0) { s.fade_out = v; }
                    if let Some(v) = f("denoise", 0.0, 1.0) { s.denoise = v; }
                    if let Some(v) = a["voice"].as_bool() { s.voice = v; }
                    if let Some(v) = f("bass", -12.0, 12.0) { s.bass = v; }
                    if let Some(v) = f("treble", -12.0, 12.0) { s.treble = v; }
                    if let Some(v) = a["duck"].as_bool() { s.duck = v; }
                };
                let ids: Vec<u64> = if a["all"].as_bool() == Some(true) {
                    let p = &self.project;
                    let audio = |m| p.media(m).is_some_and(|x| x.has_audio);
                    p.timeline.clips.iter().filter(|c| audio(c.media)).map(|c| c.id).chain(p.timeline.connected.iter().filter(|c| audio(c.media)).map(|c| c.id)).collect()
                } else {
                    target_clip_ids(a)?
                };
                if ids.is_empty() {
                    return Err("there are no clips with sound".into());
                }
                self.edit(|t| {
                    for i in &ids {
                        apply(t.sound_mut(*i).ok_or(retrocut_core::EditError::NoSuchClip(*i))?);
                    }
                    Ok(())
                })?;
                let s = self.project.timeline.sound(ids[0]).cloned().unwrap_or_default();
                let what = if s.is_neutral() { "as recorded".to_string() } else { serde_json::to_string(&s).unwrap_or_default() };
                self.changed(&format!("Set the sound on {} clip(s): {what}", ids.len()))
            }
            "set_mix" => {
                use retrocut_core::Loudness;
                let f = |k: &str, lo: f64, hi: f64| a[k].as_f64().map(|v| v.clamp(lo, hi) as f32);
                let mut mix = self.project.timeline.mix.clone();
                if let Some(lane) = a["track"].as_i64() {
                    let lane = lane as i32;
                    if let Some(v) = f("track_db", -60.0, 12.0) {
                        if v == 0.0 { mix.tracks.remove(&lane); } else { mix.tracks.insert(lane, v); }
                    }
                    if let Some(m) = a["track_mute"].as_bool() {
                        mix.muted.retain(|x| *x != lane);
                        if m { mix.muted.push(lane); }
                    }
                    if let Some(m) = a["track_solo"].as_bool() {
                        mix.solo.retain(|x| *x != lane);
                        if m { mix.solo.push(lane); }
                    }
                    // The track's EQ and compressor: a preset, then any single setting.
                    let mut fx = mix.track_fx.get(&lane).copied().unwrap_or_default();
                    if let Some(name) = a["track_fx"].as_str() {
                        fx = retrocut_core::sound::TrackFx::PRESETS.iter().find(|(n, ..)| n.eq_ignore_ascii_case(name)).map(|(_, p, _)| *p)
                            .ok_or(format!("unknown track_fx {name} (Flat, Voice, Music under voice, Game sound)"))?;
                    }
                    if let Some(v) = f("track_low", -12.0, 12.0) { fx.low = v; }
                    if let Some(v) = f("track_mid", -12.0, 12.0) { fx.mid = v; }
                    if let Some(v) = f("track_high", -12.0, 12.0) { fx.high = v; }
                    if let Some(v) = f("track_comp", 0.0, 1.0) { fx.comp = v; }
                    if fx.is_flat() { mix.track_fx.remove(&lane); } else { mix.track_fx.insert(lane, fx); }
                }
                if let Some(v) = f("master_db", -30.0, 12.0) { mix.master_db = v; }
                if let Some(v) = f("duck_db", 3.0, 30.0) { mix.duck_db = v; }
                if let Some(l) = a["loudness"].as_str() {
                    mix.loudness = match l.to_lowercase().as_str() {
                        "off" | "none" => Loudness::Off,
                        "web" | "youtube" | "-14" => Loudness::Web,
                        "podcast" | "-16" => Loudness::Podcast,
                        "tv" | "broadcast" | "-23" => Loudness::Broadcast,
                        _ => return Err(format!("unknown loudness {l} (off, web, podcast, tv)")),
                    };
                    mix.measured_db = None;
                }
                let mut note = String::new();
                if a["measure"].as_bool() == Some(true) {
                    let mut p = self.project.clone();
                    p.timeline.mix = mix.clone();
                    match retrocut_playback::export::measure_loudness(&retrocut_playback::plan(&p), |_| true)? {
                        Some((i, tp)) => {
                            mix.measured_db = mix.loudness.lufs().map(|t| retrocut_playback::export::loudness_gain(i, t));
                            note = format!(" Measured {i:.1} LUFS, true peak {tp:.1} dBTP.");
                        }
                        None => note = " The mix is silent.".into(),
                    }
                }
                self.edit(|t| {
                    t.mix = mix;
                    Ok(())
                })?;
                let m = &self.project.timeline.mix;
                self.changed(&format!("Mix: master {:+.1} dB, ducking -{:.0} dB, loudness {}.{note}", m.master_db, m.duck_db, m.loudness.name()))
            }
            "set_motion" => {
                use retrocut_core::{Ease, Motion};
                let clip = id(a, "clip_id")?;
                let tl = &self.project.timeline;
                let len = tl.clips.iter().find(|c| c.id == clip).map(|c| c.duration).or_else(|| tl.connected.iter().find(|c| c.id == clip).map(|c| c.duration)).ok_or(format!("no clip with id {clip}"))?;
                let mut m = tl.motion(clip).cloned().unwrap_or_default();
                if let Some(p) = a["preset"].as_str() {
                    let name = Motion::presets().into_iter().find(|x| x.eq_ignore_ascii_case(p)).ok_or(format!("unknown preset {p}"))?;
                    m = Motion::preset(name, len).unwrap();
                }
                if a["clear_keys"].as_bool() == Some(true) {
                    m.base = m.at(0.0);
                    m.keys.clear();
                }
                if let Some(t) = a["remove_key_at"].as_f64() {
                    m.remove_key(Time::from_secs(t));
                }
                let f = |k: &str| a[k].as_f64().map(|v| v as f32);
                let any = ["x", "y", "scale", "stretch", "rotation", "opacity", "crop"].iter().any(|k| !a[*k].is_null());
                let key_at = a["key_at"].as_f64().map(|t| Time::from_secs(t.clamp(0.0, len.secs())));
                if any || key_at.is_some() {
                    let at = key_at.unwrap_or(Time::ZERO);
                    let mut v = m.at(at.secs());
                    if let Some(x) = f("x") { v.pos[0] = x.clamp(-2.0, 2.0); }
                    if let Some(y) = f("y") { v.pos[1] = y.clamp(-2.0, 2.0); }
                    if let Some(s) = f("scale") { v.scale = s.clamp(0.01, 10.0); }
                    if let Some(s) = f("stretch") { v.stretch = s.clamp(0.1, 10.0); }
                    if let Some(r) = f("rotation") { v.rotation = r.clamp(-36000.0, 36000.0); }
                    if let Some(o) = f("opacity") { v.opacity = o.clamp(0.0, 1.0); }
                    if let Some(c) = a["crop"].as_array() {
                        let c: Vec<f32> = c.iter().filter_map(|x| x.as_f64()).map(|x| (x as f32).clamp(0.0, 0.45)).collect();
                        if c.len() != 4 {
                            return Err("crop is [left, top, right, bottom]".into());
                        }
                        v.crop = [c[0], c[1], c[2], c[3]];
                    }
                    match key_at {
                        Some(t) => m.add_key(t, v),
                        None => m.set_at(Time::ZERO, v),
                    }
                    let ease = match (a["ease"].as_str(), a["bezier"].as_array()) {
                        (_, Some(b)) => {
                            let b: Vec<f32> = b.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect();
                            if b.len() != 4 {
                                return Err("bezier is [x1, y1, x2, y2]".into());
                            }
                            Some(Ease::Bezier([b[0], b[1], b[2], b[3]]))
                        }
                        (Some(e), None) => Some(match e.to_lowercase().replace(['&', '-', '_'], " ").split_whitespace().collect::<Vec<_>>().join(" ").as_str() {
                            "linear" => Ease::Linear,
                            "ease in" | "in" => Ease::EaseIn,
                            "ease out" | "out" => Ease::EaseOut,
                            "ease in ease out" | "ease in out" | "ease in   out" | "in out" | "ease" => Ease::EaseInOut,
                            "hold" => Ease::Hold,
                            _ => return Err(format!("unknown ease {e}")),
                        }),
                        (None, None) => None,
                    };
                    if let (Some(e), Some(t)) = (ease, key_at) {
                        if let Some(k) = m.keys.iter_mut().find(|k| (k.at - t).secs().abs() < 1e-3) {
                            k.ease = e;
                        }
                    }
                }
                let keys = m.keys.len();
                self.edit(|t| {
                    *t.motion_mut(clip).ok_or(retrocut_core::EditError::NoSuchClip(clip))? = m;
                    Ok(())
                })?;
                let m = self.project.timeline.motion(clip).cloned().unwrap_or_default();
                let b = m.at(0.0);
                self.changed(&format!(
                    "Motion on clip {clip}: {} at the start: x {:.2}, y {:.2}, scale {:.2}, rotation {:.0}°, opacity {:.2}",
                    if keys > 0 { format!("{keys} keyframe(s);") } else { "no keyframes;".into() },
                    b.pos[0], b.pos[1], b.scale, b.rotation, b.opacity
                ))
            }
            "link_clip" => {
                let (clip, linked) = (id(a, "clip_id")?, a["linked"].as_bool().unwrap_or(true));
                self.edit(|t| t.set_linked(clip, linked))?;
                self.changed(if linked { "Linked" } else { "Unlinked" })
            }
            "bring_section" => {
                let src = retrocut_core::Project::load(std::path::Path::new(&string(a, "from_project")?)).map_err(|e| e.to_string())?;
                let want = string(a, "section")?;
                let gid = self
                    .project
                    .timeline
                    .groups
                    .iter()
                    .find(|g| g.name.eq_ignore_ascii_case(&want) || g.id.to_string() == want)
                    .or_else(|| self.project.timeline.groups.iter().find(|g| g.name.to_lowercase().contains(&want.to_lowercase())))
                    .map(|g| g.id)
                    .ok_or(format!("no section called \"{want}\""))?;
                let (from, to) = (Time::from_secs(num(a, "from")?), Time::from_secs(num(a, "to")?));
                let before = self.project.clone();
                let got = match self.project.bring_section(&src, from, to, gid) {
                    Ok(g) => g,
                    Err(e) => {
                        self.project = before;
                        return Err(e.to_string());
                    }
                };
                self.changed(json!({ "brought_clips": got.clips, "removed_clips": got.removed, "old_length": got.old_len.secs(), "new_length": got.new_len.secs() }).to_string())
            }
            "group_clips" => {
                let clips: Vec<u64> = a["clip_ids"].as_array().ok_or("`clip_ids` (a list of clip ids) is required")?.iter().filter_map(Value::as_u64).collect();
                let name = a["name"].as_str().map(str::to_string).unwrap_or_else(|| format!("Section {}", self.project.timeline.groups.len() + 1));
                let gid = self.edit(|t| t.make_group(&name, &clips))?;
                self.changed(format!("Grouped as \"{name}\" (group {gid})"))
            }
            "build_top10" => {
                if retrocut_core::top10::entries(&self.project.script).is_empty() {
                    self.project.script = retrocut_core::top10::skeleton(10);
                }
                let list = retrocut_core::top10::entries(&self.project.script);
                let layout = crate::sections::top10_layout(&mut self.project);
                let built = self.edit(|t| t.build_top10(&list, &layout))?;
                let made: Vec<Value> = built.iter().zip(&list).map(|(b, e)| json!({ "section": e.section_name(), "group_id": b.group, "slot_clip_id": b.slot, "card_title_id": b.card })).collect();
                self.changed(json!({ "made": made }).to_string())
            }
            "missing_from_recording" => {
                if self.project.transcripts.is_empty() {
                    return Err("no captions yet: transcribe the recordings first".into());
                }
                let heard: Vec<String> = retrocut_core::captions::spoken(&self.project).0.into_iter().map(|w| w.text).collect();
                let cover = retrocut_core::script::coverage(&self.project.script, &heard);
                let sections: Vec<Value> = cover
                    .iter()
                    .map(|c| json!({
                        "section": c.heading,
                        "lines": c.lines.len(),
                        "missing": c.missing().map(|l| l.text.clone()).collect::<Vec<_>>(),
                        "redo": c.redo().map(|l| json!({ "line": l.text, "missed": l.missed })).collect::<Vec<_>>(),
                    }))
                    .collect();
                let missing: usize = cover.iter().map(|c| c.missing().count()).sum();
                text(json!({ "missing_lines": missing, "sections": sections }))
            }
            "fit_sections_to_voice" => {
                let tail = Time::from_secs(a["tail"].as_f64().unwrap_or(crate::sections::TOP10_TAIL));
                let n = self.edit(|t| t.fit_all_sections_to_voice(tail))?;
                self.changed(format!("Fitted {n} sections to their voice"))
            }
            "rename_group" => {
                let (gid, name) = (id(a, "group_id")?, string(a, "name")?);
                self.edit(|t| t.rename_group(gid, &name))?;
                self.changed("Renamed")
            }
            "move_group" => {
                let (gid, index) = (id(a, "group_id")?, id(a, "index")? as usize);
                self.edit(|t| t.move_group(gid, index))?;
                self.changed("Moved section")
            }
            "ungroup" => {
                let gid = id(a, "group_id")?;
                self.edit(|t| t.ungroup(gid))?;
                self.changed("Ungrouped")
            }
            "delete_group" => {
                let gid = id(a, "group_id")?;
                self.edit(|t| t.delete_group(gid))?;
                self.changed("Deleted section")
            }
            "list_scripts" => {
                let built: Vec<Value> = retrocut_core::scripts::BUILT_IN.iter().map(|b| json!({ "id": b.id, "name": b.name, "about": b.about, "steps": b.steps, "built_in": true })).collect();
                let mine: Vec<Value> = crate::user_scripts::load_all().iter().map(|u| json!({ "name": u.name, "about": u.about, "steps": u.steps, "built_in": false })).collect();
                text(json!({ "scripts": built.into_iter().chain(mine).collect::<Vec<_>>(), "folder": crate::user_scripts::folder() }))
            }
            "run_script" => {
                let name = string(a, "name")?;
                let before = self.project.clone();
                let picked = crate::user_scripts::Picked {
                    selected: ["title_ids", "clip_ids"].iter().flat_map(|key| {
                        a[*key].as_array().into_iter().flatten().filter_map(Value::as_u64)
                    }).collect(),
                    playhead: Time::from_secs(a["at"].as_f64().unwrap_or(0.0)),
                };
                match crate::user_scripts::run_on(&mut self.project, &name, &picked) {
                    Ok(lines) => self.changed(lines.join("; ")),
                    Err(e) => {
                        self.project = before;
                        Err(e)
                    }
                }
            }
            "save_script" => {
                let s = json!({ "name": string(a, "name")?, "about": a["about"].as_str().unwrap_or(""), "steps": a["steps"].clone() });
                let script = crate::user_scripts::parse(&s.to_string())?;
                let path = crate::user_scripts::save(&script)?;
                text(json!(format!("Saved \"{}\" to {}. It shows in the Scripts tab.", script.name, path.display())))
            }
            "set_frame_rate" => {
                let (label, n, d) = retrocut_core::Format::nearest_rate(num(a, "fps")?);
                self.project.set_fps(n, d);
                self.changed(format!("Frame rate is now {label} fps"))
            }
            "relink_missing" => {
                let lost: Vec<_> = self.project.media.iter().filter(|m| crate::relink::is_lost(&m.path)).cloned().collect();
                if lost.is_empty() {
                    return text(json!("No files are missing."));
                }
                // Nearby places first; every drive only when asked, as that can take minutes.
                let everywhere = a["everywhere"].as_bool().unwrap_or(false);
                let roots = crate::relink::search_roots(&self.project, self.path.as_deref(), &Settings::load().libraries, everywhere);
                let found = crate::relink::search(&lost, &roots, &std::sync::atomic::AtomicBool::new(false));
                crate::relink::apply(&mut self.project, &found);
                self.changed("Relinked")?;
                let still: Vec<_> = lost.iter().filter(|m| !found.iter().any(|f| f.0 == m.id)).map(|m| m.path.clone()).collect();
                text(json!({ "linked": found.iter().map(|f| f.1.clone()).collect::<Vec<_>>(), "still_missing": still }))
            }
            "transcribe" => {
                let again = a["again"].as_bool().unwrap_or(false);
                let all = a["all"].as_bool().unwrap_or(false);
                let named: Vec<u64> = a["media_ids"].as_array().map(|v| v.iter().filter_map(|x| x.as_u64()).collect()).unwrap_or_default();
                let ids = transcribe_targets(&self.project, a["media_id"].as_u64(), &named, all)?;
                let win = self.window.as_ref().map(|l| l.window.clone());
                let client = self.client.clone();
                for id in ids {
                    let Some(m) = self.project.media(id).filter(|m| m.has_audio).cloned() else { continue };
                    if again || !self.project.transcripts.contains_key(&id) {
                        // How far it is, in the open window's AI note, about once a second.
                        let started = std::time::Instant::now();
                        let mut told = std::time::Instant::now() - std::time::Duration::from_secs(2);
                        let heard = retrocut_media::transcribe::transcribe(&m.path, |part| {
                            if let Some(w) = win.as_ref().filter(|_| told.elapsed().as_secs_f32() >= 1.0) {
                                told = std::time::Instant::now();
                                let left = crate::captions_ui::time_left(started.elapsed().as_secs_f32(), part).map(|l| format!(", {l}")).unwrap_or_default();
                                let label = format!("Listening to {}: {:.0}%{left}", m.name, part * 100.0);
                                w.ask(json!({ "op": "ai", "state": "busy", "label": label, "ai": client }), crate::instances::SHORT).ok();
                            }
                            true
                        })?;
                        let words = heard.into_iter().map(|(text, s, e)| retrocut_core::Word { text, start: Time::from_secs(s), end: Time::from_secs(e) }).collect();
                        self.project.transcripts.insert(id, words);
                    }
                }
                self.changed("Transcribed")?;
                text(self.captions())
            }
            "list_captions" => text(self.captions()),
            "voice_off_main_track" => {
                let lane = a["lane"].as_i64().map(|l| l as i32).filter(|&l| l < 0).unwrap_or(-1);
                let only: Option<Vec<u64>> = a["clip_ids"].as_array().map(|v| v.iter().filter_map(|x| x.as_u64()).collect());
                let sound_only = |id: u64, p: &Project| p.media(id).is_some_and(|m| m.has_audio && !m.has_video);
                let picks: Vec<u64> = self
                    .project
                    .timeline
                    .clips
                    .iter()
                    .filter(|c| only.as_ref().map_or(true, |o| o.contains(&c.id)) && sound_only(c.media, &self.project))
                    .map(|c| c.id)
                    .collect();
                if picks.is_empty() {
                    return Err("no sound-only clips on the main track".into());
                }
                // One black picture, reused for every placeholder.
                let black = match self.project.media.iter().find(|m| m.path.to_string_lossy() == "antoncut-bg:color/000000").map(|m| m.id) {
                    Some(id) => id,
                    None => {
                        let bg = crate::backgrounds_ui::from_kind("black", None, None).ok_or("couldn't make a black placeholder")?;
                        let f = self.project.format();
                        let fps = f.fps_num.max(1) as f64 / f.fps_den.max(1) as f64;
                        self.project.add_media(crate::backgrounds_ui::media_item(bg, (f.width, f.height), fps))
                    }
                };
                self.edit(|t| t.sound_to_row(&picks, black, lane))?;
                self.changed(format!("Moved {} voice clip(s) off the main track onto row A{}", picks.len(), 1 - lane))
            }
            "gaps" => {
                let max = a["max"].as_f64().unwrap_or(0.5);
                let list: Vec<Value> = self
                    .project
                    .timeline
                    .near_misses(max)
                    .into_iter()
                    .map(|(lane, at, gap)| json!({ "row": if lane > 0 { format!("V{}", lane + 1) } else { format!("A{}", 1 - lane) }, "at": (at * 100.0).round() / 100.0, "gap": (gap * 1000.0).round() / 1000.0, "kind": if gap > 0.0 { "gap" } else { "overlap" } }))
                    .collect();
                let summary = if list.is_empty() { "Every clip touches the next one exactly or has a real gap.".to_string() } else { format!("{} spots where clips almost touch.", list.len()) };
                text(json!({ "summary": summary, "near_misses": list }))
            }
            "close_tiny_gaps" => {
                let max = Time::from_secs(a["max"].as_f64().unwrap_or(0.5));
                let mut n = 0;
                self.edit(|t| {
                    n = t.close_small_gaps(max);
                    Ok(())
                })?;
                self.changed(format!("Closed {n} tiny gap(s)"))
            }
            "tighten" => {
                use retrocut_core::timeline::{lane_is_sound, sound_span};
                let pad = a["pad"].as_f64().unwrap_or(0.15).clamp(0.0, 1.0);
                let rate = retrocut_media::thumbs::WAVE_RATE as f64;
                let tl = &self.project.timeline;
                let picked: Option<Vec<u64>> = a["clip_ids"].as_array().map(|v| v.iter().filter_map(Value::as_u64).collect());
                // The voice rows: rows holding a transcribed recording, else A2.
                let mut voice_lanes: Vec<i32> = tl
                    .connected
                    .iter()
                    .filter(|c| lane_is_sound(c.lane) && self.project.transcripts.contains_key(&c.media))
                    .map(|c| c.lane)
                    .collect();
                voice_lanes.sort();
                voice_lanes.dedup();
                if voice_lanes.is_empty() {
                    voice_lanes.push(-1);
                }
                let chosen: Vec<&retrocut_core::Connected> = tl
                    .connected
                    .iter()
                    .filter(|c| match &picked {
                        Some(ids) => ids.contains(&c.id),
                        None => voice_lanes.contains(&c.lane),
                    })
                    .filter(|c| lane_is_sound(c.lane))
                    .collect();
                if chosen.is_empty() {
                    return Err("no voice clips to tighten (pass clip_ids, or put the voice on A2)".into());
                }
                let lanes: Vec<i32> = {
                    let mut l: Vec<i32> = chosen.iter().map(|c| c.lane).collect();
                    l.sort();
                    l.dedup();
                    l
                };
                // (start, end, sound start, sound end) on the timeline, in order.
                let mut waves: std::collections::HashMap<retrocut_core::MediaId, Option<Vec<f32>>> = Default::default();
                let mut voice: Vec<(f64, f64, f64, f64)> = Vec::new();
                for c in &chosen {
                    let Some(start) = tl.connected_start(c) else { continue };
                    let peaks = waves
                        .entry(c.media)
                        .or_insert_with(|| self.project.media(c.media).and_then(|m| retrocut_media::thumbs::cached_waveform(&m.path)))
                        .as_deref();
                    let (from, to) = (c.source_in.secs(), (c.source_in + c.duration).secs());
                    let (s, e) = (start.secs(), (start + c.duration).secs());
                    let (sa, sb) = peaks.and_then(|p| sound_span(p, rate, from, to, pad)).unwrap_or((from, to));
                    voice.push((s, e, s + (sa - from), e - (to - sb)));
                }
                voice.sort_by(|x, y| x.0.total_cmp(&y.0));
                // Before each clip's sound, after it, and the gap to the next one.
                let mut ranges: Vec<(f64, f64)> = Vec::new();
                for (i, v) in voice.iter().enumerate() {
                    ranges.push((v.0, v.2));
                    let next = voice.get(i + 1).map_or(v.1, |n| n.0.max(v.1));
                    ranges.push((v.3, next));
                }
                ranges.retain(|r| r.1 - r.0 > 0.02);
                ranges.sort_by(|x, y| x.0.total_cmp(&y.0));
                let mut merged: Vec<(f64, f64)> = Vec::new();
                for r in ranges {
                    match merged.last_mut() {
                        Some(m) if r.0 <= m.1 + 0.001 => m.1 = m.1.max(r.1),
                        _ => merged.push(r),
                    }
                }
                if merged.is_empty() {
                    return text(json!({ "said": "Already tight: no silence to take out" }));
                }
                // Sound effects: short clips on the other sound rows. They keep
                // their length and move with the moment they sat on.
                let removed_before = |t: f64| -> f64 { merged.iter().map(|r| (t.min(r.1) - r.0).max(0.0)).sum() };
                let sfx: Vec<(u64, f64)> = tl
                    .connected
                    .iter()
                    .filter(|c| lane_is_sound(c.lane) && !lanes.contains(&c.lane) && !c.linked && c.duration.secs() < 30.0)
                    .filter_map(|c| tl.connected_start(c).map(|s| (c.id, s.secs())))
                    .map(|(id, s)| (id, s - removed_before(s)))
                    .collect();
                let saved: f64 = merged.iter().map(|r| r.1 - r.0).sum();
                let n = merged.len();
                let sfx_ids: Vec<u64> = sfx.iter().map(|s| s.0).collect();
                self.edit(|t| {
                    for &(x, y) in merged.iter().rev() {
                        t.close_up(Time::from_secs(x), Time::from_secs(y), |c| {
                            !sfx_ids.contains(&c.id) && (lanes.contains(&c.lane) || c.linked || !lane_is_sound(c.lane))
                        })?;
                    }
                    for &(id, at) in &sfx {
                        if t.connected.iter().any(|c| c.id == id) {
                            t.move_connected(id, Time::from_secs(at.max(0.0)), None)?;
                        }
                    }
                    Ok(())
                })?;
                self.changed(format!(
                    "Tightened and closed up {n} gap(s): {saved:.1} s shorter. Gameplay moved with the voice, {} sound effect(s) kept on their moments, music stayed whole.",
                    sfx.len()
                ))
            }
            "set_track" => {
                let track = string(a, "track")?.trim().to_uppercase();
                if track.is_empty() {
                    return Err("track: a short name like A2".into());
                }
                let (name, locked, hidden) = (a["name"].as_str().map(|s| s.trim().to_string()), a["locked"].as_bool(), a["hidden"].as_bool());
                self.project.set_track_style(&track, |s| {
                    if let Some(n) = name.clone() {
                        s.name = n;
                    }
                    if let Some(l) = locked {
                        s.locked = l;
                    }
                    if let Some(h) = hidden {
                        s.hidden = h;
                    }
                });
                self.changed(format!("Track {track} updated"))
            }
            "recording_words" => {
                let media = id(a, "media_id")?;
                let words = self.project.transcripts.get(&media).ok_or("that recording isn't transcribed yet: transcribe with media_id first")?;
                let heard: Vec<crate::voice_takes::Heard> = words.iter().map(|w| (w.start.secs(), w.end.secs(), w.text.clone())).collect();
                let (from, to) = (a["from"].as_f64().unwrap_or(0.0), a["to"].as_f64().unwrap_or(f64::MAX));
                let list: Vec<Value> = crate::voice_takes::phrases(&heard, 0.45)
                    .into_iter()
                    .filter(|p| p.end >= from && p.start <= to)
                    .map(|p| json!({ "from": (p.start * 100.0).round() / 100.0, "to": (p.end * 100.0).round() / 100.0, "text": p.text }))
                    .collect();
                text(json!({ "media_id": media, "phrases": list }))
            }
            "voice_from_takes" => {
                use crate::voice_takes::{end_of, lay_out, Heard, Take};
                let media = id(a, "media_id")?;
                let m = self.project.media(media).cloned().ok_or("no media with that id (see project_info)")?;
                let words: Vec<Heard> = self.project.transcripts.get(&media).ok_or("that recording isn't transcribed yet")?
                    .iter().map(|w| (w.start.secs(), w.end.secs(), w.text.clone())).collect();
                let peaks = retrocut_media::thumbs::cached_waveform(&m.path).ok_or("couldn't read the recording's sound")?;
                let rate = retrocut_media::thumbs::WAVE_RATE as f64;
                let lane = a["lane"].as_i64().map(|l| l as i32).filter(|&l| l < 0).unwrap_or(-2);
                let sections = a["sections"].as_array().ok_or("sections must be an array of {clip_id, takes}")?;
                let mut plan = Vec::new();
                for s in sections {
                    let clip = s["clip_id"].as_u64().ok_or("each section needs clip_id")?;
                    let takes: Vec<Take> = s["takes"].as_array().ok_or("each section needs takes")?.iter()
                        .map(|t| Take { from: t["from"].as_f64().unwrap_or(0.0), to: t["to"].as_f64().unwrap_or(0.0), join: t["join"].as_bool().unwrap_or(false) })
                        .collect();
                    let lead = s["lead_in"].as_f64().unwrap_or(crate::voice_takes::LEAD_IN);
                    plan.push((clip, lay_out(&takes, &words, &peaks, rate, lead)));
                }
                let name = m.name.clone();
                let mut report = Vec::new();
                self.edit(|t| {
                    for (clip, pieces) in &plan {
                        let span = t.span_of(*clip)?;
                        let old: Vec<u64> = t.connected.iter().filter(|c| c.media == media && c.anchor == *clip && c.lane == lane).map(|c| c.id).collect();
                        for id in old {
                            t.remove_connected(id)?;
                        }
                        let want = Time::from_secs(end_of(pieces) + 1.0);
                        if want > span.end - span.start {
                            t.trim_end(*clip, want - (span.end - span.start))?;
                        }
                        for p in pieces {
                            t.connect(*clip, Time::from_secs(p.at), media, &name, Time::from_secs(p.source_in), Time::from_secs(p.duration), lane)?;
                        }
                        report.push(json!({ "clip_id": clip, "pieces": pieces.len(), "voice_seconds": (end_of(pieces) * 10.0).round() / 10.0 }));
                    }
                    Ok(())
                })?;
                self.changed(format!("Laid out the kept takes: {}", serde_json::to_string(&report).unwrap_or_default()))
            }
            "set_captions" => {
                if let Some(show) = a["show"].as_bool() {
                    self.project.captions.show = show;
                }
                if let Some(want) = a["style"].as_str() {
                    self.project.captions.style = retrocut_core::CaptionStyle::ALL
                        .into_iter()
                        .find(|s| s.name().eq_ignore_ascii_case(want))
                        .ok_or("style is outline, box or rounded")?;
                }
                if let Some(on) = a["gradient"].as_bool() {
                    self.project.captions.gradient = on;
                }
                if let Some(c) = hex_rgb_arg(a, "gradient_top")? {
                    self.project.captions.gradient_top = c;
                }
                if let Some(c) = hex_rgb_arg(a, "gradient_bottom")? {
                    self.project.captions.gradient_bottom = c;
                }
                if let Some(want) = a["exit"].as_str() {
                    self.project.captions.exit = retrocut_core::captions::CaptionExit::from_word(want).ok_or("exit is cut, fade, pop or drop")?;
                }
                self.changed(format!("Captions {}, {} style", if self.project.captions.show { "shown" } else { "hidden" }, self.project.captions.style.name()))
            }
            "edit_caption" => {
                let lines = retrocut_core::captions::lines(&self.project);
                let line = lines.get(id(a, "index")? as usize).ok_or("no caption line with that index")?;
                retrocut_core::captions::retext(&mut self.project, line, &string(a, "text")?)?;
                self.changed("Caption changed")
            }
            "send_to_resolve" => {
                let parent = PathBuf::from(string(a, "folder")?);
                let parent = std::fs::canonicalize(&parent).map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\").to_string())).unwrap_or(parent);
                let sent = crate::resolve_send::send(&self.project, &parent, |_, _| {})?;
                text(json!({ "folder": sent.folder, "timeline": sent.timeline, "titles": sent.titles, "not_carried": sent.notes }))
            }
            "export_subtitles" => {
                let out = PathBuf::from(string(a, "path")?);
                let f = self.project.format();
                let blocks = retrocut_core::captions::blocks(&retrocut_core::captions::spoken(&self.project).0, (f.fps_num.max(1), f.fps_den.max(1)));
                let vtt = out.extension().is_some_and(|e| e.eq_ignore_ascii_case("vtt"));
                let body = if vtt { retrocut_core::captions::vtt(&blocks) } else { retrocut_core::captions::srt(&blocks) };
                std::fs::write(&out, body).map_err(|e| e.to_string())?;
                text(json!(format!("Saved {} ({} blocks)", out.display(), blocks.len())))
            }
            "get_script" => text(json!({ "script": self.project.script })),
            "thumbnail" => {
                use retrocut_core::thumbnail::{Side, COLOURS};
                let before = self.project.thumbnail.clone();
                let th = &mut self.project.thumbnail;
                if let Some(t) = a["text"].as_str() {
                    th.text = t.to_string();
                }
                if let Some(t) = a["time"].as_f64() {
                    th.at = Some(t.max(0.0));
                }
                match a["image"].as_str() {
                    Some("") => th.image = None,
                    Some(p) if Path::new(p).is_file() => th.image = Some(PathBuf::from(p)),
                    Some(p) => return Err(format!("no picture at {p}")),
                    None => {}
                }
                if let Some(s) = a["side"].as_str() {
                    th.side = match s.to_lowercase().as_str() {
                        "left" => Side::Left,
                        "right" => Side::Right,
                        "centre" | "center" | "middle" => Side::Centre,
                        _ => return Err("side is left, centre or right".into()),
                    };
                }
                if let Some(c) = a["colour"].as_str().or(a["color"].as_str()) {
                    th.colour = COLOURS.iter().position(|(n, _)| n.eq_ignore_ascii_case(c)).ok_or("colour is white, yellow, red or green")? as u8;
                }
                if let Some(f) = a["font"].as_str() {
                    th.font = retrocut_core::thumbnail::FONTS.iter().find(|n| n.eq_ignore_ascii_case(f)).ok_or("font is Gilroy Black, Arial Black or Impact")?.to_string();
                }
                if let Some(b) = a["caps"].as_bool() {
                    th.caps = b;
                }
                if let Some(b) = a["titles"].as_bool() {
                    th.titles = b;
                }
                let th = self.project.thumbnail.clone();
                let out = PathBuf::from(string(a, "path")?);
                let at = Time::from_secs(th.at.unwrap_or(0.0));
                crate::thumbnail_ui::make(&self.project, &th, at, &out)?;
                let png = std::fs::read(&out).map_err(|e| e.to_string())?;
                let said = format!("Saved the 1280x720 thumbnail to {} (frame at {:.1} s)", out.display(), at.secs());
                if self.project.thumbnail != before {
                    self.changed(said.clone())?;
                }
                Ok(json!([
                    { "type": "text", "text": said },
                    { "type": "image", "data": base64(&png), "mimeType": "image/png" },
                ]))
            }
            "three_ds_layout" => {
                let clip = a["clip_id"].as_u64().ok_or("clip_id is needed")?;
                let layout = retrocut_core::three_ds::Layout::from_name(&string(a, "layout")?).ok_or("layout is stacked, top or side")?;
                let pic = crate::split_screen_ui::picture_size(&self.project, clip).ok_or("no clip with a picture by that id")?;
                if retrocut_core::three_ds::screens(pic).is_none() {
                    return Err(format!("this recording ({}x{}) isn't a two-screen 3DS one", pic.0, pic.1));
                }
                let f = self.project.format();
                let frame = (f.width, f.height);
                let copy = self.edit(|t| t.three_ds_layout(clip, pic, frame, layout))?;
                self.changed(json!({ "layout": format!("{layout:?}"), "bottom_screen_copy": copy }).to_string())
            }
            "sponsors" => text(json!(crate::sponsor_ui::load())),
            "save_sponsor" => {
                let name = string(a, "name")?;
                let mut list = crate::sponsor_ui::load();
                let i = match list.iter().position(|s| s.name.trim().eq_ignore_ascii_case(name.trim())) {
                    Some(i) => i,
                    None => {
                        list.push(retrocut_core::sponsor::Sponsor { name: name.trim().to_string(), ..Default::default() });
                        list.len() - 1
                    }
                };
                let s = &mut list[i];
                for (key, field) in [("read", &mut s.read), ("link", &mut s.link), ("line", &mut s.line), ("lower", &mut s.lower)] {
                    if let Some(v) = a[key].as_str() {
                        *field = v.trim().to_string();
                    }
                }
                match a["logo"].as_str() {
                    Some("") => s.logo = None,
                    Some(p) if Path::new(p).is_file() => s.logo = Some(PathBuf::from(p)),
                    Some(p) => return Err(format!("no picture at {p}")),
                    None => {}
                }
                let saved = s.clone();
                crate::sponsor_ui::save(&list)?;
                text(json!({ "saved": saved }))
            }
            "add_sponsor_block" => {
                let name = string(a, "name")?;
                let s = crate::sponsor_ui::find(&name).ok_or(format!("no saved sponsor called {name}: save_sponsor first"))?;
                let at = Time::from_secs(num(a, "at")?.max(0.0));
                let parts = crate::sponsor_ui::parts(&mut self.project, &s)?;
                let index = self.project.timeline.sponsor_index(at);
                let next = crate::sponsor_ui::section_at(&self.project, index);
                let made = self.edit(|t| t.insert_sponsor(index, &s, &parts))?;
                crate::sponsor_ui::after(&mut self.project, &s, next.as_deref());
                self.changed(json!({ "section": s.section_name(), "group_id": made.group, "slot_clip_id": made.slot, "start": secs(made.start), "length": secs(made.len), "before_section": next }).to_string())
            }
            "three_shorts" => {
                let file = self.path.clone().ok_or("save the project first: the Shorts go in a folder beside it")?;
                let count = a["count"].as_u64().unwrap_or(3).clamp(1, 10) as usize;
                let shorts = crate::shorts_ui::shorts_from_video(&self.project, count)?;
                let paths = crate::shorts_ui::save_shorts(&file, &shorts)?;
                let made: Vec<Value> = shorts
                    .iter()
                    .zip(&paths)
                    .map(|((p, _), path)| json!({ "name": p.name, "from": p.start, "to": p.end, "seconds": (p.end - p.start), "why": p.why, "file": path }))
                    .collect();
                text(json!({ "shorts": made, "said": "Saved as draft projects; nothing exported" }))
            }
            "upload_text" => {
                let before = self.project.upload.clone();
                let u = &mut self.project.upload;
                for (key, field) in [("title", &mut u.title), ("summary", &mut u.summary), ("sponsor_line", &mut u.sponsor_line), ("sponsor_link", &mut u.sponsor_link), ("tags", &mut u.tags)] {
                    if let Some(v) = a[key].as_str() {
                        *field = v.trim().to_string();
                    }
                }
                let p = &self.project;
                let chapters: Vec<String> = retrocut_core::upload::chapters(&p.timeline).iter().map(|(at, n)| format!("{} {n}", retrocut_core::upload::stamp(*at))).collect();
                let out = json!({
                    "title": retrocut_core::upload::title(p),
                    "description": retrocut_core::upload::description(p),
                    "chapters": chapters,
                    "tags": retrocut_core::upload::tags(p),
                    "sponsor": retrocut_core::upload::sponsor(&p.timeline),
                    "warning": (chapters.len() < 3).then_some("YouTube needs 3 or more chapters, each 10 s or longer"),
                });
                if self.project.upload != before {
                    self.changed(out.to_string())
                } else {
                    text(out)
                }
            }
            "plan" => {
                let board = crate::ideas::Board::load();
                let mut items: Vec<&crate::ideas::Idea> = board.ideas.iter().filter(|i| !i.due.is_empty()).collect();
                items.sort_by(|x, y| x.due.cmp(&y.due));
                let list: Vec<Value> = items
                    .iter()
                    .map(|i| json!({ "id": i.id, "title": i.title, "date": i.due, "short": i.short, "hours": i.hours, "stage": format!("{:?}", i.stage), "notes": i.notes, "thumb": i.thumb, "project": i.path, "steps": i.steps.iter().map(|s| json!({ "text": s.text, "done": s.done })).collect::<Vec<_>>() }))
                    .collect();
                text(json!({ "today": crate::plan_ui::date_of(crate::plan_ui::today()), "plan": list }))
            }
            "plan_add" | "plan_update" => {
                let steps_of = |v: &Value| v.as_array().map(|a| a.iter().filter_map(|s| s.as_str()).map(|t| crate::ideas::Step { text: t.to_string(), done: false }).collect::<Vec<_>>());
                let mut board = crate::ideas::Board::load();
                let id = if name == "plan_add" {
                    let short = a["short"].as_bool().unwrap_or(false);
                    board.add(&string(a, "title")?, short).ok_or("The title is empty")?
                } else {
                    num(a, "id")? as u64
                };
                let fresh = name == "plan_add";
                let idea = board.get(id).ok_or(format!("No plan item {id}"))?;
                if fresh {
                    let (steps, hours) = crate::ideas::usual_steps(idea.short);
                    idea.steps = steps;
                    idea.hours = hours;
                }
                if let Some(d) = a["date"].as_str() {
                    let day = crate::plan_ui::day_of(d).ok_or(format!("{d} is not a YYYY-MM-DD date"))?;
                    idea.due = crate::plan_ui::date_of(day);
                }
                if let Some(t) = a["title"].as_str().filter(|t| !t.trim().is_empty()) {
                    idea.title = t.trim().to_string();
                }
                if let Some(h) = a["hours"].as_f64() {
                    idea.hours = h as f32;
                }
                if let Some(n) = a["notes"].as_str() {
                    idea.notes = n.to_string();
                }
                if let Some(st) = steps_of(&a["steps"]) {
                    idea.steps = st;
                }
                if let Some(k) = a["tick"].as_u64() {
                    if let Some(s) = idea.steps.get_mut(k as usize) {
                        s.done = !s.done;
                    }
                }
                if a["published"].as_bool() == Some(true) {
                    idea.stage = crate::ideas::Stage::Published;
                    idea.steps.iter_mut().for_each(|s| s.done = true);
                }
                if a["remove"].as_bool() == Some(true) {
                    idea.due.clear();
                }
                if let Some(t) = a["thumb"].as_str() {
                    idea.thumb = t.to_string();
                }
                if let Some(p) = a["project"].as_str() {
                    idea.path = p.to_string();
                }
                if let Some(l) = a["seconds"].as_f64() {
                    idea.secs = l;
                }
                board.save();
                text(json!({ "id": id, "said": if fresh { "Added to the plan" } else { "Plan updated" } }))
            }
            "set_script" => {
                self.project.script = string(a, "text")?;
                self.changed(format!("Script updated ({} chars)", self.project.script.len()))
            }
            other => Err(format!("unknown tool {other}")),
        }
    }
}

/// Whether AntonCut has a tool with this name.
pub(crate) fn is_tool(name: &str) -> bool {
    TOOLS.iter().any(|t| t.0 == name)
}

/// The tools as a plain list, for the instructions a script-writing AI gets.
pub(crate) fn tool_list(skip: &[&str]) -> String {
    TOOLS.iter().filter(|t| !skip.contains(&t.0)).map(|t| format!("- {}({}): {}
", t.0, t.2.join(", "), t.1)).collect()
}

/// A setting a tool doesn't have is an error, not quietly ignored: a typo
/// (gain_db for volume_db) would otherwise look like it worked.
/// Read the `calls` of a batch: real objects or JSON-encoded strings, each
/// `{"tool": name, "args": {...}}`. `calls` itself may also be a JSON string.
fn parse_batch_calls(calls: &Value) -> Result<Vec<(String, Value)>, String> {
    let owned;
    let calls = if let Some(s) = calls.as_str() {
        owned = serde_json::from_str::<Value>(s).map_err(|_| "calls must be an array of {\"tool\": name, \"args\": {...}}".to_string())?;
        &owned
    } else {
        calls
    };
    let list = calls.as_array().ok_or("calls must be an array of {\"tool\": name, \"args\": {...}}")?;
    if list.is_empty() {
        return Err("calls is empty".into());
    }
    let mut out = Vec::new();
    for (i, c) in list.iter().enumerate() {
        let parsed;
        let c = if let Some(s) = c.as_str() {
            parsed = serde_json::from_str::<Value>(s).map_err(|_| format!("step {}: expected {{\"tool\": name, \"args\": {{...}}}}, got text that isn't JSON", i + 1))?;
            &parsed
        } else {
            c
        };
        let tool = c["tool"].as_str().ok_or(format!("step {}: no \"tool\" name", i + 1))?;
        let args = match &c["args"] {
            Value::Null => json!({}),
            Value::String(s) => serde_json::from_str(s).map_err(|_| format!("step {}: args must be an object", i + 1))?,
            v => v.clone(),
        };
        out.push((tool.to_string(), args));
    }
    Ok(out)
}

fn check_args(name: &str, a: &Value) -> Result<(), String> {
    let Some(tool) = TOOLS.iter().find(|t| t.0 == name) else { return Ok(()) };
    let Some(given) = a.as_object() else { return Ok(()) };
    let known: Vec<&str> = tool.2.iter().map(|p| p.split(':').next().unwrap_or("").trim_end_matches('?')).collect();
    let wrong: Vec<&String> = given.keys().filter(|k| !known.contains(&k.as_str())).collect();
    if wrong.is_empty() {
        return Ok(());
    }
    let list = |v: &[&String]| v.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ");
    Err(format!(
        "{name} has no setting {}; nothing was changed. It takes: {}",
        list(&wrong),
        if known.is_empty() { "nothing".into() } else { known.join(", ") }
    ))
}

/// Run one tool on a project in memory (a step of a script), not on a file
/// or a window. Returns what the tool said.
pub(crate) fn run_tool_on(project: &mut Project, name: &str, args: &Value) -> Result<String, String> {
    let mut server = Server::new(Registry { dir: PathBuf::new(), me: 0 });
    server.project = std::mem::take(project);
    let result = server.call(name, args);
    *project = std::mem::take(&mut server.project);
    let v = result?;
    Ok(v[0]["text"].as_str().map_or_else(|| v.to_string(), str::to_string))
}

fn hex_rgb_arg(a: &Value, key: &str) -> Result<Option<[u8; 3]>, String> {
    let Some(v) = a[key].as_str() else { return Ok(None) };
    let v = v.trim_start_matches('#');
    let n = u32::from_str_radix(v, 16).map_err(|_| format!("`{key}` must look like #FFE14A"))?;
    Ok(Some([(n >> 16) as u8, (n >> 8) as u8, n as u8]))
}

fn apply_card_title_args(a: &Value, look: &mut retrocut_core::titles::TitleLook) -> Result<(), String> {
    let badge_c = hex_rgb_arg(a, "badge_colour")?;
    let card_c = hex_rgb_arg(a, "card_colour")?;
    let sub_c = hex_rgb_arg(a, "sub_colour")?;
    let has_card_arg = a["badge"].as_str().is_some() || badge_c.is_some() || card_c.is_some() || sub_c.is_some();
    if let Some(enabled) = a["card"].as_bool() {
        if enabled {
            look.card.get_or_insert_with(retrocut_core::titles::CardStyle::default);
            look.boxed = false;
            look.outline_size = 0.0;
        } else if !has_card_arg {
            look.card = None;
        }
    } else if has_card_arg {
        look.card.get_or_insert_with(retrocut_core::titles::CardStyle::default);
        look.boxed = false;
        look.outline_size = 0.0;
    }
    if let Some(card) = &mut look.card {
        if let Some(b) = a["badge"].as_str() {
            card.badge = b.to_string();
        }
        if let Some(c) = badge_c {
            card.badge_colour = c;
        }
        if let Some(c) = card_c {
            card.card_colour = c;
        }
        if let Some(c) = sub_c {
            card.sub_colour = c;
        }
    }
    Ok(())
}

fn base64(bytes: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(SET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The AntonCut project for an AntonRecord recording (`….antonrecord`),
/// made beside it the first time and reused after, so edits are never
/// overwritten. Nothing in the recording is mixed: the gameplay goes on the
/// storyline, the face camera above it in the bottom-right corner (move,
/// resize or hide it freely), the microphone and the game sound each on
/// their own row, all lined up by the times AntonRecord measured. Stretches
/// paused while recording are taken out (the files keep them), and markers
/// become timeline markers.
pub(crate) fn project_from_recording(rec: &std::path::Path) -> Result<PathBuf, String> {
    let folder = rec.parent().ok_or("the recording is not in a folder")?;
    let stem = rec.file_stem().ok_or("the recording has no name")?.to_string_lossy().into_owned();
    let out = folder.join(format!("{stem}.acproj"));
    if out.exists() {
        return Ok(out);
    }
    let text = std::fs::read_to_string(rec).map_err(|e| format!("could not read {}: {e}", rec.display()))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("not an AntonRecord project: {e}"))?;
    let tracks = v["tracks"].as_array().ok_or("the recording lists no tracks")?;
    let track = |kind: &str| tracks.iter().find(|t| t["kind"] == kind && t["duration_ms"].as_u64().unwrap_or(0) > 0 && t["file"].as_str().is_some_and(|f| !f.is_empty()));
    let ms = |t: &Value| t["offset_ms"].as_i64().unwrap_or(0);
    let main = track("gameplay").or_else(|| track("camera")).ok_or("the recording has no picture to edit")?;
    let base = ms(main);
    let mut s = Server::new(Registry { dir: PathBuf::new(), me: 0 });
    s.call("new_project", &json!({ "path": out.to_string_lossy(), "name": stem }))?;
    if let Some(fps) = main["fps"].as_f64() {
        let _ = s.call("set_frame_rate", &json!({ "fps": fps }));
    }
    // Each track: its file in, and where it starts on the timeline. One that
    // began before the main picture loses the bit before it.
    let place = |s: &mut Server, t: &Value, append: bool, lane: i64| -> Result<Option<u64>, String> {
        // Tools answer as [{"type": "text", "text": …}].
        let said = |v: &Value| v[0]["text"].as_str().unwrap_or_default().to_string();
        let clip_of = |v: &Value| said(v).rsplit("as clip ").next().and_then(|n| n.split_whitespace().next()?.parse::<u64>().ok());
        let path = folder.join(t["file"].as_str().unwrap_or_default());
        let got = s.call("import_media", &json!({ "paths": [path.to_string_lossy()] }))?;
        // This one's text is a JSON list.
        let got: Value = serde_json::from_str(&said(&got)).unwrap_or(Value::Null);
        let media = got[0]["media_id"].as_u64().ok_or_else(|| format!("could not open {}: {}", path.display(), got[0]["error"]))?;
        let at = (ms(t) - base) as f64 / 1000.0;
        let (at, source_in) = if at < 0.0 { (0.0, -at) } else { (at, 0.0) };
        let r = if append {
            s.call("append_clip", &json!({ "media_id": media, "source_in": source_in }))?
        } else {
            s.call("connect_clip", &json!({ "media_id": media, "at": at, "source_in": source_in, "lane": lane }))?
        };
        Ok(clip_of(&r))
    };
    place(&mut s, main, true, 0)?;
    if !std::ptr::eq(main, track("camera").unwrap_or(&Value::Null)) {
        if let Some(cam) = track("camera") {
            if let Ok(Some(id)) = place(&mut s, cam, false, 1) {
                let _ = s.call("set_motion", &json!({ "clip_id": id, "preset": "Bottom right" }));
            }
        }
    }
    for (kind, lane) in [("voice", -1), ("game_sound", -2)] {
        if let Some(t) = track(kind) {
            let _ = place(&mut s, t, false, lane);
        }
    }
    // Paused stretches, latest first so the earlier times stay put.
    let mut pauses: Vec<(f64, f64)> = v["pauses"].as_array().into_iter().flatten().filter_map(|p| Some(((p[0].as_i64()? - base) as f64 / 1000.0, (p[1].as_i64()? - base) as f64 / 1000.0))).filter(|(a, b)| b > a && *b > 0.0).collect();
    pauses.sort_by(|a, b| b.0.total_cmp(&a.0));
    let removed_before = |t: f64| pauses.iter().filter(|(a, _)| *a < t).map(|(a, b)| (b.min(t) - a.max(0.0)).max(0.0)).sum::<f64>();
    let markers: Vec<(f64, String)> = v["markers"].as_array().into_iter().flatten().filter_map(|m| Some(((m["at_ms"].as_i64()? - base) as f64 / 1000.0, m["name"].as_str().unwrap_or("Marker").to_string()))).collect();
    for (a, b) in &pauses {
        let _ = s.call("ripple_delete_range", &json!({ "from": a.max(0.0), "to": b, "keep_music": false }));
    }
    for (at, name) in &markers {
        let inside = pauses.iter().any(|(a, b)| at > a && at < b);
        if *at >= 0.0 && !inside {
            let _ = s.call("add_marker", &json!({ "at": at - removed_before(*at), "name": name }));
        }
    }
    s.call("save_project", &json!({}))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_antonrecord_recording_opens_with_every_track_on_its_own_row() {
        let dir = std::env::temp_dir().join(format!("antoncut-rec-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let make = |args: &[&str]| assert!(std::process::Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).status().unwrap().success());
        make(&["-f", "lavfi", "-i", "testsrc=s=320x180:r=30:d=4", "-c:v", "libx264", "-pix_fmt", "yuv420p", dir.join("Gameplay.mp4").to_str().unwrap()]);
        make(&["-f", "lavfi", "-i", "sine=f=440:d=4", "-c:a", "aac", dir.join("Voice.m4a").to_str().unwrap()]);
        // The voice started 0.3 s before the game; 1.5-2.0 s was paused; a marker at 2.5 s.
        let rec = json!({
            "version": 1, "app": "AntonRecord", "app_version": "0.1.0", "name": "Test", "started": "2026-11-30T00:00:00", "clean_stop": true,
            "tracks": [
                { "kind": "gameplay", "file": "Gameplay.mp4", "source": "Roblox", "offset_ms": 300, "duration_ms": 4000, "size": [320, 180], "fps": 30 },
                { "kind": "voice", "file": "Voice.m4a", "source": "Mic", "offset_ms": 0, "duration_ms": 4000 },
                { "kind": "camera", "file": "", "source": "Cam", "offset_ms": 0, "duration_ms": 0, "problems": ["never started"] }
            ],
            "pauses": [[1800, 2300]],
            "markers": [{ "at_ms": 2800, "name": "Funny bit" }]
        });
        let path = dir.join("Test.antonrecord");
        std::fs::write(&path, rec.to_string()).unwrap();
        let out = project_from_recording(&path).unwrap();
        assert_eq!(out, dir.join("Test.acproj"));
        let p = Project::load(&out).unwrap();
        let mut s = Server::new(Registry { dir: PathBuf::new(), me: 0 });
        s.call("open_project", &json!({ "path": out.to_string_lossy() })).unwrap();
        let tl = s.timeline();
        // 4 s of game, less the half-second pause.
        assert!((tl["duration"].as_f64().unwrap() - 3.5).abs() < 0.05, "{tl}");
        let voice = tl["connected"].as_array().unwrap().iter().find(|c| c["name"] == "Voice.m4a").expect("voice on its own row");
        assert_eq!(voice["lane"], -1);
        assert!((voice["source_in"].as_f64().unwrap() - 0.3).abs() < 0.01, "the voice's head before the game is cut: {voice}");
        assert_eq!(p.timeline.markers.len(), 1);
        assert!((p.timeline.markers[0].at.secs() - 2.0).abs() < 0.05, "marker after the pause moves up with it");
        // Opening it again reuses the project, so edits are kept.
        std::fs::write(&path, "not read again").unwrap();
        assert_eq!(project_from_recording(&path).unwrap(), out);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_calls_take_objects_and_json_strings() {
        let c = parse_batch_calls(&json!([{"tool": "list_timeline"}, {"tool": "x", "args": {"a": 1}}, "{\"tool\":\"project_info\",\"args\":{}}"])).unwrap();
        assert_eq!(c.len(), 3);
        assert_eq!(c[0], ("list_timeline".to_string(), json!({})));
        assert_eq!(c[1].1["a"], 1);
        assert_eq!(c[2].0, "project_info");
        assert!(parse_batch_calls(&json!("[{\"tool\":\"gaps\"}]")).is_ok());
        assert!(parse_batch_calls(&json!(["not json"])).is_err());
        assert!(parse_batch_calls(&json!([{"args": {}}])).unwrap_err().contains("no \"tool\""));
        let schema = schema(TOOLS.iter().find(|t| t.0 == "batch").unwrap());
        assert_eq!(schema["inputSchema"]["properties"]["calls"]["items"]["type"], "object");
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn every_tool_has_a_valid_schema() {
        for tool in TOOLS {
            let s = schema(tool);
            assert_eq!(s["inputSchema"]["type"], "object");
            assert!(s["description"].as_str().unwrap().len() > 10);
        }
    }

    #[test]
    fn an_edit_through_tools_keeps_the_timeline_gap_free() {
        let mut s = Server::new(Registry { dir: PathBuf::new(), me: 0 });
        let media = s.project.add_media(retrocut_core::MediaItem {
            id: 0,
            path: "a.mp4".into(),
            name: "a.mp4".into(),
            duration: Time::from_secs(10.0),
            width: 400,
            height: 240,
            fps: 60.0,
            has_video: true,
            has_audio: true,
            vfr: false,
            still: false,
            codec: "h264".into(),
        });
        s.call("append_clip", &json!({ "media_id": media })).unwrap();
        s.call("split_at", &json!({ "time": 4.0 })).unwrap();
        s.call("trim_clip", &json!({ "clip_id": 1, "end_delta": -1.0 })).unwrap();
        let tl = s.timeline();
        assert_eq!(tl["duration"], 9.0);
        // The second clip moved up to close the space.
        assert_eq!(tl["storyline"][1]["start"], 3.0);
        // A bad edit reports an error and changes nothing.
        assert!(s.call("split_at", &json!({ "time": 99.0 })).is_err());
        assert!(s.call("append_clip", &json!({ "media_id": media, "source_in": 8.0, "duration": 5.0 })).is_err());
        assert_eq!(s.timeline()["duration"], 9.0);
    }

    #[test]
    fn quality_check_lists_problems_with_tool_calls_and_the_text_on_screen() {
        let mut s = Server::new(Registry { dir: PathBuf::new(), me: 0 });
        let media = s.project.add_media(retrocut_core::MediaItem {
            id: 0,
            path: "Z:/gone/a.mp4".into(),
            name: "a.mp4".into(),
            duration: Time::from_secs(10.0),
            width: 1920,
            height: 1080,
            fps: 60.0,
            has_video: true,
            has_audio: true,
            vfr: false,
            still: false,
            codec: "h264".into(),
        });
        s.call("append_clip", &json!({ "media_id": media })).unwrap();
        s.call("add_title", &json!({ "text": "Helo wrld", "at": 1.0 })).unwrap();
        let out = s.quality_check(&json!({})).unwrap();
        assert_eq!(out["counts"]["serious"], 1);
        let offline = out["problems"].as_array().unwrap().iter().find(|p| p["kind"] == "media_offline").unwrap();
        assert_eq!((offline["at_clock"].as_str(), offline["severity"].as_str()), (Some("0:00"), Some("serious")));
        assert_eq!(offline["fix"]["tool"], "relink_missing");
        // The text is there for a spelling check.
        assert_eq!(out["titles"][0]["text"], "Helo wrld");
        assert!(out["summary"].as_str().unwrap().contains("1 serious"));
    }

    #[test]
    fn effects_are_added_by_id_or_name_and_listed_in_order() {
        let mut s = Server::new(Registry { dir: PathBuf::new(), me: 0 });
        let media = s.project.add_media(retrocut_core::MediaItem {
            id: 0,
            path: "a.mp4".into(),
            name: "a.mp4".into(),
            duration: Time::from_secs(10.0),
            width: 400,
            height: 240,
            fps: 60.0,
            has_video: true,
            has_audio: false,
            vfr: false,
            still: false,
            codec: "h264".into(),
        });
        s.call("append_clip", &json!({ "media_id": media })).unwrap();
        s.call("add_effect", &json!({ "clip_id": 1, "effect": "CRT TV" })).unwrap();
        s.call("add_effect", &json!({ "clip_id": 1, "effect": "glitch", "amount": 2.0 })).unwrap();
        let fx = &s.timeline()["storyline"][0]["effects"];
        assert_eq!(fx[0]["effect"], "crt");
        assert_eq!(fx[1]["effect"], "glitch");
        assert_eq!(fx[1]["amount"], 1.0);
        assert!(s.call("add_effect", &json!({ "clip_id": 1, "effect": "laser eyes" })).is_err());
        assert!(s.call("add_effect", &json!({ "clip_id": 99, "effect": "blur" })).is_err());
        s.call("edit_effect", &json!({"clip_id":1,"index":0,"key_at":0.0,"amount":0.0,"ease":"linear"})).unwrap();
        s.call("edit_effect", &json!({"clip_id":1,"index":0,"key_at":2.0,"amount":1.0,"ease":"ease out"})).unwrap();
        let fx = &s.project.timeline.clips[0].effects[0];
        assert!((fx.amount_at(Time::from_secs(1.0))-0.5).abs()<0.001);
        assert_eq!(s.timeline()["storyline"][0]["effects"][0]["keys"].as_array().unwrap().len(),2);
        s.call("edit_effect", &json!({"clip_id":1,"index":0,"remove_key_at":2.0})).unwrap();
        assert_eq!(s.project.timeline.clips[0].effects[0].keys.len(),1);
        s.call("edit_effect", &json!({"clip_id":1,"index":0,"clear_keys":true,"amount":0.3})).unwrap();
        assert!(s.project.timeline.clips[0].effects[0].keys.is_empty());

    }
}

/// Which recordings `transcribe` works on: the named ones, else only voice
/// clips on the timeline (never game footage or music unless `all`).
fn transcribe_targets(p: &Project, one: Option<u64>, many: &[u64], all: bool) -> Result<Vec<u64>, String> {
    let named: Vec<u64> = one.into_iter().chain(many.iter().copied()).collect();
    if !named.is_empty() {
        for id in &named {
            p.media(*id).filter(|m| m.has_audio).ok_or(format!("no recording with sound has media id {id} (see project_info)"))?;
        }
        let mut ids = named;
        ids.dedup();
        return Ok(ids);
    }
    let tl = &p.timeline;
    let mut ids: Vec<u64> = tl
        .clips
        .iter()
        .map(|c| (c.media, c.sound.voice))
        .chain(tl.connected.iter().map(|c| (c.media, c.sound.voice)))
        .filter(|(id, voice)| {
            p.media(*id).is_some_and(|m| m.has_audio && (all || *voice || (!m.has_video && retrocut_core::bring::is_voice(&m.name))))
        })
        .map(|(id, _)| id)
        .collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

#[cfg(test)]
mod transcribe_pick_tests {
    use super::*;
    fn media(p: &mut Project, name: &str, video: bool) -> u64 {
        let item = retrocut_core::project::MediaItem {
            id: 0,
            path: name.into(),
            name: name.into(),
            duration: Time::from_secs(10.0),
            width: 0,
            height: 0,
            fps: 0.0,
            has_video: video,
            has_audio: true,
            vfr: false,
            still: false,
            codec: String::new(),
        };
        let id = p.add_media(item);
        p.timeline.append(id, name, Time::ZERO, Time::from_secs(10.0), Time::from_secs(10.0)).unwrap();
        id
    }
    #[test]
    fn explicit_ids_win_and_default_is_voice_only() {
        let mut p = Project::default();
        let voice = media(&mut p, "Voiceover 2026-11-27 14-05.wav", false);
        let music = media(&mut p, "theme song.mp3", false);
        let game = media(&mut p, "gameplay.mp4", true);
        assert_eq!(transcribe_targets(&p, None, &[], false).unwrap(), vec![voice]);
        assert_eq!(transcribe_targets(&p, Some(game), &[], false).unwrap(), vec![game]);
        assert_eq!(transcribe_targets(&p, None, &[music, voice], false).unwrap(), vec![music, voice]);
        assert!(transcribe_targets(&p, Some(999), &[], false).is_err());
        assert_eq!(transcribe_targets(&p, None, &[], true).unwrap().len(), 3);
        // A clip marked as voice counts even with a plain name.
        p.timeline.clips.iter_mut().find(|c| c.media == music).unwrap().sound.voice = true;
        assert_eq!(transcribe_targets(&p, None, &[], false).unwrap(), vec![voice, music]);
    }
}
