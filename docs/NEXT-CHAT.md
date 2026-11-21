# Start here in a new chat

Paste the block below as the first message. Pick the model (Opus) in the
model selector beside the message box before sending.

```
I'm Anthony. Carry on my AntonCut work. Read the project notes first
(the memory index loads on its own) and the skill `antoncut-dev`.

Where things stand on 2026-11-21:
- AntonCut is at version 0.3.3 (not released yet; don't publish without
  asking me). Everything is committed and pushed on branch
  ui/shared-anton-ui-kit. The roadmap is docs/EDITOR-ROADMAP.md.
- Today's job: GPU preview, phase 1 of docs/gpu-preview-plan.md
  (layered shots stacked by the graphics card). Start by running the
  heavy_fps timing tool on my Top 10 project and writing the "before"
  table into the plan, then build phase 1, measure "after", commit, push.
  Exports must not change.
- First, a quick bug: slow zooms on still pictures wobble (see the top of
  docs/gpu-preview-plan.md). Fix it, then re-export the Fix a Theme Park
  trailer.
- Then small AI models: docs/ai-models-plan.md (small ones built in,
  bigger ones as optional packs; start with CLIP footage search, voice
  detection, voice clean-up, beat tracking, sound events). Ask me before
  any download.
- Also still open: a hardening pass (play and edit my real projects hard
  to shake out rare bugs).
- My Top 10 project: C:\Users\Anthony\Documents\Codex\2026-11-18\
  nearly-the-building-is-done-and\outputs\Top 10 Nintendo Switch Games -
  Rebuild.acproj. The Fix a Theme Park trailer project:
  C:\Users\Anthony\Documents\AntonCut Projects\Fix a Theme Park Trailer.acproj
- Build to C:/Users/Anthony/rc-build with CARGO_INCREMENTAL=0 and -j 2.
  C: is tight (about 11-18 GB free) and memory is short: if Spinstone is
  running and eating RAM, ask me before closing it. Never delete or move my
  files without asking.

Start by telling me in a few lines what phase 1 will change, then build it.
```
