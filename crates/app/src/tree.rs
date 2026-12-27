//! The tree of the Zeezou folder in the sidebar, and the pages for a folder and a file.

use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText, ScrollArea, Sense, Shape, Stroke, Ui, vec2};

use crate::app::{View, ZeezouApp};
use crate::i18n::{t, tf};
use crate::theme::Palette;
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
        return View::Home;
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
        View::Home => path == app.layout.root,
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
        let note = tag.as_ref().map(|(text, good)| (text.as_str(), if *good { p.good } else { p.muted }));
        if widgets::row(ui, p, &entry.name, selected, vec2(ui.available_width(), 32.0), note).clicked() {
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
    let name = root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into_owned());
    node(app, ui, p, &Entry { name, path: root, is_dir: true }, 0);
}

/// The page of a folder: what is in it.
pub fn folder_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette, dir: &Path) {
    let title = dir.file_name().map_or_else(|| t("Folder"), |n| n.to_string_lossy().into_owned());
    ui.label(RichText::new(title).size(26.0).color(p.text));
    let list = entries(app, dir);
    if list.is_empty() {
        ui.label(RichText::new(t("This folder is empty.")).color(p.muted));
    }
    for entry in list {
        let view = target(app, &entry.path, entry.is_dir);
        let text = if entry.is_dir { format!("{}/", entry.name) } else { entry.name.clone() };
        if widgets::row(ui, p, &text, false, vec2(ui.available_width(), 40.0), None).clicked() {
            app.go(view);
        }
    }
}

/// The page of a file: its text, in a dark box.
pub fn file_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette, path: &Path) {
    let title = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    ui.label(RichText::new(title).size(26.0).color(p.text));
    let text = app.file_text.clone();
    egui::Frame::new().fill(p.code_bg).corner_radius(10).inner_margin(18).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ScrollArea::both().auto_shrink([false, true]).show(ui, |ui| {
            ui.label(RichText::new(text).monospace().color(p.code_text));
        });
    });
}
