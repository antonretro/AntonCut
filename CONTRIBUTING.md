# Contributing to AntonCut

Thanks for helping make AntonCut the best editor for creators.

## Get it building

AntonCut uses a shared UI kit, [anton-ui](https://github.com/antonretro/anton-ui),
found by path. Clone both into the same folder:

```bash
git clone https://github.com/antonretro/AntonCut.git
git clone https://github.com/antonretro/anton-ui.git
cd AntonCut
cargo run --release -p retrocut-app
```

**Windows 10 or 11 only for now.** Mac and Linux haven't been tried and
won't build without work; help there is welcome, but start with an issue.

Send pull requests to `main`. Every pull request is built and tested
automatically on Windows.

You also need `ffmpeg` and `ffprobe` on your PATH. Speech to text for
captions needs Python with `pip install faster-whisper`.

Run the tests before sending a change:

```bash
cargo test -p retrocut-core
cargo test -p retrocut-media
cargo test -p retrocut-app
```

## Where things live

The crates are still named `retrocut-*` (the old name).

| Crate | What it does |
|---|---|
| `retrocut-core` | the project model, no UI: timeline, captions, quality check, undo |
| `retrocut-playback` | decoding, playback, export, audio |
| `retrocut-media` | ffprobe, thumbnails, waveforms |
| `retrocut-import` | DaVinci Resolve project import |
| `retrocut-app` | the egui app and the AI tool server (`mcp.rs`) |

## Ground rules

- **Never delete what's behind.** A clip dropped onto others stacks; it
  must not overwrite, trim or push them.
- **Speed claims need numbers.** Use `retrocut-bench` and say what machine.
- **Clean room.** Take ideas from other editors, never their code, artwork
  or files. No decompiled or leaked code.
- **Plain words in the UI.** Short sentences a creator understands, no
  engineering terms.
- Keep pull requests focused on one thing, with a test where it can have one.

## Reporting bugs

Open an issue with what you did, what you expected, what happened, and
your AntonCut version (Help > About).

By contributing you agree your work is released under the MIT licence.
