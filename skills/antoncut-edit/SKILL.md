---
name: antoncut-edit
description: Edit a video in AntonCut by talking to it - build a timeline, cut, add titles, captions, looks, effects, music and transitions through AntonCut's built-in AI tools. Use whenever the user asks to make, cut, fix or change a video, Short or edit in AntonCut, or names an .rcproj project.
---
AntonCut exposes its editing as tools (the `retrocut` MCP server). This skill is the order to use them in, so an edit takes a few calls instead of trial and error.

If the tools are missing, the user adds them once:
```bash
claude mcp add retrocut -- "C:/Users/Anthony/Downloads/AntonCut.exe" --mcp
```

## The rules of the tools
- **All times are seconds.** Clip, title, group and transition ids come from `list_timeline`; media ids from `project_info` or `import_media`.
- **Every change saves the project** once it has a file, and an open AntonCut window reloads it, so the user watches the edit happen. Save new projects to a path straight away (`new_project` with `path`).
- **Look before you cut.** Call `list_timeline` before any split, trim, move or delete, and again after a batch: ids and positions change when clips close up.
- **Check by eye.** After anything visual (title, look, effect, motion, backdrop) call `render_frame` at a time inside it and look at the picture.
- The main storyline never has gaps: deleting or trimming closes the space. To put something *over* footage without moving it, use `connect_clip` (video above = b-roll or picture-in-picture, audio below = music or voiceover).

## Order of work
1. **Open**: `open_project`, or `new_project` (+ `set_format`, e.g. "YouTube 16:9", "Shorts 9:16", and `set_frame_rate`). A DaVinci Resolve edit: `list_resolve_projects` then `open_resolve_project`.
2. **Footage**: `search_library` to find it, `import_media` with full paths, then `append_clip` in story order (use `source_in` + `duration` to take only the good part).
3. **Cut**: `split_at`, `trim_clip`, `delete_clip`, `move_clip`. Name the parts with `group_clips` ("Intro", "#3", "Outro") so whole sections can be moved with `move_group`.
4. **Words**: `transcribe` (slow, runs on this PC), `list_captions`, fix mishearings with `edit_caption`, then `set_captions` show=true and a style (outline, box, rounded).
5. **Titles**: `list_title_presets` once, `add_title` at the time it should appear, `edit_title` for place, size, colour and animation.
6. **Look**: `set_look` per clip (quick looks: Warm, Cool, Punchy, Faded, Teal & orange, Night; retro looks such as CRT TV or Game Boy). `list_effects` then `add_effect` for anything stronger. `set_backdrop` kind "blurred-clip" or "anton-retro" when footage does not fill the frame.
7. **Move**: `set_motion` for picture-in-picture, zooms and keyframes. `add_transition` on a cut (default is a 1 s cross dissolve; `list_transition_kinds` for the rest).
8. **Sound**: `connect_clip` music under the storyline, `set_sound` on it with `duck` so it dips under speech, fades at both ends; `set_sound` voice=true on talking clips; `set_mix` loudness "web" for YouTube.
9. **Finish**: use the `antoncut-ship` skill.

## Say what you did
End with a short list in plain words: what was added or cut and at what time, what you checked with `render_frame`, and anything you could not do. Never say a step worked if its tool call returned an error.
