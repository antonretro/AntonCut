# AntonCut

**The free, open-source video editor built for YouTubers and content creators.**

Most free editors are general tools you have to bend into a YouTube
workflow. AntonCut starts there: Shorts, captions, voice-overs, thumbnails
and a check before you post are built in.

![AntonCut editing a YouTube Short with word-by-word captions](docs/screenshot.png)

**[Download AntonCut for Windows (free)](https://github.com/antonretro/AntonCut-releases/releases/latest)**

## Why AntonCut

- **An AI can edit with you.** About 200 built-in tools let Claude (or any
  MCP-capable AI) cut, trim, caption, mix, check and export your video while
  you watch it happen in the window. Ask "make this a Short" or "tighten the
  pauses" and it does the work; every step is a normal undo.
- **A quality check before you post.** Finds cut-off words, repeated
  footage, gaps, black frames and loudness problems, and offers to fix them.
- **Made for creators.** Shorts / Reels / TikTok layouts from one edit,
  word-by-word captions, voice clean-up, a Prompter for recording to a
  script, three-Shorts-from-one-video, sponsor blocks and YouTube chapters.
- **Gaming and retro tools.** 3DS dual-screen layouts, show-as-4:3, sharp
  pixel scaling, and finding shots inside long game captures.
- **Fast and light.** Native Rust + GPU, one exe, no install, opens in well
  under a second and runs on a modest PC.
- **Magnetic timeline that never deletes what's behind.** Clips snap
  together with no gaps, and dropping a clip stacks it instead of erasing.
- **Free and open.** MIT licensed. Contributions welcome: see
  [CONTRIBUTING.md](CONTRIBUTING.md).

Download the latest build from
[AntonCut-releases](https://github.com/antonretro/AntonCut-releases/releases).
Status: **beta**. See [PLAN.md](PLAN.md) for the roadmap.

## What works now

- **Import & Media Pool**: Drag and drop files from File Explorer into the Media Pool to import, or drop **directly onto the Timeline** to import and add them right away (`ffprobe` on PATH). Toggle between **⊞ Grid** (2+ column thumbnail cards) and **☰ List** views, with clip length, size, frame rate, and VFR warnings.
- **Magnetic timeline & Integrated Audio Sublayer**: Add, split (`B`), delete (`Del`), reorder (`Alt+Left/Right`), multi-clip box select, connected clips, and unlimited undo/redo (`Ctrl+Z` / `Ctrl+Y`). Clip audio is tucked into an **FCPX-style bottom sublayer** on `V1`/`V2+` by default (toggle **Sublayer** anytime, drag the audio strip down to detach to `A2+`, or drag/right-click to re-attach to `A1`).
- **Freeze Frames & Individual Clip Skimming**: Right-click any clip to insert a **Freeze Frame**, resize it by dragging its edges or using quick duration presets (`1s`–`10s`, `+1s`, `-0.5s`). Hovering a clip skims just that clip.
- Format switcher (the viewer changes shape).
- Save and open `.rcproj` projects (Ctrl+S / Ctrl+O).
- **Playback with sound** (Space): the sound card's clock drives the picture,
  all audio clips are mixed, and small retro sources are scaled up with sharp
  pixels. Click or drag in the timeline to scrub while paused.

- **Thumbnails and waveforms**: media pool tiles show a real picture, video
  clips show a filmstrip and audio clips show their waveform. They are made
  in the background after import.

Playback limits for now: the preview is capped at 960×540, connected video
clips cover the storyline instead of being composited, and frames come from
ffmpeg through a pipe (needs `ffmpeg` on PATH), so cuts between clips can
hitch briefly.

Also working:
- **Library page**: link footage folders (your Videos folder is linked on
  first run). Files are listed newest first and stay where they are.
- **Recent projects** in File > Open recent and on the Library page.
- **Backdrop**: a picture shown behind footage that doesn't fill the frame,
  in the preview and in the export.
- **Ship page**: export the timeline to an MP4 in the active format (x264 or
  NVIDIA). Exports are safe: AntonCut renders to a partial file, checks it
  (every frame there, right size, full-length sound, a full decode with no
  damaged frames) and only then replaces your file. A cancelled, failed or
  short render is deleted with the reason shown; free space is checked
  before starting; leftovers from a crash are removed on the next start.
  Colours are converted and tagged as HD (BT.709).

- **Captions page**: "Make captions" listens to the sound on the timeline
  (on this PC, nothing is uploaded) and writes word-timed captions in the
  Anton Captions style: the same line rules as the DaVinci plugin, the
  spoken word highlighted, three looks (outline, box, rounded). Captions
  follow the edit, show in the viewer, burn into exports, and save as SRT
  or VTT. Double-click a line to fix its words.
  Speech to text currently needs Python with `pip install faster-whisper`.
- **Home and first run**: AntonCut opens on Home: recent projects with a
  picture of each, and one-click new projects in YouTube, Shorts, Instagram
  or square shape. The first launch asks what you make and where your
  footage is, then offers a one-minute tour. Help has the tour, every
  keyboard shortcut, and About.
- **Titles**: nine ready-made looks (Basic, Big Bold, Lower Third, Top 10
  Number, Boxed, Chapter Card, Subscribe, Retro Pixel, Typewriter Note) in
  a Titles tab. Drag one onto the timeline, type your text, pick a font,
  colours, a place on screen (or drag it in the viewer) and an animation
  (fade, pop, slide up, typewriter). Titles ride along with the clip they
  sit on, and look the same in the viewer and the export.
- **Transitions**: 57 looks in a browser with moving previews. Drag one
  onto a cut (yellow `[ ]` cut brackets light up on hover), right-click a clip
  for **Add transition at cut ▸**, double-click a transition, or press `Ctrl+T`
  for a cross dissolve. They sit centred on the cut, keep the timeline length,
  crossfade the sound, and render the same in the preview and the export.
- **Sections and linked sound**: group clips into named sections (G) and
  jump between them; link a voice to its clip so it trims and splits with it.
- **Find missing files**: when footage has been moved, a red bar in the
  media pool offers to search the PC and link it back. A file only counts
  when its length and size match, so a different file with the same name
  is never linked.
- **Frame rate that stays put**: the first clip sets the project's frame
  rate. Pick one yourself and it is kept, and used for new projects too.

- **Look page**: give each clip a colour grade and a retro look. Colour
  wheels for shadows, midtones and highlights; exposure, contrast,
  saturation, temperature and tint; curves (master, red, green, blue);
  colour ranges (turn just the blues, take out just the reds); a mask
  (oval or box, soft edge, inside or outside) you drag in the viewer; a
  `.cube` LUT; quick looks (Warm, Cool,
  Punchy, Faded, Teal & orange, Night). Retro: CRT TV, Game Boy, Arcade, VHS
  tape, Old film and Black & white, or set the palette, big pixels,
  scanlines, vignette and grain yourself. Before / after (`\`), copy and
  paste a look, or paste it to every clip. Graded clips get an orange dot on
  the timeline. The viewer and the export run the same ffmpeg filters, so
  the viewer shows exactly what you will ship.

- **Sound page**: a mixer with a fader, mute and solo per track and a
  master; each clip's volume, fade in and out, noise removal, voice
  clean-up, bass and treble; music that dips under voices (ducking); and a
  loudness target (YouTube -14, podcast -16, TV -23 LUFS) the export is
  brought to, with a limiter. The preview and the export share one mixer,
  so you hear exactly what ships. Fades and volume show on the timeline.

- **Motion page**: move, size, turn, fade and crop any video clip, by
  dragging its box in the viewer or with numbers. A clip on V2 with motion
  sits on top of the main picture: picture in picture. Keyframes animate
  it, each with an ease (linear, in, out, in & out, hold, or your own
  Bézier curve). Quick moves: corners, Ken Burns zoom, slide in, pop in,
  fade in, spin in. Keyframes show as diamonds on the timeline.

Not yet: text-based editing (delete words to cut the video).

## Use it from an AI assistant (MCP)

`retrocut --mcp` is an MCP server on stdin/stdout. Its tools open and save
projects, search the linked libraries, import media, cut, trim, move and
delete clips, set the format and backdrop, render a frame to look at, and
export. Changes are saved to the project file, and a AntonCut window with
that project open reloads it, so edits show up live.

```bash
claude mcp add retrocut -- "C:/path/to/AntonCut.exe" --mcp
```

## FAQ

**Is AntonCut free?**
Yes. AntonCut is a free, open-source video editor (MIT licence) with no
watermark, no account and no subscription.

**What is AntonCut?**
A video editor for Windows made for YouTubers and content creators: YouTube
videos, YouTube Shorts, TikTok and Instagram Reels from one edit, with
automatic word-by-word captions, voice clean-up and a quality check.

**Can an AI edit videos in AntonCut?**
Yes. AntonCut has a built-in MCP server, so Claude, ChatGPT or any
MCP-capable AI can cut, caption, mix and export your video for you, live in
the open window, with every change undoable.

**Is it a CapCut or DaVinci Resolve alternative?**
For creators making YouTube videos and Shorts, yes: a free, offline CapCut
alternative with auto captions that run on your PC, and a lighter option
than DaVinci Resolve for talking-head, gaming and Shorts edits. It can also
open DaVinci Resolve projects.

**Does it make automatic captions?**
Yes. Captions are made on your PC with Whisper (nothing is uploaded), the
spoken word lights up, and they follow your cuts. Export them burned in or
as SRT / VTT subtitles.

**Which platforms?**
Windows 10 and 11. Mac and Linux are not supported yet.

## Build

Clone [anton-ui](https://github.com/antonretro/anton-ui) next to this
folder (it is found by path), then:

```bash
cargo run --release -p retrocut-app
```

More in [CONTRIBUTING.md](CONTRIBUTING.md).

```bash
cargo test --workspace
```

## Clean-room rule

AntonCut copies ideas and workflows from other editors, never their code,
artwork or file contents. No decompiled or leaked code is accepted.

## Licence

MIT. See [LICENSE](LICENSE).
