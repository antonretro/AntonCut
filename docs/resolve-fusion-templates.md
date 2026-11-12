# Resolve's Fusion transitions and titles in AntonCut

What was looked at in DaVinci Resolve, what was found, what AntonCut now
draws from it, and what is still different. Written 10 November 2026.

## 1. What was and wasn't looked at

**No authorization document was available.** The task named one, but its path
was never filled in, and nothing like it is in this repository or in
Resolve's folders. So nothing that would need Blackmagic's permission was
done:

- No Resolve program file (`Resolve.exe`, `FusionPage.dll`, any `.dll`,
  `.exe` or `.bin`) was opened, disassembled, decompiled or traced.
- No Resolve file was changed, and Resolve was not run.

This is also AntonCut's own clean-room rule (`PLAN.md` §15b, `README.md`).

What was read:

| What | Where | Why it is fair to read |
|---|---|---|
| The Fusion template bundle | `C:\Program Files\Blackmagic Design\DaVinci Resolve\Fusion\Templates\Templates.drfx` | A plain zip of plain-text `.setting` files. Resolve shows the same node graphs to any user who opens a template on the Fusion page. |
| Folders in it | `Edit/Transitions/` (67 transitions), `Edit/Titles/` (about 110 titles) | |
| Anthony's own projects | Resolve's `Project.db`, read-only, as before (`docs/resolve-import.md`) | |

The bundle was unpacked to a temporary folder outside the repository. **None
of its text or pictures is in AntonCut.** AntonCut holds only the numbers
needed to draw the same thing (easing names, scales, offsets, a few curve
points), which are listed below with the file each came from.

`PLAN.md` §15b lists the sources AntonCut may study, and the template bundle
is not on that list yet. Anthony should decide whether to add it.

Not looked at, because their code is inside Resolve's programs:

- The Edit page's own (non-Fusion) transitions: Cross Dissolve, Dip to
  Color, Push, Wipe, Iris and so on. They have no template file. AntonCut
  still maps these to the nearest ffmpeg look, as before.
- ResolveFX plugins that some templates use (Prism Blur, Mosaic Blur,
  Directional Blur).
- The exact maths inside Fusion's nodes. See "Inferred" below.

## 2. How a Fusion transition template is built

Every transition is a `GroupOperator` with two picture inputs. `MainInput1`
is the outgoing clip and `MainInput2` the incoming one (in "Cross Dissolve"
the Dissolve's Background is `MainInput1` and its Mix runs 0 → 1).

Inside are ordinary nodes (`Transform`, `Merge`, `Dissolve`,
`BrightnessContrast`…). What animates them is the **Anim Curves** modifier
(`LUTLookup` in the file). It turns the transition's progress, 0 to 1, into a
value. Its settings, as stored:

| Setting | In the file | Meaning |
|---|---|---|
| Source | `Source = FuID { "Transition" }` or `"Duration"` | 0 → 1 over the transition. Both give the same here. |
| Curve | `Curve = FuID { "Easing" }` or `"Custom"`; not stored when Linear | Linear, an easing, or a drawn spline |
| Ease In / Ease Out | `EaseIn = FuID { "Cubic" }` … | Sine, Quad, Cubic, Quart, Quint, Expo, Circ, Back, Elastic, Bounce |
| Custom spline | a `LUTBezier` with `KeyColorSplines`: each key is `[x] = { y, LH = {x, y}, RH = {x, y} }` | cubic Bézier, handles as absolute points |
| Mirror | `Mirror = 1` | reaches the end at the half-way point, then plays back |
| Invert | `Invert = 1` | runs 1 → 0 |
| Scale, Offset | `Scale = 0.938`, `Offset = 1` | value = offset + scale × curve |

A **Vector** modifier turns a distance and an angle into a position:
0° is right and 90° is up. The distance is a share of the frame width. Going
up or down it is multiplied by `ImageAspect` (1.777778 in the files): "Slide
Up" uses a distance of 0.562, which is one frame height on 16:9.

`Edges = 3` on a Transform is **Mirror**: outside the picture you see its
mirror image. `Edges = 1` on a Merge is **Wrap**.

## 3. The 15 transitions AntonCut now draws

Code: `crates/retrocut-core/src/fusion_fx.rs` (new). In the app they are in
the transition picker under **Resolve**. On import, a Fusion transition
whose template is one of these is brought in as it.

| AntonCut id | Template file (`Edit/Transitions/`) | What the nodes do |
|---|---|---|
| `fu-slide-right` | `Slide Right.setting` | Both pictures go through one Transform moving one frame to the right, Edges = Mirror. The incoming one is flipped first, so after a whole frame the mirror shows it the right way round. A Dissolve mixes them. Move and mix both follow a cubic ease in and out. |
| `fu-slide-left` | `Slide Left.setting` | The same to the left (angle −180), but the easing is **Expo**, not Cubic. |
| `fu-slide-up`, `fu-slide-down` | `Slide Up.setting`, `Slide Down.setting` | The same up and down (angle ±90, distance 0.562, vertical flip). Cubic. |
| `fu-hold-up` and `-down`, `-left`, `-right` | `Slide and Hold.setting` (its Direction menu) | The incoming picture is merged under the outgoing one, one frame away, with Edges = Wrap. One Transform moves the lot: a push. The drawn curve goes to 30%, holds until 77% of the time (reaching 32%), then finishes. Up is the template's default. |
| `fu-zoom-in` | `Zoom In.setting` | Outgoing: Size 1 → 2. Incoming: Size 0.6 → 1 with Edges = Mirror. Dissolve. All cubic. |
| `fu-zoom-in-out` | `Zoom In and Out.setting` | A Dissolve, then one Transform: Size 1 → 1.938 → 1 (quad, mirrored). |
| `fu-pop-wobble` | `Pop Wobble.setting` | The incoming picture's Size follows an **elastic** ease out, over the outgoing one. |
| `fu-fall-bounce` | `Fall and Bounce.setting` | The incoming picture comes down from above (angle 90) on a **bounce** ease out. |
| `fu-brightness-flash` | `Brightness Flash.setting` | A Dissolve (quart), then Brightness/Contrast (Brightness 0.67, Saturation 1.83) blended in and out (sine, mirrored). |
| `fu-rotate` | `Rotate.setting` | A Dissolve between the outgoing picture and the incoming one flipped both ways, then one Transform turning the result 180° with Edges = Mirror. Both quint. ("Spin Left"; the template's other button sets −180.) |
| `fu-inverse-flash` | `Inverse Flash.setting` | A Dissolve that is really a quick cut (45% → 55% of the time), then Channel Booleans set to Negative, blended in around the middle. |

### How AntonCut draws them

AntonCut draws transitions with ffmpeg, so the viewer and the export
match. Each of these is a small filter graph built by `fusion_fx::graph`,
used in place of `xfade` in `decode::blend_graph`:

- A curve is one Rust function (`Curve::at`). For ffmpeg it is baked into 64
  straight pieces, as an expression of the frame's time. The largest error
  is under 0.001.
- A move is a window (`crop`) sliding along the two pictures side by side
  (`hstack`, with `hflip` for the mirror image).
- A zoom is `scale` per frame, a turn is `rotate`, a mirrored edge is `pad`
  plus `fillborders=mode=mirror`.
- A Dissolve with a curved Mix is `maskedmerge` with a flat mask whose
  level follows the curve.

Speed for one second at 1920×1080, 60 fps on this PC: Slide 1.0 s, Slide
and Hold 0.4 s, Rotate 2.1 s, Zoom In 3.2 s (ffmpeg's plain dissolve: 0.4 s).

A first version used ffmpeg's `xfade` custom expressions, one sum per
pixel. It drew the same pictures but took over half a second a frame at
640×360, and ffmpeg shares an expression's variables between its threads, so
it only worked on one thread. It was dropped.

### Tests

- `fusion_fx` unit tests: each easing, Mirror / Invert / Scale / Offset
  against the template numbers, the drawn curves through their keys, the
  baked curve against the real one, and every graph well formed.
- `crates/retrocut-playback/tests/fusion_transitions.rs`: real clips through
  the real viewer and export. It checks where the pictures are part-way
  through Slide Right (including the mirror image), Slide and Hold (and that
  it holds), Fall and Bounce (falling, then in the air again) and Inverse
  Flash. Viewer and export differ by under 2 levels in 255. All 15 start
  on the old picture and end on the new one.
- `Top 10 2026` imported again (read-only): its 17 "Slide Right" and 1
  "Rotate" now come in as `fu-slide-right` and `fu-rotate`. Before, they were
  "Slide In Right" and "Iris Open".
- `cargo test --workspace`: 101 tests pass.

## 4. What is inferred, not read (the honest limits)

**Nothing here has been compared with a frame rendered by Resolve.** No
Resolve render of these transitions is on this PC, and making one means
opening a project in Resolve, which writes to its database. The settings are
read from the files; how each node turns them into a picture is taken from
what the node is documented to do. In particular:

1. **Easing equations.** The files only name them ("Cubic", "Elastic").
   AntonCut uses the standard equations of those names. Fusion's own are in
   its program. Elastic and Bounce are the likeliest to differ (how big the
   wobble is, how many bounces).
2. **Ease In + Ease Out together** is taken as: first half eases in, second
   half eases out.
3. **A curve with no `Curve` setting is Linear.** "Zoom In and Out" sets
   Expo easing on its Dissolve but no `Curve`, so that easing is taken to
   be switched off and the mix is a straight line.
4. **Brightness Flash**: Brightness is taken as added to the picture and
   Saturation as scaling colour about its grey, in ffmpeg's `eq` (which
   works in YUV). Resolve's exact order and weights aren't known.
5. **Rotate** direction: Fusion's positive angle is taken as anticlockwise.
6. **Mirror edges** are ffmpeg's `fillborders=mode=mirror`. It may differ
   from Fusion's by one pixel at the seam.
7. Slide Up / Down move 0.562 × 1.777778 = 0.9991 of a frame height, as the
   file says, so the last frame is under 1 pixel short on 1080p. On a frame
   that isn't 16:9 this is copied literally and may not be what Resolve does.
8. **Template defaults only.** If a transition's settings were changed in
   the Inspector (another angle, easing or curve), the import still uses the
   template's defaults. The per-clip values are in the project but aren't
   read yet.
9. Motion blur (off by default in every template here) isn't drawn.

Left out on purpose:

- **Zoom In and Out**: the Prism Blur at the end (ResolveFX, closed). The
  zoom and dissolve are drawn; the colour fringing isn't.
- **Pan Left / Right / Up / Down**, **Round and Down**: a slide plus a
  `Displace` lens bulge whose maths isn't known.
- **Pop Wobble Reverse**: read literally, the file shrinks the *incoming*
  picture to nothing, which would end on the old picture. Something about it
  isn't understood, so it isn't drawn.
- **Three Color Flash**: its curve uses stepped keys, and a "Hypotenuse"
  merge mode.
- **Mosaic**, **Stretch Blur**: built on closed ResolveFX.

## 5. The other transition templates

The 15 ids above come from 12 template files. "Cross Dissolve" is a plain
linear Dissolve, which AntonCut already had (`fade`). The other 54 are not
drawn: on import they still map to the nearest ffmpeg look and are listed in
the report. Grouped by what stands in the way (from the node types in each
file; only the ones in sections 3 and 4 were read line by line):

| Needs | Templates |
|---|---|
| A 3D scene (camera, lights, bent planes) | Box Twist, Cube, Disarrange, Elastic Rubber, Fold, Flip 3D, Page Curl, Perspective, Shatter, Spin |
| Noise, displacement or warps | Block Glitch, Camera Shake, Drop Warp, Glitch, Mosaic Dissolve, Mosaic Center Wipe, Mosaic Edge Wipe, Noise Dissolve, Ripple Warp, Shash, Tunnel of Light, Warp, Pan ×4, Round and Down |
| Drawn masks and shapes | Box Wipe, Checker Wipe, Circle Spin, Circles, Horizon Reveal, Multi Circle Wipe, Shape Transition, Slice Push, Tile Wipe, Vee Wipe, Film Strip, Foreground Wipe |
| A picture or text you supply | Logo Wipe, Luma Wipe, Paint On |
| Glows, blurs, colour steps | Detail Dissolve, Edgy, Glow, Posterize, Radial, RGB Splitter, Crash Zoom |
| Not read closely yet (plain Transforms, likely doable) | Rotate 90, Pop Wobble Reverse, Three Color Flash |
| Closed ResolveFX | Mosaic, Stretch Blur |

The mask-and-shape group is the most reachable next: the same `maskedmerge`
approach with a drawn mask in place of a flat one.

## 6. Fusion titles: found, not built yet

Title templates are a Text+ node (or several) with keyframes
(`BezierSpline`), paths (`PolyPath`) and a **Keyframe Stretcher**. The two
that Anthony's projects use were read in full:

**`Edit/Titles/Simple Box 1 Line Lower Third.setting`** (15 uses in
`Top 10 2026`)

- 120 frames long. Keyframe Stretcher: `StretchStart = 20`,
  `StretchEnd = 103`. So the first 20 frames (in) and the last 16 (out)
  keep their length, and the middle stretches to the clip's length.
- Text: Open Sans Regular, Size 0.0629, left aligned, Center (0.1, 0.164).
- The box is the Text+'s second shading element (`ElementShape2 = 2`):
  colour (0.161, 0.157, 0.165) at **30% opacity**, rounded 0.079, extended
  0.66 across and 0.1 up and down.
- In: the text's offset runs along a path from X = −7.5 to −0.5 by frame 20,
  easing out hard. The box moves from −0.92 to −0.5 by frame 16. Text
  opacity 0 → 1 over frames 0–7, box over 0–3.
- Out: the same backwards over frames 103–119; opacity out over 111–119
  (text) and 108–119 (box).

So it **flies in from the left** and out to the left. AntonCut still draws
it with "Slide up", a solid square box.

**`Edit/Titles/Slide In and Scroll.setting`**

- Heading (Open Sans Bold, 0.0787) slides in from the left (X −5.5 → −0.5,
  frames 2–25), blurred at first (Softness 10 → 0), opacity in over 2–14.
- Lower text (Open Sans Light, 0.0433) comes up from below (Y 4.5 → −0.5,
  frames 2–25) behind a rectangle mask.
- Out by frame 117, the same in reverse. Stretcher: 25 to 83.

Why they aren't built yet:

1. The **units** of a Text+ shading offset (−7.5, −0.92) aren't stated in
   the file. Without one Resolve render to measure, where the text starts
   would be a guess.
2. AntonCut's titles are drawn with ASS subtitles in the export, which can
   move text in a straight line at a steady speed, once. These need curved
   speed, a separate in and out, a blur that changes and a see-through
   rounded box. That needs a new title renderer, which is more than a
   module.

Other title templates that are one Text+ and a few keyframes, and so are the
best first targets once that renderer exists: Fade On, Lift, Scale Up, Drop
In, Vertical Slide, Vertical Reveal, Text Box, Long Title, Clean and Simple.
About 30 are plain styled Text+ with no animation (Headline, Statement,
Summer…). About 15 need 3D text.

## 7. To check these against Resolve

One render from Resolve would settle section 4. On a test project (not a
real one): two clips, each of the 15 transitions at 1 second, exported as
PNGs. Then render the same in AntonCut and compare frame by frame. The
easing equations (1), the Elastic and Bounce shapes and the mirror seam (6)
are the first things to look at. For titles, one frame of "Simple Box 1 Line
Lower Third" at frame 5 gives the offset units.
