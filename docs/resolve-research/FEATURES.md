# DaVinci Resolve 21.1.1.10 — Feature Research & AntonCut Comparison Matrix

## Part A: DaVinci Resolve Systems Investigation (Phase 2)

### 1. Media Management, Proxies, Thumbnails, and Metadata
- **Observed Behavior:**
  - `MediaStorage` browses local/mounted volumes (`GetMountedVolumeList`, `GetFileList`) and imports into `MediaPool` bins (`MpMediaFolder`, `MpVideoClip`, `MpAudioClip`, `Sm2MpMedia`).
  - Supports **Proxy Media** (`LinkProxyMedia`, `UnlinkProxyMedia`) and **Blackmagic Proxy Generator Lite** (installed alongside `Resolve.exe`) to generate lightweight H.264/ProRes/DNxHR proxies matched by timecode/reel/filename.
  - **Smart Bins** (`SmartBinForKeywords`, `SmartBinForCollections`, `SmartBinForOfflineClips`, etc. in `config.user.xml`) filter clips dynamically by metadata.
  - **Metadata & Relinking:** `CoMediaMetadata`, `GetMetadata`/`SetMetadata`, `RelinkClips`/`UnlinkClips`, `UniqueMediaPoolItemId` UUIDs, plus `FaceTaggingClip` & `AnalyzeForIntellisearch` (AI search).
  - **Thumbnails:** `BtThumnail` / `Sm2TiItem.Thumbnail` cached in `Project.db` and `UI_Resource` / `.ui.cache.db`.

### 2. Timeline Architecture, Clip Editing, Trimming, and Transitions
- **Observed Behavior:**
  - Track-based timeline (`Sm2Timeline` -> `Sm2Sequence` -> `Sm2TiTrack` + `Sm2TiItem`), supporting Video tracks (`Type=0`), Audio tracks (`Type=1`, Mono/Stereo/5.1/7.1/Adaptive `SubType`), and Subtitle tracks.
  - **Trim Modes:**
    - **Selection / Pointer (`A`):** Select, move, edge-trim (in track mode, leaves gap unless Ripple is active).
    - **Trim Edit Mode (`T`):** Edge-drag **Ripple** (shifts downstream clips), **Roll** (moves cut point between two adjacent clips without changing total duration), **Slip** (shifts `source_in` within fixed timeline `[start, end]`), **Slide** (moves clip along timeline, trimming adjacent left/right clips to preserve total duration).
    - **Blade (`B` / `Ctrl+B`):** Split clip(s) at cursor or playhead.
    - **Dynamic Trim (`W`):** J/K/L-driven live trimming (`EnableDynamicTrimWhenOpenTrimEditor` in `config.user.xml`).
  - **Transitions (`Sm2TiTransition`):** Placed centered on cut, start on cut, or end on cut (`AddTransition`). Uses clip handles (`DefaultNumberOfHandleFrames=24` in `config.user.xml`). Includes Dissolve, Iris, Wipe, Motion, Zoom, and Fusion Transitions.
  - **Compound Clips / Nested Timelines / Groups:** `CreateCompoundClip`, linked video+audio (`LinkedItemSync`), clip color tags, flags, and markers (`MarkersBA`).

### 3. Playback, Caching, Rendering, and GPU Acceleration
- **Observed Behavior:**
  - **DVIP (DaVinci Image Processing):** GPU-accelerated pipeline (`DecoderCUDA.dll`, `DecoderOpenCL.dll`, `DirectML.dll`) running on CUDA, OpenCL, or Metal.
  - **Render Cache:** Smart / User / None modes (`SetNodeCacheMode`, `Sm2TiItem.RenderCacheBA`, `IsMarkedForCaching`) pre-rendering heavy Fusion/Color/OFX nodes to disk in mezzanine codecs (DNxHR/ProRes/Uncompressed).
  - **Timeline Proxy Resolution:** Half / Quarter resolution playback scaling without re-encoding media.
  - **Playback Control:** J/K/L shuttle (1x, 2x, 4x, 8x, 16x, 32x, 64x forward/reverse, K+J/K+L slow-motion), `StopPlaybackOnDropFrame`, `PlayPriority`.

### 4. Keyframes, Animation, Compositing, and Motion Graphics
- **Observed Behavior:**
  - **Edit Page Inspector:** Transform (Zoom X/Y, Position X/Y, Rotation, Anchor, Pitch/Yaw, Flip), Cropping (L/R/T/B + Softness), Dynamic Zoom, Composite Mode, Speed/Retime (`SmSpeedProfile`, `MediaTimemapBA`, Optical Flow).
  - **Keyframing:** Linear, Ease In/Out, Bezier spline curves per parameter.
  - **Fusion Page (`FusionPage.dll`):** Node-based 2D/3D/USD compositing (`3d.plugin`, `particles.plugin`, `paint.plugin`, `text.plugin`), Lua `.fuse` + DCTL GPU kernels, Macro templates, and **OGraf** HTML5/Web Component templates (`ograf.plugin` via CEF).

### 5. Color Correction, LUTs, Masks, and Scopes
- **Observed Behavior:**
  - **Node Graph (`ListMgt::LmPowerNode`):** Serial, Parallel, Layer, Splitter/Combiner, Outside nodes; Pre-clip / Clip / Post-clip / Timeline group graphs (`ColorGroup`).
  - **Tools:** Lift/Gamma/Gain/Offset wheels, Log wheels, HDR wheels, Primaries Bars, Custom/Hue-vs-Hue/Hue-vs-Sat/Lum-vs-Sat Curves, 3D Qualifier (HSL), Power Windows (Circle, Linear, Polygon, Curve, Gradient) with Mocha/Point tracker.
  - **Color Management & LUTs:** `DAVINCI_YRGB`, `DAVINCI_YRGB_COLOR_MANAGED`, `ACES` (`ACES_VERSION_1_2_0`), `.cube` / `.ilut` / `.olut` / `.dctl` transforms.
  - **Scopes:** Waveform, Parade, Vectorscope, Histogram, CIE Chromaticity (`ScopesScaleType`).

### 6. Audio Mixing, Effects, and Automation
- **Observed Behavior:**
  - **Fairlight Page (`FairlightPage.dll`):** Sample-accurate timeline, Track Mixer (`AudioMixerBA`), Buses (Main, Submix, Aux), VCA groups, Panning (2D/3D/Atmos/Ambisonics via `DolbyAtmosBridge.dll`, `AmbisonicsBridge.dll`).
  - **Built-in Processing:** 6-band Parametric EQ, Dynamics (Compressor, Limiter, Gate, Expander), FairlightFX (`FairlightFXConfiguration.xml`), VST3 (`VstScanner.exe`, `VST3Configuration.xml`), AI **Voice Isolation** (`VoiceIsolation.dll`), **Loudness** metering/normalization (`NormalizeAudioOptions`: ITU-R BS.1770 / EBU R128 / ATSC A/85), **Audio Crossfades** (0 dB, +3 dB, -3 dB).
  - **Automation:** Keyframed volume, pan, and plugin parameters (`FLActAutomationEditRippleMove` in `Resolve.exe`).

### 7. Captions, Transcription, and Text-Based Editing
- **Observed Behavior:**
  - **Local AI Transcription (`ggml*.dll`):** `TranscribeAudio`, `CreateSubtitlesFromAudio` (`AutoCaptionSettings`: chars per line, single/double line, gap, caption preset).
  - **Text-Based Editing:** `Transcription`, `TranscriptionSegment`, `TranscriptionWord` with word-level timestamps; delete words/silences to cut timeline clips.
  - **Subtitle Tracks:** Dedicated subtitle track with `.srt` / `.vtt` / `.ttml` import/export and Burn-in options.

### 8. Project Formats, Serialization, and Interchange
- **Observed Behavior:**
  - Local SQLite (`Project.db`) + PostgreSQL Project Server (`qsqlpsql.dll`) for multi-user collaboration.
  - Interchange: FCPXML (1.8 / 1.9 / 1.10), FCP 7 XML, OTIO, EDL (CMX 3600), AAF, ALE, CDL, DRT, DRP, DRA.

### 9. Hardware Encoding and Export Pipelines
- **Observed Behavior:**
  - **Deliver Page:** Render Queue (`GetRenderJobList`, `StartRendering`), Quick Export (`QuickExportRenderSettings`), Burn-ins, Individual Clips vs Single Clip mode, Render Presets (`DeliverPresetList.xml`).
  - **Hardware Encoders (confirmed in `Resolve.exe` & DLLs):** NVIDIA NVENC (H.264/H.265/AV1), Intel QuickSync (`IOQuickSyncEncoder`), AMD AMF, Apple ProRes (`IOProResCodec`), Avid DNxHR/DNxHD (`DNxSDK-vs2019.dll`), CineForm (`CFHDEncoder64.dll`), DCP (`fraunhoferdcp.dll`), IMF.

---

## Part B: AntonCut Feature Comparison Matrix (Phase 3)

**Inspected AntonCut Codebase:** `crates/retrocut-core`, `crates/retrocut-media`, `crates/retrocut-playback`, `crates/retrocut-app`, `crates/retrocut-import`, plus `FEATURES.md`.

| Feature Area | DaVinci Resolve 21.1.1 | AntonCut Current State | Status | Dependencies & Complexity |
|---|---|---|---|---|
| **Timeline Model** | Multi-track (`Sm2TiTrack`) + `Sm2TiItem` | Magnetic storyline + `Connected` clips + `Group` bands (`timeline.rs`) | **Implemented and working** | Low (core model solid) |
| **Edge-Drag Trimming (Ripple)** | Pointer/Trim mode edge drag | `Timeline::trim_start` / `trim_end` exist in `core`, but **no mouse edge-drag** in `main.rs` | **Implemented but incomplete** | Low–Medium (`main.rs` hit-test & drag state) |
| **Roll / Slip / Slide Trim** | Trim mode (`T`) Roll, Slip, Slide | Not in `Timeline` or UI | **Missing** | Medium (`timeline.rs` ops + UI edge/body drag) |
| **Keyboard Shortcuts** | Full Resolve keymap (`J/K/L`, `I/O`, `A`, `T`, `B`, `Ctrl+B`, `Ctrl+Shift+[/]`, `Shift+Z`, `M`, etc.) | Partial (`Space`, `B`, `Delete`, `Ctrl+Z/Y/S/O`, `Alt+Left/Right`, `Home/End`, `G`, `Shift+Z`, `Ctrl+T`) | **Implemented but incomplete** | Low (`main.rs` + `settings.rs` preset) |
| **Project Interchange** | FCPXML 1.8–1.10, OTIO, EDL, AAF, DRP, DRT | Read-only `.db` (`Project.db`) import in `retrocut-import`; **no FCPXML/EDL/OTIO** | **Implemented but incomplete** | Medium (`retrocut-import` / `retrocut-core`) |
| **Playback & Preview Caching** | DVIP GPU pipeline + Smart/User Render Cache + Proxy mode | `Player` (`player.rs`) decodes via FFmpeg (`decode.rs`); limited frame cache | **Implemented but incomplete** | Medium–High (`retrocut-playback`) |
| **Media & Relink** | Media Pool, Smart Bins, Proxies, Relink | Linked folders, search, auto-relink by size/duration (`relink.rs`); no proxies | **Implemented but incomplete** | Medium (`retrocut-media`) |
| **Transitions** | Dissolve, Iris, Wipe, Motion, Zoom, Fusion | 57 transitions (`transitions.rs`) + audio crossfade | **Implemented and working** | Low (add drag-length handles & CapCut extras) |
| **Titles & Motion Graphics** | Text+, Fusion Titles, OGraf | 9 Title looks (`titles.rs`), fade/pop/slide/typewriter; no keyframes on titles | **Implemented but incomplete** | Medium (`titles.rs`, `titles_ui.rs`) |
| **Keyframes & Motion** | Transform, Crop, Bezier splines, Speed ramps | `Motion` (`motion.rs`) with Bezier keyframes; no speed ramps | **Implemented but incomplete** | Medium (`motion.rs`, `decode.rs`) |
| **Color Grading & Scopes** | Node graph, Wheels, Curves, Windows, LUTs, Scopes | `Grade` (`grade.rs`), wheels, curves, masks, LUTs, retro pack; no scopes | **Implemented but incomplete** | Medium (`look_ui.rs`, `grade.rs`) |
| **Audio & Fairlight** | Mixer, EQ, Dynamics, Voice Isolation, Loudness, Ducking | `Mix`/`Sound` (`sound.rs`), faders, mute/solo, ducking, loudness, EQ, voice cleanup | **Implemented and working** | Low–Medium (clip fades / more FX) |
| **Captions & Transcription** | Local `ggml` STT, SRT/VTT, Text-based editing | Local STT (`transcribe.rs`), word timings, SRT/VTT, line rules; no text-based editing | **Implemented but incomplete** | Medium (`captions_ui.rs`, `timeline.rs`) |
| **Hardware Export** | NVENC, QSV, AMF, ProRes, DNxHR, Render Queue | FFmpeg MP4 export (`export.rs`); no render queue or multi-format presets | **Implemented but incomplete** | Low–Medium (`export.rs`) |
| **Direct `.drp` / `.drt` Archive** | ZIP XML archive (`project.xml`) | Only SQLite `Project.db` supported | **Requires investigation** | Medium (inspect sample `.drp` XML) |
