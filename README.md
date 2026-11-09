# RetroCut

An open-source video editor written in Rust, built for antonretro videos:
retro game footage, decomp devlogs, narrated videos and Shorts.

- **Magnetic timeline**: clips snap together, so there are never gaps.
- **One edit, many formats**: YouTube, Shorts, Reels, Instagram, TikTok.
- **Fast**: native Rust + GPU, opens in well under a second.

Status: **milestone 1** (early). See [PLAN.md](PLAN.md) for the full roadmap.

## What works now

- Import by drag and drop or File > Import (needs `ffprobe` from ffmpeg on PATH).
- Library list with length, size, frame rate and a VFR warning.
- Magnetic timeline: add, split (B), delete (Del), reorder (Alt+Left/Right),
  connected clips, unlimited undo/redo (Ctrl+Z / Ctrl+Y).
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
  NVIDIA). First version: one ffmpeg run, so very long edits (roughly 100+
  cuts) can hit the command length limit.

Not yet: captions (milestone 5), and the Look, Motion and Sound pages.

## Use it from an AI assistant (MCP)

`retrocut --mcp` is an MCP server on stdin/stdout. Its tools open and save
projects, search the linked libraries, import media, cut, trim, move and
delete clips, set the format and backdrop, render a frame to look at, and
export. Changes are saved to the project file, and a RetroCut window with
that project open reloads it, so edits show up live.

```bash
claude mcp add retrocut -- "C:/path/to/retrocut.exe" --mcp
```

## Build

```bash
cargo run --release -p retrocut-app
```

```bash
cargo test --workspace
```

## Clean-room rule

RetroCut copies ideas and workflows from other editors, never their code,
artwork or file contents. No decompiled or leaked code is accepted.

## Licence

MIT. See [LICENSE](LICENSE).
