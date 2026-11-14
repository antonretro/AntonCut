# DaVinci Resolve 21.1.1.10 — Component Inventory

**Inspected Installation:** `C:\Program Files\Blackmagic Design\DaVinci Resolve`  
**Observed Binary Version:** `21.1.1.10` (`Resolve.exe`, `608,703,344` bytes, Copyright © 2026 Blackmagic Design Pty. Ltd.)

---

## 1. Directory Layout

### 1.1 Program Files (`C:\Program Files\Blackmagic Design\DaVinci Resolve`)
| Directory | File Count | Role |
|---|---:|---|
| `AfResources` | 72 | Audio/Fairlight UI & DSP resources |
| `audio` | 1 | Qt audio plugin (`qtaudio_windows.dll`) |
| `CanonLUTs` | 45 | Built-in Canon camera LUTs |
| `Control` | 1 | Control surface support |
| `Documents` | 4 | `DaVinci Resolve.pdf`, `License.html`, `ReadMe.html`, `Third Party Licenses.rtf` |
| `Fusion` | 78 | Fusion compositing runtime, presets, and configs |
| `imageformats` | 5 | Qt image plugins (`qgif.dll`, `qico.dll`, `qjpeg.dll`, `qsvg.dll`, `qtiff.dll`) |
| `PGTools` | 10 | PostgreSQL client utilities (`pg_dump`, `psql`, etc.) for Project Server DBs |
| `platforms` | 1 | Qt Windows platform plugin (`qwindows.dll`) |
| `Plugins` | 1,073 | Built-in Fusion/3D/FX plugins (`3d.plugin`, `alembic.plugin`, `fbx.plugin`, `fuses.plugin`, `krokodove.plugin`, `ograf.plugin`, `opencolorio.plugin`, `openfx.plugin`, `openvr.plugin`, `paint.plugin`, `particles.plugin`, `text.plugin`, `utilities.plugin`, `USD/`, `ChromiumEmbeddedFramework/`) |
| `Qt`, `QtGraphicalEffects`, `QtQml`, `QtQuick`, `QtQuick.2` | 575 | Qt 5 QML/Quick UI runtime |
| `ResolvePython` | 36 | Bundled Python 3.14 (`python314.dll`, `ResolvePython.exe`, `DaVinciResolveScript.py`) |
| `scenegraph` | 1 | Qt Quick scenegraph backend |
| `Skins` | 1 | UI skin/stylesheet assets |
| `sqldrivers` | 2 | Qt SQL drivers: `qsqlite.dll` (local Disk DB) and `qsqlpsql.dll` (PostgreSQL Project Server) |
| `styles` | 1 | Qt Windows style plugin |
| `UI_Resource` | 1,404 | Icons, `DVPImages/` (71), `Steinway/` (1,332), `ASClogo.jpg` |

### 1.2 Shared System Data (`C:\ProgramData\Blackmagic Design\DaVinci Resolve`)
| Path | File Count | Role |
|---|---:|---|
| `Support\Developer\CodecPlugin` | 21 | C++ IO Codec Plugin SDK (`IOPluginDefs.h`, `IOPluginProps.h`, `x264_encoder_plugin`) |
| `Support\Developer\DaVinciCTL` | 21 | DCTL GPU shader examples & ACES IDT/ODT transforms (`.dctl`) |
| `Support\Developer\Fusion Fuse` | 19 | Lua + DCTL GPU kernel `.fuse` SDK (`Fusion Fuse SDK.pdf`, `.fuse` examples) |
| `Support\Developer\Fusion Templates` | 4 | Template packaging examples |
| `Support\Developer\OGraf HTML Templates` | 21 | HTML/JS Web Component motion graphics templates (`.ograf`, `.ograf.json`) |
| `Support\Developer\OpenFX` | 82 | OpenFX C++ plugin SDK |
| `Support\Developer\Scripting` | 26 | Python/Lua scripting API (`README.md`, `DaVinciResolveScript.pyi`, examples) |
| `Support\Developer\Workflow Integrations` | 47 | Electron/JS Workflow Integration plugin examples |
| `Support\LUT` | 124 | Built-in LUTs (`.cube`: 109, `.ilut`: 8, `.olut`: 2, `.xml`: 3, `.dat`: 2) |
| `Support\Technical Documentation` | 2 | `DaVinci Remote Panel.txt`, `User Configuration folders and customization.txt` |
| `Support\Fairlight` | 8 | Fairlight system presets/resources |
| `Support\easyDCP` | 77 | DCP packaging/certificate resources |
| `Support\plugins` | 22 | CineForm (`CFHDDecoder64.dll`, `CFHDEncoder64.dll`) and `.bin` plugin caches |

### 1.3 Per-User Data (`%APPDATA%\Blackmagic Design\DaVinci Resolve`)
- `Preferences\`:
  - `config.user.xml` — User preferences (`SM_UserPrefs` XML + `FieldsBlob` hex-encoded `QDataStream` map)
  - `keyboard.preset.xml` — Custom keyboard mapping overrides
  - `dblist.conf`, `activedb.conf` — Active & registered project databases (`DISK` or PostgreSQL)
  - `recentprojects.conf`, `UI.preset`, `config.dat`
  - `Fairlight\` — `System Parameters.xml`, `FairlightFXConfiguration.xml`, `VST3Configuration.xml`, `MonitorIO.xml`
- `Support\`:
  - `Resolve Disk Database\Resolve Projects\` — Local SQLite database root (`SoundLib.db`, `Settings\SYSTEM CONFIG.xml`, `Users\<user>\User.db`, `Users\<user>\Projects\<name>\Project.db`)
  - `OFXPluginCacheV2.xml` — Cached third-party OFX plugin descriptors
  - `logs\` — `davinci_resolve.log`, `DPDecoder.*.log`, `gpudetect.bin`, `resolve_graphics_log.txt`

---

## 2. Executables

| Executable | Size | Version | Purpose |
|---|---:|---|---|
| `Resolve.exe` | 608,703,344 | 21.1.1.10 | Main DaVinci Resolve application |
| `Blackmagic Remote Monitor.exe` | 204,170,096 | 21.1.0 | Remote monitoring client |
| `DaVinci Resolve Welcome.exe` | 32,795,504 | — | Onboarding / Project Manager welcome |
| `VstScanner.exe` | 4,741,048 | 21.1.1.9 | Out-of-process VST3 audio plugin scanner |
| `sqlite3.exe` | 3,770,296 | 3.53.2 | Bundled SQLite CLI |
| `DaVinciPanelDaemon.exe` | 1,583,984 | — | Blackmagic hardware control panel daemon |
| `bmdpaneld.exe` | 257,976 | — | BMD panel service |
| `EuphonixPanelDaemon.exe` | 178,104 | — | EuCon / Euphonix audio control surface daemon |
| `JLCooperPanelDaemon.exe` | 168,816 | — | JLCooper panel daemon |
| `TangentPanelDaemon.exe` | 100,720 | — | Tangent color panel daemon |
| `fuscript.exe` | 94,576 | 21.1.1 | Fusion / Resolve external scripting host |
| `OFXLoader.exe` | 25,456 | — | Out-of-process OFX plugin probe |
| `TestIOWin.exe` | 35,288 | — | IO diagnostic utility |
| `zip.exe` | 145,880 | — | Archive utility (used for `.drp` / `.dra` packaging) |

---

## 3. Core Technologies & Dependencies (Confirmed by DLLs & Binaries)

- **UI Framework:** Qt 5 (`Qt5Core.dll`, `Qt5Gui.dll`, `Qt5Widgets.dll`, `Qt5Quick.dll`, `Qt5Qml.dll`, `Qt5QuickControls2.dll`, `Qt5Charts.dll`, `Qt5Sql.dll`, `Qt5OpenGL.dll`, `Qt5WebSockets.dll`) + Chromium Embedded Framework (`Plugins\ChromiumEmbeddedFramework`) for web/OGraf/integrations.
- **Media Decoding / Encoding / Containers:**
  - FFmpeg 6.x (`avcodec-60.dll`, `avformat-60.dll`, `avutil-58.dll`, `swscale-7.dll`)
  - Camera & Mezzanine SDKs: `BlackmagicRawAPI.dll`, `ArriImageSdk.9.dll` (CPU/CUDA/OpenCL transforms), `CrmSdk.dll` (Canon Cinema RAW), `SonyRawDev.dll`, `SonyXAVCEncoder.dll`, `ProResRAW.dll`, `DNxSDK-vs2019.dll`, `DNxUncompressedSDK-vs2019.dll`, `codexhdedecoder.dll`, `CFHDDecoder64.dll` / `CFHDEncoder64.dll` (CineForm), `fraunhoferdcp.dll`
  - Hardware Acceleration (confirmed via DLLs & `Resolve.exe` RTTI): NVIDIA CUDA 11/12 + cuDNN 9 + cuFFT (`cublas64_12.dll`, `cublasLt64_12.dll`, `cudnn64_9.dll`, `cufft64_11.dll`, `DecoderCUDA.dll`), Intel QuickSync (`IOQuickSyncD3DDevice`, `IOQuickSyncDecoder`, `IOQuickSyncEncoder`), OpenCL (`DecoderOpenCL.dll`), DirectML (`DirectML.dll`), OpenVINO (`openvino.dll`, `openvino_intel_gpu_plugin.dll`).
- **AI / ML Inference:**
  - `ggml.dll`, `ggml-base.dll`, `ggml-cpu.dll`, `ggml-cuda.dll` (local speech-to-text / LLM inference)
  - `torch.dll`, `torch_cpu.dll`, `c10.dll`, `fbgemm.dll` (PyTorch / Neural Engine)
- **Image Processing & 3D / VFX:**
  - OpenCV 4.9.0 (`opencv_*490.dll`: core, imgproc, imgcodecs, video, videoio, optflow, calib3d, objdetect, ximgproc, ml)
  - `OpenEXR.dll`, `OpenImageIO.dll`, `openvdb.dll`, `ceres.dll` (solver for tracking/stabilization)
  - `fusiongraphics.dll`, `fusionoperators.dll`, `fusionsystem.dll`, `fusionscript.dll`, `FusionPage.dll`
  - Universal Scene Description (`Plugins\USD\`, 814 files), Alembic (`alembic.plugin`), FBX (`fbx.plugin`), OpenColorIO (`opencolorio.plugin`), OpenVR (`openvr.plugin`)
- **Audio Engine (Fairlight):**
  - `FairlightPage.dll`, `BMDAudioPlugins.dll`, `VoiceIsolation.dll`, `DolbyAtmosBridge.dll`, `AmbisonicsBridge.dll`, `AudioVividBridge.dll`, `portaudio_x64.dll`, `soxr.dll`
- **Interchange & Database:**
  - `AAFCOAPI.dll` (AAF import/export)
  - `gstreamer.dll`, `id3.dll`, `quazip.dll`, `hunspell.dll`, `sqlite3.exe` (3.53.2)
