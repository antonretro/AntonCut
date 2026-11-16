# AntonCut editor audit (2026-11-15)

Read-only audit from the code as of commit `0d286e0`. "Verified" means I read the code or ran the
tests. "Unverified" means I did not run it or measure it. I have not run the app under a profiler,
and I have not opened a long project in it.

## 1. What it is today

**Names.** One program with three names:
- **AntonCut** is the product and the binary (`AntonCut.exe`), version 0.3.0, GitHub `antonretro/AntonCut`.
- **RetroCut** is the original/internal name: the crates are `retrocut-core`, `-media`, `-playback`,
  `-app`, `-import`, and the project file extension is `.rcproj`.
- **AntonRetro-Editor** is just the folder name on this PC. It belongs to the wider "AntonSuite" family
  of apps (Record, Photo, Docs, Slides, Audio, Sheets are splash-screen concepts only; no code).

**Stack.** Rust workspace, about 45,000 lines: app 27k, core 8.8k, playback 4.3k, import 3.7k, media 1.6k.
UI is `egui`/`eframe` 0.31 on `wgpu` 24 (DX12 only). Audio output is `cpal`. All video decoding,
effects, transitions, compositing and encoding are done by running `ffmpeg`/`ffprobe` as child
processes and reading raw RGBA frames from a pipe. FFmpeg is not bundled; it must be on PATH or next to
the exe. Windows only in practice. A small `mcp.rs` exposes editing actions as an MCP tool API.

**What a user can do, start to finish (verified in code, partly exercised by hand):**
Ideas board, Library (import media, media groups, Cutting Board for picking good takes), Script page
(write script, record voiceover, text-to-speech), Captions (transcription via Whisper script, Take
Picker that finds retakes), Edit (magnetic timeline, V2+ overlays, BG tracks under V1, titles, ~50 FX,
~50 transitions, Fusion-template transitions rebuilt from Resolve), Look (colour grade with live GPU
preview), Motion (keyframes with easing), Sound (per-track mixer, ducking, loudness target), Check
(watch-through, black/frozen/silence detection), Ship (multi-format export). Built-in screen/game recorder.
Opens DaVinci Resolve projects read-only. Imports/exports FCPXML, OTIO, EDL.

**Intended niche.** A retro/Y2K-styled editor for YouTubers and game-capture creators, organised around
the order a video is made (idea, script, takes, captions, edit, look, motion, sound, check, ship), not
around a generic NLE layout.

## 2. Reliability

Verified in code:
- **Autosave:** any change is written 1.5 s later and again on close (`autosave.rs`). Untitled
  projects get a file in `Documents\AntonCut Projects`. No "save?" question during normal use.
- **Atomic project save:** writes `.rcproj.tmp` then renames (`project.rs`), so a crash mid-write
  does not corrupt the project.
- **Backups:** first save of a session keeps `<name>.backup.rcproj`; every 10 minutes a timestamped
  copy goes in a `versions` folder, newest 10 kept. File > Versions lists them.
- **Export safety:** exports go to a temp file and are renamed on success; a journal removes partial
  files after a crash (`export_safety` test).
- **Undo/redo:** snapshot-based. Every timeline edit goes through one `edit()` wrapper that clones
  the whole timeline (500 steps). Simple and reliable; the clone cost grows with project size.
  Undo history is not saved with the project.
- **Project versioning:** `PROJECT_VERSION = 1`; a file from a newer app is refused with a clear
  error. There has never been a format change, so **no migration path exists** (unverified: what
  happens on the first breaking change). Older files rely on serde defaults for new fields.
- **Offline media:** missing files show a "Media offline" card; relink tool exists.

Gaps and risks:
- No panic hook or crash report. A crash loses at most the last ~1.5 s of edits, but there is no
  crash log and no "recover" prompt (unverified beyond reading the code).
- Freeze-frame images are written to the Windows temp folder, not with the project. If temp is
  cleaned, those clips lose their picture (found this session, not fixed).
- Media is referenced by absolute path; moving a project to another PC relies on relinking.
- Several UI interaction bugs were found and fixed this session (drag-drop silently dropped
  transitions/titles/effects, edge-grab trimming, thumbnails). None lost data, but they show the
  timeline UI is under-tested. Unverified: other drag/drop paths.

## 3. Playback and performance (mostly unverified)

- **Preview is capped at 960x540** (`PREVIEW_MAX`) by default. "Fast" uses proxies when they exist;
  there are Fit/50/100/200 and "full native" viewing options. Frames come from ffmpeg over a pipe,
  converted to RGBA on the CPU, uploaded as a texture.
- **Hardware decode:** ffmpeg is started with `-hwaccel auto` and a persistent reader (`VideoReader`)
  keeps a decoder alive during playback.
- **GPU:** only the colour grade runs on the GPU (wgpu shader, live while sliders move). Effects,
  transitions, overlays and compositing run in ffmpeg filter graphs on the CPU, one graph per segment.
  Grades using ranges, power windows or grain fall back to ffmpeg.
- **Proxies:** `make_proxy` exists and the viewer uses a proxy if present, but proxies are made
  manually (one call site), not automatically on import. No render cache, no background rendering,
  no smart cache of effect output.
- **1080p/4K smooth playback, 30-minute / 200-clip behaviour:** **unverified**. `PLAN.md` states
  "smooth, no proxies needed" as a target; no benchmark numbers are recorded in the repo. An
  `examples/bench.rs` exists but I did not run it.
- Likely weak spots, from the architecture: many clips means many short-lived ffmpeg processes on cuts
  and transitions; stacked effects get slower with each layer; scrubbing latency depends on process
  startup.

## 4. Editing precision

Verified present: ripple trim, **roll** (default at a cut since this session), **slip**, **slide**,
blade (B) with snapping to playhead and markers, snapping with N to toggle, range selection,
box select, Ctrl+A, groups/compound clips, markers, in/out points, freeze frames, speed/retime and
reverse, J/K/L, I/O, M, arrow stepping, shuttle keys, Resolve-style tool keys (A, T, R, P),
Position tool that leaves Gap Clips. Keyframes exist for motion (position, scale, rotation, crop,
fades) with eased and custom Bezier curves, plus a dope-sheet view. Multi-track audio with per-lane
volume, mute, solo, ducking, fades, noise reduction, voice presets, master loudness targets
(-14 / -16 / -23 LUFS). About 50 keyboard commands (`commands.rs`).

Missing or flaky:
- **V1 is a single non-overlapping line** (the "magnetic" model). Stacking happens on V2+ and the new
  BG tracks. Moving the only V1 clip leaves a "Gap" clip (now see-through).
- No true multicam, nested sequences beyond groups, adjustment layers, or audio keyframes on the
  timeline (unverified for the last).
- Custom keybindings: unverified.
- Timeline interaction polish is uneven; see section 7.

## 5. Output correctness

Verified:
- Export tags output as BT.709, TV range, `yuv420p`, 8-bit (`export.rs`).
- Encoders: libx264 (CRF 18), libx265, NVENC H.264/HEVC/AV1, QuickSync H.264/HEVC, AMF H.264/HEVC,
  ProRes 422 HQ and DNxHR HQ (.mov). Encoders are detected and a recommended one is chosen (`hw.rs`).
- Frame accuracy: `cut_accuracy` test checks a cut off a keyframe lands on exactly the right frame
  (preview decoder, synthetic clip). Passes.
- Variable frame rate sources are conformed with ffmpeg's `fps` filter.

Not verified / weak:
- **Colour:** no colour management. No 10-bit, no HDR, no wide-gamut, no ICC/ACES. Input colourspace
  handling for odd sources (BT.2020, full-range, log) is unverified.
- **A/V sync over long timelines:** only covered by the short `sound_mix` test. Unverified on a
  30-minute export.
- Hardware encoder output quality is generally a bit below x264 slow; the default may matter.

## 6. Testing

335 automated tests pass: core 123, app 130, playback 34, import 27, media 21. CI config exists
(`.github/workflows`; unverified that it runs).
- Core has property-style tests (thousands of random edits must never leave a gap and must undo
  fully) and a project save/load round trip.
- Playback has real-ffmpeg integration tests that compare output: cut accuracy, effects match,
  grade match (GPU vs ffmpeg), motion match, Fusion transitions, offline media, export safety,
  sound mix, quality check. These act as golden-frame checks for the render path.
- App tests cover layout, lane logic, snapping maths, updates JSON.

Only checked by hand: **all pointer interaction in the timeline and viewer** (drag, drop, trim, roll,
snapping, selection), long-project performance, A/V sync over long exports, installer/first-run.
Every serious bug found this session lived there.

## 7. Ten things that most make it feel amateur (ranked by how noticeable)

1. **Timeline interaction reliability** (large). Drag/drop, edge grabs, selection and snapping were
   inconsistent; several bugs only appeared by hand. Needs an interaction test harness and the
   drop/trim logic pulled out of the 2,000-line `timeline_ui.rs`.
2. **V1 is not a free track** (large). Users expect any clip to stack anywhere; here the main line is
   special, with Gap clips and an insert-vs-stack zone to learn.
3. **Preview speed and sharpness** (large). 540p CPU pipeline from ffmpeg pipes; scrub and seek
   latency and 4K behaviour unverified. No automatic proxies.
4. **No background render or cache** (large). Effects/transitions are recomputed live; heavy stacks
   will drop frames. Resolve/Premiere both render ahead.
5. **Colour management and bit depth** (large). 8-bit BT.709 only; no HDR/log/10-bit.
6. **Giant files and thin UI tests** (medium). `main.rs` ~3.9k lines, `timeline_ui.rs` ~2k; changes
   keep breaking neighbours. A refactor and UI tests would stop regressions.
7. **Setup friction** (medium). Needs a separate FFmpeg install, unsigned exe triggers SmartScreen, no
   installer, no auto-update path beyond a note.
8. **Visual consistency and discoverability** (medium). Many features hidden behind modifier keys or
   unmarked zones (insert vs stack, Shift to ripple); tooltips and on-screen hints are inconsistent.
9. **Audio tools** (medium). Mixer is volume/mute/solo/duck; no EQ UI, no meters per track in all
   views, no audio keyframes (unverified).
10. **Pro basics missing** (medium/large). Multicam, nested sequences, adjustment layers, proxy
    workflow UI, media management at scale (unverified).

## 8. What it does that others don't (worth building a reputation on)

- **Workflow built for creators:** idea, script, take-picking, captions, edit, look, motion, sound,
  check, ship in one program.
- **Take Picker and Cutting Board:** finds retakes and stumbles from the transcript and cuts them.
- **Auto crop (new):** finds black borders once and zooms them away. Users have called it a feature
  they have not seen elsewhere.
- **Check page:** watch-through with automatic black/frozen/silence detection before export.
- **YouTube-first export:** loudness targets, Shorts, multi-format Ship in one click.
- **Resolve compatibility:** reads Resolve projects, rebuilds Fusion transitions as native ones.
- **Large retro/Y2K effect and title library** (50+ effects, Top-10 title presets, backgrounds).
- **Non-destructive stacking philosophy:** a drop never erases what is behind (the owner's rule).
- **An MCP tool API** so an AI agent can drive edits.
- Autosave with versions and atomic saves, no "save changes?" prompts in daily use.
