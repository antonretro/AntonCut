# GPU preview plan (written Nov 21, 2026; start Nov 22)

Goal: heavy shots (layers, 4:3 on blur, blur, transitions) play smoothly in
the viewer the moment you press play, without waiting for the render cache.
Exports do not change: they keep the ffmpeg path that is proven and checked
frame by frame. The GPU preview only draws what it can draw exactly; anything
else falls back to today's path, shot by shot.

About three long sessions, one phase each. Each phase is useful on its own
and gets committed when it is measured and checked.

## How the preview works today

- `retrocut-playback/src/player.rs` plays a `Plan` segment by segment. For a
  layered segment (`VideoSeg::layered()`: overlays, blur behind, shadow,
  backdrop blur) `decode::decode_video` runs one ffmpeg filter graph
  (`segment_graph`) that scales, crops, rotates, fades and overlays every
  layer on the processor, and hands back finished RGBA frames.
- The render cache (`retrocut-app/src/render_cache.rs`) renders heavy shots
  once in the background and plays them back as plain video. Good after the
  first time; the first play still waits.
- Pieces already on the GPU, to build on:
  - `gpu_grade.rs`: a wgpu fragment shader that grades the viewer texture
    (an `egui_wgpu` paint callback), with a CPU copy of the maths for tests.
  - `live_motion_preview.rs`: while a clip is dragged on the Motion page it
    decodes the layer under it and the clip separately and draws both with
    egui (textured quads, so the GPU stacks them).

## ✅ First: fix the wobbly zoom on stills (found Nov 21, fixed Nov 22)

The Fix a Theme Park trailer's end card (a 1920x1080 PNG with the "Ken Burns
zoom" motion preset) wobbles like an old PlayStation game in the export:
measured on the logo's edge, it moves back and forth by 1-8 px from frame to
frame (270 of 359 frames jump more than 0.6 px; a smooth slow zoom moves a
fraction of a pixel, always the same way). Likely the per-frame scale and
place being rounded to whole (even) pixels for a still on the main track,
so size and position snap separately. 0.3.2 fixed this for some paths
("Slow zooms grow smoothly instead of in 2-pixel steps"); find which path a
still with motion takes and make it subpixel (e.g. scale once to a larger
size, then crop/scale with the zoom kept in fractions). Check with the same
measurement on `Videos\Fix a Theme Park Trailer.mp4` from 30 s, then
re-export the trailer.

**What was found on Nov 22 (morning):**
- The right measurement is patch tracking, not one row's edges (a zoom slides
  letters across a row by itself): `scratchpad/trailer/wobble.py` style,
  following 8 detailed patches by normalised cross-correlation to a tenth of
  a pixel. Checked on a mathematically perfect zoom of the same logo
  (rendered in Python, bicubic affine, same x264 encode): 0.01-0.10 px
  frame-to-frame change, no direction flips. The trailer's end card:
  0.47-0.96 px, direction flips on about half the frames. So the shimmer is
  real.
- Cause: the slow-zoom path in `decode.rs` (`overlay_chain`, the `ss > 1`
  branch) draws at 2x for big canvases (4x only up to 1400 px), so sizes step
  in half pixels; centring rounds again; and `overlay` places the canvas at
  whole pixels (it truncates). The roundings fight each other.
- Tried and ruled out (all ffmpeg 9.0):
  - `perspective` with eval=frame: its `in` counter never advances, so it
    can't animate (tested with a moving bar: no movement).
  - `libplacebo` crop_x/pos_x: per-frame, but rounds to whole pixels.
  - `geq` with interpolation=bilinear and T: perfectly smooth (0.02 px), but
    about 0.07x real time even on a simple formula, and far slower with the
    motion's piecewise formula (the trailer export went from 63 s to over
    10 min). Not usable.
  - Drawing at 8x: smooth enough, but ~500 MB a frame at 1080p.
- **Built Nov 22 (`retrocut-playback/src/still_motion.rs`):** measured after: 0.002-0.03 px a frame, no direction flips (perfect reference: 0.01-0.10); export 63 s -> 76 s the first time, then cached. Original note: draw slow motion on a *still picture* in Rust, not ffmpeg:
  for each frame, an exact affine resample (separable bicubic, premultiplied,
  rayon across rows) of the picture into the canvas, with the fraction of
  the position included; write the frames as a lossless intermediate
  (FFV1/qtrle with alpha) named by a hash of picture + motion + size + fps,
  and use that file as the overlay source with the motion already applied
  (overlay at the whole-pixel position). Stills are the common case
  (logos, photos, Ken Burns on screenshots). For slow zooms on *video*, the
  GPU preview (phase 1) draws them exactly in the viewer; for the export,
  look at decoding at 2x and the same Rust resample, measured before adopting.

Also test a slow zoom and a slow move (pan) on a **video** clip, on the main
track and on an overlay row, in the export and in the viewer, with the same
measurement: fix every path that steps or wobbles, and add a test that fails
if a slow zoom ever moves backwards or by more than a pixel a frame.

## Measure first (start of phase 1)

`crates/retrocut-playback/examples/heavy_fps.rs` times the current path on a
project's heaviest shots (frames a second against the 60 needed):

    cargo run -p retrocut-playback --example heavy_fps --profile quick -- "<Top 10 Rebuild.acproj>" 8

Record the table in this file before changing anything, and again after
each phase, on the same shots.

## Measured Nov 22, and why phase 1 is deferred

heavy_fps on the Top 10 Rebuild project (cold where noted). The preview ran
layered shots with 2 ffmpeg filter threads; playing ones now get
2 + 2 per overlay, up to 6 (`decode.rs` `decode_video`; a paused frame keeps
2; `RC_LAYER_THREADS` sets it by hand for measuring):

| shot | layers | before (2 threads) | after |
|---|---|---|---|
| 650.5 s | 3 | 52-56 fps | 84 fps |
| 669.8 s | 3 | 42-44 fps | 62 fps |
| 7.9 s | 2 | 78 fps | 94 fps |
| 32.9 s | 2 | 70 fps | 93 fps |

After the change none of the top 40 layered shots runs under 60 fps. The
2023 Imported project's 514.8 s shot: 51 fps cold (slow drive), 65-71 warm.
This project has no blur shots.

So phase 1's goal (layered shots at 60 fps from cold) is met by the thread
change, and the GPU layer work below is **deferred** until a shot needs it.
Phases 2 (blur) and 3 (transitions) are still open.

## Phase 1: layered shots stacked by the GPU (about 1 session)

What: picture-in-picture, face cams, split screen, multicam angles, overlays
that move, size, turn, crop or fade.

1. **Layer streams.** For a layered segment, decode each layer on its own at
   preview size with only its per-source work (speed, grade, effects that
   are not overlay effects): reuse the single-source path of `decode_video`.
   One reader thread per layer, frames matched by index.
2. **Frame type.** `player::Frame` gains a layered form: the base frame plus
   each overlay's RGBA and its `Transform` at that frame
   (`Motion::at(local)`), with blend mode. The player sends that instead of
   a composited frame when the segment qualifies.
3. **Drawing.** The viewer draws the base texture, then each overlay as a
   textured quad: scaled, rotated about its centre, cropped (UVs), with
   opacity as vertex alpha. Start with egui meshes (as
   `live_motion_preview.rs` does); move to a wgpu callback only if a shader
   is needed (phase 2 will need one).
4. **Which segments qualify** (`gpu_ok(seg)`): overlays with motion, crop,
   opacity, hold or eased keyframes, flips; normal blend. Not yet: chroma
   key, blend modes other than normal, drop shadows, backdrop blur, the
   blurred-clip backdrop (phase 2), transitions (phase 3). Those stay on
   ffmpeg.
5. **Exactness.** Compare against ffmpeg on still frames: render the same
   moment both ways (windowless `--picture` on the GPU path, `render_frame`
   for ffmpeg) and require the difference to be within a few grey levels
   outside edges. Add a test per case (PiP corner, split screen 2x2, a fade,
   a turned clip, a hold cut).
6. **Fallback.** Any decode error or unsupported layer: the segment plays the
   old way. Never a black viewer.

Done when: the Top 10's PiP / split-screen / multicam shots play at 60 fps
from cold in the viewer, the comparison tests pass, the screen check is
unchanged, and the heavy_fps table shows the gain.

## Phases 2-3 measured first (Nov 22): not needed

A test project (Mario Kart 8 1080p60 from the E: drive): a 4:3 game on its
blurred self, Gaussian blur, lens blur, and two dissolves (one into lens
blur). `heavy_fps <project> 12 all` now times every busy shot and splits
the time to the first frame from the steady speed; `fast` plays it as the
app does in Fast quality (editing copies, 768x432).

| shot | originals: first frame / steady fps | Fast (copies): first frame / steady fps |
|---|---|---|
| 4:3 on blur (3 layers) | 1.23 s / 65 | 0.21 s / 122 |
| Gaussian blur | 0.64 s / 89 | 0.35 s / 146 |
| lens blur | 0.56 s / 154 | 0.37 s / 206 |
| dissolve into lens blur | 0.95 s / 85 | 0.16 s / 160 |
| dissolve | 1.76 s / 97 | 0.14 s / 256 |

Every kind of shot already runs faster than 60 fps once started. The only
slow part was the first frame from the original files: Switch captures have
a keyframe every ~4 s, so jumping in decodes up to 4 s of video (about 1 s;
hardware decoding measured no faster). The editing copies (made in the
background on import) fix that, and the player starts the next two shots
early while one plays. So GPU blur and GPU transitions would not be felt;
they stay parked unless a project shows a shot under 60 fps in `fast` mode.

## Phase 2: blur on the GPU (about 1 session) (parked)

What: the 4:3 game on its blurred self (`blur_behind`), backdrop blur,
Gaussian blur, and probably bloom.

1. A wgpu callback (like `gpu_grade.rs`) with a separable Gaussian blur in
   two passes at reduced size (half or quarter, as the ffmpeg chain does),
   in linear light, premultiplied, with mirrored edges, matching
   `retrocut_core::effects::gaussian_blur`.
2. `blur_behind`: draw the clip scaled to cover the frame, blurred, then the
   true-shape clip on top (phase 1 quad).
3. Gaussian / backdrop blur as effects on a layer, when their settings are
   constant or keyframed on amount only.
4. Exactness tests against ffmpeg as in phase 1 (blur differs a little by
   nature: allow a small mean difference, check no visible banding).

Done when: the TTYD 4:3-on-blur shot and blurred shots play from cold at
60 fps.

## Phase 3: transitions and finishing (about 1 session)

1. Dissolves, dips to black and white, flashes and whips as shaders between
   the two sides (each side drawn by phases 1-2 or decoded plain).
2. Titles stay as they are (already drawn by egui over the picture).
3. Go through every effect and look AntonCut has and mark each GPU-ready or
   not, so the fallback is explicit.
4. Soak test: play the whole Top 10 and the Fix a Theme Park trailer in the
   viewer; count dropped frames before and after; scrub hard.
5. Update the roadmap, What's new (next unreleased version), commit, push.

## Rules for this work

- Exports never use the GPU path.
- Build to `C:/Users/Anthony/rc-build`, `CARGO_INCREMENTAL=0`, `-j 2`;
  watch C: space and memory (close Spinstone if it is eating RAM, with
  Anthony's OK).
- Every phase: `cargo test`, `python tools/screen_check.py`, the heavy_fps
  table, then commit and push.
