//! AI packs (Preferences > AI packs): the small models AntonCut can use,
//! what each does, its size, where it comes from and its licence. A pack is
//! only downloaded when its Install button is clicked; everything runs on
//! this PC afterwards. Packs live in `<cache root>\models\<pack>`.

use crate::{App, DIM};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(crate) struct Pack {
    pub(crate) name: &'static str,
    pub(crate) does: &'static str,
    pub(crate) folder: &'static str,
    /// (file inside the folder, where it comes from). An archive (.zip,
    /// .tar.gz) is unpacked into the folder.
    pub(crate) files: &'static [(&'static str, &'static str)],
    /// A file that shows the pack is ready (after unpacking).
    pub(crate) ready: &'static str,
    pub(crate) size: &'static str,
    pub(crate) licence: &'static str,
}

pub(crate) const PACKS: &[Pack] = &[
    Pack {
        name: "Footage search and menu spotting",
        does: "Describe a shot on the Library page and find it in your videos; footage pickers skip menu and loading screens.",
        folder: "clip-b32",
        files: &[
            ("vision_model_quantized.onnx", "https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/main/onnx/vision_model_quantized.onnx"),
            ("text_model_quantized.onnx", "https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/main/onnx/text_model_quantized.onnx"),
            ("tokenizer.json", "https://huggingface.co/Xenova/clip-vit-base-patch32/resolve/main/tokenizer.json"),
        ],
        ready: "text_model_quantized.onnx",
        size: "about 150 MB",
        licence: "OpenAI CLIP ViT-B/32, MIT (ONNX by Xenova, Hugging Face)",
    },
    Pack {
        name: "Speech detection",
        does: "Voice cuts (Take Picker, Tighten pauses, Voice Editor) never land on a quiet word the transcript missed.",
        folder: "silero-vad",
        files: &[("silero_vad.onnx", "https://github.com/snakers4/silero-vad/raw/master/src/silero_vad/data/silero_vad.onnx")],
        ready: "silero_vad.onnx",
        size: "2 MB",
        licence: "Silero VAD, MIT (GitHub)",
    },
    Pack {
        name: "Voice clean-up",
        does: "Noise removal on a clip takes away fans, hum, keyboard and game sound under your voice, far better than the plain filter.",
        folder: "deepfilternet3",
        files: &[("DeepFilterNet3_onnx.tar.gz", "https://github.com/Rikorose/DeepFilterNet/raw/main/models/DeepFilterNet3_onnx.tar.gz")],
        ready: "tmp/export/df_dec.onnx",
        size: "16 MB",
        licence: "DeepFilterNet 3, MIT / Apache 2.0 (GitHub)",
    },
    Pack {
        name: "Sound events",
        does: "Hears laughing, cheering, shouting and explosions, so Make a Short picks the liveliest part.",
        folder: "yamnet",
        files: &[(
            "yamnet-onnx-float.zip",
            "https://qaihub-public-assets.s3.us-west-2.amazonaws.com/qai-hub-models/models/yamnet/releases/v0.67.0/yamnet-onnx-float.zip",
        )],
        ready: "yamnet-onnx-float/yamnet_onnx/yamnet.onnx",
        size: "15 MB",
        licence: "Google YAMNet, Apache 2.0 (ONNX by Qualcomm AI Hub)",
    },
];

fn models_dir() -> PathBuf {
    retrocut_media::cache::root_dir().join("models")
}

pub(crate) fn installed(p: &Pack) -> bool {
    models_dir().join(p.folder).join(p.ready).is_file()
}

fn folder_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => folder_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

fn quiet(cmd: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Download and unpack one pack (in the background). Err says why not.
fn install(p: &Pack) -> Result<(), String> {
    let dir = models_dir().join(p.folder);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (file, url) in p.files {
        let to = dir.join(file);
        let part = dir.join(format!("{file}.part"));
        // curl ships with Windows 10 and later.
        let ok = quiet(std::process::Command::new("curl").args(["-s", "-f", "-L", "-m", "1800", "-o"]).arg(&part).arg(url)).status().is_ok_and(|s| s.success());
        if !ok {
            let _ = std::fs::remove_file(&part);
            return Err(format!("couldn't download {file}"));
        }
        std::fs::rename(&part, &to).map_err(|e| e.to_string())?;
        if file.ends_with(".zip") || file.ends_with(".tar.gz") {
            // Windows' tar unpacks both.
            let ok = quiet(std::process::Command::new("tar").arg("-xf").arg(&to).arg("-C").arg(&dir)).status().is_ok_and(|s| s.success());
            if !ok {
                return Err(format!("couldn't unpack {file}"));
            }
        }
    }
    if installed(p) { Ok(()) } else { Err("the download didn't have the expected files".into()) }
}

/// Packs being installed: name -> None while working, Some(result) when done.
#[derive(Default, Clone)]
pub(crate) struct State(Arc<Mutex<std::collections::HashMap<&'static str, Option<Result<(), String>>>>>);

impl App {
    pub(crate) fn prefs_packs(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("AI packs").strong().size(15.0));
        ui.label(
            egui::RichText::new("Small models that run on this PC; nothing you edit is uploaded. A pack is downloaded only when you click Install.").color(DIM),
        );
        let engine = retrocut_media::onnx::available();
        ui.add_space(4.0);
        ui.label(if engine {
            egui::RichText::new("✔ AI engine ready (ONNX Runtime)").color(egui::Color32::from_rgb(120, 200, 120))
        } else {
            egui::RichText::new("AI engine missing: put onnxruntime.dll next to AntonCut.exe (ONNX Runtime, MIT).").color(egui::Color32::from_rgb(240, 190, 70))
        });
        ui.add_space(6.0);
        let busy = self.packs.0.lock().map(|m| m.clone()).unwrap_or_default();
        for p in PACKS {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(p.name).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match busy.get(p.name) {
                        Some(None) => {
                            ui.spinner();
                            ui.label("Downloading…");
                        }
                        _ if installed(p) => {
                            let mb = folder_size(&models_dir().join(p.folder)) as f64 / 1_048_576.0;
                            if ui.small_button("Open folder").clicked() {
                                let _ = std::process::Command::new("explorer").arg(models_dir().join(p.folder)).spawn();
                            }
                            ui.label(egui::RichText::new(format!("✔ Installed ({mb:.0} MB)")).color(egui::Color32::from_rgb(120, 200, 120)));
                        }
                        _ => {
                            if ui.button(format!("Install ({})", p.size)).on_hover_text(p.files.iter().map(|f| f.1).collect::<Vec<_>>().join("\n")).clicked() {
                                let (state, name) = (self.packs.0.clone(), p.name);
                                if let Ok(mut m) = state.lock() {
                                    m.insert(name, None);
                                }
                                let ctx = ui.ctx().clone();
                                std::thread::spawn(move || {
                                    let r = PACKS.iter().find(|q| q.name == name).map_or(Err("unknown pack".into()), install);
                                    if let Ok(mut m) = state.lock() {
                                        m.insert(name, Some(r));
                                    }
                                    ctx.request_repaint();
                                });
                            }
                        }
                    });
                });
                ui.label(egui::RichText::new(p.does).color(DIM));
                ui.label(egui::RichText::new(p.licence).small().color(DIM));
                if let Some(Some(Err(why))) = busy.get(p.name) {
                    ui.label(egui::RichText::new(format!("Install failed: {why}. Check the internet connection and try again.")).color(egui::Color32::from_rgb(240, 120, 110)));
                }
            });
            ui.add_space(4.0);
        }
        ui.label(egui::RichText::new("Features whose pack isn't installed stay hidden; nothing else changes.").small().color(DIM));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_pack_says_where_it_comes_from() {
        for p in super::PACKS {
            assert!(!p.files.is_empty() && p.files.iter().all(|f| f.1.starts_with("https://")), "{}", p.name);
            assert!(!p.licence.is_empty() && !p.size.is_empty());
        }
    }
}
