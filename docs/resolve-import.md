# Opening DaVinci Resolve projects in RetroCut

**File > Open DaVinci Resolve project…** (or the MCP tool `open_resolve_project`)
opens a timeline from your Resolve projects as a new, unsaved RetroCut project.
Resolve's files are only read, never changed. The code is in
`crates/retrocut-import`.

This page records how Resolve stores a project, which route the importer
takes, and, honestly, what comes across exactly, what is drawn differently, and
what can't come across yet.

## 1. Route chosen: read `Project.db` directly

Three routes were looked at:

| Route | Verdict |
|---|---|
| **Read Resolve's `Project.db` directly (SQLite, read-only)** | **Chosen.** Everything is in there: cuts to the frame, transitions, Text titles, Fusion title text and layout, compound clips. Works when Resolve is closed or not installed. |
| Resolve's own FCPXML / OTIO export | Needs Resolve running and the project opened, which writes to Resolve's database. FCPXML loses Text+ text and style and the Fusion template data. `davinci-resolve-mcp` (at `C:\Users\Anthony\Projects\davinci-resolve-mcp`) can export through `timeline("export_timeline_checked", {"format": "fcpxml"})` and render with alpha through `render(...)` with `ExportAlpha`. That is the way to bring in Fusion work as rendered clips later. |
| `.drp` export plus `drp-format` | The `drp-format` code in `davinci-resolve-mcp/resolve-advanced/vendor/drp-format` (MIT) reads `.drp` zips of XML, not `Project.db`. Its notes on keyed dicts, Text+ comps and markers matched what was found here and saved time. |

The database is opened as `file:...Project.db?mode=ro&immutable=1`, so SQLite
never writes or locks it.

## 2. What is stored where

All of this was worked out from Anthony's own projects (`Top 10 2026`,
`Top 10 Must Have 3DS eShop Games`, `Top 10 Nintendo Switch Games 2023`).
Resolve's programs were never opened up, which is the clean-room rule.

| What | Where |
|---|---|
| Timelines | `Sm2Timeline (Name, Sequence)` → `Sm2Sequence` |
| Frame rate | `Sm2Sequence.FrameRate`: 16 bytes, little-endian f64 (`60.0`) |
| Size | `Sm2Sequence.Resolution`: `[u32 0][u32 w][u32 0][u32 h]` big-endian |
| Start timecode | `Sm2Sequence.MediaExtents`: LE f64 start seconds (3600 = 01:00:00:00) |
| Tracks | `Sm2SequenceContainer(Sm2Sequence_id)` → `Sm2SequenceContainer_Sm2TiTrack (DbPropertyName = VideoTrackVec / AudioTrackVec, DbIndex)` |
| Items on a track | `Sm2TiItem_Sm2TiTrack (DbOwner = track, DbIndex)` → `Sm2TiItem` |
| Item kind | `Sm2TiItem.DbType`: `Sm2TiVideoClip`, `Sm2TiAudioClip`, `Sm2TiGenerator`, `Sm2TiTransition` |
| Position | `Start`, `Duration`, `In` = `"<frames>|<LE f64 fraction as hex>"`, in **timeline** frames. `In` is also counted at the timeline's rate, even for 30 fps clips (checked against the source frame counts). |
| File | `MediaFilePath`; details in `Sm2MpMedia` → `BtVideoInfo.Time` (`NumFrames`, `FrameRate`) and `.Geometry` (`Resolution`), which are keyed dicts |
| Transition look | `PrettyType` ("Dip To Color Dissolve", "Slide", "Fusion Transition"). Fusion transitions name their template in `FieldsBlob` (`Templates/Edit/Transitions/Slide Right`). |
| Transition placement | `AlignmentType`: 2 = centred on the cut, 1 = starts on the cut, 0 = ends on it |
| Edit-page Text title | `Sm2TiGenerator` named "Rich": the rich text, fonts and colour are inside `EffectFiltersBA` (effect 48, parameter 15). Its position and zoom are the Inspector's (below). |
| Inspector: Transform | `EffectFiltersBA` effect 4. 42/43 = zoom X/Y (1 = fit). 40 = position X as a share of the frame width, 41 = position Y as a share of the height, **up is positive** (so −0.3277 is 354 px down on 1080). Unset slots mean the default. Rotation, anchor, pitch/yaw and flip were never set in the projects, so their ids are unknown; any other number found is reported. |
| Inspector: Cropping | effect 6. 54 = left, 55 = right (shares of the frame width), 56 = top, 57 = bottom (shares of the height). The rest of the picture **stays where it was** ("Retain Image Position" doesn't change that here). |
| Inspector: Composite | effect 2. Mode and opacity were left at Normal / 100% on every clip, so no values were stored. |
| Dynamic Zoom | effect 118, with keyframes (field 10 instead of a value). Not decoded. |
| ResolveFX | effect 50, named `com.blackmagicdesign.resolvefx.<id>`: `dropshadow`, `gaussianblur`, `ofx3dkeyer` in these projects |
| Fusion title / Text+ | `Sm2TiVideoClip` with no file and a `CompositionTable` → `Sm2TiCompositionTable.CompositionBA` |
| Compound clip | the item's `MediaRef` → `Sm2MpMedia` with `DbType = Sm2MpCompoundClip` and its own `Sequence` |
| Colour grades | per-item version tables (`pLmVerTable` → `ListMgt::LmVersionTable`). Not decoded yet. |

Blob wrappings:

- **Keyed dict**: `[u32 BE 1][u32 count]`, then for each entry a UTF-16BE key
  with its byte length, a u32 type, a null flag byte and the value. This is
  Qt's QVariant layout: 1 bool, 2/3 int, 4/5 int64, 6 double, 0x0a string,
  0x0c bytes.
- **Fields**: `[u32 BE 2][u32 BE len][flag]` then protobuf. Flag `0x81` means
  the protobuf is zstd-compressed.
- **Fusion comp**: `[u32 len][zlib]` holds a Qt map. In it, the Lua
  `Composition { … CustomData = { TEMPLATE_ID = … } … Compressed = true }` is
  followed by `\0`, a `[u32 LE len]` and a second zlib holding the Lua tool
  table (`StyledText`, `Font`, `Style`, `Size`, `Center`, `Red1…`). Text is
  UTF-8 with Lua `\ddd` byte escapes. Older projects use Windows-1252.

## 3. How a Resolve timeline becomes a RetroCut one

- **Video track 1 → the magnetic storyline.** Empty stretches become black
  "Gap (black)" clips, so every later cut stays on its frame. One gap also
  runs to the end of the longest track, so music past the last picture isn't
  cut off.
- **Higher video tracks and all audio → connected clips** on the storyline
  clip they start over. The lane is the track number: V2 is lane 1, A1 is
  lane −1.
- **Linked sound.** Audio that sits exactly under its own picture (same file,
  start and in point) is that clip's own sound and is not added twice. A
  file's sound only plays if Resolve had it on an audio track, so game footage
  that was silent in Resolve stays silent.
- **Compound clips** are opened up and trimmed to the part they show. On
  track 1 each one becomes a **section** with its name.
- **Transitions on track 1** → RetroCut transitions on the matching cut, same
  length.
- **Text titles and Fusion titles** → RetroCut titles: text, font
  (`Font` + `Style`, e.g. "LEMON MILK Medium Italic"), size, colour, box,
  position and anchor, then moved and zoomed by the clip's Inspector values.
- **Inspector zoom, position and crop → Motion** (`motion.base`) on the
  storyline and connected clips, so stacked and scaled layers come in as
  picture-in-picture. A moved clip is drawn over what's below it; an
  unmoved one fills the frame and covers lower layers, as in Resolve.
  Units: zoom stays as it is (both mean 1 = fit), RetroCut position
  = (X, −Y), and crop is turned from a share of the frame into a share of
  the fitted picture. Because RetroCut centres what's left after a crop and
  Resolve doesn't, the position is shifted by half the cropped amount.
  Zoom and position on a compound clip are combined with those of the clips
  inside it.
- The project's first format is set to the timeline's size, with its frame
  rate.

Everything that isn't exact is listed in the import report, a window in the
app or the text returned by the MCP tool, with timecodes. Nothing is dropped
silently.

## 4. Checked on `Top 10 2026` (Timeline 2)

Checked with a separate Python reader against Resolve's own rows
(`scratchpad/verify.py`, not part of the app):

| Check | Result |
|---|---|
| Storyline clips: start, end, in point and name | **419 of 419 identical**, to the frame |
| Timeline length | 104,524 frames in both |
| Clips on other tracks: lane, start, length, in point | **51 of 51 identical** |
| Title start times | **18 of 18 identical** |
| Transitions | 19 of 21 on cuts with the same length. 1 fade-in at 00:00 skipped (see below). 2 "Slide"s on a title are drawn as the title's own slide. |

Frames rendered with `retrocut.exe --mcp` → `render_frame`. The footage isn't
on this PC (all 299 files are on drives or folders that no longer exist), so
for this check each missing file was swapped for a generated test clip that
prints its own frame number:

| Time | Resolve's data says | RetroCut rendered |
|---|---|---|
| 00:05.50 | Galaxy 2_1.mp4, source frame 28621 | source frame **28621**, plus "TOP 10 / MUST HAVE" in LEMON MILK Bold |
| 00:27.55 | the cut, in the middle of a 58-frame Dip to Black | frame dimmed to about half, as expected mid-dip |
| 00:28.60 | Segment_0001.mp4, source frame 2972; "#10 \| Super Mario 3D World + Bowser's Fury" lower third | source frame **2972**; black text on a white box, bottom-left |
| 08:49.80 | middle of a "Slide Right" | both clips half-way through RetroCut's "Slide In Right" |
| 15:30.00 | Text title "Promo code: AntonRetro / surfshark.deals/antonretro" | same text, LEMON MILK Medium, lower middle |

Inspector moves (test pictures have the real files' sizes, rendered at 960×540):

| Time | Resolve's data says | RetroCut rendered |
|---|---|---|
| 08:47 | subscribe-button clip on V6: zoom 0.65, X +430 px, Y −354 px | 624×351 picture centred at (695, 447), the bottom-right corner |
| 15:31 | Sidepanel.png (square) on V2: zoom 1.86, Y −1337 px | only its top edge shows, a bar across the bottom 19% under the promo text |
| 15:37.5 | Surfshark logo (3127×720) on V4: zoom 0.64 | 614×141, centred. From 15:38.73 a full-frame clip on V5 covers it, in both |
| 3DS eShop 00:46 | background copy at zoom 2.84 plus foreground at 0.89, both cropped 3.1% / 3.4% left/right | blown-up background behind an 797-wide centred picture |
| 3DS eShop 05:13 | 400×480 3DS capture: bottom 50.1% cropped, zoom 1.78, Y −482 px | the top screen fills the frame, as the edit intends |

No Resolve render of this video exists on this PC, and opening the project in
Resolve to render one would write to Resolve's database. So title **size and
placement** were not compared pixel for pixel against Resolve. Cuts and
timing were checked exactly.

## 5. What matches, what is close, what can't come across yet

### Matches exactly
- Every cut, clip length and source in point on every track, including
  sub-frame audio positions.
- Clip order and names, timeline frame rate and size.
- Which files' sound plays (only sound that was on Resolve's audio tracks).
- Title text, timing and font name. The ’ apostrophes in "Bowser’s Fury"
  were mis-stored by Resolve as U+0092 and are put back.
- Lengths of dissolves and dips (Cross Dissolve, Dip To Color, Blur Dissolve).

### Close, not exact
- **Slide / Push / Wipe / Zoom / Rotate transitions** map to the nearest
  ffmpeg `xfade` look ("Slide Right" → "Slide In Right", "Rotate" → "Iris
  Open"). The timing is the same but the motion isn't. Transitions Resolve had
  off-centre are centred, keeping their length.
- **Fusion title templates** ("Simple Box 1 Line Lower Third", "Slide In and
  Scroll"): text, font, colour, box and position come across. The template's
  own animation is replaced by RetroCut's "Slide up". The rounded,
  see-through box is drawn square and solid. Shapes, masks and extra layers
  aren't drawn.
- **Text+ size**: Text+ `Size` is treated as letter height ÷ frame height.
  That fits how wide his lower thirds have to be, but hasn't been measured
  against a Resolve render.
- **Edit-page Text titles**: text size before the Inspector zoom is a
  guess (8% of the frame). Text with several fonts is drawn in its first
  font.
- **Zoom X ≠ zoom Y** (8 clips in the 3DS project, e.g. 0.84 × 0.89): drawn at
  the average both ways.
- **Fonts in exports**: titles render through ffmpeg's libass, which on this
  PC finds "LEMON MILK Medium" but not "LEMON MILK Medium Italic", so lower
  thirds export in a fallback sans font. The viewer uses the right file. This
  is a RetroCut export issue (libass needs a `fontsdir`), not an import one.
- **Transitions on tracks 2 and up**: kept as the title's own animation when
  they sit on a title's start or end, otherwise listed as skipped.

### Not brought in yet (always listed in the report)
- **Colour grades.** Most clips have a Color page version table. The node
  graphs aren't decoded yet, so imported clips start with no look; RetroCut's
  Look page (`Grade` on each clip) can grade them after import.
- **Gaussian Blur and Drop Shadow** (ResolveFX). The 3DS eShop layout is a
  blurred, blown-up copy behind a sharp, shadowed picture; the copy comes in
  sharp (221 blurs, 219 shadows). RetroCut has no blur or shadow yet.
- **3D Keyer** (green screen): the subscribe-button clip's green isn't keyed
  out, so its whole picture shows (3 clips).
- **Dynamic Zoom** (Ken Burns, 6 clips) and keyframes on any Inspector value
  (none in these projects; the first value would be used).
- **Composite modes and opacity** (Screen, Add and so on): reported if set;
  none were in these projects. RetroCut has no blend modes.
- Rotation, anchor point, pitch/yaw and flip: ids unknown (never used), so
  they're reported by number if they turn up.
- Crops on a compound clip (its own zoom and position are applied).
- **Fusion effects on footage** and Fusion clips with no Text+. They need
  rendering from Resolve with alpha (possible through `davinci-resolve-mcp`'s
  render tools while Resolve runs) and bringing in as clips.
- **A fade from black at the very start** (Dip to Color, "starts on cut", at
  00:00). RetroCut transitions need a clip on both sides.
- Speed changes, audio volume and keyframes, markers, AutoSubs captions as
  editable captions (captions made with AutoSubs are Text+ clips and come in
  as titles), and subtitle tracks. None of these were in the three test
  projects except as titles.
- Track on/off, mute and lock (`Sm2TiTrack.Flags` isn't decoded). Such tracks
  are brought in and noted.

## 6. Using it

- App: **File > Open DaVinci Resolve project…**, search, pick the project and
  timeline (the biggest is picked first), then **Open**. The report window
  lists every difference with timecodes. Save to keep it as `.rcproj`. Use
  **File > Find missing files** for moved footage.
- MCP: `list_resolve_projects {filter}` and
  `open_resolve_project {project, timeline?, path?}`.
- Command line (developer):
  `cargo run --release -p retrocut-import --example resolve_dump -- "Top 10 2026" out.rcproj`.

Also fixed while checking this: since 44e62cd, the subtitle script's
`[V4+ Styles]` and `[Events]` headers had leading spaces. libass skipped them,
so every title and caption rendered with default looks (white, no box). This
is fixed in `retrocut-core/src/captions.rs`, with a test.
