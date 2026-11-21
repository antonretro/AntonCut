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

## First: fix the wobbly zoom on stills (found Nov 21)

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

## Phase 2: blur on the GPU (about 1 session)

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
