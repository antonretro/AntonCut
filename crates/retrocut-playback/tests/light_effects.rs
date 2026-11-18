//! The effects drawn with per-pixel expressions (Shine, 3D swing, Liquid
//! glass, Redrawn) must be filters ffmpeg accepts.

use retrocut_core::effects::{filter, Effect};

#[test]
fn expression_effects_run_in_ffmpeg() {
    for kind in ["shine", "swing3d", "liquid_glass", "redraw"] {
        let graph = filter(&[Effect::new(kind)], (160, 90), (30, 1), "t").expect("a filter");
        let out = retrocut_media::command("ffmpeg")
            .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", "testsrc2=s=160x90:d=1,format=rgba", "-vf", &graph, "-frames:v", "3", "-f", "null", "-"])
            .output()
            .expect("ffmpeg runs");
        assert!(out.status.success(), "{kind}: {}\n{graph}", String::from_utf8_lossy(&out.stderr));
    }
}
