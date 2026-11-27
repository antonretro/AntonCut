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
        let mut ms = Vec::new();
        for i in 0..60 {
            w.hover(Pos2::new(300.0 + i as f32 * 15.0, 820.0));
            let t = Instant::now();
            w.frame();
            ms.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!("{label:<28} median {:>6.1} ms   worst {:>6.1} ms", ms[ms.len() / 2], ms[ms.len() - 1]);
    }

    #[test]
    #[ignore]
    fn perf_probe() {
        let Ok(path) = std::env::var("ANTONCUT_PROBE") else { return };
        let mut w = Windowless::new(1920.0, 1040.0);
        w.app.open(path.into());
        w.frames(30);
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
        w.app.page = crate::Page::Home;
        run(&mut w, "Home page (no timeline)");
    }
}
