//! Your own scripts: a name, one line on what it does, and a list of steps.
//! Each step is a built-in script (`{"script": "intro_fade"}`), another of
//! your scripts by name, or one of AntonCut's AI tool calls
//! (`{"tool": "set_mix", "args": {"duck_db": 18}}`, the same tools as
//! `AntonCut.exe --mcp`). That way ChatGPT or Claude can write one for you:
//! the Scripts tab copies instructions to paste into them.
//!
//! They are saved as small .json files in the scripts folder next to the
//! settings, so they can also be written or changed by hand.

use crate::backgrounds_ui;
use retrocut_core::scripts::{self, BUILT_IN};
use retrocut_core::{EditError, MediaId, Project};
use retrocut_media::background::Background;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserScript {
    pub name: String,
    #[serde(default)]
    pub about: String,
    pub steps: Vec<Value>,
}

/// Tools a script may not use: they open, save or render whole projects,
/// or touch things outside the open project.
const NOT_IN_SCRIPTS: &[&str] = &[
    "new_project",
    "open_project",
    "open_resolve_project",
    "list_resolve_projects",
    "save_project",
    "list_recent",
    "link_library_folder",
    "export",
    "export_subtitles",
    "render_frame",
    "quality_check",
    "transcribe",
    "stabilize_clip",
    "auto_frame",
    "match_tone",
    "relink_missing",
    "run_script",
    "save_script",
];

/// The folder your scripts live in.
pub fn folder() -> PathBuf {
    crate::settings::Settings::file().parent().map(|p| p.join("scripts")).unwrap_or_else(|| PathBuf::from("scripts"))
}

fn file_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
    format!("{}.json", clean.trim())
}

/// Every saved script, by name.
pub fn load_all() -> Vec<UserScript> {
    let Ok(entries) = std::fs::read_dir(folder()) else { return Vec::new() };
    let mut out: Vec<UserScript> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok())
        .collect();
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

/// Read a script from pasted text. An AI's reply often wraps it in a
/// ```json block or says something around it: only the {...} part is read.
pub fn parse(text: &str) -> Result<UserScript, String> {
    let (Some(a), Some(b)) = (text.find('{'), text.rfind('}')) else {
        return Err("No script found: paste the part that starts with { and ends with }.".into());
    };
    let s: UserScript = serde_json::from_str(&text[a..=b]).map_err(|e| format!("That isn't a script AntonCut can read: {e}"))?;
    if s.name.trim().is_empty() {
        return Err("The script needs a \"name\".".into());
    }
    if s.steps.is_empty() {
        return Err("The script has no \"steps\".".into());
    }
    if BUILT_IN.iter().any(|b| b.name.eq_ignore_ascii_case(s.name.trim()) || b.id == s.name.trim()) {
        return Err(format!("\"{}\" is the name of a built-in script: pick another name.", s.name.trim()));
    }
    for (i, step) in s.steps.iter().enumerate() {
        check_step(step).map_err(|e| format!("Step {}: {e}", i + 1))?;
    }
    Ok(s)
}

fn check_step(step: &Value) -> Result<(), String> {
    if let Some(tool) = step["tool"].as_str() {
        if NOT_IN_SCRIPTS.contains(&tool) {
            return Err(format!("{tool} can't be used in a script"));
        }
        if !crate::mcp::is_tool(tool) {
            return Err(format!("AntonCut has no tool called {tool}"));
        }
        return Ok(());
    }
    if step["script"].as_str().is_some() {
        return Ok(());
    }
    Err("each step needs \"script\" or \"tool\"".into())
}

/// Save a script (replacing one with the same name).
pub fn save(s: &UserScript) -> Result<PathBuf, String> {
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(file_name(&s.name));
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Move a script's file to the Recycle Bin's stand-in: a "deleted" folder
/// beside it, so nothing is lost for good.
pub fn remove(name: &str) -> Result<(), String> {
    let dir = folder();
    let from = dir.join(file_name(name));
    let bin = dir.join("deleted");
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    std::fs::rename(&from, bin.join(file_name(name))).map_err(|e| e.to_string())
}

/// What a step does, in a few words, for the script's card.
pub fn describe(step: &Value) -> String {
    if let Some(id) = step["script"].as_str() {
        return scripts::info(id).map_or_else(|| id.to_string(), |i| i.name.to_string());
    }
    let tool = step["tool"].as_str().unwrap_or("?").replace('_', " ");
    let args = step["args"].as_object().map(|o| o.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    if args.is_empty() { tool } else { format!("{tool}: {args}") }
}

/// A black background media item in the project (added once).
fn black(project: &mut Project) -> MediaId {
    let f = project.format();
    let fps = f.fps_num.max(1) as f64 / f.fps_den.max(1) as f64;
    project.add_media(backgrounds_ui::media_item(Background::Color([0, 0, 0]), (f.width, f.height), fps))
}

/// Run a script (built-in id or one of yours, by name) on a project.
/// Returns a line per step. On an error the project may be half done:
/// the caller keeps a copy to put back.
pub fn run(project: &mut Project, name: &str) -> Result<Vec<String>, String> {
    run_on(project, name, &Picked::default())
}

/// What is picked when a script runs: selected clips and titles, and the
/// playhead. Scripts like Impact entrance work on these.
#[derive(Default)]
pub struct Picked {
    pub selected: Vec<u64>,
    pub playhead: retrocut_core::Time,
}

/// [`run`], with what is picked in the window.
pub fn run_on(project: &mut Project, name: &str, picked: &Picked) -> Result<Vec<String>, String> {
    run_step(project, &serde_json::json!({ "script": name }), 0, picked)
}

fn quantize(project: &mut Project, picked: &Picked) -> Result<String, String> {
    use retrocut_core::Time;

    let format = project.format();
    let num = i64::from(format.fps_num.max(1));
    let den = i64::from(format.fps_den.max(1));
    let ticks = i128::from(Time::PER_SEC) * i128::from(den);
    let nearest = |t: Time| {
        let frame = (i128::from(t.0.max(0)) * i128::from(num) + ticks / 2) / ticks;
        Time((frame * ticks / i128::from(num)) as i64)
    };
    let target = nearest(picked.playhead);
    let frame_ticks = Time::from_frames(1, num, den).0.max(1);
    let edge = |id, t: Time| {
        if picked.selected.is_empty() {
            if (t.0 - target.0).abs() <= frame_ticks { target } else { t }
        } else if picked.selected.contains(&id) {
            nearest(t)
        } else {
            t
        }
    };
    let mut timeline = project.timeline.clone();
    let original = &project.timeline;
    let mut changed = 0;
    for clip in original.connected.iter().filter(|c| !c.linked && c.lane > 0) {
        let Some(media) = project.media(clip.media).filter(|m| m.has_video) else { continue };
        let Some(start) = original.connected_start(clip) else { continue };
        let end = start + clip.duration;
        let (new_start, new_end) = (edge(clip.id, start), edge(clip.id, end));
        if (new_start, new_end) == (start, end) || new_end <= new_start { continue }
        let length = new_end - new_start;
        let max = if media.still || retrocut_media::background::is_generated(&media.path) {
            Time::from_secs(86400.0)
        } else {
            media.duration
        };
        if clip.source_in + length > max { continue }
        timeline.move_connected(clip.id, new_start, None).map_err(|e| e.to_string())?;
        timeline.trim_connected_end(clip.id, length - clip.duration, max).map_err(|e| e.to_string())?;
        changed += 1;
    }
    for title in &original.titles {
        let Some(start) = original.title_start(title) else { continue };
        let end = start + title.duration;
        let (new_start, new_end) = (edge(title.id, start), edge(title.id, end));
        if (new_start, new_end) == (start, end) || new_end <= new_start { continue }
        timeline.move_title(title.id, new_start).map_err(|e| e.to_string())?;
        timeline.update_title(title.id, |t| t.duration = new_end - new_start).map_err(|e| e.to_string())?;
        changed += 1;
    }
    project.timeline = timeline;
    Ok(format!("Quantize: aligned {changed} overlay(s) or title(s)"))
}

fn run_step(project: &mut Project, step: &Value, depth: usize, picked: &Picked) -> Result<Vec<String>, String> {
    if depth > 8 {
        return Err("Scripts call each other too deeply (a script that runs itself?).".into());
    }
    if let Some(tool) = step["tool"].as_str() {
        check_step(step)?;
        let args = step.get("args").cloned().unwrap_or_else(|| serde_json::json!({}));
        return crate::mcp::run_tool_on(project, tool, &args).map(|s| vec![s]);
    }
    let Some(name) = step["script"].as_str() else { return Err("each step needs \"script\" or \"tool\"".into()) };
    if let Some(info) = scripts::info(name).or_else(|| BUILT_IN.iter().find(|b| b.name.eq_ignore_ascii_case(name))) {
        if info.id == "quantize" {
            return quantize(project, picked).map(|message| vec![message]);
        }
        if info.id == "intro_fade" && project.timeline.has_intro_fade() {
            return Err("Intro fade is already on. Ctrl+Z it first to run it again.".into());
        }
        if info.id == "short_loop" && project.timeline.has_short_loop() {
            return Err("The loop is already on the end.".into());
        }
        let bg = if info.id == "intro_fade" && !project.timeline.clips.is_empty() { black(project) } else { 0 };
        let picture: std::collections::HashSet<MediaId> = project.media.iter().filter(|m| m.has_video).map(|m| m.id).collect();
        return match project.timeline.run_script_on(info.id, bg, |m| picture.contains(&m), &picked.selected, picked.playhead) {
            Ok(s) => Ok(vec![s]),
            Err(EditError::NothingThere) => Err(format!("{}: {}", info.name, info.needs)),
            Err(e) => Err(format!("{}: {e}", info.name)),
        };
    }
    let Some(mine) = load_all().into_iter().find(|s| s.name.eq_ignore_ascii_case(name)) else {
        return Err(format!("No script called \"{name}\"."));
    };
    let mut out = Vec::new();
    for (i, s) in mine.steps.iter().enumerate() {
        let lines = run_step(project, s, depth + 1, picked).map_err(|e| format!("{} step {}: {e}", mine.name, i + 1))?;
        out.extend(lines);
    }
    Ok(out)
}

/// Instructions to paste into ChatGPT or Claude so it can write a script.
pub fn ai_instructions() -> String {
    let mut s = String::from(
        "You are writing a script for AntonCut, a video editor. A script is a saved one-click routine: \
a name, one line on what it does, and steps that run in order on whatever project is open.\n\n\
Reply with ONLY this JSON (no other text):\n\
{\n  \"name\": \"Short name\",\n  \"about\": \"One plain sentence on what it does.\",\n  \"steps\": [\n    {\"script\": \"intro_fade\"},\n    {\"tool\": \"set_mix\", \"args\": {\"duck_db\": 18}}\n  ]\n}\n\n\
A step is either {\"script\": \"<id>\"} to run a built-in script, or {\"tool\": \"<tool>\", \"args\": {...}} to run one AntonCut tool.\n\
A script runs on any project, so avoid steps that need a clip_id, title_id or media_id: they differ in every project. \
Prefer built-in scripts and tools that work on the whole video or at a time in seconds.\n\n\
Built-in scripts:\n",
    );
    for b in BUILT_IN {
        s.push_str(&format!("- {}: {} {}\n", b.id, b.name, b.about));
    }
    s.push_str("\nTools (arguments as name:type, ? = optional):\n");
    s.push_str(&crate::mcp::tool_list(NOT_IN_SCRIPTS));
    s.push_str("\nWhat I want the script to do: ");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_script_pasted_from_an_ai_reply() {
        let reply = "Here you go:\n```json\n{\"name\": \"Shorts start\", \"about\": \"x\", \"steps\": [{\"script\": \"intro_fade\"}, {\"tool\": \"set_mix\", \"args\": {\"duck_db\": 18}}]}\n```\nEnjoy!";
        let s = parse(reply).unwrap();
        assert_eq!(s.name, "Shorts start");
        assert_eq!(s.steps.len(), 2);
        assert_eq!(describe(&s.steps[0]), "Intro fade");
        assert_eq!(describe(&s.steps[1]), "set mix: duck_db 18");
    }

    #[test]
    fn refuses_what_it_cannot_run() {
        assert!(parse("hello").is_err());
        assert!(parse("{\"name\": \"x\", \"steps\": []}").is_err());
        assert!(parse("{\"name\": \"x\", \"steps\": [{\"tool\": \"export\"}]}").is_err());
        assert!(parse("{\"name\": \"x\", \"steps\": [{\"tool\": \"make_coffee\"}]}").is_err());
        assert!(parse("{\"name\": \"Intro fade\", \"steps\": [{\"script\": \"intro_fade\"}]}").is_err());
    }

    #[test]
    fn runs_a_built_in_and_a_tool_on_a_project() {
        let mut p = Project::default();
        let voice = p.add_media(retrocut_core::MediaItem { id: 0, path: "C:/v.wav".into(), name: "v.wav".into(), duration: retrocut_core::Time::from_secs(60.0), width: 0, height: 0, fps: 0.0, has_video: false, has_audio: true, vfr: false, still: false, codec: "pcm".into() });
        p.timeline.append(voice, "v.wav", retrocut_core::Time::ZERO, retrocut_core::Time::from_secs(10.0), retrocut_core::Time::from_secs(60.0)).unwrap();
        let lines = run(&mut p, "intro_fade").unwrap();
        assert!(lines[0].starts_with("Intro fade"));
        assert!(p.timeline.has_intro_fade());
        assert!(run(&mut p, "intro_fade").is_err());
        run_step(&mut p, &serde_json::json!({"tool": "set_mix", "args": {"duck_db": 18}}), 0, &Picked::default()).unwrap();
        assert_eq!(p.timeline.mix.duck_db, 18.0);
    }

    #[test]
    fn instructions_list_scripts_and_tools() {
        let s = ai_instructions();
        assert!(s.contains("intro_fade") && s.contains("set_mix"));
        // Read-only export_chapters is allowed; only the exact forbidden tool must be absent.
        for tool in NOT_IN_SCRIPTS { assert!(!s.contains(&format!("- {tool}:")), "forbidden tool {tool} was advertised"); }
    }
}
