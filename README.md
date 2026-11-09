# RetroCut

An open-source video editor written in Rust, built for antonretro videos:
retro game footage, decomp devlogs, narrated videos and Shorts.

- **Magnetic timeline**: clips snap together, so there are never gaps.
- **One edit, many formats**: YouTube, Shorts, Reels, Instagram, TikTok.
- **Fast**: native Rust + GPU, opens in well under a second.

Status: **milestone 0** (early). See [PLAN.md](PLAN.md) for the full roadmap.

## What works now

- Import by drag and drop or File > Import (needs `ffprobe` from ffmpeg on PATH).
- Library list with length, size, frame rate and a VFR warning.
- Magnetic timeline: add, split (B), delete (Del), reorder (Alt+Left/Right),
  connected clips, unlimited undo/redo (Ctrl+Z / Ctrl+Y).
- Format switcher (the viewer changes shape).
- Save and open `.rcproj` projects (Ctrl+S / Ctrl+O).

Not yet: video playback (milestone 1), export (milestone 4), captions
(milestone 5).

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
