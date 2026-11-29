//! More MCP tools, so an assistant can do what a person does in the editor:
//! read a clip's full properties, undo and redo, duplicate, ripple delete,
//! razor, copy attributes, slip, markers, tracks, project and media pool
//! housekeeping. Same rules as `mcp.rs`: times in seconds, ids from
//! `list_timeline`, every change goes through `Server::edit` / `changed`, so
//! an open window gets it as one undo step.

use super::*;
use retrocut_core::timeline::{is_picture_lane, lane_is_sound, bg_row};

/// Names of the tools this file handles (their entries are in `TOOLS`).
pub(super) const NAMES: &[&str] = &[
    "get_clip",
    "undo",
    "redo",
    "undo_history",
    "undo_to",
    "duplicate_clips",
    "ripple_delete_range",
    "razor",
    "copy_attributes",
    "slip_clip",
    "rename_clip",
    "make_compound",
    "list_tracks",
    "list_markers",
    "edit_marker",
    "get_title",
    "get_captions_style",
    "rename_project",
    "add_format",
    "set_export_end",
    "list_export_presets",
    "rename_media",
    "remove_media",
    "relink_media",
    "move_media_to_folder",
];

fn id_list(a: &Value, key: &str) -> Result<Vec<u64>, String> {
    let arr = a[key].as_array().ok_or_else(|| format!("`{key}` (a list of ids) is required"))?;
    let mut out = Vec::new();
    for v in arr {
        let n = v.as_u64().ok_or_else(|| format!("`{key}` must be whole numbers"))?;
        if !out.contains(&n) {
            out.push(n);
        }
    }
    if out.is_empty() {
        return Err(format!("`{key}` must not be empty"));
    }
    Ok(out)
}

/// The short name of a row: V1, V2.., BG1.., A2..
fn row_name(lane: i32) -> String {
    if let Some(n) = bg_row(lane) {
        format!("BG{n}")
    } else if lane > 0 {
        format!("V{}", lane + 1)
    } else {
        format!("A{}", 1 - lane)
    }
}

impl Server {
    /// The window showing this project, and the answer to "state" from it.
    fn window_state(&self) -> Result<(Window, Value), String> {
        let w = self
            .path
            .as_ref()
            .and_then(|p| self.windows.owner_of(p))
            .or_else(|| self.windows.windows().into_iter().next())
            .ok_or("this needs an open AntonCut window with the project on screen")?;
        let path = self.path.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let st = w.ask(json!({ "op": "state", "path": path, "ai": self.client }), crate::instances::SHORT)?;
        if let (Some(mine), Some(shown)) = (self.path.as_ref(), st["path"].as_str()) {
            if Path::new(shown) != mine.as_path() {
                return Err("that project is open in AntonCut but not the one on screen: bring its tab to the front first".into());
            }
        }
        Ok((w, st))
    }

    fn history_report(st: &Value) -> Value {
        json!({ "steps": st["history"], "done": st["history_done"], "undo_would_take_back": st["undo_name"], "redo_would_put_back": st["redo_name"] })
    }

    pub(super) fn more(&mut self, name: &str, a: &Value) -> Result<Value, String> {
        match name {
            "get_clip" => text(self.clip_details(id(a, "clip_id")?)?),
            "undo" | "redo" => {
                let steps = a["steps"].as_u64().unwrap_or(1).clamp(1, 100);
                let (w, mut st) = self.window_state()?;
                let (key, have) = if name == "undo" { ("undo", "undo_name") } else { ("redo", "redo_name") };
                let mut moved = 0;
                for _ in 0..steps {
                    if st[have].is_null() {
                        break;
                    }
                    w.ask(json!({ "op": "control", "path": "", "ai": self.client, key: true }), crate::instances::SHORT)?;
                    moved += 1;
                    st = w.ask(json!({ "op": "state", "path": "", "ai": self.client }), crate::instances::SHORT)?;
                }
                if moved == 0 {
                    return Err(format!("nothing to {name}"));
                }
                let mut r = Self::history_report(&st);
                r["steps_taken"] = json!(moved);
                text(r)
            }
            "undo_history" => text(Self::history_report(&self.window_state()?.1)),
            "undo_to" => {
                let done = id(a, "done")?;
                let (w, st) = self.window_state()?;
                if done as usize > st["history"].as_array().map_or(0, Vec::len) {
                    return Err("`done` is more than the history has (see undo_history)".into());
                }
                w.ask(json!({ "op": "control", "path": "", "ai": self.client, "history_go": done }), crate::instances::SHORT)?;
                let st = w.ask(json!({ "op": "state", "path": "", "ai": self.client }), crate::instances::SHORT)?;
                text(Self::history_report(&st))
            }
            "duplicate_clips" => {
                let ids = id_list(a, "clip_ids")?;
                let board = self.project.copy_clips(&ids);
                if board.is_empty() {
                    return Err("none of those are copyable clips (see list_timeline; gaps are left out)".into());
                }
                let at = match a["at"].as_f64() {
                    Some(t) if t >= 0.0 => Time::from_secs(t),
                    Some(_) => return Err("`at` can't be negative".into()),
                    None => board.clips.iter().map(|c| c.start).min().unwrap_or(Time::ZERO),
                };
                let before = self.project.clone();
                let made = self.project.paste_clips(&board, at).map_err(|e| {
                    self.project = before;
                    e.to_string()
                })?;
                self.changed(format!("Duplicated {} clip(s) at {} s: new clip ids {made:?}", made.len(), secs(at)))
            }
            "ripple_delete_range" => {
                let (from, to) = (num(a, "from")?, num(a, "to")?);
                let dur = self.project.timeline.storyline_duration().secs();
                if from < 0.0 || to <= from {
                    return Err("`from` must be 0 or more and before `to`".into());
                }
                if from >= dur {
                    return Err(format!("`from` is past the end of the storyline ({} s)", secs(Time::from_secs(dur))));
                }
                let to = to.min(dur);
                let keep_music = a["keep_music"].as_bool().unwrap_or(true);
                let eps = Time::from_secs(1e-4);
                self.edit(|t| {
                    for s in t.spans().iter().rev() {
                        let (x, y) = (Time::from_secs(from).max(s.start), Time::from_secs(to).min(s.end));
                        if y - x <= eps {
                            continue;
                        }
                        if x <= s.start + eps && y >= s.end - eps {
                            t.remove_keep_unlinked(s.id)?;
                        } else {
                            t.close_up(x, y, |c| c.linked || !lane_is_sound(c.lane) || !(keep_music && c.sound.duck))?;
                        }
                    }
                    Ok(())
                })?;
                self.changed(format!("Took {} s out ({from} to {to}) and closed the gap", secs(Time::from_secs(to - from))))
            }
            "razor" => {
                let mut times: Vec<f64> = a["times"].as_array().ok_or("`times` (a list of seconds) is required")?.iter().filter_map(Value::as_f64).collect();
                if times.is_empty() {
                    return Err("`times` must hold at least one number".into());
                }
                times.sort_by(f64::total_cmp);
                times.dedup();
                let only = a["clip_id"].as_u64();
                let connected = only.is_some_and(|c| self.project.timeline.connected.iter().any(|x| x.id == c));
                if let (Some(c), false) = (only, connected) {
                    self.project.timeline.span_of(c).map_err(|e| e.to_string())?;
                }
                let range = only.and_then(|c| self.project.timeline.span_of(c).ok()).map(|s| (s.start.secs(), s.end.secs()));
                let (mut cut, mut skipped) = (Vec::new(), Vec::new());
                self.edit(|t| {
                    let mut cur = only;
                    for &x in &times {
                        if let Some((a0, b0)) = range {
                            if x <= a0 || x >= b0 {
                                skipped.push(x);
                                continue;
                            }
                        }
                        let at = Time::from_secs(x);
                        let done = match (connected, cur) {
                            (true, Some(id)) => t.split_connected_at(id, at).map(|(_, r)| cur = Some(r)),
                            _ => t.split_at(at).map(|_| ()),
                        };
                        match done {
                            Ok(()) => cut.push(x),
                            Err(_) => skipped.push(x),
                        }
                    }
                    Ok(())
                })?;
                if cut.is_empty() {
                    return Err(format!("nothing was cut: those times are on an edge or over no clip ({skipped:?})"));
                }
                self.changed(format!("Cut at {cut:?}; skipped {skipped:?}"))
            }
            "copy_attributes" => {
                let from = id(a, "from_clip_id")?;
                let to: Vec<u64> = id_list(a, "to_clip_ids")?.into_iter().filter(|t| *t != from).collect();
                let what: Vec<String> = match a["what"].as_array() {
                    Some(w) => w.iter().filter_map(Value::as_str).map(str::to_lowercase).collect(),
                    None => vec!["look".into(), "motion".into(), "sound".into(), "effects".into()],
                };
                if let Some(bad) = what.iter().find(|w| !["look", "grade", "motion", "sound", "effects", "fx"].contains(&w.as_str())) {
                    return Err(format!("what: look, motion, sound or effects (not \"{bad}\")"));
                }
                let has = |k: &[&str]| what.iter().any(|w| k.contains(&w.as_str()));
                let tl = &self.project.timeline;
                let (g, m, s, e) = (tl.grade(from).cloned(), tl.motion(from).cloned(), tl.sound(from).cloned(), tl.effects(from).cloned());
                if g.is_none() {
                    return Err("from_clip_id is not a clip (see list_timeline)".into());
                }
                self.edit(|t| {
                    for id in &to {
                        if t.grade(*id).is_none() {
                            return Err(retrocut_core::EditError::NoSuchClip(*id));
                        }
                        if let (true, Some(g)) = (has(&["look", "grade"]), &g) {
                            *t.grade_mut(*id).expect("checked") = g.clone();
                        }
                        if let (true, Some(m)) = (has(&["motion"]), &m) {
                            *t.motion_mut(*id).expect("checked") = m.clone();
                        }
                        if let (true, Some(s)) = (has(&["sound"]), &s) {
                            *t.sound_mut(*id).expect("checked") = s.clone();
                        }
                        if let (true, Some(e)) = (has(&["effects", "fx"]), &e) {
                            *t.effects_mut(*id).expect("checked") = e.clone();
                        }
                    }
                    Ok(())
                })?;
                self.changed(format!("Copied {} from clip {from} onto {} clip(s)", what.join(", "), to.len()))
            }
            "slip_clip" => {
                let clip = id(a, "clip_id")?;
                let delta = Time::from_secs(num(a, "delta")?);
                let media_len = self
                    .project
                    .timeline
                    .connected
                    .iter()
                    .find(|c| c.id == clip)
                    .and_then(|c| self.project.media(c.media))
                    .map_or(Time::ZERO, |m| if m.still { Time::ZERO } else { m.duration });
                let connected = self.project.timeline.connected.iter().any(|c| c.id == clip);
                self.edit(|t| if connected { t.slip_connected(clip, delta, media_len) } else { t.slip_clip(clip, delta) })?;
                self.changed(format!("Slipped clip {clip} by {} s", secs(delta)))
            }
            "rename_clip" => {
                let (clip, name) = (id(a, "clip_id")?, string(a, "name")?.trim().to_string());
                if name.is_empty() || name == "Gap" {
                    return Err("give a name (not empty, not \"Gap\")".into());
                }
                let tl = &mut self.project.timeline;
                if let Some(c) = tl.clips.iter_mut().find(|c| c.id == clip) {
                    if c.name == "Gap" {
                        return Err("a gap can't be renamed".into());
                    }
                    c.name = name.clone();
                } else if let Some(c) = tl.connected.iter_mut().find(|c| c.id == clip) {
                    c.name = name.clone();
                } else {
                    return Err("no clip with that id (see list_timeline)".into());
                }
                self.changed(format!("Clip {clip} is now \"{name}\""))
            }
            "make_compound" => {
                let ids = id_list(a, "clip_ids")?;
                let name = a["name"].as_str().unwrap_or("Compound").to_string();
                let gid = self.edit(|t| t.make_compound(&name, &ids))?;
                self.changed(format!("Made compound clip \"{name}\" (group {gid})"))
            }
            "list_tracks" => text(self.tracks_json()),
            "list_markers" => {
                let mut m: Vec<_> = self.project.timeline.markers.iter().collect();
                m.sort_by_key(|m| m.at);
                text(json!(m.iter().map(|m| json!({ "marker_id": m.id, "at": secs(m.at), "name": m.name, "color": m.color })).collect::<Vec<_>>()))
            }
            "edit_marker" => {
                let mid = id(a, "marker_id")?;
                let at = a["at"].as_f64();
                if at.is_some_and(|t| t < 0.0) {
                    return Err("`at` can't be negative".into());
                }
                let m = self.project.timeline.markers.iter_mut().find(|m| m.id == mid).ok_or("no marker with that id (see list_markers)")?;
                if let Some(n) = a["name"].as_str() {
                    m.name = n.to_string();
                }
                if let Some(t) = at {
                    m.at = Time::from_secs(t);
                }
                if let Some(c) = a["color"].as_u64() {
                    m.color = c.min(5) as u8;
                }
                let said = format!("Marker {mid}: \"{}\" at {} s", m.name, secs(m.at));
                self.changed(said)
            }
            "get_title" => {
                let tid = id(a, "title_id")?;
                let tl = &self.project.timeline;
                let t = tl.titles.iter().find(|t| t.id == tid).ok_or("no title with that id (see list_timeline)")?;
                let start = tl.title_start(t).map(secs);
                text(json!({ "title_id": t.id, "text": t.text, "start": start, "end": start.map(|s| s + secs(t.duration)), "anchor_clip_id": t.anchor,
                    "lane": t.lane, "is_caption": t.is_caption, "look": serde_json::to_value(&t.look).unwrap_or_default() }))
            }
            "get_captions_style" => {
                let c = &self.project.captions;
                text(json!({ "shown": c.show, "style": c.style.name(), "options": serde_json::to_value(c).unwrap_or_default() }))
            }
            "rename_project" => {
                let n = string(a, "name")?.trim().to_string();
                if n.is_empty() {
                    return Err("give a name".into());
                }
                self.project.name = n.clone();
                self.changed(format!("Project is now called \"{n}\""))
            }
            "add_format" => {
                let (name, w, h) = (string(a, "name")?.trim().to_string(), id(a, "width")?, id(a, "height")?);
                if name.is_empty() || !(16..=8192).contains(&w) || !(16..=8192).contains(&h) {
                    return Err("give a name and a width and height between 16 and 8192".into());
                }
                if self.project.formats.iter().any(|f| f.name.eq_ignore_ascii_case(&name)) {
                    return Err("a format with that name exists already".into());
                }
                let mut f = retrocut_core::Format::new(&name, w as u32 / 2 * 2, h as u32 / 2 * 2);
                (f.fps_num, f.fps_den) = (self.project.format().fps_num, self.project.format().fps_den);
                self.project.formats.push(f);
                if a["use"].as_bool() == Some(true) {
                    self.project.active_format = self.project.formats.len() - 1;
                }
                self.changed(format!("Added format {name} ({w}x{h})"))
            }
            "set_export_end" => {
                if a["clear"].as_bool() == Some(true) {
                    self.project.timeline.export_end = None;
                    return self.changed("Export end cleared");
                }
                let at = num(a, "at")?;
                if at <= 0.0 {
                    return Err("`at` must be after 0 (or pass clear=true)".into());
                }
                self.project.timeline.export_end = Some(Time::from_secs(at));
                self.changed(format!("Export ends at {at} s"))
            }
            "list_export_presets" => {
                let p = &self.project;
                let rate = |f: &retrocut_core::Format| f.fps_num as f64 / f.fps_den.max(1) as f64;
                let fastest = retrocut_playback::hw::system_profile().fastest_h264();
                text(json!({
                    "formats": p.formats.iter().enumerate().map(|(i, f)| json!({ "name": f.name, "width": f.width, "height": f.height, "fps": (rate(f) * 1000.0).round() / 1000.0, "active": i == p.active_format })).collect::<Vec<_>>(),
                    "encoders": { "default": if fastest == Encoder::X264 { "x264" } else { "nvenc" }, "options": ["x264", "nvenc"] },
                    "loudness": retrocut_core::sound::Loudness::ALL.iter().map(|(l, n)| json!({ "name": n, "lufs": l.lufs() })).collect::<Vec<_>>(),
                    "loudness_now": p.timeline.mix.loudness.name(),
                    "phones": "export_for_phones makes a 1080x1920 file for Shorts, TikTok and Reels (captions lifted, -14 LUFS)",
                }))
            }
            "rename_media" => {
                let (mid, n) = (id(a, "media_id")?, string(a, "name")?.trim().to_string());
                if n.is_empty() {
                    return Err("give a name".into());
                }
                let m = self.project.media.iter_mut().find(|m| m.id == mid).ok_or("no media with that id (see project_info)")?;
                m.name = n.clone();
                self.changed(format!("Media {mid} is now \"{n}\""))
            }
            "remove_media" => {
                let ids: Vec<u64> = if a["unused"].as_bool() == Some(true) {
                    self.project.media.iter().filter(|m| self.project.uses_of(m.id) == 0).map(|m| m.id).collect()
                } else {
                    vec![id(a, "media_id").map_err(|_| "give media_id or unused=true".to_string())?]
                };
                let mut removed = Vec::new();
                for mid in &ids {
                    if self.project.media(*mid).is_none() {
                        return Err("no media with that id (see project_info)".into());
                    }
                    match self.project.remove_media(*mid) {
                        Some(m) => removed.push(m.name),
                        None => return Err(format!("media {mid} is still used by {} clip(s): delete them first", self.project.uses_of(*mid))),
                    }
                }
                self.project.media_folders.retain(|k, _| ids.contains(k).then_some(()).is_none());
                self.changed(format!("Removed {} file(s) from the project: {}", removed.len(), removed.join(", ")))
            }
            "relink_media" => {
                let (mid, path) = (id(a, "media_id")?, PathBuf::from(string(a, "path")?));
                if !path.is_file() {
                    return Err(format!("{} is not a file", path.display()));
                }
                if self.project.media(mid).is_none() {
                    return Err("no media with that id (see project_info)".into());
                }
                let item = crate::media_item(path).map_err(|(_, why)| why)?;
                let m = self.project.media.iter_mut().find(|m| m.id == mid).expect("checked");
                let was = m.duration;
                let (name, folder_keep) = (m.name.clone(), m.id);
                *m = retrocut_core::MediaItem { id: folder_keep, name, ..item };
                let note = if (was - m.duration).secs().abs() > 1.0 { format!(" (length changed from {} s to {} s: check the clips)", secs(was), secs(m.duration)) } else { String::new() };
                let said = format!("Media {mid} now points at {}{note}", m.path.display());
                self.changed(said)
            }
            "move_media_to_folder" => {
                let (ids, folder) = (id_list(a, "media_ids")?, string(a, "folder")?.trim().to_string());
                if let Some(bad) = ids.iter().find(|i| self.project.media(**i).is_none()) {
                    return Err(format!("no media with id {bad} (see project_info)"));
                }
                for i in &ids {
                    if folder.is_empty() {
                        self.project.media_folders.remove(i);
                    } else {
                        self.project.media_folders.insert(*i, folder.clone());
                    }
                }
                self.changed(format!("Moved {} file(s) {}", ids.len(), if folder.is_empty() { "back to their automatic folder".into() } else { format!("to \"{folder}\"") }))
            }
            other => Err(format!("unknown tool {other}")),
        }
    }

    fn clip_details(&self, id: u64) -> Result<Value, String> {
        let p = &self.project;
        let tl = &p.timeline;
        let media_name = |m| p.media(m).map(|x| x.name.clone());
        let extras = |v: &mut Value| {
            if let Some(g) = tl.group_of(id) {
                v["section"] = json!({ "group_id": g.id, "name": g.name, "compound": g.compound });
            }
            let peers = tl.link_peers(id);
            if !peers.is_empty() {
                v["linked_with"] = json!(peers);
            }
            let t: Vec<u64> = tl.transitions.iter().filter(|t| t.after == id).map(|t| t.id).collect();
            if !t.is_empty() {
                v["transitions_after"] = json!(t);
            }
            let titles: Vec<u64> = tl.titles.iter().filter(|t| t.anchor == id).map(|t| t.id).collect();
            if !titles.is_empty() {
                v["titles_on_it"] = json!(titles);
            }
            if let Some(preset) = tl.preset_links.get(&id) {
                v["element_preset"] = json!(preset);
            }
        };
        if let Some(c) = tl.connected.iter().find(|c| c.id == id) {
            let start = tl.connected_start(c).ok_or("that clip has lost its anchor")?;
            let short = row_name(c.lane);
            let mut v = json!({ "clip_id": c.id, "kind": if is_picture_lane(c.lane) { "video above the storyline" } else { "audio below" },
                "name": c.name, "media_id": c.media, "media": media_name(c.media),
                "track": short, "track_name": p.track_style(&short).name, "lane": c.lane, "attached_to": c.anchor, "linked_to_picture": c.linked,
                "start": secs(start), "end": secs(start + c.duration), "duration": secs(c.duration),
                "source_in": secs(c.source_in), "source_out": secs(c.source_in + c.duration),
                "look": serde_json::to_value(&c.grade).unwrap_or_default(), "sound": serde_json::to_value(&c.sound).unwrap_or_default(),
                "motion": serde_json::to_value(&c.motion).unwrap_or_default(), "effects": effects_json(&c.effects) });
            extras(&mut v);
            return Ok(v);
        }
        let span = tl.span_of(id).map_err(|_| "no clip with that id (see list_timeline)".to_string())?;
        let c = &tl.clips[span.index];
        let mut v = json!({ "clip_id": c.id, "kind": "storyline", "index": span.index, "name": c.name, "media_id": c.media, "media": media_name(c.media),
            "track": "V1", "track_name": p.track_style("V1").name,
            "start": secs(span.start), "end": secs(span.end), "duration": secs(c.duration),
            "source_in": secs(c.source_in), "source_out": secs(c.source_out()), "audio_detached": c.audio_detached,
            "look": serde_json::to_value(&c.grade).unwrap_or_default(), "sound": serde_json::to_value(&c.sound).unwrap_or_default(),
            "motion": serde_json::to_value(&c.motion).unwrap_or_default(), "effects": effects_json(&c.effects) });
        extras(&mut v);
        Ok(v)
    }

    fn tracks_json(&self) -> Value {
        let (p, tl) = (&self.project, &self.project.timeline);
        let mix = &tl.mix;
        let mut rows: Vec<Value> = Vec::new();
        let mut add = |short: String, kind: &str, lane: i32, clips: usize| {
            let s = p.track_style(&short);
            rows.push(json!({ "track": short, "kind": kind, "name": s.name, "locked": s.locked, "hidden": s.hidden, "clips": clips, "lane": lane,
                "mixer": { "db": mix.tracks.get(&lane).copied().unwrap_or(0.0), "mute": mix.muted.contains(&lane), "solo": mix.solo.contains(&lane), "fx": mix.track_fx.contains_key(&lane) } }));
        };
        let mut lanes: Vec<i32> = tl.connected.iter().map(|c| c.lane).collect();
        lanes.sort_unstable();
        lanes.dedup();
        for lane in lanes.iter().rev().filter(|l| **l > 0) {
            add(row_name(*lane), "video", *lane, tl.connected.iter().filter(|c| c.lane == *lane).count());
        }
        add("V1".into(), "video (main)", 0, tl.clips.len());
        add("A1".into(), "audio (main)", 0, tl.clips.iter().filter(|c| !c.audio_detached).count());
        for lane in lanes.iter().filter(|l| lane_is_sound(**l)).rev() {
            add(row_name(*lane), "audio", *lane, tl.connected.iter().filter(|c| c.lane == *lane).count());
        }
        for lane in lanes.iter().filter(|l| bg_row(**l).is_some()).rev() {
            add(row_name(*lane), "background", *lane, tl.connected.iter().filter(|c| c.lane == *lane).count());
        }
        let mut t_rows: Vec<usize> = tl.titles.iter().filter_map(|t| t.lane).collect();
        t_rows.sort_unstable();
        t_rows.dedup();
        let titles: Vec<Value> = t_rows.iter().map(|n| json!({ "track": format!("T{n}"), "titles": tl.titles.iter().filter(|t| t.lane == Some(*n)).count() })).collect();
        json!({ "rows": rows, "title_rows": titles, "note": "lane numbers are the ones connect_clip / move_clip / set_mix use (1 = V2, -1 = A2)" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> (Server, u64) {
        let mut s = Server::new(Registry { dir: PathBuf::new(), me: 0 });
        let media = s.project.add_media(retrocut_core::MediaItem {
            id: 0, path: "a.mp4".into(), name: "a.mp4".into(), duration: Time::from_secs(30.0), width: 400, height: 240, fps: 60.0,
            has_video: true, has_audio: true, vfr: false, still: false, codec: "h264".into(),
        });
        s.call("append_clip", &json!({ "media_id": media, "duration": 10.0 })).unwrap();
        (s, media)
    }

    fn dur(s: &Server) -> f64 {
        s.timeline()["duration"].as_f64().unwrap()
    }

    #[test]
    fn every_new_tool_is_listed_and_handled() {
        for t in NAMES {
            assert!(TOOLS.iter().any(|x| x.0 == *t), "{t} missing from TOOLS");
        }
        let (mut s, _) = server();
        for t in NAMES {
            // Every one is dispatched (never "unknown tool").
            if let Err(why) = s.call(t, &json!({})) {
                assert!(!why.starts_with("unknown tool"), "{t}: {why}");
            }
        }
    }

    #[test]
    fn get_clip_reads_everything_and_rejects_bad_ids() {
        let (mut s, _) = server();
        s.call("set_sound", &json!({ "clip_id": 1, "volume_db": -6.0 })).unwrap();
        let v = s.more("get_clip", &json!({ "clip_id": 1 })).unwrap();
        let v: Value = serde_json::from_str(v[0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(v["kind"], "storyline");
        assert_eq!(v["track"], "V1");
        assert_eq!(v["duration"], 10.0);
        assert_eq!(v["sound"]["gain_db"], -6.0);
        assert!(s.more("get_clip", &json!({ "clip_id": 99 })).is_err());
        assert!(s.more("get_clip", &json!({})).is_err());
    }

    #[test]
    fn razor_cuts_many_times_and_skips_edges() {
        let (mut s, _) = server();
        s.call("razor", &json!({ "times": [8.0, 2.0, 5.0, 5.0, 10.0, 99.0] })).unwrap();
        assert_eq!(s.project.timeline.clips.len(), 4);
        assert_eq!(dur(&s), 10.0);
        // All times on edges or off the clips: an error, nothing changed.
        assert!(s.call("razor", &json!({ "times": [0.0, 2.0] })).is_err());
        assert_eq!(s.project.timeline.clips.len(), 4);
        assert!(s.call("razor", &json!({ "times": [] })).is_err());
    }

    #[test]
    fn ripple_delete_range_closes_the_gap_across_clips() {
        let (mut s, media) = server();
        s.call("append_clip", &json!({ "media_id": media, "duration": 10.0 })).unwrap();
        assert_eq!(dur(&s), 20.0);
        // From inside the first clip to inside the second.
        s.call("ripple_delete_range", &json!({ "from": 8.0, "to": 12.0 })).unwrap();
        assert_eq!(dur(&s), 16.0);
        assert_eq!(s.project.timeline.clips.len(), 2);
        // A whole clip.
        s.call("ripple_delete_range", &json!({ "from": 0.0, "to": 8.0 })).unwrap();
        assert_eq!(dur(&s), 8.0);
        assert!(s.call("ripple_delete_range", &json!({ "from": 5.0, "to": 2.0 })).is_err());
        assert!(s.call("ripple_delete_range", &json!({ "from": 50.0, "to": 60.0 })).is_err());
    }

    #[test]
    fn duplicate_clips_stacks_on_a_free_row_without_touching_the_original() {
        let (mut s, _) = server();
        s.call("duplicate_clips", &json!({ "clip_ids": [1], "at": 2.0 })).unwrap();
        assert_eq!(s.project.timeline.clips.len(), 1);
        assert_eq!(dur(&s), 12.0);
        assert_eq!(s.project.timeline.connected.len(), 1);
        assert!(s.call("duplicate_clips", &json!({ "clip_ids": [77] })).is_err());
        assert!(s.call("duplicate_clips", &json!({ "clip_ids": [1], "at": -1.0 })).is_err());
        assert_eq!(s.project.timeline.connected.len(), 1);
    }

    #[test]
    fn copy_attributes_moves_only_the_asked_parts() {
        let (mut s, media) = server();
        s.call("append_clip", &json!({ "media_id": media, "duration": 5.0 })).unwrap();
        s.call("set_sound", &json!({ "clip_id": 1, "volume_db": -3.0 })).unwrap();
        s.call("set_look", &json!({ "clip_id": 1, "contrast": 0.5 })).unwrap();
        s.call("copy_attributes", &json!({ "from_clip_id": 1, "to_clip_ids": [2], "what": ["sound"] })).unwrap();
        let tl = &s.project.timeline;
        assert_eq!(tl.sound(2).unwrap().gain_db, -3.0);
        assert!(tl.grade(2).unwrap().is_neutral());
        assert!(s.call("copy_attributes", &json!({ "from_clip_id": 1, "to_clip_ids": [2], "what": ["nonsense"] })).is_err());
        assert!(s.call("copy_attributes", &json!({ "from_clip_id": 1, "to_clip_ids": [42] })).is_err());
        assert!(s.call("copy_attributes", &json!({ "from_clip_id": 42, "to_clip_ids": [2] })).is_err());
    }

    #[test]
    fn slip_rename_compound_and_markers() {
        let (mut s, _) = server();
        s.call("slip_clip", &json!({ "clip_id": 1, "delta": 5.0 })).unwrap();
        assert_eq!(s.project.timeline.clips[0].source_in, Time::from_secs(5.0));
        assert!(s.call("slip_clip", &json!({ "clip_id": 1, "delta": 100.0 })).is_err());
        s.call("rename_clip", &json!({ "clip_id": 1, "name": "Boss" })).unwrap();
        assert_eq!(s.project.timeline.clips[0].name, "Boss");
        assert!(s.call("rename_clip", &json!({ "clip_id": 1, "name": " " })).is_err());
        s.call("make_compound", &json!({ "clip_ids": [1], "name": "Intro" })).unwrap();
        assert_eq!(s.project.timeline.groups.len(), 1);
        s.call("add_marker", &json!({ "at": 4.0, "name": "A" })).unwrap();
        let mid = s.project.timeline.markers[0].id;
        s.call("edit_marker", &json!({ "marker_id": mid, "name": "B", "at": 6.0, "color": 9 })).unwrap();
        let m = &s.project.timeline.markers[0];
        assert_eq!((m.name.as_str(), m.at, m.color), ("B", Time::from_secs(6.0), 5));
        assert!(s.call("edit_marker", &json!({ "marker_id": 999, "name": "x" })).is_err());
        let l = s.call("list_markers", &json!({})).unwrap();
        assert!(l[0]["text"].as_str().unwrap().contains("\"B\""));
    }

    #[test]
    fn project_and_media_housekeeping() {
        let (mut s, media) = server();
        s.call("rename_project", &json!({ "name": "Top 10" })).unwrap();
        assert_eq!(s.project.name, "Top 10");
        s.call("add_format", &json!({ "name": "Wide", "width": 2561, "height": 1080, "use": true })).unwrap();
        assert_eq!(s.project.format().name, "Wide");
        assert_eq!(s.project.format().width, 2560);
        assert!(s.call("add_format", &json!({ "name": "wide", "width": 100, "height": 100 })).is_err());
        assert!(s.call("add_format", &json!({ "name": "Tiny", "width": 2, "height": 2 })).is_err());
        s.call("set_export_end", &json!({ "at": 4.0 })).unwrap();
        assert_eq!(s.project.timeline.export_end, Some(Time::from_secs(4.0)));
        s.call("set_export_end", &json!({ "clear": true })).unwrap();
        assert_eq!(s.project.timeline.export_end, None);
        s.call("rename_media", &json!({ "media_id": media, "name": "Gameplay" })).unwrap();
        assert_eq!(s.project.media(media).unwrap().name, "Gameplay");
        s.call("move_media_to_folder", &json!({ "media_ids": [media], "folder": "Games" })).unwrap();
        assert_eq!(s.project.media_folders.get(&media).map(String::as_str), Some("Games"));
        assert!(s.call("move_media_to_folder", &json!({ "media_ids": [55], "folder": "x" })).is_err());
        // Used media can't be removed; unused media can.
        assert!(s.call("remove_media", &json!({ "media_id": media })).is_err());
        s.project.add_media(retrocut_core::MediaItem {
            id: 0, path: "b.mp4".into(), name: "b.mp4".into(), duration: Time::from_secs(3.0), width: 4, height: 4, fps: 30.0,
            has_video: true, has_audio: false, vfr: false, still: false, codec: "h264".into(),
        });
        s.call("remove_media", &json!({ "unused": true })).unwrap();
        assert_eq!(s.project.media.len(), 1);
        assert!(s.call("remove_media", &json!({})).is_err());
        assert!(s.call("relink_media", &json!({ "media_id": media, "path": "Z:/nope/none.mp4" })).is_err());
    }

    #[test]
    fn tracks_titles_captions_and_export_presets_read_back() {
        let (mut s, media) = server();
        s.call("connect_clip", &json!({ "media_id": media, "at": 1.0, "duration": 2.0, "lane": -1 })).unwrap();
        s.call("set_track", &json!({ "track": "A2", "name": "Voice", "locked": true })).unwrap();
        let t = s.tracks_json();
        let a2 = t["rows"].as_array().unwrap().iter().find(|r| r["track"] == "A2").unwrap();
        assert_eq!((a2["name"].as_str(), a2["locked"].as_bool(), a2["clips"].as_u64()), (Some("Voice"), Some(true), Some(1)));
        s.call("add_title", &json!({ "text": "Hi", "at": 1.0 })).unwrap();
        let tid = s.project.timeline.titles[0].id;
        let v = s.more("get_title", &json!({ "title_id": tid })).unwrap();
        assert!(v[0]["text"].as_str().unwrap().contains("\"Hi\""));
        assert!(s.more("get_title", &json!({ "title_id": 999 })).is_err());
        let c = s.more("get_captions_style", &json!({})).unwrap();
        assert!(c[0]["text"].as_str().unwrap().contains("\"style\""));
        let e = s.more("list_export_presets", &json!({})).unwrap();
        assert!(e[0]["text"].as_str().unwrap().contains("YouTube 16:9"));
    }

    #[test]
    fn undo_needs_an_open_window() {
        let (mut s, _) = server();
        assert!(s.call("undo", &json!({})).is_err());
        assert!(s.call("undo_to", &json!({ "done": 0 })).is_err());
        assert!(s.call("undo_history", &json!({})).is_err());
    }
}
