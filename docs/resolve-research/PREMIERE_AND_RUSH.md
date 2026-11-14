# Adobe Premiere Pro 2025 & Premiere Rush 2.0 — Technical Investigation

**Inspected Installations:**
- **Adobe Premiere Pro 2025** (`25.6.3.2`): `C:\Program Files\Adobe\Adobe Premiere Pro 2025`
- **Adobe Premiere Rush 2.0** (`2.10.0.30`, DVA engine `15.4.0.47`): `C:\Program Files\Adobe\Adobe Premiere Rush 2.0`
- **Adobe Media Encoder 2025**: `C:\Program Files\Adobe\Adobe Media Encoder 2025`

---

## 1. Architecture & Shared Engine (Premiere Pro vs. Rush)

Both applications share Adobe's **DVA (Digital Video & Audio)** C++ core (`dynamiclinkmanager.exe`, `GPUSniffer.exe`, `dvaaudiofilterscan.exe`, `TeamProjectsLocalHub.exe`), **CEP / UXP** HTML5/JS plugin panels (`CEP/`, `UXP/`), **Lumetri** color (`Lumetri/`), and **MediaIO** preset pipelines (`MediaIO/`):

- **Premiere Pro 2025:** Full NLE with `1,492` plugin files (`PlugIns/`), `84` audio filters (`dvaaudiofilters/`), `OpenColorIO-Configs/`, `AAF/`, `PProHeadless.exe`, `ImporterREDServer.exe`, and `33` local ML models (`MLModels/`).
- **Premiere Rush 2.0:** Streamlined creator-focused editor (built on the same DVA engine) with `27` `BundledMogrts/` animated titles/overlays, simplified Lumetri looks (`153` files), simplified export presets (`Settings/`), and fast social-media aspect switching (16:9, 9:16, 1:1, 4:5).

---

## 2. File Formats & Compatibility

| Format | Used By | Structure | AntonCut Status |
|---|---|---|---|
| **`.prproj`** | Premiere Pro | Gzip-compressed XML (`<PremiereData>`, `<Media>`, `<VideoClipTrackItem>`, ticks = `254,016,000,000`/sec) | **Supported** (`import_premiere_prproj` in `interchange.rs`) |
| **FCP 7 `<xmeml>`** | Premiere Pro / FCP7 | XML (`<xmeml>`, `<sequence>`, `<clipitem>`) | **Supported** (`import_xmeml` in `interchange.rs`) |
| **`.kys`** | Premiere Pro / Rush | XML keyboard shortcut mappings (`Adobe Premiere Pro Defaults.kys`) | **Planned** (add Premiere Pro keymap preset alongside Resolve) |
| **`.mogrt`** | Premiere Pro / Rush | ZIP containing `definition.json` + thumbnail + motion template | **Research** (extractable `definition.json` metadata & text fields) |
| **`.epr`** | Premiere Pro / AME | XML export preset definitions (`MediaIO\systempresets\*\*.epr`) | **Reference** (YouTube/Shorts/ProRes presets already in `export.rs`) |
| **`.cube` / `.look`** | Lumetri | 3D LUTs (`Lumetri\`) | **Supported** (`.cube` LUTs in `grade.rs`) |

---

## 3. Key Premiere Pro & Rush Features Worth Adopting in AntonCut

Confirmed directly from `Premiere Pro 2025\MLModels\`, `BundledMogrts\`, and `Keyboard Shortcuts\`:

1. **Audio Auto-Tagging (`audiotagger_*.mlem` / Essential Sound):**
   - Automatically classifies clips as *Dialogue*, *Music*, *SFX*, or *Ambience* and applies one-click leveling/ducking. *(Pairs directly with AntonCut's **Auto YouTube Mastering** & **Emotive Mix**!)*
2. **Filler-Word & Silence Removal (`filler_merged_wav2vec.mlem`, `vadnet-v2*.mlem`):**
   - Detects "um"/"uh" and dead-air silences in transcripts so creators can delete them in one click.
3. **Auto Reframe / Saliency Tracking (`retinaface640*.mlem`, `dhf1k_salcon*.mlem`):**
   - Automatically keeps faces or main action centered when converting 16:9 YouTube videos into 9:16 Shorts.
4. **Scene Edit Detection (`seq8frame_*.mlem`):**
   - Automatically detects hard cuts in an already-rendered video file and splits it into clips.
5. **Auto Tone / Color (`autotone_mobilenet_v2*.mlem`):**
   - One-click automatic exposure, contrast, and white-balance correction.
6. **Premiere Pro Keyboard Preset (`C`, `V`, `Ctrl+K`, `Q`/`W` ripple trim):**
   - Adding a *Premiere Pro* keymap toggle (`V` Select, `C` Razor/Blade, `Ctrl+K` Cut, `Q`/`W` Ripple Trim Previous/Next Edit to Playhead) alongside Resolve's `A`/`T`/`B`/`Ctrl+B`/`Ctrl+Shift+[/]`.
7. **Rush-Style Bundled Animated Title/Overlay Packs (`BundledMogrts`):**
   - Ready-to-drag animated lower thirds, subscribe popups, and Top-10 number cards.
