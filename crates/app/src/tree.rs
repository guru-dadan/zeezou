//! The tree of the ZeeZou folder in the sidebar, and the pages for a folder and a file.

use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Button, Color32, Key, Modifiers, RichText, ScrollArea, Sense, Shape, Stroke, TextEdit, TextStyle, Ui, vec2,
};

use crate::app::{View, ZeezouApp};
use crate::glyph::Glyph;
use crate::i18n::{t, tf};
use crate::theme::{self, Palette};
use crate::widgets;

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

/// A folder with more than this many entries is cut short.
const MOST_ENTRIES: usize = 300;
/// Of a long file, only the end is read. That is where a log is interesting.
const MOST_BYTES: u64 = 256 * 1024;

fn read_entries(dir: &Path) -> Vec<Entry> {
    let mut found: Vec<Entry> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| Entry {
            name: e.file_name().to_string_lossy().into_owned(),
            is_dir: e.path().is_dir(),
            path: e.path(),
        })
        .collect();
    found.sort_by_key(|e| (!e.is_dir, e.name.to_lowercase()));
    found.truncate(MOST_ENTRIES);
    found
}

pub fn entries(app: &mut ZeezouApp, dir: &Path) -> Vec<Entry> {
    app.dir_cache.entry(dir.to_path_buf()).or_insert_with(|| read_entries(dir)).clone()
}

/// The file that the page shows, and what is typed in it.
#[derive(Default)]
pub struct OpenFile {
    /// What is in the box. Line ends are \n here.
    pub text: String,
    /// What was read from the disk, in the same form.
    pub disk: String,
    /// The file used \r\n, and gets it back when it is saved.
    crlf: bool,
    /// The whole file is text that can be changed here.
    pub editable: bool,
}

impl OpenFile {
    pub fn load(path: &Path) -> OpenFile {
        let small = fs::metadata(path).is_ok_and(|m| m.len() <= MOST_BYTES);
        if small
            && let Ok(bytes) = fs::read(path)
            && !bytes.contains(&0)
            && let Ok(text) = String::from_utf8(bytes)
        {
            let crlf = text.contains("\r\n");
            let text = if crlf { text.replace("\r\n", "\n") } else { text };
            return OpenFile { disk: text.clone(), text, crlf, editable: true };
        }
        // A big file, or one that is not text, is only shown.
        let shown = read_text(path);
        OpenFile { disk: shown.clone(), text: shown, crlf: false, editable: false }
    }

    pub fn dirty(&self) -> bool {
        self.editable && self.text != self.disk
    }

    /// The text as it is written to the disk.
    pub fn to_disk(&self) -> String {
        if self.crlf { self.text.replace('\n', "\r\n") } else { self.text.clone() }
    }
}

/// The text of a file, or why it cannot be shown.
pub fn read_text(path: &Path) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = fs::File::open(path) else { return t("This file cannot be opened.") };
    let len = file.metadata().map_or(0, |m| m.len());
    let skipped = len.saturating_sub(MOST_BYTES);
    if skipped > 0 && file.seek(SeekFrom::Start(skipped)).is_err() {
        return t("This file cannot be read.");
    }
    let mut bytes = Vec::new();
    if file.take(MOST_BYTES).read_to_end(&mut bytes).is_err() {
        return t("This file cannot be read.");
    }
    if bytes.contains(&0) {
        return t("This file is not text.");
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if skipped > 0 {
        format!("{}\n{text}", tf("... the first {} KB are not shown ...", &[&(skipped / 1024).to_string()]))
    } else {
        text
    }
}

fn chevron(ui: &mut Ui, open: bool, color: Color32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 32.0), Sense::click());
    let c = rect.center();
    let points = if open {
        vec![c + vec2(-4.0, -2.0), c + vec2(0.0, 3.0), c + vec2(4.0, -2.0)]
    } else {
        vec![c + vec2(-2.0, -4.0), c + vec2(3.0, 0.0), c + vec2(-2.0, 4.0)]
    };
    ui.painter().add(Shape::line(points, Stroke::new(2.0, color)));
    response
}

/// Where a click on this path goes.
fn target(app: &ZeezouApp, path: &Path, is_dir: bool) -> View {
    let root = &app.layout.root;
    if path == root {
        return View::Folder(root.clone());
    }
    if !is_dir {
        return View::File(path.to_path_buf());
    }
    let relative: Vec<String> = path
        .strip_prefix(root)
        .map(|r| r.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    match relative.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["apps", "php"] => View::Php,
        ["www", name] if zeezou_core::services::clean_site_name(name) == *name => View::Site((*name).to_string()),
        ["data", name] if name.starts_with("mysql-") => View::Backups,
        _ => View::Folder(path.to_path_buf()),
    }
}

/// A short note on the right of a row.
fn tag(app: &ZeezouApp, path: &Path) -> Option<(String, bool)> {
    let relative = path.strip_prefix(&app.layout.root).ok()?;
    let parts: Vec<String> = relative.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
    match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["apps", name] => {
            let state = app.overview.services.iter().filter(|s| s.name.eq_ignore_ascii_case(name)).map(|s| s.status);
            let state: Vec<_> = state.collect();
            if state.is_empty() {
                return None;
            }
            let up = state.iter().all(|s| *s == crate::data::Status::Running);
            Some((if up { t("Running") } else { t("Stopped") }, up))
        }
        ["apps", "php", version] => {
            let used = app.overview.services.iter().any(|s| s.name == "PHP" && s.version == *version);
            used.then(|| (t("In use"), true))
        }
        _ => None,
    }
}

fn is_current(app: &ZeezouApp, path: &Path, view: &View) -> bool {
    match &app.view {
        View::Folder(p) | View::File(p) => p == path,
        View::Home => false,
        other => other == view && path != app.layout.root,
    }
}

fn node(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette, entry: &Entry, depth: usize) {
    let open = entry.is_dir && app.tree_open.contains(&entry.path);
    let view = target(app, &entry.path, entry.is_dir);
    let selected = is_current(app, &entry.path, &view);
    let tag = tag(app, &entry.path);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(depth as f32 * 18.0);
        if entry.is_dir {
            let response = chevron(ui, open, p.muted).on_hover_text(if open { t("Collapse") } else { t("Expand") });
            if response.clicked() {
                if open {
                    app.tree_open.remove(&entry.path);
                } else {
                    app.tree_open.insert(entry.path.clone());
                }
            }
        } else {
            ui.add_space(28.0);
        }
        let glyph = if entry.is_dir { Glyph::Folder } else { Glyph::File };
        let note = tag.as_ref().map(|(text, good)| (text.as_str(), if *good { p.good } else { p.muted }));
        if widgets::row(ui, p, &entry.name, selected, vec2(ui.available_width(), 32.0), Some(glyph), note).clicked() {
            if entry.is_dir {
                app.tree_open.insert(entry.path.clone());
            }
            app.go(view.clone());
        }
    });
    if open {
        for child in entries(app, &entry.path) {
            node(app, ui, p, &child, depth + 1);
        }
    }
}

pub fn show(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette) {
    let root = app.layout.root.clone();
    // The folder of ZeeZou is shown as "Computer", a name that anyone knows.
    node(app, ui, p, &Entry { name: t("Computer"), path: root, is_dir: true }, 0);
}

/// The page of a folder: what is in it.
pub fn folder_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette, dir: &Path) {
    let title = if dir == app.layout.root {
        t("Computer")
    } else {
        dir.file_name().map_or_else(|| t("Folder"), |n| n.to_string_lossy().into_owned())
    };
    ui.label(theme::bold(title).size(28.0).color(p.text));
    let list = entries(app, dir);
    if list.is_empty() {
        ui.label(RichText::new(t("This folder is empty.")).color(p.muted));
    }
    for entry in list {
        let view = target(app, &entry.path, entry.is_dir);
        let text = if entry.is_dir { format!("{}/", entry.name) } else { entry.name.clone() };
        if widgets::row(
            ui,
            p,
            &text,
            false,
            vec2(ui.available_width(), 44.0),
            Some(if entry.is_dir { Glyph::Folder } else { Glyph::File }),
            None,
        )
        .clicked()
        {
            app.go(view);
        }
    }
}

/// The page of a file: its text in a dark box. A text file can be changed here and saved.
pub fn file_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette, path: &Path) {
    let title = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let (mut save, mut revert) = (false, false);
    ui.horizontal(|ui| {
        ui.label(theme::bold(title).size(28.0).color(p.text));
        if app.file.dirty() {
            ui.label(RichText::new(t("Unsaved changes")).color(p.muted));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let dirty = app.file.dirty();
            if app.file.editable {
                save = ui.add_enabled(dirty, crate::views::primary(&t("Save"))).clicked();
                revert = ui.add_enabled(dirty, Button::new(t("Revert")).min_size(vec2(0.0, theme::TARGET))).clicked();
            }
            if ui.add(Button::new(t("Open in editor")).min_size(vec2(0.0, theme::TARGET))).clicked() {
                app.open_file(path);
            }
        });
    });
    if app.file.editable && app.file.dirty() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S)) {
        save = true;
    }
    if !app.file.editable {
        ui.label(
            RichText::new(t(
                "This file is only shown. It is too big, or it is not text, so it cannot be changed here.",
            ))
            .color(p.muted),
        );
    } else if path.starts_with(app.layout.config()) {
        ui.label(
            RichText::new(t(
                "ZeeZou writes this file again each time the services start, so changes made here do not last.",
            ))
            .color(p.muted),
        );
    }
    let height = (ui.available_height() - 36.0).max(120.0);
    egui::Frame::new().fill(p.code_bg).corner_radius(10).inner_margin(14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_height(height - 28.0);
        // Selected text is light on a dark box, so the selection must be dark too.
        ui.visuals_mut().selection.bg_fill = Color32::from_rgb(0x3A, 0x4F, 0x8C);
        ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            if app.file.editable {
                let rows = ((height - 28.0) / ui.text_style_height(&TextStyle::Monospace)).max(6.0) as usize;
                ui.add(
                    TextEdit::multiline(&mut app.file.text)
                        .id_salt("file-editor")
                        .code_editor()
                        .text_color(p.code_text)
                        .frame(egui::Frame::new())
                        .desired_width(f32::INFINITY)
                        .desired_rows(rows),
                );
            } else {
                ui.label(RichText::new(&app.file.text).monospace().color(p.code_text));
            }
        });
    });
    if revert {
        app.file.text = app.file.disk.clone();
    }
    if save {
        app.save_file();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zez-tree-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_text_file_can_be_edited_and_keeps_its_line_ends() {
        let dir = scratch("edit");
        let path = dir.join("index.php");
        fs::write(&path, "one\r\ntwo\r\n").unwrap();
        let mut file = OpenFile::load(&path);
        assert!(file.editable && !file.dirty());
        // The box has plain \n, so that the cursor and the lines behave in the editor.
        assert_eq!(file.text, "one\ntwo\n");
        file.text.push_str("three\n");
        assert!(file.dirty());
        assert_eq!(file.to_disk(), "one\r\ntwo\r\nthree\r\n");
        // A file with \n stays with \n.
        let unix = dir.join("a.txt");
        fs::write(&unix, "x\ny\n").unwrap();
        assert_eq!(OpenFile::load(&unix).to_disk(), "x\ny\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_is_not_text_or_is_too_big_is_only_shown() {
        let dir = scratch("shown");
        let binary = dir.join("a.bin");
        fs::write(&binary, [0u8, 159, 146, 150]).unwrap();
        let file = OpenFile::load(&binary);
        assert!(!file.editable && !file.dirty());
        let not_utf8 = dir.join("b.txt");
        fs::write(&not_utf8, [b'a', 0xE9, b'b']).unwrap();
        assert!(!OpenFile::load(&not_utf8).editable);
        let big = dir.join("c.log");
        fs::write(&big, vec![b'x'; MOST_BYTES as usize + 10]).unwrap();
        let file = OpenFile::load(&big);
        assert!(!file.editable);
        // What is only shown is never "changed", so it can never be saved over the real file.
        assert!(!file.dirty());
        fs::remove_dir_all(&dir).unwrap();
    }
}
