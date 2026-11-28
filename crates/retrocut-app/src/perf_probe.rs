//! Timing probe for a big project: `ANTONCUT_PROBE=<file.acproj> cargo test
//! -p retrocut-app --profile quick perf_probe -- --ignored --nocapture`.
//! Loads the project with no window, moves the pointer across the timeline
//! and prints how long frames take.

#[cfg(test)]
mod tests {
    use crate::windowless::Windowless;
    use eframe::egui::Pos2;
    use std::time::Instant;

    fn run(w: &mut Windowless, label: &str) {
        crate::perf::reset();
        let mut ms = Vec::new();
        for i in 0..60 {
            w.hover(Pos2::new(300.0 + i as f32 * 15.0, 820.0));
            let t = Instant::now();
            crate::perf::frame_begin();
            w.frame();
            crate::perf::frame_end(0.0);
            ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let parts: Vec<String> = crate::perf::worst_parts().iter().take(5).map(|(n, ms)| format!("{n} {ms:.1}")).collect();
        ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!("{label:<28} median {:>6.1} ms   worst {:>6.1} ms", ms[ms.len() / 2], ms[ms.len() - 1]);
        println!("    worst frame: {}", parts.join(", "));
    }

    #[test]
    #[ignore]
    fn paused_scroll_stays_put() {
        let Ok(path) = std::env::var("ANTONCUT_PROBE") else { return };
        let mut w = Windowless::new(1920.0, 1040.0);
        w.app.open(path.into());
        w.frames(20);
        w.app.px_per_sec = 120.0;
        w.frames(3);
        println!("start scroll_x {:.0}, playhead {:.2}", w.app.tracks.scroll_x, w.app.playhead.secs());
        // Scroll away from the playhead with the wheel over the timeline, slowly.
        for _ in 0..40 {
            w.app.s.scroll_to = Some(w.app.tracks.scroll_x + 15.0);
            w.hover(Pos2::new(900.0, 820.0));
            w.frame();
        }
        let after = w.app.tracks.scroll_x;
        w.frames(30);
        println!("after scrolling {:.0}, 30 frames later {:.0}, playhead {:.2}", after, w.app.tracks.scroll_x, w.app.playhead.secs());
    }

    #[test]
    #[ignore]
    fn perf_probe() {
        let Ok(path) = std::env::var("ANTONCUT_PROBE") else { return };
        let mut w = Windowless::new(1920.0, 1040.0);
        w.app.open(path.into());
        w.frames(30);
        for _ in 0..4 {
            let t = Instant::now();
            let plan = retrocut_playback::plan(&w.app.project);
            println!("plan build {:>6.1} ms ({} video segs, {} audio)", t.elapsed().as_secs_f64() * 1000.0, plan.video.len(), plan.audio.len());
        }
        run(&mut w, "Edit page, Select tool");
        w.app.tool = crate::edit_tools::EditTool::Blade;
        run(&mut w, "Edit page, Blade");
        w.app.tool = Default::default();
        // A voice clip selected, as when editing the voice.
        let voice = w.app.project.timeline.connected.iter().find(|c| c.lane < 0).map(|c| c.id);
        w.app.selected = voice;
        run(&mut w, "Voice clip selected");
        // Dragging along the timeline: 24 pointer steps and 4 settling frames.
        let t = Instant::now();
        w.drag(Pos2::new(400.0, 840.0), Pos2::new(1200.0, 840.0));
        println!("{:<28} average {:>5.1} ms a frame", "Dragging", t.elapsed().as_secs_f64() * 1000.0 / 28.0);
        // Clicking clip after clip, as when picking clips to trim.
        crate::perf::reset();
        let mut ms = Vec::new();
        let spots = w.timeline();
        let tl = &w.app.project.timeline;
        let points: Vec<Pos2> = tl
            .connected
            .iter()
            .filter_map(|c| {
                let mid = tl.connected_start(c)?.secs() + c.duration.secs() * 0.5;
                spots.as_ref()?.at(crate::tracks::Track::Connected(c.lane), mid)
            })
            .filter(|p| p.x > 200.0 && p.x < 1500.0 && p.y > 600.0 && p.y < 1000.0)
            .take(30)
            .collect();
        for at in points {
            let t = Instant::now();
            crate::perf::frame_begin();
            w.click(at);
            crate::perf::frame_end(0.0);
            ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        if !ms.is_empty() {
            ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
            println!("{:<28} median {:>6.1} ms   worst {:>6.1} ms  ({} clicks)", "Clicking clips", ms[ms.len() / 2], ms[ms.len() - 1], ms.len());
            let parts: Vec<String> = crate::perf::worst_parts().iter().take(6).map(|(n, ms)| format!("{n} {ms:.1}")).collect();
            println!("    worst frame: {}", parts.join(", "));
        }
        w.app.page = crate::Page::Home;
        run(&mut w, "Home page (no timeline)");
    }
}
