# AI tool coverage (MCP) against the editor

Sources: File/Edit/Timeline menus (`menus_ui.rs`), command palette (`commands.rs`), panels. Tools live in `crates/retrocut-app/src/mcp.rs`; those added for this change in `mcp_more.rs`.
"New" = added in this change.

| Action in the editor | Tool |
|---|---|
| Undo / Redo (Ctrl+Z / Ctrl+Y) | `undo`, `redo` (new; also `viewer_control`) |
| Undo history window, jump to a step | `undo_history`, `undo_to` (new) |
| Inspect a clip's properties | `get_clip` (new), `list_timeline` |
| Split at playhead | `split_at`; many at once: `razor` (new) |
| Delete clip / ripple delete a range | `delete_clip`; range: `ripple_delete_range` (new) |
| Copy / Paste clip | `duplicate_clips` (new) |
| Copy / Paste Attributes | `copy_attributes` (new) |
| Slip | `slip_clip` (new) |
| Trim, move, link, group, section ops | `trim_clip`, `move_clip`, `link_clip`, `group_clips`, `rename_group`, `move_group`, `ungroup`, `delete_group` |
| Compound clip | `make_compound` (new) |
| Rename a clip | `rename_clip` (new) |
| Look / FX / Sound / Motion, many clips | `set_look`, `add_effect`, `edit_effect`, `remove_effect`, `set_sound`, `set_motion`, `ease_keyframes` (all take clip_ids) |
| Auto frame, match tone, stabilize, motion tracking | `auto_frame`, `match_tone`, `stabilize_clip`, `track_point` |
| Transitions | `add_transition`, `remove_transition`, `list_transition_kinds` |
| Titles: add / edit / remove / read | `add_title`, `edit_title`, `remove_title`, `get_title` (new), `list_title_presets` |
| Captions: text, show/style, read back, subtitles | `list_captions`, `edit_caption`, `set_captions`, `get_captions_style` (new), `export_subtitles`, `transcribe` |
| Markers add / remove / list / edit | `add_marker`, `remove_marker`, `list_markers` (new), `edit_marker` (new), `export_chapters` |
| Tracks: name, lock, hide; read all rows | `set_track`, `list_tracks` (new); mixer `set_mix` |
| Add a video / audio / background track | not needed: a clip placed on a new `lane` makes the row (`connect_clip`, `move_clip`) |
| Project: new, open, save, save as, recent | `new_project`, `open_project`, `save_project` (path = save as), `list_recent` |
| Project name, format, fps, backdrop | `rename_project` (new), `set_format`, `add_format` (new), `set_frame_rate`, `set_backdrop` |
| Export end line (set / clear) | `set_export_end` (new) |
| Export, presets, phones, quality check | `export`, `list_export_presets` (new), `export_for_phones`, `quality_check` |
| Media pool: import, search | `import_media`, `project_info`, `search_library`, `link_library_folder`, `index_footage`, `find_shots` |
| Media pool: rename, remove, relink one file, folders | `rename_media`, `remove_media` (id or unused), `relink_media`, `move_media_to_folder` (all new); `relink_missing` finds them all |
| Sections, Top 10, voice, scripts, sponsors, plan, thumbnails, Shorts, Resolve | covered earlier (`build_top10`, `drop_in_voice`, `run_script`, `sponsors`, `plan`, `thumbnail`, `three_shorts`, `send_to_resolve`, ...) |
| Playhead, playback, preview quality | `viewer_control` |
| Freeze frame at playhead (F) | left out: needs a frame grabbed by ffmpeg into a new still, done in the window only |
| Insert gap / blank silence | left out: the window adds a black background media; `add_background` + `append_clip` does the same by hand |
| Clip speed, reverse | left out: the timeline model has no speed or reverse yet (nothing to set) |
| Volume keyframes on a clip | left out: sound is static per clip (volume, fades) in the model; effect strength keyframes exist via `edit_effect` |
| Snapping, tools (A / T), zoom, mark in/out, selection | left out: window-only view state, nothing saved in the project |
| Layout, preferences, What's new, tour, shortcuts, About | left out: app UI, not part of an edit |
| Record game and mic (F9), second screen, proxies, cache clean | left out: needs the live window / capture hardware / long background jobs |
| Import / export timeline (FCPXML / OTIO / EDL) | left out: file dialogs; `send_to_resolve` and Resolve import cover the main path |
| Version history (Versions...) | left out: restore-from-backup; use `undo_history` for edits |
| Select a clip in the window | left out: `viewer_control` reads the selection; tools take ids instead |
