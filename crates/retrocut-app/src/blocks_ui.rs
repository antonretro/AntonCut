//! Blocks: a set of clips kept to use again, like an intro, an outro, a
//! lower third or a "number card", with their titles, effects, motion and
//! places relative to each other. Saved from a selection on the timeline and
//! put back at the playhead from the Elements tab.
//!
//! A block is the same text Ctrl+C puts on the clipboard (`Clipboard`), kept
//! in a file of its own under AntonCut's settings folder, so it works in any
//! project and survives updates.

use crate::{App, DIM, TEXT};
use eframe::egui::{self, RichText};
use retrocut_core::Clipboard;
use std::path::PathBuf;

/// The folder blocks are kept in.
pub(crate) fn folder() -> PathBuf {
    crate::settings::Settings::file().with_file_name("blocks")
}

/// A name that is safe as a file name: letters, digits, spaces, `-` and `_`.
fn file_safe(name: &str) -> String {
    let kept: String = name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    let kept = kept.trim().chars().take(60).collect::<String>();
    if kept.is_empty() { "Block".into() } else { kept }
}

/// Every saved block, as (name, file), by name.
pub(crate) fn list() -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "acblock"))
        .filter_map(|p| Some((p.file_stem()?.to_string_lossy().into_owned(), p)))
        .collect();
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

/// Keep `board` as a block called `name`, next to the others. A name that is
/// taken gets a number, so nothing saved before is overwritten.
pub(crate) fn save(name: &str, board: &Clipboard) -> std::io::Result<String> {
    let dir = folder();
    std::fs::create_dir_all(&dir)?;
    let base = file_safe(name);
    let (mut n, mut name) = (1, base.clone());
    while dir.join(format!("{name}.acblock")).exists() {
        n += 1;
        name = format!("{base} {n}");
    }
    std::fs::write(dir.join(format!("{name}.acblock")), board.to_text())?;
    Ok(name)
}

#[derive(Default)]
pub(crate) struct State {
    /// The name being typed for the selection about to be saved.
    pub naming: Option<String>,
    /// The block whose delete button was pressed once, waiting for "Sure?".
    pub deleting: Option<PathBuf>,
}

impl App {
    /// The "Your blocks" part of the Elements tab.
    pub(crate) fn blocks_section(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Your blocks").color(TEXT).strong());
            let picked = self.selection();
            if !picked.is_empty() && self.blocks.naming.is_none() {
                let n = picked.len();
                if ui
                    .small_button(format!("Save the selection ({n})"))
                    .on_hover_text("Keep the selected clips, with their titles, effects and places, as a block to use again in any project")
                    .clicked()
                {
                    self.blocks.naming = Some(String::new());
                }
            }
        });
        if let Some(name) = &mut self.blocks.naming {
            let mut save_it = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                let edit = ui.add(egui::TextEdit::singleline(name).hint_text("Name, e.g. Number card").desired_width(150.0));
                if !edit.has_focus() && name.is_empty() {
                    edit.request_focus();
                }
                save_it = ui.button("Save").clicked() || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                cancel = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
            if save_it {
                let name = if name.trim().is_empty() { "Block".to_string() } else { name.trim().to_string() };
                let board = self.project.copy_clips(&self.selection());
                self.status = if board.is_empty() {
                    "Select clips on the timeline to save as a block.".into()
                } else {
                    match save(&name, &board) {
                        Ok(saved) => format!("Saved the block \"{saved}\". Double-click it in Elements to put it at the playhead."),
                        Err(e) => format!("Couldn't save the block: {e}"),
                    }
                };
                self.blocks.naming = None;
            } else if cancel {
                self.blocks.naming = None;
            }
        }
        let blocks = list();
        if blocks.is_empty() {
            ui.label(RichText::new("Select clips on the timeline (an intro, a number card…) and save them here to use again.").small().color(DIM));
        }
        let mut insert: Option<PathBuf> = None;
        let mut remove: Option<PathBuf> = None;
        for (name, path) in blocks {
            ui.horizontal(|ui| {
                let row = ui.add(egui::Button::new(RichText::new(&name).color(TEXT)).min_size(egui::vec2(150.0, 22.0)));
                if row.on_hover_text("Double-click to put it at the playhead, on free rows").double_clicked() {
                    insert = Some(path.clone());
                }
                let sure = self.blocks.deleting.as_ref() == Some(&path);
                if ui.small_button(if sure { "Sure? Delete" } else { "\u{E4F6}" }).on_hover_text("Delete this block (your projects are not changed)").clicked() {
                    if sure {
                        remove = Some(path.clone());
                    } else {
                        self.blocks.deleting = Some(path.clone());
                    }
                }
            });
        }
        if let Some(path) = insert {
            match std::fs::read_to_string(&path).ok().and_then(|t| Clipboard::from_text(&t)) {
                Some(board) => self.paste_clips(&board),
                None => self.status = "That block couldn't be read.".into(),
            }
        }
        if let Some(path) = remove {
            self.status = match std::fs::remove_file(&path) {
                Ok(()) => "Deleted the block.".into(),
                Err(e) => format!("Couldn't delete the block: {e}"),
            };
            self.blocks.deleting = None;
        }
        ui.add_space(8.0);
    }
}

#[cfg(test)]
mod tests {
    use super::file_safe;

    #[test]
    fn block_names_are_safe_as_file_names() {
        assert_eq!(file_safe("Intro: v2/final"), "Intro_ v2_final");
        assert_eq!(file_safe("   "), "Block");
        assert_eq!(file_safe("Number card"), "Number card");
    }
}
