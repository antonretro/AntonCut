# AntonCut — open-source video editor for antonretro

Working name: **AntonCut** (rename any time).

An original, **fully native Rust** video editor that:
- covers DaVinci Resolve 21's features where they matter for antonretro
- uses Final Cut Pro X's gap-free magnetic timeline
- adds CapCut's quick creator tools
- lets you switch one edit between YouTube, Shorts, Reels and TikTok
- has built-in MCP so Claude can edit with it
- opens your existing DaVinci projects

Open source (MIT). Windows first.

> Clean-room rule: copy *features and workflows*, never Resolve's, FCPX's or
> CapCut's code, icons, artwork, page names or exact layouts. Everything is
> designed and drawn fresh.

---

## 1. Goals

| Goal | Target |
|---|---|
| Cold start | < 0.5 s (Resolve 21: 20 s+). M0 measured: about 0.65 s warm on DirectX 12 |
| Open a 1-hour project | < 1 s |
| Scrubbing 1080p60 / 4K | Smooth, with hardware decode and no proxies needed |
| Export with no effects | Smart cut (stream copy), at disk speed |
| Export with effects | GPU render + NVENC/QSV/AMF, same speed as Resolve or faster |
| Memory | < 500 MB on a normal project |
| Timeline gaps | **Never**, because the timeline is magnetic by default |
| One edit, many formats | 16:9, 9:16, 4:5, 1:1 from the same project, one click to switch |

---

## 2. Tech stack (all Rust)

| Part | Crate / tool | Notes |
|---|---|---|
| Window + UI | **egui** + eframe (wgpu backend) | Instant start; timeline and viewer are custom-painted |
| GPU render (preview AND export) | **wgpu** (D3D12 / Vulkan) + WGSL shaders | One render path, so the preview always matches the export |
| Decode / encode | **ffmpeg** via `rsmpeg` / `ffmpeg-next` | Hardware decode (D3D11VA / NVDEC / QSV) for H.264, HEVC, AV1, ProRes, etc. |
| Audio playback + mixing | `cpal` + own mixer; `ebur128` for loudness | Sample-accurate, A/V clock master |
| Speech to text | `whisper-rs` (whisper.cpp) | Local, offline, with word timestamps |
| AI models (reframe, background removal, beat detect) | `ort` (ONNX Runtime, DirectML) | Runs on any GPU |
| MCP server | **`rmcp`** (official Rust MCP SDK), stdio + HTTP | Lets Claude drive the editor |
| Library index | `rusqlite` (SQLite + full-text search) + `notify` (watch folders) | Search by name, date, tags or spoken words |
| Project file | `.rcproj`, JSON (serde) with autosave and versions | Easy to diff and back up |
| Concurrency | `rayon` for background jobs, `crossbeam` channels; UI thread never blocks | |
| Tests | `cargo test`, golden frame-hash tests, `criterion` benchmarks | |
| CI | GitHub Actions: Windows installer (MSI via `cargo-wix`) on each tag | |

**ffmpeg licence**: ship an LGPL build (with NVENC/QSV/AMF) by default. A GPL
build with x264/x265 is an optional download.

---

## 3. App layout (original design)

| Page | What it does |
|---|---|
| **Library** | Connected video libraries, bins, search, import, proxies, photos |
| **Edit** | Magnetic timeline: the main page, CapCut-simple by default, pro tools one click away |
| **Look** | Colour (wheels, curves, LUTs, nodes-lite), retro shaders, effects |
| **Motion** | Titles, keyframes (Bézier), graphics templates, stickers |
| **Sound** | Mixer, ducking, loudness, noise removal, voice isolation |
| **Captions** | Auto subtitles in the Anton Captions style (§6) |
| **Ship** | Formats, export presets, render queue, thumbnails, chapters, YouTube description |

Top bar: a **format switcher** with tabs: `YouTube 16:9 | Shorts 9:16 | Reels 9:16 | IG Post 4:5 | Square 1:1 | TikTok 9:16`.

There are two modes:
- **Simple** (CapCut-like, big buttons)
- **Pro** (all panels, full keyboard control: J/K/L, I/O, B, A, Ctrl+Z / Ctrl+Shift+Z)

---

## 4. Timeline: FCPX-style magnetic, no gaps ever

- **Primary storyline**: clips snap together. Delete or trim a clip and
  everything after it closes up automatically, so no gaps.
- **Connected clips**: B-roll, titles, captions, music and SFX are attached to
  a storyline clip and move with it.
- **Gap clip** only when you ask for one ("insert 2 s black").
- **Position tool** (P) to break magnetism when you really want free placement.
  Track mode is also available for Resolve users.
- Roles and lanes: Dialogue / Music / Effects / Captions / B-roll, for colour
  coding and per-role mute and export.
- Compound clips, multicam, auditions (try alternate takes in the same slot).
- Ripple, roll, slip and slide, blade, range select, snapping, markers,
  chapters, linked A/V.
- **Drag and drop everywhere**:
  - from Windows Explorer
  - from the Library
  - between projects
  - onto clips (effects, transitions, LUTs)
  - out to Explorer (exports a clip)
- Undo/redo as a command stack (every edit is a command), unlimited history,
  autosave every 30 s, crash recovery.

---

## 5. Video libraries

- **Connect library folders** (e.g. `D:\Videos`, the OBS folder, the Azahar
  recordings folder, the aiTrends renders folder). Anything new is indexed
  automatically through watch folders.
- The index stores thumbnails, waveforms, duration, codec, resolution, date and
  tags, and (optionally) a **transcript of every clip**. That means you can
  search "where I said 'decomp'" across the whole library, like Resolve 21's
  IntelliSearch.
- Smart collections: "3DS recordings", "voiceovers", "this week",
  "unused clips".
- Favourites and ratings, and I/O range favourites like FCPX keyword ranges.
- Clips stay where they are; the library only links to them. A relink tool
  handles moved drives.

---

## 6. Captions: port of the Anton Captions system

Rebuild the DaVinci setup natively in Rust. The sources are:
- `anton_captions.lua`, the AutoSubs word-highlight plugin
- `davinci-resolve-mcp/src/utils/captions.py`, the SRT/VTT broadcast rules
- `resolve-advanced/vendor/drp-format/subtitle-style.js` and
  `place-subtitles.js`

**On-screen captions (Anton style)**, keeping the same settings and defaults:
- `MIN_WORDS 3`, `MAX_WORDS 6`, `MAX_CHARS 22`
- `BREAK_PAUSE 0.7 s`, `HOLD_GAP 3.0 s`, `TAIL 0.5 s`, `CUT_LEAD 0.6 s`
- New line at every cut on the footage track, so captions match the segments.
- Captions stay up until the next line starts (no flicker gaps on short pauses).
- Presets:
  - `outline`: white Open Sans Bold, black outline, soft shadow, spoken word
    yellow `#FFE14A`
  - `box`: black on a white rounded box, spoken word deep pink
  - `rounded`
- Spoken-word highlight styles: fill, outline, glow, bubble. Pop-in and fade
  animation.
- CapCut-style extras: word-by-word bounce, emoji auto-insert, keyword
  colouring, more animated style presets.

**File captions**: SRT and VTT export under the broadcast rules from
`captions.py`:
- 42 characters per line, 2 lines maximum
- blocks last between 0.833 s and 7 s
- a 2-frame gap between blocks
- breaks at sentence ends, then clauses, then pauses
- no orphan words

**Per format**: caption position, size and line length adjust automatically
for 9:16 vs 16:9.

**Editing**:
- Transcript view: edit text, re-time words, split and merge lines.
- **Text-based editing**: delete words in the transcript to cut the video.

Port the existing tests (`test_captions.py`, `subtitle-style.test.mjs`) to Rust
so the output matches the DaVinci version.

### Captions roadmap: best in class (added Dec 2026)

Goal: beat CapCut, Submagic and Descript on captions, so "best caption
system" is true, not a claim. Gaps today:

- **More animated styles**: a gallery of looks (pop, bounce, slide,
  karaoke fill, typewriter, glow, gradient text), each previewed live,
  plus an exit animation for each line. Save your own as a preset.
- **Keyword highlights**: pick out the important words (names, numbers,
  "never", "free") and give them a colour, bigger size or a shake, by
  hand or automatically.
- **Auto emoji**: an optional emoji above or beside a line that matches
  what is said, chosen automatically and easy to change or remove.
- **More languages**: speech to text is English only today
  (`language="en"` in `retrocut-media/src/listen.rs`). Detect the language
  automatically or let the creator pick one; translated captions as a
  second track.
- Keep what we lead on: offline, captions follow every cut, muted rows
  stay out, last line holds into a loop, the AI can fix wording.

---

## 7. Formats: one edit, full + Shorts + Instagram

- A project has one edit and **many Formats**. Each format has its own canvas
  size, safe zones, caption layout and per-clip reframe.
- **Auto reframe**: face, person and motion tracking (ONNX) keeps the subject in
  frame when switching 16:9 → 9:16. You can adjust with a keyframed crop.
- Retro footage can use the 3DS layout instead: stack top and bottom screens
  for 9:16, side by side for 16:9.
- Per-format overrides: hide a clip in Shorts only, use a different title, a
  shorter cut (mark a "Shorts range").
- **Ship** exports every ticked format in one click: YouTube 1080p60/4K, Shorts,
  Reels, IG Post, TikTok, each with the platform's best settings.
- Safe-zone overlays for each platform's UI (buttons and captions areas).

---

## 8. antonretro feature packs

### A. Retro game footage
- **Pixel-perfect scaling** with integer scale and nearest-neighbour (no blur).
- **3DS layouts** (top 400×240, bottom 320×240):
  - top only
  - stacked
  - side by side
  - big top with small bottom
  - picture-in-picture
  - a one-click **Azahar preset**
- 4:3 with border styles: black, blurred fill, custom art.
- Shaders: CRT, scanlines, LCD grid, 3DS screen look.
- Duplicate-frame removal, and 59.94/60 fps handling.

### B. Decomp / devlog videos
- **Focus box**: smooth zoom and pan to a rectangle (for code and progress
  sites).
- Before/after split wipe (original game vs rebuild).
- Progress overlay driven by keyframes or a JSON file (decomp %).
- Code card (syntax-highlighted panel), cursor highlight and click ripples.

### C. Narrated videos (aiTrends 2D, documentaries)
- Captions (§6), text-based editing, auto ducking.
- Loudness normalise to -14 LUFS.
- Silence and filler-word removal.
- Markers become YouTube chapters, plus a description generator.
- Import the aiTrends 2D studio outputs (MP4, voiceover, Whisper JSON, music
  stems) as a ready-made timeline.

### D. Brand kit
- antonretro intro/outro, watermark, lower thirds, colour palette and fonts as
  templates.
- Thumbnail maker: frame grab, text, border, 1280×720 PNG.

---

## 9. CapCut-style features

- Auto captions with animated styles (§6).
- Text templates, stickers, emoji.
- Effects and filter libraries (drag onto clips).
- Transitions library.
- **Speed ramps** with curve presets: montage, hero, bullet.
- Freeze frame, reverse.
- **Auto beat sync**: detect music beats and snap cuts to them.
- **Background removal** (ONNX matting) and chroma key.
- Masks: shape, linear, mirror. Blend modes.
- Keyframe animation presets: in/out/combo, zoom punch, shake.
- **Text to speech** voices (local model, e.g. Piper) and voice effects.
- Noise removal / voice isolation.
- Auto-cut silences, auto-reframe.
- Stabilisation.
- **Templates**: save any edit as a reusable template with replaceable slots.

---

## 10. DaVinci Resolve 21 feature parity

Resolve 21 (final June 2026, latest 21.1.2) added:
- Photo page
- AI tools: IntelliSearch, Speech Generator, CineFocus, UltraSharpen, and more
- Bézier keyframing
- MultiMaster trim
- Krokodove graphics in Fusion
- Fairlight track folders and Chain FX
- wider RAW support

| Resolve 21 feature | AntonCut plan |
|---|---|
| Media / Cut / Edit pages | ✅ Library + magnetic Edit (core) |
| Colour page | ✅ Look: wheels, curves, HSL qualifier, power windows (masks), LUTs, simple node chain. ❌ Full Resolve node graph is out of scope |
| Fusion (node VFX, Krokodove graphics) | ⚠️ Motion page: layer-based titles, shapes, particles-lite, templates. ❌ No full node compositor |
| Fairlight | ✅ Mixer, EQ, compressor, ducking, loudness, noise removal, track folders, FX chains. ❌ No ADR or immersive audio |
| Deliver | ✅ Ship + multi-format export |
| Photo page (v21) | ⚠️ Later: basic photo import, crop and grade only |
| IntelliSearch (v21) | ✅ Transcript and visual search across libraries (§5) |
| Speech Generator (v21) | ✅ Local TTS (§9) |
| Bézier keyframing (v21) | ✅ Curve editor in Motion |
| MultiMaster trim (v21) | ✅ Multi-format exports cover the same need |
| Subtitles | ✅ Better: Anton Captions (§6) |
| UltraSharpen, CineFocus, Magic Mask (Neural Engine) | ⚠️ Later, through ONNX models where open models exist |
| Collaboration / cloud | ❌ Out of scope |
| RAW cameras (BRAW, R3D, ARRI) | ❌ Out of scope (SDKs are proprietary). Canon/Sony via ffmpeg only |

✅ = planned, ⚠️ = simplified or later, ❌ = not in v0.1.

### Full parity roadmap (after v0.1)

Anthony's goal is **parity with every Resolve feature, fully open source**. The
table above is the v0.1 scope. Everything marked ⚠️ or ❌ moves to these later
phases instead of being dropped:

| Phase | Adds |
|---|---|
| P1 | Full node-graph colour page: serial, parallel and layer nodes, qualifiers, power windows, tracking, scopes, HDR wheels, ACES / colour management |
| P2 | Node compositor (Fusion equivalent): 2D/3D nodes, particles, planar and point tracking, keyers, rotoscoping, graphics tool library |
| P3 | Full audio post (Fairlight equivalent): bussing, automation, ADR, VST3/CLAP plugin hosting, surround and immersive mixes |
| P4 | Photo page: albums, ratings, RAW develop, tethered capture |
| P5 | AI tools with open models: magic mask, depth map, super scale, refocus, sharpen, voice isolation, relight |
| P6 | Collaboration: shared projects over a self-hosted server, bin and timeline locking, comments |
| P7 | Pro formats and hardware: OpenFX plugins, control surfaces, capture/playback cards, DCP and IMF delivery |

Honest limits:
- This is years of work even with an AI doing most of the coding, so it is
  built phase by phase and each phase ships on its own.
- A few formats can never be fully open source because their decoders are
  closed: Blackmagic RAW, RED R3D, ARRIRAW (official SDKs), Dolby Vision and
  Dolby Atmos tools. AntonCut can load those SDKs as **optional plugins the
  user installs**, but they can't live in the MIT repo.
- Every dependency in the main repo must be MIT, Apache-2.0, BSD, Zlib or LGPL
  (dynamically linked). `cargo deny` checks this in CI.

---

## 11. Opening your existing projects

Importers, in priority order:
1. **DaVinci Resolve**:
   - `.drp`, reusing the format knowledge in `davinci-resolve-mcp/resolve-advanced/vendor/drp-format`
   - `.drt` timelines
   - FCPXML / EDL / OTIO exported from Resolve
2. **AutoSubs / Anton Captions** caption tracks and SRTs.
3. **FCPXML**, **OpenTimelineIO**, **EDL**, which also work for Premiere and
   Final Cut.
4. **aiTrends 2D** studio render folders (§8C).

Exporters: FCPXML, OTIO, EDL, SRT/VTT, so a project can go back to Resolve if
needed.

Unsupported Resolve parts (Fusion comps, complex grades) are imported as a
rendered clip or a marker saying what was skipped, never silently dropped.

---

## 12. MCP: let Claude edit with AntonCut

A built-in MCP server, started from the menu or with `retrocut --mcp`.

Tools:

| Group | Tools |
|---|---|
| Project | `open_project`, `new_project`, `save`, `list_projects`, `project_info` |
| Library | `search_library` (name, tag or transcript), `import_media`, `get_clip_info` |
| Timeline | `list_timeline`, `insert_clip`, `append`, `cut_at`, `trim`, `delete_range`, `move_clip`, `add_marker`, `set_speed` |
| Captions | `transcribe`, `generate_captions` (with preset), `export_srt`, `edit_caption` |
| Formats | `list_formats`, `add_format`, `auto_reframe`, `switch_format` |
| Effects | `apply_effect`, `apply_lut`, `apply_retro_layout`, `add_title` |
| Audio | `duck_music`, `normalize_loudness`, `remove_silence` |
| Output | `render_frame` (returns a PNG so Claude can *see* the frame), `export`, `render_status` |

- Keep tool names close to `davinci-resolve-mcp`'s so existing prompts, skills
  and aiTrends workflows carry over.
- Every MCP edit goes through the same undo stack, so anything Claude does can
  be undone.
- Optional MCP client: call other MCP servers from inside the editor (e.g.
  stock music or image generators). This comes later.

---

## 13. Speed rules

- The UI thread only paints. Decoding, thumbnails, waveforms, indexing and
  renders run on background workers.
- Hardware decode by default; a frame cache sized to the available VRAM/RAM.
- Each effect is a WGSL shader used in both the preview and the export, so
  there's no CPU fallback in the hot path.
- `bench/` measures on every milestone:
  - cold start
  - project open
  - scrub fps
  - 5-min export
  - memory

  It compares against Resolve 21 numbers recorded once.
- No merge if a benchmark gets slower than its target.

---

## 13b. Playback status and next speed work

Milestone 1 first pass (done): ffmpeg decodes through a pipe, the sound card
clock drives the picture, and the paused viewer keeps only the newest scrub
request.

Measured so far:
- warm start about 0.5 s on DirectX 12
- a cut 1.3 s into a clip (off a keyframe) lands on the exact frame (automated
  test)
- on-screen frame matches the playhead to within one frame at 60 fps

Next, in this order, each one only if the benchmark shows it is needed:
1. **Scrub benchmark**: time from a seek to the correct frame on screen, on a
   real gameplay recording. Target: under 50 ms for 95% of seeks.
2. **Frame cache** around the playhead, biased toward the scrub direction.
3. **Editing proxies** with every frame independently decodable, made in the
   background for footage that seeks slowly. Show the proxy while dragging and
   refine from the original on release, keeping the timestamp mapping so both
   land on the same cut.
4. **Link ffmpeg directly and keep frames on the GPU**, to remove the pipe
   copy and the short hitch at cuts, and to lift the 960x540 preview cap.
5. Compare dropped frames and seek latency against Resolve on the same 4K
   clip with matching preview settings.

Timeline edits never wait for the decoder: an edit updates the timeline at
once and the viewer catches up on its own thread.

## 14. Milestones (build in order, commit after each)

| # | Milestone | Done when |
|---|---|---|
| M0 | **Setup**: Cargo workspace (`core`, `media`, `render`, `audio`, `ui`, `mcp`, `captions`, `importers`), egui window, ffmpeg download script, CI, MIT licence | App opens in < 0.5 s; CI builds the MSI |
| M1 | **Playback engine**: hardware decode, wgpu viewer, audio clock, A/V sync, VFR conform | A 4K HEVC phone clip and a VFR Azahar recording play smoothly and in sync |
| M2 | **Magnetic timeline + drag and drop**: storyline, connected clips, all trim tools, undo, autosave | A 5-min edit is cut with no gaps, and undo works for every action |
| M3 | **Library**: connected folders, index, search, watch folders | Drop a new OBS recording in the folder and it appears searchable |
| M4 | **Export**: GPU render, presets, smart cut, render queue, frame-hash tests | Export matches the preview frame-for-frame |
| M5 | **Captions (§6)**: Whisper, the Anton style, SRT/VTT, text-based editing; ported tests pass | Output matches the DaVinci AutoSubs version on the same audio |
| M6 | **Formats (§7)**: switcher, auto reframe, multi-export | One edit exports YouTube + Shorts + Reels in one click |
| M7 | **MCP (§12)** | Claude cuts a video and adds captions through MCP, then renders a frame to check |
| M8 | **Importers (§11)** | An existing antonretro Resolve project opens with clips, cuts and captions |
| M9 | **Retro + devlog packs (§8 A/B)** | Azahar recording becomes a pixel-perfect 3DS layout with CRT in 3 clicks |
| M10 | **CapCut pack (§9)** | Speed ramps, beat sync, background removal, templates, TTS |
| M11 | **Look + Sound + Motion pages (§10)** | Colour wheels, curves, LUTs, masks; mixer, ducking, loudness; Bézier keyframes |
| M12 | **Polish + release**: benchmarks vs Resolve, Simple/Pro modes, installer, GitHub release, antonretro.com page | v0.1 published with benchmark numbers |

M0–M4 make it a usable editor. M5–M8 make it *your* editor. M9–M12 add the
extra features.

---

## 15. Testing

- `testmedia/` (download script, not committed):
  - Azahar VFR recording
  - OBS 1080p60 capture
  - phone 4K HEVC clip
  - WAV voiceover
  - music track
  - one real antonretro `.drp` project
- Unit tests for the timeline model (magnetic rules: no gaps after any edit
  sequence, plus property tests).
- Golden frame-hash tests for each effect and export path.
- Caption tests ported from the DaVinci MCP project.
- End-to-end: drive the app through its own MCP server in CI.

### First check for M1 (playback) and M4 (export)

Cut a variable-frame-rate clip on a visible cue with a matching sound (a clap
or a game sound effect). Then check that:
- the cut lands on the same frame in the preview and in the export
- the audio stays in sync before and after the cut

## 15b. How we study Resolve (clean-room)

Allowed sources, all public or shipped for developers:
- the DaVinci Resolve Reference Manual (proxies, render cache, colour
  management, every page's behaviour)
- the developer docs Resolve installs under
  `ProgramData\Blackmagic Design\DaVinci Resolve\Support\Developer`:
  Scripting API, OpenFX, LUT format, Fusion Fuse SDK, Fusion Templates, Codec
  Plugin, Workflow Integrations, OGraf templates, DaVinciCTL
- files Resolve exports: FCPXML, EDL, OTIO, SRT, `.cube` LUTs, and Anthony's
  own `.drp` projects
- black-box timing: start time, scrub speed and export time on the same test
  project, measured from outside
- Anthony's existing `davinci-resolve-mcp` project, which drives Resolve
  through its official scripting API

Not allowed: decompiling, disassembling or patching Resolve's programs, or
using leaked code. Any of these would make AntonCut unsafe to release as open
source.

## 16. Risks

- **Size of scope**: far bigger than a normal app. Milestone order protects
  this, because a usable editor exists after M4.
- **A/V sync with VFR footage**: handled in M1, tested on real recordings.
- **egui looking too "tool-like"**: custom theme and widgets in M12. Fallback is
  Slint for panels.
- **.drp import**: undocumented format. Start from the existing `drp-format`
  code and fall back to FCPXML.
- **AI model licences**: use only models with open licences, and download them
  on first use.

## 17. Decisions to confirm with Anthony

1. Name: AntonCut, or something else?
2. Folder: `C:\Users\Anthony\Documents\Projects\AntonRetro-Editor`?
3. Public GitHub repo from day one, or private until v0.1?
4. After M8, which comes first: the Retro pack or the CapCut pack?
