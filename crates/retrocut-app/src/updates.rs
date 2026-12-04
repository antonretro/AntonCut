//! New versions: a note when a newer release is on GitHub, and a "What's
//! new" window the first time a new version is opened.
//!
//! The check is one web request, made in the background when the app starts.
//! It never installs anything by itself: "Update now" downloads the new
//! AntonCut.exe and swaps it in, and you choose when to restart.
//! It can be switched off in the What's new window.

use crate::{App, accent, DIM, TEXT};
use eframe::egui::{self, Align2, Vec2};
use std::sync::mpsc::{channel, Receiver};

/// This build's version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The code is open source, so releases live with it. (Up to 0.3.8 they were
/// read from antonretro/AntonCut-releases, which keeps getting each release
/// too until old copies have updated.)
const RELEASES_API: &str = "https://api.github.com/repos/antonretro/AntonCut/releases?per_page=10";
pub const RELEASES_PAGE: &str = "https://github.com/antonretro/AntonCut/releases";

/// What changed in each version, newest first. Add to the top when the
/// version in `Cargo.toml` goes up.
const WHATS_NEW: &[(&str, &[&str])] = &[
    (
        "0.3.9",
        &[
            "AntonCut is open source: the code, downloads and updates all live at github.com/antonretro/AntonCut now.",
        ],
    ),
    (
        "0.3.8",
        &[
            "Loop playback (Ctrl+L, View menu, or the loop button by Play): watch a Short repeat the way it does on a phone.",
            "Fade handles: drag the small dot at a sound clip's top corner to fade it in or out, and back to the edge to remove the fade.",
            "No more cut-off S: AntonCut now hears the hiss of an S, F or X, so the quality check catches a clipped word and AI cuts keep the whole word.",
            "The cut-off word check skips muted clips and music, so no more false warnings.",
            "Captions leave out muted rows: talking in footage on a muted track no longer shows up as stray words.",
            "New recordings from Record and the Prompter get Voice clean-up, so a new line matches the rest.",
            "Prompter: Just record (no script) for a line that isn't in your script.",
            "The last caption stays up to the final frame, so a looping Short never shows a blank moment.",
            "Media Pool: moving over a clip shows that footage in the big viewer.",
            "The AI stays connected to your open window, so you never have to close AntonCut for it to edit.",
        ],
    ),
    (
        "0.3.7",
        &[
            "New icons everywhere (Phosphor), and no more empty boxes where a symbol was missing.",
            "Captions have one home: the Captions page, with Settings and Words tabs. Make captions ticks only your voice files by default.",
            "Captions change with the picture: over a voiceover, each cut starts a new caption line right on the cut.",
            "Hyphenated words (\"3DS-style\") read as one word but light up part by part as you say them.",
            "Click any empty spot to let go of everything selected.",
            "Window > Full-width timeline: the timeline runs the whole width under the side panels.",
            "Captions stay up until the next line, even between voice takes, so the screen no longer blinks empty. Pauses over 1.5 s still clear them: set your own default in Preferences > General.",
            "Quickly said words (\"has a Mii\", \"but I don't\") always show in captions now.",
            "No more shimmer while a caption word pops or bounces.",
            "Phone videos filmed upright show full-frame instead of small and squashed, in old projects too.",
            "Tighten & close up works when a voice take comes from later in its recording, and sound effects stay on their moment.",
            "Exports keep sound peaks safely under -1 dB, so they don't crackle after upload.",
            "Timeline zoom is instant (no wobble), and saving is safer if the PC loses power. AI tools: tighten.",
        ],
    ),
    (
        "0.3.6",
        &[
            "Much faster in big projects: clicking, trimming and the Blade no longer freeze, and reopening a project shows thumbnails and waveforms at once.",
            "Overwrite by default, roll edits between touching clips, gentler snapping (5 px, never more than half a second), and a magnet icon where clips touch. Right-click > Magnet together.",
            "Voice and music rows: A2 Voice, A3 Music. Right-click a voice on the main track > Move to the Voice row.",
            "While playing, scroll freely; Follow playhead brings it back.",
            "Viewer on a second screen: \u{E64C} 2nd above the viewer opens the picture in its own window for another monitor (double-click for full screen).",
            "Check page: clips that almost touch but don't. AI tools: gaps, close_tiny_gaps, set_track, voice_off_main_track.",
        ],
    ),
    (
        "0.3.5",
        &[
            "AI take picker: ask Claude or ChatGPT (connected to AntonCut's AI tools) to pick your takes. It reads your recording by meaning, keeps the last full version of each line (rewordings too), and lays it out in your open window as one undo step, every cut in silence.",
            "AI transcribe does just the recording you ask for (voice only by default) and shows how far it is in your window.",
            "Tighten pauses leaves half a second, so your voice still breathes. The old word-matching Find retakes is gone.",
            "Blade: smoother; the viewer follows when the pointer rests.",
        ],
    ),
    (
        "0.3.4",
        &[
            "Update now: when a new version is out, AntonCut downloads it, swaps it in, and restarts into your project when you say.",
            "Make captions shows one bar for all your files, with about how long is left.",
            "A new voice recording's waveform shows in seconds, instead of waiting behind every video's thumbnails.",
            "Prompter: whole sentences stay together (Mr., Dr., vs., No. 1, \"Wait... what\"), a line you stopped halfway at a breath no longer replaces the whole line, and no stray full stops.",
            "Open Voice Editor button on the Sound page, under Make my voice sound good.",
        ],
    ),
    (
        "0.3.3",
        &[
            "No more crashes on big projects: AntonCut draws with Vulkan when your graphics card has it. Preferences > Graphics lets you pick Vulkan or DirectX 12.",
            "Quiet mode while you record a voice: playback stops, background jobs and autosave wait, and helper programs slow down, so your fans stay calm and out of the mic.",
            "Script page: a green tick on each section that is fully recorded, and how many sections are done.",
            "Lower-third cards: Switch Rank, Honorable Mention (a HONORABLE MENTION tab instead of a badge) and Clean. Ctrl+K \"Number the rank cards\" numbers them #10 to #1 in order.",
            "Viewer ▶ YT button: see where YouTube's play bar, controls, title and your watermark sit over the video (the Shorts buttons for 9:16).",
            "Easier selecting: Shift+click a range, Ctrl+click to add or remove one, double-click a title on the viewer to type into it, Undo on every delete note, and the snap line says what it snapped to.",
            "Smoother: zoom eases, clips glide into place, and menus show their shortcuts on the right.",
            "Hover to preview: scrub a video on its Media pool tile, rest on an effect to see it on the selected clip, and title tiles play their animation.",
            "New moves: Bounce in, Whip in, Glitch in, Zoom punch, Punch in at the playhead, Pulse or Shake on the beat (right-click a clip, Move it), and Word by word titles. Titles have a soft drop shadow by default.",
            "Voice clean-up: Noise removal now uses DeepFilterNet, which takes fans, hum, keyboard and game sound out from under your voice far better than before (made once in the background; the slider sets how much).",
            "AI features run inside AntonCut, no Python needed. Preferences > AI packs lists each one with what it does, its size and where it comes from, and installs it with one click.",
            "Footage search: on the Library page, describe a shot (\"racing karts\", \"a dark cave\", \"a menu screen\") and AntonCut finds those moments in your videos; double-click one to add it. Each video is looked at once, all on this PC.",
            "Cut to the beat: AntonCut finds a song's tempo, beats and bars. Mark the bars puts a marker on every bar, and Cut to the beat moves the selected cuts onto the nearest beat.",
            "Layered shots (picture-in-picture, split screen, multicam) play more smoothly in the viewer, straight away.",
            "Slow zooms and pans on pictures are drawn exactly: no more shimmer or stepping, like an old game console.",
            "Make a Short now hears laughing, cheering, shouting and explosions, and picks the part with the most of them.",
            "Voice cuts get a second opinion from a speech detector, so a cut never lands on a quiet word the transcript missed.",
            "Footage pickers skip menu, loading and title screens, and Check the shots points them out.",
            "Titles can use any font installed on your PC.",
            "Auto Top 10: one button on the Sections panel makes the sections from your script, drops in your recorded voice and fills every empty section with good moments from the pool folder named after its game.",
            "Smart B-roll fill: right-click a section > Fill with footage from a folder: about a shot every 3 seconds, picked for brightness, detail and movement.",
            "Voice drop-in: one long voiceover is cut into the script's sections by its words, and each section fits its voice.",
            "Motion tracking: right-click a clip > Track a point, click the point, and a title or overlay follows it as keyframes you can still change.",
            "Multicam: Line up by sound slides a face cam or second recording into sync with the game; then switch angles with 1-9 while it plays (Timeline menu).",
            "Split screen: 2, 3 or 4 pieces of gameplay at once (side by side, stacked, columns, 1 big + 2, 2x2), each filling its part.",
            "Make a Short: the liveliest 45 seconds of a clip, found by its sound, as a new 9:16 project filling the tall frame, captions on.",
            "Ease button (E): pick keyframes and they get a smooth start and landing. Smooth is now the first ease.",
            "Each mixer track has an FX button: EQ (low, mid, high) and a compressor, with Voice, Music under voice and Game sound presets.",
            "Show as a 4:3 game: one click brings old consoles captured stretched to 16:9 back to their true shape, on a blurred background.",
            "Replace with: swap a clip's footage for another video, same place and length.",
            "Better blur: Gaussian blur in linear light with smooth edges, a real lens (bokeh) blur, and new Bloom, Tilt-shift and Frosted glass effects.",
            "Smoother playback: the next shots start loading early so quick cuts don't hitch, and heavy shots (blur, 4:3 on blur, layers) are rendered once in the background and then play smoothly.",
            "Long exports render in parts of about a minute and re-use the parts that didn't change since the last export.",
            "Crash recovery: if AntonCut ever closes unexpectedly, it reopens your projects where you were, and nothing is lost.",
            "Easier screens: one + button for everything you can add, a Quick tab (size, speed, volume), readable clip names (Metroid Dread · 4:12), media pool folders, Tab hides the side panels, and the top bar says when the project was saved.",
            "Check the shots finds black or blank moments and slides them to a good one.",
            "Fixed: pictures hidden with a keyframe could show for a moment after jumping to a spot, and files imported together could land in a random order.",
        ],
    ),
    (
        "0.3.2",
        &[
            "Stabilization: two-pass camera smoothing, shake sensitivity, accuracy and automatic edge zoom, plus Quick mode and cancellation. Originals stay available through Undo.",
            "Effect strength keyframes: animate sliders at the playhead, jump between keys and choose easing curves; trims and splits preserve the animation.",
            "Exports are about 15 times faster: fades no longer work out every pixel, and the graphics card encodes the video when there is one. A 34 s 1080p video went from almost 6 minutes to about 23 seconds.",
            "Slow zooms grow smoothly instead of in 2-pixel steps, and pictures that grow or pop in are never cut down to their first frame's size.",
            "Voice Editor: work on one recording at a time, with its waveform and words. Drag where each cut goes (edges snap to silence), hear each join, pick the best take of a line said twice, and apply. Nothing is lost if you close it.",
            "Voice cuts never clip a word: cuts land in real silence after a word ends, even in a slowly said one, and leave a natural pause.",
            "Prompter: record your script one line at a time, teleprompter style, from the Script page. Press the right arrow to move on; lines you haven't recorded yet are listed.",
            "Top 10 template: one section per entry from your script's # headings, each with a number card and slots for voiceover and footage.",
            "Make captions pins every word to where it is really said (on the graphics card, when the extra word-timing pack is installed), and runs Whisper on the graphics card too.",
            "Captions keep words at the edge of a cut, start a sentence with a capital after a full stop, and timeline caption blocks show whole words only. A caption line can gain a missing word.",
            "Titles: an Impact entrance (falls or shoots in, hits, bounces and settles) with Distance, Duration and Bounce settings; Slide down; and a one-click Top 10 Must Have preset. Free placement and fade length in the AI tools; Georgia, Georgia Italic, Roboto Black and Segoe UI fonts. Title drop shadows look the same in the viewer as in the export.",
            "Scripts tab: one-click routines, such as Intro fade and Impact entrance, and your own pasted from ChatGPT or Claude.",
            "AI: one window per project, AI edits appear live in the open window, and an AI button shows what's connected, with a glow and ghost cursor that replay each AI change.",
            "Several projects open at once as tabs, and clips copied between them.",
            "Make my voice sound good: one click cleans up and levels every voice and lowers music under it.",
            "Editing copies (proxies) of camera and phone footage are made in the background, so the preview jumps about six times faster.",
            "My elements: your own reusable files (a green-screen explosion, a subscribe button) in the Elements tab, with AntonCut's theme music built in.",
            "Get ready: a check for ffmpeg and captions, with a button that installs what's missing.",
            "Timeline: dragging one selected clip's edge no longer moves the clip next to it (both change only when both are selected, or with the Trim tool).",
        ],
    ),
    (
        "0.3.1",
        &[
            "Caption animations: Pop, Bounce, Appear, Pop in, Zoom, Rise, Drop in and Flash, in the Captions tab and on the Captions page. They look the same in the exported video.",
            "Caption styles: 30 to pick from, and a Custom style of your own (font, colours, size, outline or box, shadow), saved with the project.",
            "The Captions tab beside Media, Titles and Effects: drag a style onto a clip with sound, the timeline or the viewer.",
            "Captions: pick which audio files to transcribe, and captions on a voiceover row follow that clip, not the cuts under it.",
            "Take Picker is on the right-click menu. Cutting takes from a voiceover closes the gaps and glues what is left into one block; sound tied to its video is cut with the video, so it stays in sync.",
            "The Script page times your script at your own speaking pace, learned from your captioned recordings.",
            "Transitions on a clip with nothing beside it, and on overlay and background rows. A cross dissolve on a see-through picture now fades it out instead of darkening the picture or what is behind it.",
            "While you drag a file over the timeline, a note says what letting go will do.",
            "Undo and Redo say what they took back or put back.",
            "Delete audio only works on every selected clip. Portrait phone footage is no longer stretched, and the Motion panel has a Stretch control.",
            "Cutting Board: hold Shift and drag to pick several pieces at once.",
            "Edit by text: on the Captions page, pick lines (click, Shift+click) and cut them from the video, cut a single word, or remove every um and uh at once.",
            "Put B-roll over these words: puts the clip picked in the Media Pool above the picked lines, glued to the voiceover so later cuts keep it in place.",
            "Blocks: save selected clips (an intro, a number card) in the Elements tab and put them back at the playhead in any project.",
            "Script page: Mark sections on the timeline puts a chapter marker where each # heading's part was said.",
            "Timeline fixes: Delete after marking a range with I and O deletes the clip you picked; deleting a clip keeps its titles; deleting a range keeps music that carries on past it; moving a marker can be undone; hiding background and title rows works; Ctrl+Alt+L glues the selection; the view follows the playhead.",
            "Alt+arrows nudge overlay, sound and title clips one frame; Ctrl+B cuts every selected clip at the playhead; Ctrl+X cuts; the Range tool draws a range even over a clip.",
            "The start-up tune is off. Turn it on (quiet or normal) in Preferences.",
            "Projects are now saved as .acproj. Old .rcproj projects still open; a copy is saved as .acproj and the original is left as it was.",
        ],
    ),
    (
        "0.3.0",
        &[
            "Blade: press B and the mouse becomes the blade, with a red line where the cut will land. Click a clip to cut it; B again or Esc puts it away. Ctrl+B cuts at the playhead.",
            "Bake to one row: select stacked clips, right-click, and the hidden parts are cut away so what is left sits on one row.",
            "Auto crop has two choices: which sides to cut (all, top and bottom, or left and right) and whether the picture then fills the frame or fits inside it.",
            "Captions: 20 styles to pick from, up from 10.",
            "A video dragged in from a folder and dropped on the timeline now goes on the timeline, not only into the media pool.",
            "Several selected clips dragged to another row now all move there together.",
            "Record and F9 open AntonRecord when it is installed.",
            "A new start-up tune.",
            "Background tracks: BG1 and BG2 sit under the main track and take backgrounds or any clip. Add more from the track menus. Nothing on them can erase or push the clips above.",
            "Stacking: a clip dropped on the middle of a main-track clip now lays on top and leaves what is underneath alone. It only goes into the main track where the + INSERT marker shows, beside a cut or in a gap.",
            "Backgrounds dropped at an insert spot go into the main track like any other clip; anywhere else they land on a background track.",
            "Background clips can be made longer or shorter by their edges again.",
            "The viewer snaps: move a clip to the frame's centre and edges, and size it to fill the frame's width or height or back to its original size. Press N to switch snapping off, or hold Alt for one drag.",
            "Properties stays closed until you open it from the timeline toolbar, and Lift V1 moves the main track up a layer.",
            "Closing asks whether to save first, and says when everything is already saved.",
        ],
    ),
    (
        "0.2.0",
        &[
            "Cutting Board: pick out the good bits of a long recording, keep them, and put them on the timeline. Remove footage you brought in by mistake.",
            "Check: watch your video before shipping. Watched parts turn green and stay green until you edit them, and problems like missing files are listed.",
            "Tracks: as many as you need (V3, A3 and up), + buttons, drag clips between tracks, and delete a track with Undo.",
            "A clip's sound now moves with it: a clip on V2 shows its sound on A2, and dragging it back to V1 puts the sound back on A1.",
            "A picture dropped onto a clip now covers it, and the clip's sound keeps playing underneath.",
            "Lifting a clip from V1 to V2 no longer deletes the voice linked to it.",
            "Right-click menus on clips, transitions, tracks and empty timeline space.",
            "Recorder: record your screen or a game with your microphone.",
            "Preferences (Edit > Preferences), a cleaner About window, and a new look: Segoe UI text and consistent buttons, panels and windows.",
        ],
    ),
    (
        "0.1.0",
        &[
            "First beta. Tabs now follow how a video is made: Ideas, Library, Script, Captions, Edit, Look, Motion, Sound, Ship.",
            "Ideas: a board for video and Shorts ideas. \"Start\" makes a project from one, and links show where a finished video is published.",
            "Script: its own tab, saved with the project, with a word count and reading time.",
            "Mic check before recording, and a PEAKING warning while you record.",
            "Take Picker on the Captions page: finds retakes, \"cut\" and \"again\", and stumbles, and cuts them for you.",
            "Captions: one-click choices for what a caption does when the voice pauses.",
            "Inspector on the Edit page: click a clip for its size and position, look and sound.",
            "Autosave: changes are saved by themselves and on closing, with a backup copy of the version before.",
            "A missing file now shows a \"Media offline\" card. The viewer and exports keep working.",
            "Finding moved files is faster and looks in nearby folders first.",
            "Ship: shows the space an export needs and warns if the old video is open in a player.",
            "Trim tools (ripple, roll, slip, slide), markers, timeline import and export (FCPXML, OTIO, EDL), a hardware advisor and more encoders.",
            "File, Edit, View, Go and Help menus. AntonCut tells you when a newer version is out.",
        ],
    ),
    (
        "0.0.1",
        &[
            "First alpha, now called AntonCut.",
            "15 of DaVinci Resolve's Fusion transitions rebuilt (Slide, Slide and Hold, Zoom In, Rotate, Pop Wobble and more), under \"Resolve\" in the transition picker.",
            "Opening a Resolve project brings those transitions in as themselves.",
        ],
    ),
];

/// A newer release found on GitHub.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub name: String,
    pub notes: String,
    pub url: String,
    /// The release's AntonCut.exe download and its size in bytes, when it has one.
    pub exe: Option<(String, u64)>,
}

#[derive(Default)]
pub struct State {
    rx: Option<Receiver<Option<Release>>>,
    /// A check asked for from Help > Check for updates: Err = couldn't reach GitHub.
    manual: Option<Receiver<Result<Option<Release>, ()>>>,
    asked: bool,
    /// A newer version, until its note is closed.
    newer: Option<Release>,
    /// The What's new window is open.
    whats_new: bool,
    /// A new version being downloaded, or ready to restart into.
    update: Option<Update>,
}

/// One-click update: the new AntonCut.exe is downloaded beside this one, then
/// swapped in (Windows lets a running program's file be renamed, not
/// replaced), and AntonCut restarts into the same project.
struct Update {
    /// Where the download goes, and how big it will be.
    part: std::path::PathBuf,
    size: u64,
    rx: Receiver<Result<(), String>>,
    /// `None` while downloading; then whether it worked.
    result: Option<Result<(), String>>,
}

/// The version the update check compares with: this build's, unless
/// `ANTONCUT_PRETEND_VERSION` is set, which is for trying Update now against
/// a real release.
fn running_version() -> String {
    std::env::var("ANTONCUT_PRETEND_VERSION").ok().filter(|v| numbers(v).is_some()).unwrap_or_else(|| VERSION.to_string())
}

/// This program's file, when AntonCut can update it in place.
fn own_exe() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok().filter(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("AntonCut.exe")))
}

/// Downloads `url` to `part` in the background, checks the size, and swaps
/// it in for `exe`, keeping the old one as AntonCut.old.exe until next start.
fn download(url: String, size: u64, part: std::path::PathBuf, exe: std::path::PathBuf) -> Receiver<Result<(), String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = std::fs::remove_file(&part);
        let mut cmd = std::process::Command::new("curl");
        cmd.args(["-s", "-L", "-f", "--retry", "2", "-H", "User-Agent: AntonCut", "-o"]).arg(&part).arg(&url);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let got = cmd.status().map_err(|e| format!("Couldn't start the download: {e}"));
        let result = got.and_then(|status| {
            let len = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            if !status.success() || len != size {
                let _ = std::fs::remove_file(&part);
                return Err("The download didn't finish. Check your internet and try again.".into());
            }
            swap_in(&part, &exe)
        });
        tx.send(result).ok();
    });
    rx
}

/// Puts `new` where `exe` is. The running file is renamed out of the way
/// first; if anything fails, the old one goes back.
fn swap_in(new: &std::path::Path, exe: &std::path::Path) -> Result<(), String> {
    let old = exe.with_file_name("AntonCut.old.exe");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("Couldn't make room for the new version ({e}). Use Get it instead."))?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(format!("Couldn't put the new version in place ({e}). Nothing changed."));
    }
    Ok(())
}

/// Removes what a finished (or broken off) update left behind.
fn tidy_old_version() {
    if let Some(exe) = own_exe() {
        let _ = std::fs::remove_file(exe.with_file_name("AntonCut.old.exe"));
        let _ = std::fs::remove_file(exe.with_file_name("AntonCut.download.exe"));
    }
}

/// Starts AntonCut again (the new file) on `project` two seconds from now,
/// once this one has closed, so it isn't handed to the closing window.
fn start_again_soon(exe: &std::path::Path, project: Option<&std::path::Path>) {
    let mut line = format!("ping -n 3 127.0.0.1 >nul & start \"\" \"{}\"", exe.display());
    if let Some(p) = project {
        line.push_str(&format!(" \"{}\"", p.display()));
    }
    let mut cmd = std::process::Command::new("cmd");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.raw_arg("/C").raw_arg(&line);
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    cmd.arg("-c").arg(&line);
    let _ = cmd.spawn();
}

/// "v0.1.2-beta" -> (0, 1, 2). Letters after the numbers are ignored, so an
/// alpha and its final release count as the same version.
fn numbers(version: &str) -> Option<(u32, u32, u32)> {
    let core = version.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+', ' ']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u32>().ok());
    Some((parts.next()??, parts.next().flatten().unwrap_or(0), parts.next().flatten().unwrap_or(0)))
}

fn is_newer(theirs: &str, ours: &str) -> bool {
    matches!((numbers(theirs), numbers(ours)), (Some(t), Some(o)) if t > o)
}

/// The newest release in GitHub's list that is newer than `ours`. Drafts are
/// skipped, and pre-releases too unless `pre` is set, or every release is
/// one (while AntonCut is in beta, the betas are the new versions).
fn pick(json: &str, ours: &str, pre: bool) -> Option<Release> {
    let list: serde_json::Value = serde_json::from_str(json).ok()?;
    let text = |r: &serde_json::Value, key: &str| r.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let draft = |r: &serde_json::Value| r.get("draft").and_then(|d| d.as_bool()) == Some(true);
    let beta = |r: &serde_json::Value| r.get("prerelease").and_then(|p| p.as_bool()) == Some(true);
    let all = list.as_array()?;
    let pre = pre || !all.iter().any(|r| !draft(r) && !beta(r));
    all.iter()
        .filter(|r| !draft(r))
        .filter(|r| pre || !beta(r))
        .map(|r| {
            let exe = r.get("assets").and_then(|a| a.as_array()).and_then(|assets| {
                assets.iter().find(|a| a.get("name").and_then(|n| n.as_str()).is_some_and(|n| n.eq_ignore_ascii_case("AntonCut.exe"))).and_then(|a| {
                    Some((a.get("browser_download_url")?.as_str()?.to_string(), a.get("size")?.as_u64()?))
                })
            });
            Release { version: text(r, "tag_name"), name: text(r, "name"), notes: text(r, "body"), url: text(r, "html_url"), exe }
        })
        .filter(|r| is_newer(&r.version, ours))
        .max_by_key(|r| numbers(&r.version))
}

/// Asks GitHub in the background. The answer (or `None` when there is
/// nothing newer, or no internet) arrives on the receiver.
fn check(pre: bool) -> Receiver<Option<Release>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        tx.send(fetch(pre).ok().flatten()).ok();
    });
    rx
}

/// Like `check`, but says when GitHub couldn't be reached.
fn check_loudly(pre: bool) -> Receiver<Result<Option<Release>, ()>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        tx.send(fetch(pre)).ok();
    });
    rx
}

/// Whether a GitHub answer is a release list at all.
fn is_release_list(json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(json).is_ok_and(|v| v.is_array())
}

fn fetch(pre: bool) -> Result<Option<Release>, ()> {
    {
        // curl ships with Windows 10 and later, macOS and most Linux.
        let mut cmd = std::process::Command::new("curl");
        cmd.args(["-s", "-L", "-m", "8", "-H", "User-Agent: AntonCut", "-H", "Accept: application/vnd.github+json", RELEASES_API]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = cmd.output().map_err(|_| ())?;
        let body = String::from_utf8_lossy(&out.stdout);
        if !is_release_list(&body) {
            return Err(());
        }
        Ok(pick(&body, &running_version(), pre))
    }
}

/// The two update choices, shared by the What's new window and Preferences.
/// A change is saved straight away.
pub(crate) fn update_checkboxes(ui: &mut egui::Ui, settings: &mut crate::settings::Settings) {
    let mut on = !settings.no_update_check;
    let mut previews = settings.update_previews;
    let a = ui.checkbox(&mut on, "Tell me when a new version is out").on_hover_text("Asks GitHub once each time AntonCut starts. Nothing is downloaded or installed unless you click Update now.");
    let b = ui.add_enabled(on, egui::Checkbox::new(&mut previews, "Include alpha and beta versions"));
    if a.changed() || b.changed() {
        settings.no_update_check = !on;
        settings.update_previews = previews;
        settings.save();
    }
}

impl App {
    /// Open the What's new window (from the Help menu).
    /// Help > Check for updates: the same check as at start-up, on demand.
    pub(crate) fn check_for_updates_now(&mut self) {
        if self.h.updates.manual.is_none() {
            self.h.updates.manual = Some(check_loudly(self.x.settings.update_previews));
            self.status = "Checking for a new version…".into();
        }
    }

    pub(crate) fn show_whats_new(&mut self) {
        self.h.updates.whats_new = true;
    }

    /// Call once a frame: starts the check, and draws the What's new window
    /// and the new-version note.
    pub(crate) fn updates_ui(&mut self, ctx: &egui::Context) {
        if !self.h.updates.asked {
            self.h.updates.asked = true;
            tidy_old_version();
            if !self.x.settings.no_update_check {
                self.h.updates.rx = Some(check(self.x.settings.update_previews));
            }
            // A version this PC hasn't opened before. Not on the very first
            // run: the setup questions come first.
            if self.x.settings.seen_version != VERSION {
                self.h.updates.whats_new = self.x.settings.onboarded;
                self.x.settings.seen_version = VERSION.to_string();
                self.x.settings.save();
            }
        }
        if let Some(found) = self.h.updates.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.h.updates.newer = found;
            self.h.updates.rx = None;
        }

        if let Some(answer) = self.h.updates.manual.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.h.updates.manual = None;
            match answer {
                Ok(Some(r)) => {
                    self.status = format!("A new version is out: {}.", r.version);
                    self.h.updates.newer = Some(r);
                }
                Ok(None) => self.status = format!("AntonCut is up to date (version {}).", running_version()),
                Err(()) => self.status = "Couldn't reach GitHub to check for updates. Check your internet and try again.".into(),
            }
        }
        if self.h.updates.manual.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        let mut open = self.h.updates.whats_new;
        egui::Window::new("What's new in AntonCut").open(&mut open).collapsible(false).resizable(false).default_width(440.0).anchor(Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for (version, lines) in WHATS_NEW {
                    ui.add_space(4.0);
                    let here = if *version == VERSION { "  (this version)" } else { "" };
                    ui.label(egui::RichText::new(format!("Version {version}{here}")).strong().color(accent()));
                    for line in *lines {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("•").color(DIM));
                            ui.label(egui::RichText::new(*line).color(TEXT));
                        });
                    }
                }
            });
            ui.separator();
            update_checkboxes(ui, &mut self.x.settings);
            ui.hyperlink_to("All versions", RELEASES_PAGE);
        });
        self.h.updates.whats_new = open;

        let Some(release) = self.h.updates.newer.clone() else { return };
        let mut keep = true;
        egui::Window::new("A new version is out").open(&mut keep).collapsible(false).resizable(false).default_width(420.0).anchor(Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -16.0)).show(ctx, |ui| {
            let title = if release.name.is_empty() { release.version.clone() } else { release.name.clone() };
            ui.label(egui::RichText::new(title).strong().color(accent()));
            ui.label(egui::RichText::new(format!("You have version {}.", running_version())).color(DIM));
            if !release.notes.is_empty() {
                egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(&release.notes).color(TEXT)).wrap());
                });
            }
            ui.add_space(6.0);
            if let Some(up) = self.h.updates.update.as_mut() {
                if up.result.is_none() {
                    if let Ok(r) = up.rx.try_recv() {
                        up.result = Some(r);
                    }
                }
                match up.result.clone() {
                    None => {
                        let got = std::fs::metadata(&up.part).map(|m| m.len()).unwrap_or(0);
                        let share = if up.size > 0 { got as f32 / up.size as f32 } else { 0.0 };
                        ui.add(egui::ProgressBar::new(share.clamp(0.0, 1.0)).text(format!("Downloading… {:.0} of {:.0} MB", got as f64 / 1e6, up.size as f64 / 1e6)));
                        ctx.request_repaint_after(std::time::Duration::from_millis(250));
                        return;
                    }
                    Some(Ok(())) => {
                        ui.label(egui::RichText::new("Ready. Restart to use the new version: your project is saved first and opens again.").color(TEXT));
                        if ui.add(egui::Button::new(egui::RichText::new("Restart now").strong().color(egui::Color32::WHITE)).fill(accent())).clicked() {
                            self.save_now();
                            if let Some(exe) = own_exe() {
                                start_again_soon(&exe, self.path.as_deref());
                            }
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        return;
                    }
                    Some(Err(why)) => {
                        ui.label(egui::RichText::new(why).color(egui::Color32::from_rgb(240, 150, 90)));
                    }
                }
            }
            ui.horizontal(|ui| {
                let one_click = release.exe.clone().zip(own_exe());
                if let Some(((url, size), exe)) = one_click {
                    if ui
                        .add(egui::Button::new(egui::RichText::new("Update now").strong().color(egui::Color32::WHITE)).fill(accent()))
                        .on_hover_text("Downloads the new version and swaps it in. You choose when to restart.")
                        .clicked()
                    {
                        let part = exe.with_file_name("AntonCut.download.exe");
                        let rx = download(url, size, part.clone(), exe);
                        self.h.updates.update = Some(Update { part, size, rx, result: None });
                    }
                }
                if ui.button("Get it").on_hover_text("Opens the download page in your browser").clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(if release.url.is_empty() { RELEASES_PAGE } else { &release.url }));
                }
                if ui.button("Later").clicked() {
                    self.h.updates.newer = None;
                }
            });
        });
        if !keep {
            self.h.updates.newer = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_release_list_counts_as_an_answer() {
        assert!(is_release_list("[]"));
        assert!(!is_release_list(""));
        assert!(!is_release_list("{\"message\":\"rate limit\"}"));
    }

    #[test]
    fn versions_compare_by_their_numbers() {
        assert_eq!(numbers("v0.0.1-alpha"), Some((0, 0, 1)));
        assert_eq!(numbers("1.2"), Some((1, 2, 0)));
        assert_eq!(numbers("nightly"), None);
        assert!(is_newer("v0.0.2", "0.0.1"));
        assert!(is_newer("v0.1.0-beta", "0.0.9"));
        assert!(is_newer("v0.0.10", "0.0.9"));
        // The alpha of the version you have is not an update.
        assert!(!is_newer("v0.0.1-alpha", "0.0.1"));
        assert!(!is_newer("v0.0.1", "0.0.2"));
        assert!(!is_newer("nightly", "0.0.1"));
    }

    #[test]
    fn the_newest_wanted_release_is_picked() {
        let json = r#"[
            {"tag_name": "v0.3.0", "name": "Draft", "body": "", "html_url": "u3", "draft": true, "prerelease": false},
            {"tag_name": "v0.2.0-beta", "name": "AntonCut 0.2 beta", "body": "Faster.", "html_url": "u2", "draft": false, "prerelease": true},
            {"tag_name": "v0.1.0", "name": "AntonCut 0.1", "body": "First.", "html_url": "u1", "draft": false, "prerelease": false},
            {"tag_name": "v0.0.1-alpha", "name": "alpha", "body": "", "html_url": "u0", "draft": false, "prerelease": true}
        ]"#;
        assert_eq!(pick(json, "0.0.1", false).map(|r| r.url), Some("u1".into()));
        assert_eq!(pick(json, "0.0.1", false).and_then(|r| r.exe), None);
        // Only betas out so far: they count even with betas switched off.
        let betas = r#"[{"tag_name": "v0.3.3-beta", "name": "b", "body": "", "html_url": "b3", "draft": false, "prerelease": true}]"#;
        assert_eq!(pick(betas, "0.3.2", false).map(|r| r.url), Some("b3".into()));
        let with_exe = r#"[{"tag_name": "v9.0.0", "name": "", "body": "", "html_url": "u", "draft": false, "prerelease": false,
            "assets": [{"name": "notes.txt", "browser_download_url": "x", "size": 1}, {"name": "AntonCut.exe", "browser_download_url": "https://e/AntonCut.exe", "size": 36410880}]}]"#;
        assert_eq!(pick(with_exe, "0.0.1", false).and_then(|r| r.exe), Some(("https://e/AntonCut.exe".into(), 36410880)));
        assert_eq!(pick(json, "0.0.1", true).map(|r| r.url), Some("u2".into()));
        assert_eq!(pick(json, "0.1.0", false), None);
        assert_eq!(pick(json, "0.2.0", true), None);
        // No internet, or GitHub said something else.
        assert_eq!(pick("", "0.0.1", true), None);
        assert_eq!(pick(r#"{"message": "rate limited"}"#, "0.0.1", true), None);
    }

    #[test]
    fn this_version_has_notes() {
        assert_eq!(WHATS_NEW[0].0, VERSION, "add this version's notes to the top of WHATS_NEW");
    }
}
