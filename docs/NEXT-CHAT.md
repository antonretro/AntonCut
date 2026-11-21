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
- Still open:
  - DeepFilterNet voice clean-up: port its DSP around the downloaded ONNX
    models (docs/ai-models-plan.md).
  - Move the models from Python helpers to the ort crate, plus a Packs list
    in Preferences.
  - GPU preview phases 2-3 (blur, transitions).
  - A hardening pass (play and edit my real projects hard to shake out rare
    bugs).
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
