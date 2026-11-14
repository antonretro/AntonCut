# AntonCut — Resolve Compatibility & Feature Implementation Plan

**Primary Target Workflow:** *Top 10 Nintendo Switch Games* (observed in Resolve `Project.db`: 2 timelines, 36 tracks, 1,214 timeline items including 437 video clips, 736 audio clips, 19 Fusion transitions, 16 Fusion titles, 2 Rich Text+ titles, 2 Dip To Color Dissolves, 2 Slides).

---

## Priority 1: Edge-Drag Trimming (Ripple, Roll, Slip, Slide)
- **`retrocut-core/src/timeline.rs`:**
  - Existing: `trim_start(id, delta)` and `trim_end(id, delta)` (Ripple trim).
  - Add `roll_edit(left_id, delta)`: adjusts `left.duration += delta` and `right.source_in += delta, right.duration -= delta`, keeping combined duration constant and checking `TooShort` / `OutOfMedia`.
  - Add `slip_clip(id, delta)`: adjusts `clip.source_in += delta` within `[0, media_duration - duration]`, preserving timeline duration.
  - Add `slide_clip(id, delta)`: shifts `clip` by adjusting `prev.duration += delta` and `next.source_in += delta, next.duration -= delta` (preserving `clip` and total timeline duration).
  - Add unit tests for all 4 trim modes + undo/redo compatibility.
- **`retrocut-app/src/main.rs`:**
  - Add Edit Tool Mode (`TrimMode::Select` [`A`], `TrimMode::Trim` [`T`], `TrimMode::Blade` [`B`], `TrimMode::Slip` / `TrimMode::Slide` or modifier-based drag).
  - Hit-test clip edges (8px handle zone) and cut boundaries:
    - Dragging left/right edge in Select/Ripple mode -> `trim_start` / `trim_end`.
    - Dragging cut boundary in Trim (`T`) mode -> `roll_edit`.
    - Dragging clip body with `Alt` (or Slip mode) -> `slip_clip`; `Shift+Alt` (or Slide mode) -> `slide_clip`.
  - Push single undo step per drag gesture (`History::push` on drag start, commit on release).

## Priority 2: DaVinci Resolve-Compatible Keyboard Shortcuts
- **`retrocut-app/src/main.rs`:**
  - Transport / Shuttle: `J` (reverse 1x/2x/4x), `K` (pause), `L` (forward 1x/2x/4x), `Left`/`Right` (1 frame step), `Shift+Left`/`Right` (1 sec step).
  - Mark In/Out: `I` (set In), `O` (set Out), `Alt+X` (clear In/Out).
  - Tools & Editing: `A` (Select), `T` (Trim Edit Mode), `B` (Blade), `Ctrl+B` (Split at playhead), `Ctrl+T` (Add default Cross Dissolve at playhead/cut), `Ctrl+Shift+[` (Ripple trim start to playhead), `Ctrl+Shift+]` (Ripple trim end to playhead), `Shift+V` (Select clip at playhead), `Alt+Y` (Select clips forward), `Shift+Z` (Zoom to fit).
  - Respect text-input focus (`!ctx.wants_keyboard_input()`) so typing never triggers shortcuts.

## Priority 3: FCPXML, EDL, and OTIO Project Interchange
- **`retrocut-import` (or `retrocut-core` interchange module):**
  - **FCPXML (1.8 / 1.9 / 1.10):** Export & Import (`<fcpxml version="1.10">`, `<resources>`, `<format>`, `<asset>`, `<sequence>`, `<spine>`, `<asset-clip>`, `<transition>`, `<title>`, connected `lane="1"` / `lane="-1"`).
  - **EDL (CMX 3600):** Export & Import (`TITLE:`, `FCM: NON-DROP FRAME`, numbered events `001`, reel, `V`/`A`, `C`/`D`, source/record timecodes, `* FROM CLIP NAME:`).
  - **OTIO (`.otio` JSON):** Export & Import (`OTIO_SCHEMA: Timeline.1`, `Stack.1`, `Track.1`, `Clip.2`, `Gap.1`, `Transition.1`, `RationalTime.1`, `TimeRange.1`).
  - Wire into `File > Import Timeline...` and `File > Export Timeline...` in `retrocut-app` + round-trip tests.

## Priority 4: Improved Timeline Playback & Preview Caching
- **`retrocut-playback/src/player.rs` & `decode.rs`:**
  - Add bounded LRU decoded-frame cache keyed by `(MediaId, frame_index)` to eliminate redundant seeks during scrubbing, J/K/L shuttle, and loop playback.
  - Pre-decode / lookahead next frames on worker thread during playback.
  - Optional half/quarter preview proxy scale factor for smooth 60fps playback of 1080p/4K Switch footage.

## Priority 5: Additional Transitions, Title Effects, and Audio Tools
- **Transitions:** Edge-drag transition duration resizing on the timeline; additional motion/zoom presets (Whip Pan, Glitch, Flash, Shake).
- **Titles:** Keyframeable title position/scale/opacity and additional pop/wobble/bounce animation curves.
- **Audio:** Clip fade-in/fade-out handles on timeline, +3 dB / -3 dB / 0 dB crossfade curve selection.
