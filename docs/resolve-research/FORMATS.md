# DaVinci Resolve 21.1.1.10 — File Formats, Schemas & Interchange

All findings below are grounded in inspected files in `C:\ProgramData\Blackmagic Design\DaVinci Resolve\`, `%APPDATA%\Blackmagic Design\DaVinci Resolve\`, `DaVinciResolveScript.pyi`, and `Project.db` SQLite databases.

---

## 1. Project Storage & Database Formats

### 1.1 Local Disk Database (`Resolve Disk Database`)
- Location: `%APPDATA%\Blackmagic Design\DaVinci Resolve\Support\Resolve Disk Database\Resolve Projects\`
- Registered in `%APPDATA%\Blackmagic Design\DaVinci Resolve\Preferences\dblist.conf` with format:
  `<DisplayName>:<PathWithEscapedDrive>:<ActiveFlag>:::DISK`
- Structure:
  - `SoundLib.db` — SQLite database for Fairlight Sound Library
  - `Settings\SYSTEM CONFIG.xml` — Global system/project defaults (`SM_Config` / `SM_Setup`)
  - `Settings\DeliverPresetList.xml`, `PTZRInputPresetList.xml`, `PTZROutputPresetList.xml`, `SlatePresetList.xml`, `WindowsPresetList.xml`
  - `Users\<username>\User.db` — User preferences/state
  - `Users\<username>\Projects\<ProjectName>\Project.db` — Per-project SQLite database

### 1.2 `Project.db` Core Tables (Inspected on `Top 10 Nintendo Switch Games\Project.db`)
| Table | Purpose | Key Columns |
|---|---|---|
| `SM_Project` | Top-level project record | `SM_Project_id`, `ProjectName`, `ProjectVersion`, `MasterSession`, `pMediaPool`, `pGallery`, `CommonConfig`, `FieldsBlob` |
| `Sm2MediaPool` / `Sm2MpFolder` | Media Pool bins | `Sm2MpFolder_id`, `Sm2MpFolder_Sm2MpMedia` |
| `Sm2MpMedia` | Media Pool clip | `Sm2MpMedia_id`, `Name`, `MarkIn`, `MarkOut`, `FrameRate`, `Video`, `EmbeddedAudio`, `MediaExtents`, `UniqueMediaPoolItemId`, `FieldsBlob` |
| `Sm2Timeline` | Timeline container | `Sm2Timeline_id`, `Name`, `Sequence`, `AudioInfo`, `ModTimeInSecs`, `CreateTimeInSecs`, `FieldsBlob` |
| `Sm2Sequence` / `Sm2SequenceContainer` | Sequence track container | Links `Sm2Timeline` to `Sm2TiTrack` |
| `Sm2TiTrack` | Video / Audio / Subtitle track | `Sm2TiTrack_id`, `Type` (`0` = Video, `1` = Audio), `SubType` (channel/track layout), `Flags`, `UserDefinedName`, `AudioMixerBA`, `FieldsBlob` |
| `Sm2TiItem` | Timeline clip / generator / transition | `Sm2TiItem_id`, `DbType` (`Sm2TiVideoClip`, `Sm2TiAudioClip`, `Sm2TiTransition`, `Sm2TiGenerator`), `PrettyType`, `Start`, `Duration`, `In`, `MediaStartTime`, `MediaFilePath`, `MediaFrameRate`, `EffectFiltersBA`, `MediaTimemapBA`, `MarkersBA`, `RenderCacheBA`, `CompositionTable`, `pLmVerTable`, `FieldsBlob` |
| `ListMgt::LmPowerNode` | Color grading node graph | Links via `pLmVerTable` |
| `Gallery::GyStill` | Gallery stills / PowerGrades | Still metadata & grade refs |

### 1.3 `FieldsBlob` Binary Serialization
Observed in `SYSTEM CONFIG.xml` and `Project.db` rows:
- Hex-encoded (XML) or raw binary (SQLite BLOB) Qt `QDataStream`-compatible stream:
  - Header: `u32` version (`1`), `u32` entry count
  - Each entry: UTF-16BE `QString` key (`u32` byte length + UTF-16BE bytes), followed by `QVariant` type tag and serialized payload (bool, i32, f64, UTF-16BE string, nested byte array).
- Allows Resolve to add new fields without altering SQLite table schemas across versions.

### 1.4 Packaged Project & Timeline Archives
- `.drp` (DaVinci Resolve Project): ZIP archive (`zip.exe`) containing `project.xml` + `MediaPool/` + `SeqContainer/` + `Gallery/` XMLs.
- `.drt` (DaVinci Resolve Timeline): Exported timeline archive (`EXPORT_DRT` in `DaVinciResolveScript.pyi`).
- `.dra` (DaVinci Resolve Archive): Project + copied source media bundle.

---

## 2. Timeline Interchange Formats (Confirmed in `DaVinciResolveScript.pyi`)

| Format | Export Constant(s) | Import Support | Notes |
|---|---|---|---|
| **FCPXML** | `EXPORT_FCPXML_1_8`, `EXPORT_FCPXML_1_9`, `EXPORT_FCPXML_1_10` | Yes (`ImportTimelineFromFile`) | Apple Final Cut Pro XML; supports `<resources>`, `<format>`, `<asset>`, `<sequence>`, `<spine>`, `<asset-clip>`, `<transition>`, `<title>`, `<marker>`, connected lanes (`lane="1"`, `lane="-1"`). Best structural match for AntonCut's magnetic storyline + connected clips. |
| **FCP 7 XML** | `EXPORT_FCP_7_XML` | Yes | Legacy track-based XML (`<xmeml>`). |
| **OTIO** | `EXPORT_OTIO` | Yes | OpenTimelineIO JSON (`.otio`). Native `Timeline` -> `Stack` -> `Track` -> `Clip` / `Gap` / `Transition` + `RationalTime` / `TimeRange`. Cleanest modern JSON interchange. |
| **EDL** | `EXPORT_EDL` | Yes | CMX 3600 plain-text edit decision list (`.edl`). Reel, track (`V`, `A1`, `A2`), cut/dissolve (`C`, `D`), source TC in/out, record TC in/out, `* FROM CLIP NAME:`. |
| **AAF** | `EXPORT_AAF`, `EXPORT_AAF_NEW`, `EXPORT_AAF_EXISTING` | Yes (`AAFCOAPI.dll`) | Avid/Pro Tools binary container. |
| **ALE / CDL** | `EXPORT_ALE`, `EXPORT_ALE_CDL`, `EXPORT_CDL` | Yes | Avid Log Exchange & ASC Color Decision List XML. |
| **Subtitles** | `SUBTITLE_CAPTION_PRESET`, `SRT`, `VTT`, `TTML` | Yes | Plain-text `.srt` / `.vtt` subtitle import/export. |

---

## 3. Color, LUTs, Shaders & Graphics Formats

- **LUTs** (`C:\ProgramData\Blackmagic Design\DaVinci Resolve\Support\LUT`):
  - `.cube` (Iridas 1D/3D LUT — 109 of 124 built-in LUTs)
  - `.ilut` / `.olut` (Blackmagic 1D input/output LUTs)
  - `.3dl`, `.dat`, `.xml` (ACES/vendor transforms)
- **DCTL** (`Support\Developer\DaVinciCTL\*.dctl`):
  - C-like GPU kernel language compiled to CUDA/OpenCL/Metal at runtime; supports `DEFINE_UI_PARAMS(...)` for sliders/checkboxes/combos and `__DEVICE__ float3 transform(...)`.
- **Fusion Fuses** (`Support\Developer\Fusion Fuse\*.fuse`):
  - Lua scripts embedding `DCTLKernel` GPU shaders and `FuRegisterClass` UI parameter definitions.
- **OGraf HTML Templates** (`Support\Developer\OGraf HTML Templates\`):
  - `.ograf` ZIP packages containing `*.ograf.json` manifest + Web Component `.js` rendered via `ChromiumEmbeddedFramework`.
- **Dolby Vision / HDR10:** `EXPORT_DOLBY_VISION_VER_2_9` / `4_0` / `5_1`, `EXPORT_HDR_10_PROFILE_A` / `B`.

---

## 4. Configuration & Preference Files

- `config.user.xml`: `SM_UserPrefs` XML (auto-save, backup counts, handle frames `DefaultNumberOfHandleFrames=24`, fast nudge `DefaultFastNudgeFrames=5`, timeline overlay, scopes scale, trim editor behavior).
- `keyboard.preset.xml`: Keybinding delta overrides over Resolve's built-in shortcut tables.
- `SYSTEM CONFIG.xml`: Default project resolution (`1920x1080`), bit depth (`10`), `ColorScience` (`DAVINCI_YRGB`), `FPS` (`24`), `ThumbnailWidth`/`Height`, `AudioSettings` (`48000` Hz, `32`-bit, `2` channels).
