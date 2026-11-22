# AntonCut roadmap (Nov 20, 2026)

Everything Anthony asked for on Nov 20 ("do all of the tasks you've written"), in the order it is being built. Each item is built, tested and committed before the next one. ✅ = done, 🔨 = in progress.

## 1. Smoother
- ✅ **Decode further ahead at fast cuts:** start the next few shots' decoders early (about 3 s ahead), so 1-3 s cuts don't hitch.
- **One decoder kept open per file:** looked at Nov 20: a Top 10 cuts to a new moment every few seconds, so each cut still needs a seek; the 2-shot lookahead, chunk proxies and render cache cover it. Left for now.
- ✅ **Render cache:** while nothing plays, shots with effects, a look, a transition or clips on top are rendered once at preview size (nearest the playhead first) and the preview plays them as they are. Tested: 22 shots in 70 s on the Top 10.
- ✅ **Preview speed (Nov 22):** measured instead of building GPU drawing: layered shots 62-84 fps with more filter threads, blur and transition shots 107-256 fps with editing copies (docs/gpu-preview-plan.md). GPU drawing parked until a shot measures under 60 fps.

## 2. Rendering
- ✅ **Section-by-section export:** each section rendered on its own, then joined by copying (no re-encode). Less memory, clearer progress.
- ✅ **Smart re-export:** parts that haven't changed are reused from the last export (kept only when the drive has room).

## 3. Blur and render effects
- ✅ Gaussian blur in linear light, float precision, premultiplied, mirrored edges.
- ✅ **Zoom / radial blur** (was already there).
- ✅ **Tilt-shift** (sharp band, blurred above and below; its mask is drawn from the clip, so it ends with it).
- ✅ **Frosted glass** (as an effect on a clip).
- ✅ **True lens blur (bokeh):** "Lens / Bokeh blur" now averages the picture round a disc in linear light, so bright points become soft circles (docs/bokeh-before-after.png).
- ✅ **Motion blur** (was already there; sideways).
- ✅ **Bloom** in linear light.
- ✅ **Sharpen** (was already there).
- ✅ **Denoise** (was already there).

## 4. Easier editing
- ✅ **Replace shot:** right-click → Speed & Footage → Replace with → a video (by folder); same place and length, then the footage picker opens.
- ✅ **4:3 game shot in one click:** right-click → Speed & Footage → Show as a 4:3 game (and MCP `show_as_4_3`): border found automatically, true shape, blurred background.
- ✅ **Smart B-roll fill:** right-click in a section → Fill with footage from → a pool folder (and MCP `fill_section`): about a shot every 3 s, picked for brightness, detail and movement; one undo step. Tested: 34 shots for Dread in 32 s. It can still land on a menu or a stream alert (see below).
- ✅ **Ripple sections:** already how the main row works: dragging a section's end line in focus mode moves everything after it, with the clips, cards and music attached to it.
- ✅ **Voice drop-in:** right-click a transcribed recording in the pool > Drop in as the voiceover (and MCP `drop_in_voice`): each script heading's first words are found in it, each part goes on A3 of its section a second in, and the sections fit their voice. Tested on the real recording: Intro left alone (already voiced), #10 placed and fitted.

## 5. Clearer screens
- ✅ **One + button** (above the track names): title, music, your elements and an avatar at the playhead; titles/cards, backgrounds, effects, transitions and elements to choose from; tracks.
- **Tidier menus** (Edit, Clips, Sections, Sound, AI) with search, and the same right-click groups everywhere.
- ✅ **Inspector "Quick" tab** (first for video and pictures): size with Fit/Half/Quarter/Centre, speed, volume, mute.
- ✅ **Readable clips:** short names ("Metroid Dread · 4:12", plain song names).
- ✅ **Focus layout:** Tab hides the side panels (Window menu too).
- ✅ No bare ★ in the Inspector header.

## 6. Smarter checks and AI
- ✅ Check the shots (black or blank moments, slide to a good moment).
- **Spot menus and results screens** too. Tried on Nov 20: movement can't tell a map screen from calm gameplay (map 0.33-0.40 of the picture changing, gameplay 0.06-0.73). Needs image recognition (a small local model that knows what a menu looks like).
- ✅ **Show what changed** after an AI / MCP edit: was already there (`ai_fx.rs` highlights the changed clips; each AI edit is a named undo step).
- ✅ **MCP batch tool** (many edits, one call, one undo step, all or nothing) and **clear errors for wrong setting names**.

## 7. Safer to change
- 🔨 **Refactor** (docs/refactor-plan.md): first two steps done (media pool and menus out of main.rs); more to go.

# World class (Nov 21, 2026)

Anthony: "if you can do these steps 1, 2, 3, 4, 5, then I think we'll be done with this editor." Already there before this list: autosave + version history, live GPU colour grading (curves, wheels, LUTs), scopes, voice noise removal, compressor, keyframe eases, hardware decoding (`-hwaccel auto`), the command search (Ctrl+K), the Learn page.

## 1. Speed you can feel
- **GPU preview:** fades, scale/position, crops and blur drawn by the graphics card (the GPU grading path, extended), so heavy shots play live without waiting for the render cache. Plan in three phases: docs/gpu-preview-plan.md (starting Nov 22). Nov 22: layered shots (PiP, split screen, multicam) now play at 60+ fps from cold with more ffmpeg threads while playing, so phase 1 is deferred; blur and transitions (phases 2-3) still open.
- ✅ **Exact slow zooms on pictures** (Nov 22): still pictures with slow motion are resampled exactly in Rust (`still_motion.rs`), no shimmer.
- **Decode on the GPU end to end** (frames stay on the card for the preview).
- **Start-up and opening:** measure, then make thumbnails and waveforms ready before they're needed.

## 2. Never loses work, never breaks
- ✅ **Crash recovery:** after a crash (or power cut), starting AntonCut with nothing reopens its projects where you were (page, playhead, zoom, scroll) and says so; a crash also writes `crash-<time>.txt` (what went wrong, where) to `%APPDATA%\RetroCut\sessions`. Tested by killing a window.
- ✅ **Screen tests on every build:** `python tools/screen_check.py` takes windowless shots of 9 main screens (test media only) and compares them with `tests/screens/`; changes are marked in red in `last-run/`. `--update` when a change was meant. Its first run caught imports landing in a random order (fixed: files go in in the order given).
- **One edit path** (refactor step 5): every change is one undo step.
- 🔨 **Refactor** of the big files (docs/refactor-plan.md).

## 3. Pro tools
- ✅ **Motion tracking:** right-click a clip > Speed & Footage > **Track a point…**, click the point in the viewer; it is followed from the playhead to the clip's end in the background (green path over the viewer, Esc stops), then a title or overlay clip on screen then, or a new title at the point, follows it as keyframes you can still edit. Weighted pattern matching with look-ahead; finds the point again after it is covered. Tested on a moving picture: typically 3 px off at 1280x720. AI tool `track_point`. (Not yet: a blur box that follows, e.g. to hide a name.)
- ✅ **Keyframe ease:** the curve editor was already there (Motion › Animation: pick "Custom curve" on a keyframe and drag its two handles). New: the **Ease button** (Anthony, Nov 21): click keyframe diamonds on the timeline (Ctrl/Shift+click for more), press **Ease** on the toolbar or **E**, and they get **Smooth** (a soft start and soft landing, now the first ease preset). With none picked it smooths every keyframe on the selected clips. Also in the diamond's right-click menu, on the Motion page's keyframe sheet, and as the AI tool `ease_keyframes`.
- ✅ **Audio per track:** each mixer strip (Sound page) has an **FX** button (lit when set): EQ (low shelf 120 Hz, mid bell 1 kHz, high shelf 6 kHz, ±12 dB) and a compressor, with presets Flat, Voice, Music under voice, Game sound. On every clip in that track, in the preview and the export (checked: three exports measure as they should). AI: `set_mix` track_fx / track_low / track_mid / track_high / track_comp.
- ✅ **Multicam:** right-click an overlay clip (face cam, second recording, external mic) > Speed & Footage > **Line up by sound**: it slides until its sound matches the main clip under it (searches 5 min either way; tested: 0.5 ms off, sure 0.996). Timeline menu > **Multicam: switch angles with 1-9**: 1 = main track, 2 = the overlay row above ..., playing or paused; each cut is a hold opacity keyframe, nothing deleted. AI tools `sync_by_sound`, `switch_angle`. Fixed on the way: hold keyframes on opacity were drawn as slow fades, and an overlay that had already faded out showed on the first frame of a segment (still frames, after a seek); the render cache now has a renderer version so fixed shots render again.
- ✅ **Split screen** (Anthony, Nov 21: "4 pieces of gameplay running at the same time"): right-click a clip > Speed & Footage > **Split screen** > 2 side by side, 2 stacked, 3 columns, 1 big + 2, or 4 (2×2). The pieces are the main clip and the video stacked above it; missing pieces are copies of the main clip from later in its footage (new overlay rows, muted). Each piece is cropped to fill its cell, thin black lines between; still editable on the Motion page. AI tool `split_screen`.
- **Colour:** add what's missing next to the GPU grading (HSL qualifier on the GPU, live scopes while playing).

## 4. Smart
- ✅ **Menu and results-screen spotting:** the CLIP image model (clip-vit-base-patch32, ONNX, 89 MB, in `%LOCALAPPDATA%\RetroCut\models\clip-b32`, downloaded with Anthony's OK Nov 21) plus a small layer trained on 264 frames from 44 videos of his library, labelled by eye. On videos it hadn't seen: 65/80 menus caught, 5/184 gameplay frames wrongly flagged (simple image measurements managed 62/80 with 25 wrong). B-roll fill and Auto Top 10 skip menu moments; Check the shots lists menu shots and can slide them to gameplay. Runs through Python + onnxruntime (`retrocut-media/src/menu_spot.rs`); without them it quietly does nothing. Also fixed: Check the shots' results vanished when the render cache finished a shot.
- ✅ **Auto Top 10:** Sections panel > **Auto Top 10**: makes the sections from the script (if not there), drops in the transcribed voice recording and fits the sections to it, then fills every section that has no footage from the pool folder named after its game ("#4 Paper Mario: TTYD" finds "Paper Mario The Thousand-Year Door"; short forms and "Super/Bros/Deluxe" are understood), one section at a time in the background. Sections that already have footage are left alone. Says which sections had no folder. (Music is still added by hand.)
- ✅ **Shorts from any video:** right-click a clip > Speed & Footage > **Make a Short**: the liveliest 45 s by its sound (jumps in loudness: hits, shouts, music), starting in a quiet moment, as a new 9:16 project in its own tab, the picture filling the tall frame, captions on if transcribed.

## 5. Feels great
- **Tidier menus** with the same right-click groups everywhere; shortcuts shown on hover.
- **First-run tour:** a short guided walk through the main screen.

## 6. Small AI models (Nov 21 list)
- ✅ Nov 22: **beat tracking + Cut to the beat** (`beats.rs`, Mark the bars, AI tools `music_beats` / `cut_to_beat`); **CLIP footage search** (Library page "Describe a shot", AI tools `index_footage` / `find_shots`); **YAMNet sound events** in Make a Short (AI tool `hear_moments`); **Silero VAD** in Take Picker, Tighten pauses and the Voice Editor. Still open: DeepFilterNet (needs its DSP ported), moving the models to the `ort` crate and a Packs list in Preferences.
- Plan: docs/ai-models-plan.md. Small models built in, bigger ones optional packs: CLIP footage search, voice detection, voice clean-up, beat tracking + cut to the beat, sound events, voice/music separation, slow-motion interpolation, retro upscaling, face cam cut-out, face-aware reframing, cut detection, on-screen text reading, scratch voiceover.
