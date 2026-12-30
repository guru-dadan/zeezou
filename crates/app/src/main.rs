//! `zeezou`, the desktop app of ZeeZou.

#![windows_subsystem = "windows"]

mod app;
mod data;
#[cfg(debug_assertions)]
mod devshot;
mod glyph;
mod i18n;
mod icon;
mod theme;
mod tray;
mod tree;
mod views;
mod widgets;

use eframe::egui;
use zeezou_core::layout::Layout;
use zeezou_core::sys;

fn main() {
    let layout = match Layout::discover() {
        Ok(layout) => layout,
        Err(e) => return report(None, &format!("{e:#}")),
    };
    // A new version that takes over from the old one waits until the old one has ended. Its single
    // window would otherwise find the old one still there, wake it, and end.
    let args: Vec<String> = std::env::args().collect();
    if let Some(pid) = args.windows(2).find(|pair| pair[0] == "--after").and_then(|pair| pair[1].parse::<u32>().ok()) {
        sys::wait_for_exit(pid, 30_000);
    }
    // One window of the app for each folder. A second start asks the first to show itself, and ends.
    let guard = match sys::single_instance(&sys::instance_key(&layout.root)) {
        Ok(sys::Start::First(guard)) => guard,
        Ok(sys::Start::Running) => return,
        Err(e) => return report(Some(&layout), &format!("{e:#}")),
    };
    // What an update left behind: the old programs, and its downloads.
    if let Some(dir) = std::env::current_exe().ok().as_deref().and_then(std::path::Path::parent) {
        zeezou_core::selfupdate::cleanup(&layout, dir);
    }
    #[allow(unused_mut)]
    let mut size = [1100.0, 760.0];
    // The window opens maximized. Its size above is where it goes when it is made smaller.
    #[allow(unused_mut)]
    let mut maximized = true;
    // Debug builds: ZEZ_APP_SIZE=760x560 sets the size of the window, for pictures.
    #[cfg(debug_assertions)]
    if let Some(wanted) = std::env::var("ZEZ_APP_SIZE").ok().and_then(|t| {
        let (w, h) = t.split_once('x')?;
        Some([w.parse().ok()?, h.parse().ok()?])
    }) {
        size = wanted;
        // A picture is taken at the size that was asked for.
        maximized = false;
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ZeeZou")
            .with_icon(egui::IconData { rgba: icon::render(64, icon::Dot::None), width: 64, height: 64 })
            .with_inner_size(size)
            .with_maximized(maximized)
            .with_min_inner_size([760.0, 520.0]),
        // The app keeps nothing outside its own folder.
        persist_window: false,
        ..Default::default()
    };
    let folder = layout.clone();
    let start = Box::new(move |cc: &eframe::CreationContext<'_>| {
        Ok(Box::new(app::ZeezouApp::new(cc, layout, &guard)) as Box<dyn eframe::App>)
    });
    if let Err(e) = eframe::run_native("ZeeZou", options, start) {
        report(Some(&folder), &format!("{e}"));
    }
}

/// A window app has no console, so a failure to start goes to a file.
fn report(layout: Option<&Layout>, text: &str) {
    let dir = layout.map_or_else(std::env::temp_dir, |l| l.logs());
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("zeezou-app-error.log"), text);
}
