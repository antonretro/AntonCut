# Architecture Comparison: DaVinci Resolve vs. AntonCut

## 1. DaVinci Resolve Architecture (Observed)

1. **Application Shell & UI (`Resolve.exe`, `BMDDavUI.dll`, `Qt5*.dll`):**
   - Monolithic C++/Qt5 desktop application with page-based workspaces (`Media`, `Cut`, `Edit`, `Fusion`, `Color`, `Fairlight`, `Deliver`) loaded from modular DLLs (`FusionPage.dll`, `FairlightPage.dll`).
   - Uses Qt Quick/QML (`QtQuick.2/`, `QtQml/`) alongside Qt Widgets (`BMDDavUI.dll`) and Chromium Embedded Framework (`ChromiumEmbeddedFramework`) for HTML/OGraf/Workflow Integrations.
2. **Persistence & Collaboration (`qsqlite.dll`, `qsqlpsql.dll`, `DbObj`):**
   - Object-relational persistence layer (`DbId` UUIDs) backed by either SQLite (`Project.db`) or PostgreSQL.
   - Schema evolution handled via `FieldsBlob` (`QDataStream` key-value blobs) + `database_upgrade_log`.
3. **Media & GPU Pipeline (`avcodec-60.dll`, `DecoderCUDA.dll`, `DecoderOpenCL.dll`, `DVIP`):**
   - FFmpeg 6 + proprietary camera RAW SDKs (`BlackmagicRawAPI.dll`, `ArriImageSdk.9.dll`, `CrmSdk.dll`, `SonyRawDev.dll`, `ProResRAW.dll`).
   - Hardware decode/encode via CUDA, OpenCL, Intel QuickSync (`IOQuickSync*`), DirectML.
4. **Audio Engine (`FairlightPage.dll`, `BMDAudioPlugins.dll`, `portaudio_x64.dll`, `soxr.dll`):**
   - Dedicated Fairlight engine with out-of-process VST3 scanning (`VstScanner.exe`), `soxr` resampling, and AI `VoiceIsolation.dll`.
5. **Extensibility:**
   - Python 3.14 / Lua Scripting (`fusionscript.dll`, `ResolvePython`), OpenFX C++ (`OFXLoader.exe`), DCTL GPU shaders, Fusion `.fuse`, Codec Plugin C++ SDK, OGraf HTML5, and Electron Workflow Integrations.

---

## 2. AntonCut Architecture (`crates/`)

AntonCut is a clean, modular 5-crate Rust workspace:

1. **`retrocut-core`:** Pure domain model with zero GPU/FFmpeg/UI dependencies.
   - `Time` (rational/microsecond-safe), `Timeline` (magnetic storyline `Vec<Clip>` + `Vec<Connected>` + `Vec<Group>` + `Vec<Transition>` + `Vec<Title>` + `Mix`), `Project` (`.rcproj` atomic JSON), `Grade`, `Motion`, `Sound`, `Captions`, `History` (undo/redo stack).
2. **`retrocut-media`:** FFmpeg/ffprobe probing, thumbnail strip generation (`thumbs.rs`), local Whisper transcription (`transcribe.rs`).
3. **`retrocut-playback`:** Frame decode (`decode.rs`), render plan (`plan.rs`), real-time player (`player.rs`), audio mixing (`audio.rs`), and FFmpeg export (`export.rs`).
4. **`retrocut-import`:** Read-only DaVinci Resolve `Project.db` SQLite importer (`db.rs`, `blob.rs`, `map.rs`, `inspector.rs`).
5. **`retrocut-app`:** `eframe`/`egui` desktop UI + embedded MCP server (`mcp.rs`).

---

## 3. Architectural Alignment & Design Principles

- **Magnetic Storyline vs. Track-Based:** Resolve's Edit page is track-based (`Sm2TiTrack`), whereas AntonCut uses a magnetic storyline (`Vec<Clip>`) + anchored `Connected` clips (closer to Resolve's Cut page / FCPX).
  - **Ripple Trim** is native to AntonCut's storyline (`trim_start`, `trim_end`).
  - **Roll Trim** maps cleanly to adjusting adjacent clips `(i, i+1)` by `(+delta, -delta)` so `duration[i] + duration[i+1]` is invariant.
  - **Slip Trim** maps cleanly to shifting `clip.source_in += delta` within `[0, media_duration - duration]`.
  - **Slide Trim** maps cleanly to shifting `clip[i]` across neighbors `(i-1, i+1)` by `(+delta, -delta)` while keeping `clip[i]` unchanged.
- **Interchange Fit:**
  - **FCPXML (1.8–1.10)** maps 1:1 to AntonCut's `<spine>` (storyline) + `lane="1"` / `lane="-1"` (connected clips) + `<transition>` + `<title>`.
  - **OTIO (`.otio`)** maps cleanly to `Track` (Video/Audio) + `Clip` + `Gap` + `Transition`.
  - **EDL (CMX 3600)** maps cleanly for linear cut/dissolve lists of the main storyline.
