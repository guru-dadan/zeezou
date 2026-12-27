//! `zeezou`, the desktop app of Zeezou.

#![windows_subsystem = "windows"]

mod app;
mod data;
#[cfg(debug_assertions)]
mod devshot;
mod i18n;
mod icon;
mod theme;
mod tray;
mod tree;
mod views;
mod widgets;

use eframe::egui;
use zeezou_core::layout::Layout;
use zeezou_core::win;

fn main() {
    let layout = match Layout::discover() {
        Ok(layout) => layout,
        Err(e) => return report(None, &format!("{e:#}")),
    };
    // One window of the app for each folder. A second start asks the first to show itself, and ends.
    let guard = match win::single_instance(&win::instance_key(&layout.root)) {
        Ok(win::Start::First(guard)) => guard,
        Ok(win::Start::Running) => return,
        Err(e) => return report(Some(&layout), &format!("{e:#}")),
    };
    #[allow(unused_mut)]
    let mut size = [1100.0, 760.0];
    // Debug builds: ZEZ_APP_SIZE=760x560 sets the size of the window, for pictures.
    #[cfg(debug_assertions)]
    if let Some(wanted) = std::env::var("ZEZ_APP_SIZE").ok().and_then(|t| {
        let (w, h) = t.split_once('x')?;
        Some([w.parse().ok()?, h.parse().ok()?])
    }) {
        size = wanted;
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Zeezou")
            .with_icon(egui::IconData { rgba: icon::render(64, icon::Dot::None), width: 64, height: 64 })
            .with_inner_size(size)
            .with_min_inner_size([760.0, 520.0]),
        // The app keeps nothing outside its own folder.
        persist_window: false,
        ..Default::default()
    };
    let folder = layout.clone();
    let start = Box::new(move |cc: &eframe::CreationContext<'_>| {
        Ok(Box::new(app::ZeezouApp::new(cc, layout, &guard)) as Box<dyn eframe::App>)
    });
    if let Err(e) = eframe::run_native("Zeezou", options, start) {
        report(Some(&folder), &format!("{e}"));
    }
}

/// A window app has no console, so a failure to start goes to a file.
fn report(layout: Option<&Layout>, text: &str) {
    let dir = layout.map_or_else(std::env::temp_dir, |l| l.logs());
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("zeezou-app-error.log"), text);
}
