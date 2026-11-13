//! Project and timeline interchange: FCPXML 1.10, OpenTimelineIO (.otio),
//! and CMX 3600 EDL (.edl) import & export.

use crate::Probe;
use flate2::read::GzDecoder;
use retrocut_core::{MediaId, MediaItem, Project, Time};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn xml_unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn fcp_time(t: Time, fps_num: u32, fps_den: u32) -> String {
    let frames = (t.secs() * fps_num as f64 / fps_den.max(1) as f64).round() as i64;
    format!("{}/{fps_num}s", frames * fps_den as i64)
}

fn parse_fcp_time(s: &str) -> Time {
    let s = s.trim().trim_end_matches('s');
    if let Some((a, b)) = s.split_once('/') {
        let num: f64 = a.parse().unwrap_or(0.0);
        let den: f64 = b.parse().unwrap_or(1.0);
        if den > 0.0 {
            return Time::from_secs(num / den);
        }
    }
    Time::from_secs(s.parse::<f64>().unwrap_or(0.0))
}

/// Export `project` to Final Cut Pro XML 1.10 (`.fcpxml`), compatible with
/// DaVinci Resolve `ImportTimelineFromFile`.
pub fn export_fcpxml(project: &Project) -> String {
    let fmt = project.format();
    let fps_num = fmt.fps_num.max(1);
    let fps_den = fmt.fps_den.max(1);
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<!DOCTYPE fcpxml>\n");
    out.push_str("<fcpxml version=\"1.10\">\n");
    out.push_str("  <resources>\n");
    out.push_str(&format!(
        "    <format id=\"r1\" name=\"FFVideoFormat{}p{}\" frameDuration=\"{fps_den}/{fps_num}s\" width=\"{}\" height=\"{}\"/>\n",
        fmt.height,
        (fps_num as f64 / fps_den as f64).round() as u32,
        fmt.width,
        fmt.height
    ));
    let mut asset_ids = HashMap::new();
    for (idx, m) in project.media.iter().enumerate() {
        let rid = format!("r{}", idx + 2);
        asset_ids.insert(m.id, rid.clone());
        let uri = format!("file:///{}", m.path.to_string_lossy().replace('\\', "/"));
        out.push_str(&format!(
            "    <asset id=\"{rid}\" name=\"{}\" src=\"{}\" start=\"0s\" duration=\"{}\" hasVideo=\"{}\" hasAudio=\"{}\"/>\n",
            xml_escape(&m.name),
            xml_escape(&uri),
            fcp_time(m.duration, fps_num, fps_den),
            if m.has_video { 1 } else { 0 },
            if m.has_audio { 1 } else { 0 }
        ));
    }
    out.push_str("  </resources>\n");
    out.push_str("  <library>\n");
    out.push_str(&format!("    <event name=\"{}\">\n", xml_escape(&project.name)));
    out.push_str(&format!("      <project name=\"{}\">\n", xml_escape(&project.name)));
    out.push_str(&format!(
        "        <sequence format=\"r1\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"NDF\">\n",
        fcp_time(project.timeline.duration(), fps_num, fps_den)
    ));
    out.push_str("          <spine>\n");
    for span in project.timeline.spans() {
        let clip = &project.timeline.clips[span.index];
        let rid = asset_ids.get(&clip.media).map(String::as_str).unwrap_or("r2");
        let attached: Vec<_> = project.timeline.connected.iter().filter(|c| c.anchor == clip.id).collect();
        let markers_here: Vec<_> = project
            .timeline
            .markers
            .iter()
            .filter(|m| m.at >= span.start && m.at < span.end)
            .collect();
        let has_children = !attached.is_empty() || !markers_here.is_empty();
        out.push_str(&format!(
            "            <asset-clip ref=\"{rid}\" name=\"{}\" offset=\"{}\" start=\"{}\" duration=\"{}\"{}>\n",
            xml_escape(&clip.name),
            fcp_time(span.start, fps_num, fps_den),
            fcp_time(clip.source_in, fps_num, fps_den),
            fcp_time(clip.duration, fps_num, fps_den),
            if has_children { "" } else { "/" }
        ));
        if has_children {
            for con in attached {
                let crid = asset_ids.get(&con.media).map(String::as_str).unwrap_or("r2");
                out.push_str(&format!(
                    "              <asset-clip ref=\"{crid}\" lane=\"{}\" name=\"{}\" offset=\"{}\" start=\"{}\" duration=\"{}\"/>\n",
                    con.lane,
                    xml_escape(&con.name),
                    fcp_time(clip.source_in + con.offset, fps_num, fps_den),
                    fcp_time(con.source_in, fps_num, fps_den),
                    fcp_time(con.duration, fps_num, fps_den)
                ));
            }
            for mk in markers_here {
                out.push_str(&format!(
                    "              <marker start=\"{}\" duration=\"1/{fps_num}s\" value=\"{}\"/>\n",
                    fcp_time(clip.source_in + (mk.at - span.start), fps_num, fps_den),
                    xml_escape(&mk.name)
                ));
            }
            out.push_str("            </asset-clip>\n");
        }
        if let Some(tr) = project.timeline.transitions.iter().find(|t| t.after == clip.id) {
            out.push_str(&format!(
                "            <transition name=\"{}\" offset=\"{}\" duration=\"{}\"/>\n",
                xml_escape(&tr.kind),
                fcp_time(span.end - Time::from_secs(tr.duration.secs() * 0.5), fps_num, fps_den),
                fcp_time(tr.duration, fps_num, fps_den)
            ));
        }
    }
    out.push_str("          </spine>\n");
    out.push_str("        </sequence>\n");
    out.push_str("      </project>\n");
    out.push_str("    </event>\n");
    out.push_str("  </library>\n");
    out.push_str("</fcpxml>\n");
    out
}

fn attr<'a>(tag: &'a str, key: &str) -> Option<String> {
    let pat = format!("{key}=\"");
    let start = tag.find(&pat)? + pat.len();
    let end = tag[start..].find('"')? + start;
    Some(xml_unescape(&tag[start..end]))
}

fn placeholder_media(path: PathBuf, name: String, duration: Time) -> MediaItem {
    MediaItem {
        id: 0,
        path,
        name,
        duration: duration.max(Time::from_secs(10.0)),
        width: 1920,
        height: 1080,
        fps: 60.0,
        has_video: true,
        has_audio: true,
        vfr: false,
        still: false,
        codec: "unknown".into(),
    }
}

/// Import an FCPXML 1.8–1.10 string into an AntonCut [`Project`].
pub fn import_fcpxml(xml: &str, probe: Probe) -> Result<Project, String> {
    let mut project = Project::default();
    let mut assets: HashMap<String, (PathBuf, String, Time)> = HashMap::new();
    let mut media_ids: HashMap<String, MediaId> = HashMap::new();
    let mut pending_transitions: Vec<(retrocut_core::ClipId, String, Time)> = Vec::new();

    for raw in xml.split('<') {
        let tag = raw.trim();
        if tag.starts_with("project ") {
            if let Some(n) = attr(tag, "name") {
                project.name = n;
            }
        } else if tag.starts_with("asset ") {
            if let Some(id) = attr(tag, "id") {
                let name = attr(tag, "name").unwrap_or_else(|| id.clone());
                let src = attr(tag, "src").unwrap_or_default();
                let path_str = src.strip_prefix("file:///").or_else(|| src.strip_prefix("file://")).unwrap_or(&src);
                let path = PathBuf::from(path_str);
                let dur = attr(tag, "duration").map(|d| parse_fcp_time(&d)).unwrap_or(Time::from_secs(60.0));
                assets.insert(id, (path, name, dur));
            }
        } else if tag.starts_with("asset-clip ") && attr(tag, "lane").is_none() {
            let rid = attr(tag, "ref").unwrap_or_default();
            let start = attr(tag, "start").map(|s| parse_fcp_time(&s)).unwrap_or(Time::ZERO);
            let dur = attr(tag, "duration").map(|d| parse_fcp_time(&d)).unwrap_or(Time::from_secs(1.0));
            let clip_name = attr(tag, "name");
            let (path, asset_name, asset_dur) = assets
                .get(&rid)
                .cloned()
                .unwrap_or_else(|| (PathBuf::from(format!("{rid}.mp4")), rid.clone(), start + dur));
            let mid = *media_ids.entry(rid).or_insert_with(|| {
                let item = probe(&path).unwrap_or_else(|| placeholder_media(path.clone(), asset_name.clone(), asset_dur));
                project.add_media(item)
            });
            let media_dur = project.media(mid).map(|m| m.duration).unwrap_or(start + dur).max(start + dur);
            let _ = project.timeline.append(mid, &clip_name.unwrap_or(asset_name), start, dur.max(Time::from_secs(0.05)), media_dur);
        } else if tag.starts_with("transition ") {
            if let Some(last) = project.timeline.clips.last().map(|c| c.id) {
                let kind = attr(tag, "name").unwrap_or_else(|| "fade".into());
                let dur = attr(tag, "duration").map(|d| parse_fcp_time(&d)).unwrap_or(Time::from_secs(0.5));
                pending_transitions.push((last, kind, dur));
            }
        }
    }
    for (clip_id, kind, dur) in pending_transitions {
        let _ = project.timeline.set_transition(clip_id, &kind, dur);
    }
    if project.timeline.clips.is_empty() {
        return Err("No timeline clips found in FCPXML".into());
    }
    Ok(project)
}

/// Export `project` to OpenTimelineIO JSON (`.otio`).
pub fn export_otio(project: &Project) -> String {
    let fmt = project.format();
    let rate = fmt.fps_num as f64 / fmt.fps_den.max(1) as f64;
    let rt = |t: Time| json!({ "OTIO_SCHEMA": "RationalTime.1", "rate": rate, "value": (t.secs() * rate).round() });
    let tr = |s: Time, d: Time| json!({ "OTIO_SCHEMA": "TimeRange.1", "start_time": rt(s), "duration": rt(d) });

    let mut video_children = Vec::new();
    for span in project.timeline.spans() {
        let c = &project.timeline.clips[span.index];
        let url = project
            .media(c.media)
            .map(|m| m.path.to_string_lossy().into_owned())
            .unwrap_or_default();
        video_children.push(json!({
            "OTIO_SCHEMA": "Clip.2",
            "name": c.name,
            "source_range": tr(c.source_in, c.duration),
            "media_reference": {
                "OTIO_SCHEMA": "ExternalReference.1",
                "target_url": url,
                "available_range": tr(Time::ZERO, c.media_duration)
            }
        }));
        if let Some(trans) = project.timeline.transitions.iter().find(|t| t.after == c.id) {
            let half = Time::from_secs(trans.duration.secs() * 0.5);
            video_children.push(json!({
                "OTIO_SCHEMA": "Transition.1",
                "name": trans.kind,
                "transition_type": "SMPTE_Dissolve",
                "in_offset": rt(half),
                "out_offset": rt(half)
            }));
        }
    }

    let markers: Vec<Value> = project
        .timeline
        .markers
        .iter()
        .map(|m| {
            json!({
                "OTIO_SCHEMA": "Marker.2",
                "name": m.name,
                "marked_range": tr(m.at, Time::from_secs(1.0 / rate))
            })
        })
        .collect();

    let doc = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "name": project.name,
        "tracks": {
            "OTIO_SCHEMA": "Stack.1",
            "name": "tracks",
            "children": [{
                "OTIO_SCHEMA": "Track.1",
                "name": "V1",
                "kind": "Video",
                "children": video_children,
                "markers": markers
            }]
        }
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

fn otio_time(v: &Value) -> Time {
    let val = v["value"].as_f64().unwrap_or(0.0);
    let rate = v["rate"].as_f64().unwrap_or(60.0).max(1.0);
    Time::from_secs(val / rate)
}

/// Import an OpenTimelineIO `.otio` JSON string into an AntonCut [`Project`].
pub fn import_otio(json_str: &str, probe: Probe) -> Result<Project, String> {
    let v: Value = serde_json::from_str(json_str).map_err(|e| format!("Invalid OTIO JSON: {e}"))?;
    let mut project = Project::default();
    if let Some(name) = v["name"].as_str() {
        project.name = name.to_string();
    }
    let mut media_by_path: HashMap<PathBuf, MediaId> = HashMap::new();
    let tracks = v["tracks"]["children"].as_array().ok_or("OTIO has no tracks")?;
    for track in tracks {
        if track["kind"].as_str() == Some("Audio") && !project.timeline.clips.is_empty() {
            continue;
        }
        let Some(children) = track["children"].as_array() else { continue };
        for item in children {
            let schema = item["OTIO_SCHEMA"].as_str().unwrap_or("");
            if schema.starts_with("Clip.") {
                let name = item["name"].as_str().unwrap_or("Clip").to_string();
                let url = item["media_reference"]["target_url"].as_str().unwrap_or(&name);
                let path = PathBuf::from(url.strip_prefix("file:///").unwrap_or(url));
                let start = otio_time(&item["source_range"]["start_time"]);
                let dur = otio_time(&item["source_range"]["duration"]);
                let avail = otio_time(&item["media_reference"]["available_range"]["duration"]);
                let mid = *media_by_path.entry(path.clone()).or_insert_with(|| {
                    let m = probe(&path).unwrap_or_else(|| placeholder_media(path.clone(), name.clone(), avail.max(start + dur)));
                    project.add_media(m)
                });
                let md = project.media(mid).map(|m| m.duration).unwrap_or(start + dur).max(start + dur);
                let _ = project.timeline.append(mid, &name, start, dur.max(Time::from_secs(0.05)), md);
            } else if schema.starts_with("Transition.") {
                if let Some(last) = project.timeline.clips.last().map(|c| c.id) {
                    let kind = item["name"].as_str().unwrap_or("fade");
                    let dur = otio_time(&item["in_offset"]) + otio_time(&item["out_offset"]);
                    let _ = project.timeline.set_transition(last, kind, dur.max(Time::from_secs(0.2)));
                }
            }
        }
        if let Some(mks) = track["markers"].as_array() {
            for mk in mks {
                let name = mk["name"].as_str().unwrap_or("Marker");
                let at = otio_time(&mk["marked_range"]["start_time"]);
                project.timeline.add_marker(at, name, 0);
            }
        }
    }
    if project.timeline.clips.is_empty() {
        return Err("No clips found in OTIO".into());
    }
    Ok(project)
}

fn tc_edl(t: Time, fps: f64) -> String {
    let total_frames = (t.secs().max(0.0) * fps).round() as u64;
    let f_rate = fps.round().max(1.0) as u64;
    let ff = total_frames % f_rate;
    let total_secs = total_frames / f_rate;
    let ss = total_secs % 60;
    let mm = (total_secs / 60) % 60;
    let hh = total_secs / 3600;
    format!("{hh:02}:{mm:02}:{ss:02}:{ff:02}")
}

fn parse_tc_edl(s: &str, fps: f64) -> Time {
    let parts: Vec<u64> = s.trim().split(':').filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 4 {
        return Time::ZERO;
    }
    let secs = parts[0] * 3600 + parts[1] * 60 + parts[2];
    Time::from_secs(secs as f64 + parts[3] as f64 / fps.max(1.0))
}

/// Export `project` storyline to CMX 3600 EDL (`.edl`).
pub fn export_edl(project: &Project) -> String {
    let fmt = project.format();
    let fps = fmt.fps_num as f64 / fmt.fps_den.max(1) as f64;
    let mut out = format!("TITLE: {}\nFCM: NON-DROP FRAME\n\n", project.name);
    for (idx, span) in project.timeline.spans().iter().enumerate() {
        let c = &project.timeline.clips[span.index];
        out.push_str(&format!(
            "{:03}  AX       V     C        {} {} {} {}\n",
            idx + 1,
            tc_edl(c.source_in, fps),
            tc_edl(c.source_out(), fps),
            tc_edl(span.start, fps),
            tc_edl(span.end, fps)
        ));
        out.push_str(&format!("* FROM CLIP NAME: {}\n\n", c.name));
    }
    out
}

/// Import a CMX 3600 EDL (`.edl`) string into an AntonCut [`Project`].
pub fn import_edl(edl: &str, fps: f64, probe: Probe) -> Result<Project, String> {
    let mut project = Project::default();
    let mut media_by_name: HashMap<String, MediaId> = HashMap::new();
    let mut events: Vec<(Time, Time, String)> = Vec::new();
    for line in edl.lines() {
        let line = line.trim();
        if let Some(title) = line.strip_prefix("TITLE:") {
            project.name = title.trim().to_string();
        } else if let Some(name) = line.strip_prefix("* FROM CLIP NAME:") {
            if let Some(last) = events.last_mut() {
                last.2 = name.trim().to_string();
            }
        } else if line.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            let tcs: Vec<&str> = line.split_whitespace().filter(|w| w.len() == 11 && w.matches(':').count() == 3).collect();
            if tcs.len() >= 2 {
                let s_in = parse_tc_edl(tcs[0], fps);
                let s_out = parse_tc_edl(tcs[1], fps);
                if s_out > s_in {
                    events.push((s_in, s_out - s_in, format!("Clip {}", events.len() + 1)));
                }
            }
        }
    }
    for (s_in, dur, name) in events {
        let mid = *media_by_name.entry(name.clone()).or_insert_with(|| {
            let p = PathBuf::from(&name);
            let m = probe(&p).unwrap_or_else(|| placeholder_media(p, name.clone(), s_in + dur));
            project.add_media(m)
        });
        let md = project.media(mid).map(|m| m.duration).unwrap_or(s_in + dur).max(s_in + dur);
        let _ = project.timeline.append(mid, &name, s_in, dur, md);
    }
    if project.timeline.clips.is_empty() {
        return Err("No events found in EDL".into());
    }
    Ok(project)
}

fn xml_tag_text<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let a = block.find(&open)? + open.len();
    let b = block[a..].find(&close)? + a;
    Some(block[a..b].trim())
}

/// Import a Final Cut Pro 7 / Premiere Pro `<xmeml>` XML timeline.
pub fn import_xmeml(xml: &str, probe: Probe) -> Result<Project, String> {
    let mut project = Project::default();
    let mut fps = 60.0f64;
    if let Some(tb) = xml_tag_text(xml, "timebase").and_then(|s| s.parse::<f64>().ok()) {
        if tb > 0.0 {
            fps = tb;
        }
    }
    if let Some(name) = xml_tag_text(xml, "name") {
        project.name = xml_unescape(name);
    }
    let mut media_by_path: HashMap<PathBuf, MediaId> = HashMap::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<clipitem") {
        rest = &rest[pos..];
        let Some(end) = rest.find("</clipitem>") else { break };
        let block = &rest[..end];
        rest = &rest[end + 11..];

        let name = xml_tag_text(block, "name").map(xml_unescape).unwrap_or_else(|| "Clip".into());
        let in_f: f64 = xml_tag_text(block, "in").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let out_f: f64 = xml_tag_text(block, "out").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let start_f: f64 = xml_tag_text(block, "start").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let end_f: f64 = xml_tag_text(block, "end").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let dur_f = if out_f > in_f { out_f - in_f } else { (end_f - start_f).max(1.0) };
        let s_in = Time::from_secs((in_f / fps).max(0.0));
        let dur = Time::from_secs((dur_f / fps).max(0.05));

        let url = xml_tag_text(block, "pathurl").map(xml_unescape).unwrap_or_else(|| name.clone());
        let path_str = url
            .strip_prefix("file://localhost/")
            .or_else(|| url.strip_prefix("file:///"))
            .unwrap_or(&url);
        let path = PathBuf::from(path_str);
        let mid = *media_by_path.entry(path.clone()).or_insert_with(|| {
            let m = probe(&path).unwrap_or_else(|| placeholder_media(path.clone(), name.clone(), s_in + dur));
            project.add_media(m)
        });
        let md = project.media(mid).map(|m| m.duration).unwrap_or(s_in + dur).max(s_in + dur);
        let _ = project.timeline.append(mid, &name, s_in, dur, md);
    }
    if project.timeline.clips.is_empty() {
        return Err("No clipitem entries found in XMEML".into());
    }
    Ok(project)
}

/// Import an Adobe Premiere Pro `.prproj` file (gzip-compressed XML or plain XML).
pub fn import_premiere_prproj(bytes: &[u8], probe: Probe) -> Result<Project, String> {
    const TICKS_PER_SEC: f64 = 254_016_000_000.0;
    let xml = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut gz = GzDecoder::new(bytes);
        let mut s = String::new();
        gz.read_to_string(&mut s).map_err(|e| format!("Could not decompress .prproj: {e}"))?;
        s
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };

    let mut project = Project::default();
    let mut media_paths: Vec<(PathBuf, String)> = Vec::new();
    let mut rest = xml.as_str();
    while let Some(pos) = rest.find("<Media ") {
        rest = &rest[pos..];
        let Some(end) = rest.find("</Media>") else { break };
        let block = &rest[..end];
        rest = &rest[end + 8..];
        if let Some(fp) = xml_tag_text(block, "FilePath") {
            let p = PathBuf::from(xml_unescape(fp));
            let title = xml_tag_text(block, "Title").map(xml_unescape).unwrap_or_else(|| {
                p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Media".into())
            });
            media_paths.push((p, title));
        }
    }

    let mut media_ids: HashMap<PathBuf, MediaId> = HashMap::new();
    let mut clips_rest = xml.as_str();
    let mut idx = 0usize;
    while let Some(pos) = clips_rest.find("<VideoClipTrackItem") {
        clips_rest = &clips_rest[pos..];
        let Some(end) = clips_rest.find("</VideoClipTrackItem>") else { break };
        let block = &clips_rest[..end];
        clips_rest = &clips_rest[end + 21..];

        let start_t: f64 = xml_tag_text(block, "Start").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let end_t: f64 = xml_tag_text(block, "End").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        let in_t: f64 = xml_tag_text(block, "InPoint").and_then(|s| s.parse().ok()).unwrap_or(0.0);
        if end_t <= start_t {
            continue;
        }
        let s_in = Time::from_secs((in_t / TICKS_PER_SEC).max(0.0));
        let dur = Time::from_secs(((end_t - start_t) / TICKS_PER_SEC).max(0.05));
        let (path, title) = media_paths
            .get(idx)
            .cloned()
            .unwrap_or_else(|| (PathBuf::from(format!("premiere_clip_{idx}.mp4")), format!("Clip {}", idx + 1)));
        idx += 1;
        let mid = *media_ids.entry(path.clone()).or_insert_with(|| {
            let m = probe(&path).unwrap_or_else(|| placeholder_media(path.clone(), title.clone(), s_in + dur));
            project.add_media(m)
        });
        let md = project.media(mid).map(|m| m.duration).unwrap_or(s_in + dur).max(s_in + dur);
        let _ = project.timeline.append(mid, &title, s_in, dur, md);
    }

    if project.timeline.clips.is_empty() {
        return Err("No VideoClipTrackItem entries found in .prproj".into());
    }
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_project() -> Project {
        let mut p = Project::default();
        p.name = "Switch Top 10".into();
        let m1 = p.add_media(placeholder_media(PathBuf::from("C:/clips/zelda.mp4"), "zelda.mp4".into(), Time::from_secs(30.0)));
        let m2 = p.add_media(placeholder_media(PathBuf::from("C:/clips/mario.mp4"), "mario.mp4".into(), Time::from_secs(30.0)));
        let c1 = p.timeline.append(m1, "zelda.mp4", Time::from_secs(2.0), Time::from_secs(5.0), Time::from_secs(30.0)).unwrap();
        p.timeline.append(m2, "mario.mp4", Time::from_secs(1.0), Time::from_secs(4.0), Time::from_secs(30.0)).unwrap();
        p.timeline.set_transition(c1, "fade", Time::from_secs(0.5)).unwrap();
        p.timeline.add_marker(Time::from_secs(0.0), "Intro", 0);
        p
    }

    #[test]
    fn fcpxml_otio_edl_round_trip() {
        let p = sample_project();
        let no_probe = |_: &Path| None;

        let xml = export_fcpxml(&p);
        let p_xml = import_fcpxml(&xml, &no_probe).unwrap();
        assert_eq!(p_xml.timeline.clips.len(), 2);
        assert_eq!(p_xml.timeline.transitions.len(), 1);

        let otio = export_otio(&p);
        let p_otio = import_otio(&otio, &no_probe).unwrap();
        assert_eq!(p_otio.timeline.clips.len(), 2);
        assert_eq!(p_otio.timeline.markers.len(), 1);

        let edl = export_edl(&p);
        let p_edl = import_edl(&edl, 60.0, &no_probe).unwrap();
        assert_eq!(p_edl.timeline.clips.len(), 2);
        assert_eq!(p_edl.timeline.clips[0].name, "zelda.mp4");

        let xmeml = r#"<xmeml version="5"><sequence><name>FCP7</name><rate><timebase>60</timebase></rate><media><video><track>
            <clipitem><name>zelda.mp4</name><start>0</start><end>120</end><in>60</in><out>180</out><file><pathurl>file:///C:/clips/zelda.mp4</pathurl></file></clipitem>
        </track></video></media></sequence></xmeml>"#;
        let p_xm = import_xmeml(xmeml, &no_probe).unwrap();
        assert_eq!(p_xm.timeline.clips.len(), 1);
        assert_eq!(p_xm.timeline.clips[0].duration, Time::from_secs(2.0));

        let pr_xml = r#"<PremiereData><Media><FilePath>C:/clips/zelda.mp4</FilePath><Title>zelda.mp4</Title></Media>
            <VideoClipTrackItem><Start>0</Start><End>508032000000</End><InPoint>0</InPoint></VideoClipTrackItem></PremiereData>"#;
        let p_pr = import_premiere_prproj(pr_xml.as_bytes(), &no_probe).unwrap();
        assert_eq!(p_pr.timeline.clips.len(), 1);
        assert_eq!(p_pr.timeline.clips[0].duration, Time::from_secs(2.0));
    }
}
