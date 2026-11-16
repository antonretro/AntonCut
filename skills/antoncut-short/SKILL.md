---
name: antoncut-short
description: Turn a long AntonCut video or raw recording into a vertical Short / Reel / TikTok - pick the moment, reframe to 9:16, big captions, hook title, tight cuts. Use when the user asks for a Short, Reel, TikTok, vertical cut, clip or highlight from a video or project in AntonCut.
---
Needs AntonCut's `retrocut` tools (see `antoncut-edit`). All times are seconds. Work in a **new project** so the long edit is never changed.

## Steps
1. `new_project` with a path next to the source (`<name>-short.rcproj`), `set_format` "Shorts 9:16", `set_frame_rate` to match the source.
2. `import_media` the source, `append_clip` the whole thing, then `transcribe` so you can read what is said and when (`list_captions`).
3. **Pick the moment.** Read the captions and choose one self-contained stretch of 20 to 45 seconds with a strong first line. If the user named a moment, use that. Tell them which lines you chose.
4. **Cut to it**: `split_at` both ends, `delete_clip` the rest. Then tighten: `list_captions` again, and trim pauses longer than about half a second with `split_at` + `delete_clip`. Keep every cut on a word boundary.
5. **Frame it.** Wide footage in 9:16 needs one of:
   - `set_backdrop` kind "blurred-clip" (the footage, blurred, fills behind it), or
   - `set_motion` to zoom and position on the subject.
   Game footage with a facecam: main game picture centred, facecam as a `connect_clip` with `set_motion` picture-in-picture. `render_frame` and look before going on.
6. **Hook title** in the first 2 seconds: `add_title` at 0 with a big preset, 3 to 6 words, `edit_title` place "top".
7. **Captions on**: `set_captions` show=true, style "box" or "rounded" (readable on a phone). Fix mishearings with `edit_caption`.
8. **Sound**: `set_sound` voice=true on speech; `set_mix` loudness "web".
9. `render_frame` at the start, middle and end. Then hand over to `antoncut-ship` to check and export.

## Report
The lines you picked and their original times, the final length, how it is framed, and what the user should watch for before posting. Shorts must be 60 seconds or less: say the length.
