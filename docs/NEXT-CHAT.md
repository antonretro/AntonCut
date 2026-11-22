# Start here in a new chat

Paste the block below as the first message. Pick the model (Opus) in the
model selector beside the message box before sending.

```
I'm Anthony. Carry on my AntonCut work. Read the project notes first
(the memory index loads on its own) and the skill `antoncut-dev`.

Where things stand on 2026-11-22:
- AntonCut is at version 0.3.3 (not released yet; don't publish without
  asking me). Everything is committed and pushed on branch
  ui/shared-anton-ui-kit. The roadmap is docs/EDITOR-ROADMAP.md.
- Done Nov 22: exact slow zooms on still pictures (still_motion.rs), beat
  tracking and Cut to the beat, CLIP footage search (Library page "Describe
  a shot"), YAMNet sound events in Make a Short (+ AI tool hear_moments),
  Silero VAD in the voice tools, smoother layered-shot preview (more ffmpeg
  threads; GPU phase 1 deferred, see docs/gpu-preview-plan.md), What's new
  for 0.3.3.
- Also done Nov 22 (later): DeepFilterNet voice clean-up (Noise removal
  uses a cleaned copy, voice_clean.rs + clean_ui.rs); every AI model runs
  inside AntonCut through ONNX Runtime (ort crate, onnx.rs; no Python),
  with Preferences > AI packs; blur and transition shots measured at 107+
  fps with editing copies, so GPU phases 2-3 are parked; a hardening pass
  (about 1,000 random AI-tool edits and 60 windowless UI runs on a Top 10
  copy: no crashes).
- Still open:
  - Release 0.3.3 when I say so (ship onnxruntime.dll beside AntonCut.exe).
  - Optional: an AI chat panel inside AntonCut using my own API key.
  - Silero VAD for ducking music under the voice.
- My Top 10 project: C:\Users\Anthony\Documents\Codex\2026-11-18\
  nearly-the-building-is-done-and\outputs\Top 10 Nintendo Switch Games -
  Rebuild.acproj. The Fix a Theme Park trailer project:
  C:\Users\Anthony\Documents\AntonCut Projects\Fix a Theme Park Trailer.acproj
- Build to C:/Users/Anthony/rc-build with CARGO_INCREMENTAL=0 and -j 2.
  C: is tight (about 11-18 GB free) and memory is short: if Spinstone is
  running and eating RAM, ask me before closing it. Never delete or move my
  files without asking.

Start by asking me which open item to do first.
```
