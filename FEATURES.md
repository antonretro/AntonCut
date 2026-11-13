# AntonCut: every feature Anthony wants, and how it stays easy

This is the wish list in one place, grouped by page, with what is done,
what is next, and how each piece stays simple. [PLAN.md](PLAN.md) has the
technical plan and milestone order; this file is the product view.

Status: **✅ done** · **🔜 next** · **📋 planned** · **🔬 research first**

---

## 1. What your own Resolve projects say you use

Read from all 130 projects in your Resolve library (read-only):

| What | How often | So AntonCut should… |
|---|---|---|
| Transitions | 3,070 | make transitions one drag, with a favourites shelf |
| Text+ titles ("Rich") | 1,301 | have a fast title tool with saved looks |
| Fusion Titles | 471 | ship animated title templates |
| Slide (incl. Right, Left, Up, Down) | 312 | include the full Slide family |
| Cross Dissolve | 116 | default transition, `Ctrl+T` like Resolve |
| Compound clips | 300+ | have **Groups** that never need opening (§4) |
| Dip To Color, Blur Dissolve | 51 each | include both |
| Zoom In, Crash Zoom, Push, Rotate | 85 | include the zoom/motion transitions |
| Cross Fade +3 dB | 29 | audio crossfades on every audio cut |
| AutoSubs Caption / Subtitle | 20 | built in now (§6) |
| Pop Wobble | 10 | include CapCut-style pop animations |
| Media: .mp4 / .wav / .mov / .png / .mp3 | 20.6k / 10k / 5.8k / 1.5k / 0.5k | these import fastest; keep them first-class |

Your biggest project is **Shorts** (4,076 timeline items). Long Shorts
projects are the stress test AntonCut must stay fast on.

Not read yet: Resolve's own timeline settings (frame rate, size) are kept
in a private binary format. Your caption settings came from your
`anton_captions.lua` plugin instead.

---

## 2. Pages (Resolve's seven, plus extras)

| AntonCut page | Resolve equivalent | Status |
|---|---|---|
| **Library** | Media | ✅ linked folders, search, recent projects |
| **Edit** | Cut + Edit | ✅ magnetic timeline, 🔜 trim tools, groups |
| **Look** | Color | ✅ wheels, sliders, curves, colour ranges, masks, LUTs, quick looks, retro filters |
| **Motion** | Fusion | ✅ position, size, turn, opacity, crop, picture in picture, keyframes with Bézier eases, quick moves |
| **Sound** | Fairlight | ✅ mixer (faders, mute, solo, master), clip volume and fades, ducking, loudness target, noise removal, voice clean-up, EQ |
| **Captions** | (AutoSubs plugin) | ✅ built in |
| **Ship** | Deliver | ✅ MP4 export, 📋 queue + all formats at once |
| **Photo** | Photo (v21) | 📋 later |
| **Home** (new) | Project Manager | ✅ recent projects with thumbnails, new in any shape, open |
| **About** (new) | About | ✅ Help ▸ About: version, credits, licences |

All pages share **one look**: the same colours, icons, spacing and button
style. Nothing looks bolted on.

---

## 3. Easy to use

- ✅ **Onboarding**: first launch asks three things (what you make: YouTube /
  Shorts / both; where your footage lives; Resolve or CapCut keys), then
  opens a 30-second guided first edit on a sample clip. Skippable,
  re-openable from Help.
- ✅ **Home screen**: big recent-project cards with thumbnails, "New
  project", and "Open Resolve project".
- 📋 **Simple / Pro switch**: Simple shows big buttons and hides panels;
  Pro shows everything.
- 📋 **Command search** (`Ctrl+K`): type "add dissolve" or "export
  shorts" and press Enter.
- 📋 **Tooltips that teach**: every button names its shortcut.
- ✅ **Nothing is ever lost**: undo for every edit, atomic saves.
  📋 Autosave every 30 s and crash recovery.
- ✅ **Frame rate stays where you put it** (the Resolve 24 fps reset fixed).
- ✅ **Missing files get found** automatically instead of red "media
  offline" tiles.

---

## 4. Edit page

- ✅ Magnetic storyline: no gaps, ever.
- ✅ Connected clips (B-roll, music, voiceover) that move with their clip.
- ✅ Thumbnails and waveforms on clips.
- ✅ **Groups that never need uncompressing**: select clips, press `G`,
  name it ("Intro", "Top 10 #3", "Outro"). A group stays open on the
  timeline as a coloured band. A **Sections** list on the left shows
  every group; click one to jump there and zoom to fit. Collapse is
  optional and only for looks.
- ✅ **Linked voice**: a voiceover or sound linked to a clip moves, trims
  and deletes with it, and can be unlinked with one click. Lip-sync
  stays exact through any edit.
- 🔜 Trim by dragging clip edges (ripple, roll), slip and slide.
- 📋 Markers that become YouTube chapters.
- 📋 Multicam, auditions (try alternate takes in one slot).
- 📋 Track mode for people who don't want magnetic editing.

---

## 5. Transitions and effects (everything Resolve has, and more)

✅ **Transitions (57)**: dissolves, dips, blur dissolve, push, slide in/out,
wipes, soft wipes, corner and diagonal wipes, clock wipe, iris, box,
barn door, split, blinds, wind, zoom, squeeze, pixelate. A browser with
moving previews, your Resolve favourites first; drag onto a cut,
double-click, or Ctrl+T. Centred on the cut like Resolve, uses spare
footage on both sides (holds the edge frame when there is none), keeps the
timeline length, crossfades the sound, and looks identical in the preview
and the export. 📋 Next: drag the box's edges to change length, CapCut
extras (whip pan, glitch, flash, shake).

📋 Effects below: built as GPU shaders that run the same in the preview and the export.

**Video transitions** (Resolve's built-in set, recreated from scratch):
- Dissolve: Cross Dissolve, Additive, Blur, Dip To Color, Non-Additive, Smooth Cut
- Iris: Arrow, Cross, Diamond, Eye, Hexagon, Oval, Pentagon, Square, Triangle
- Motion: Barn Door, Clock Wipe, Push, Slide, Split, Spin, Band, Center, Edge, Venetian Blind, X Wipe, Heart, Star
- Shape: Box, Heart, Star, Triangle (L/R)
- Wipe: Band, Center, Clock, Edge, Radial, Spiral, Venetian Blind, X
- Zoom: Zoom In, Crash Zoom, Rotate
- Plus CapCut-style: whip pan, glitch, flash, pop, shake

**Audio transitions**: Cross Fade 0 dB, +3 dB, −3 dB.

**Effects**: blur, sharpen, glow, vignette, film grain, chroma key,
stabilise, speed ramps, freeze frame, reverse, crop, transform, drop
shadow, mosaic, mirror, lens distortion, colour LUTs, and the retro pack
(CRT, scanlines, LCD grid, pixel-perfect scaling, 3DS layouts).

✅ **Titles**: nine looks (incl. lower third, Top 10 number, retro pixel),
any installed font, colours, box or outline, 3×3 placing or drag in the
viewer, fade / pop / slide up / typewriter in, fade out. 📋 Next: more
animation styles (wobble, bounce), keyframes on the Motion page.

---

## 6. Captions

- ✅ Speech to text on this PC, word timings, nothing uploaded.
- ✅ Anton Captions line rules from your DaVinci plugin.
- ✅ Outline, Box and Rounded looks, spoken word highlighted.
- ✅ Follow the edit; burn into exports; SRT and VTT files.
- ✅ Fix words by double-clicking a line.
- 🔜 Speech to text built into the exe (no Python), on the graphics card.
- 🔜 Pop-in and fade animation like the plugin.
- 📋 **Text-based editing**: delete words in the transcript to cut the video.
- 📋 Remove silences and filler words in one click.
- 📋 Emoji, keyword colours, more animated styles.

---

## 7. Library and files

- ✅ Linked footage folders, newest first, search.
- ✅ Recent projects.
- ✅ Find missing files, matched by length and size.
- ✅ AntonRetro backdrop behind footage.
- 📋 Watch folders: new OBS / Azahar recordings appear on their own.
- 📋 Search by what was said in a clip.
- 📋 Smart collections ("this week", "3DS recordings", "unused").

---

## 8. Keyboard: Resolve keys by default

📋 A **keyboard preset** picker: *DaVinci Resolve* (default), *Premiere*,
*Final Cut*, *CapCut*. Every key can be remapped.

Already matching Resolve: Space, `B`, Delete, `Ctrl+Z` / `Ctrl+Y`,
`Ctrl+S`, Home / End. Next: `J K L` shuttle, `I` / `O` in and out,
`A` select, `Ctrl+B` blade at playhead, `Ctrl+T` add transition,
`Shift+Z` zoom to fit, `M` marker, `Ctrl+Shift+[` / `]` ripple trim,
`Alt+Y` select clips forward, `Shift+V` select clip at playhead.

---

## 9. Compatible with everything

- ✅ Any file ffmpeg reads (every video, audio and image format you use).
- 🔜 **Open Resolve projects**: via FCPXML / EDL / OTIO exported from Resolve
  first, then direct `.drp` import.
- 📋 Export back to Resolve, Premiere and Final Cut (FCPXML, OTIO, EDL).
- 📋 Every social format in one click (YouTube, Shorts, Reels, TikTok, IG).
- 📋 Windows first, then macOS and Linux (the code is already portable).

---

## 10. AI (MCP)

✅ 25 tools today: projects, library search, import, cut, trim, move,
delete, format, frame rate, backdrop, captions, relink, render a frame,
export. Open windows update live.

📋 Next: add transitions and titles, groups, markers, auto-reframe, silence
removal, and "make a Short from this video".

---

## 11. Open source and release

- MIT licence, public GitHub repo, Windows installer on each release.
- Clean-room: features copied, never Resolve's code, artwork or names.
- An antonretro.com page with downloads and benchmark numbers.

---

## 12. Queued Fixes & Creator Requests

- 🔜 **Connected audio / clips extending past main storyline (`Timeline::duration()`):** Currently `Timeline::duration()` in `crates/retrocut-core/src/timeline.rs` only sums `self.clips` (main `V1`/`A1`), which stops connected audio (`A2`+) at the end of the main storyline. Update `duration()` and the playback/export plan so connected audio/video clips can extend past the main storyline without cutting off.
- 🔜 **Separate `V1` / `A1` audio detach, drag-to-`A2`, and last-clip delete:**
  - When detaching audio (`Detach audio to A2`), hide/remove the `A1` bar (currently `A1` still renders whenever `m.has_audio` is true, even when `c.sound.mute` is set).
  - Allow dragging `A1` directly down to `A2`/`A3` (auto-detaching `A1` onto that audio lane) and allow deleting `A1` independently of `V1`.
  - Allow unlinked `A2`+ music/audio clips to survive even when the last `V1` storyline clip is deleted (currently `remove_keep_unlinked` has no surviving storyline `anchor` when `clips` becomes empty).
- 🔜 **Connected clip (`V2`+ / `A2`+) edge-trimming & image overlay usability:**
  - Allow edge-dragging connected clips/images on `V2`+/`A2`+ to resize their duration (currently edge-trimming only checks `storyline`).
  - Make sure dropping an image onto `V2` never hides/replaces `V1` unexpectedly and that `V2` image overlays can be moved/resized directly.
- 📋 **Seamless Shorts Loop setting:** Add an automatic Shorts loop option (start normal, append a configurable slice of the opening at the end so it loops seamlessly back to `0:00`).
