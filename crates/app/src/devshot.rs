//! Debug builds only. A script can open a page, run an action, and save a screenshot, without a mouse.
//!
//! `ZEZ_APP_VIEW`   home, services, sites, site:<name>, packages, mail, backups, settings, php,
//!                  folder:<path in the ZeeZou folder>, file:<path in the ZeeZou folder>
//! `ZEZ_APP_ACTION` one action, or several joined by +, such as start+backup. An action is: start, stop, backup, language:<en or id>, checkupdates, selfupdate, signin:<on or off>, service:start:<id>, service:stop:<id>,
//!                  install:<name>:<version>, site:<typed text>, or choose:<package>:<value>:<site>
//! `ZEZ_APP_SHOT`   the .bmp file to write. The app closes after it saves the picture.
//! `ZEZ_APP_SIZE`   the size of the window in points, such as 760x560 (read in main.rs).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, ViewportCommand};

use crate::app::{View, ZeezouApp};

#[derive(Default)]
pub struct Dev {
    shot: Option<PathBuf>,
    /// The actions, one after the other. A new one starts when the one before it is done.
    actions: Vec<String>,
    next: usize,
    frames: u32,
    requested: bool,
    /// Set by the screenshot callback when the picture is saved.
    saved: Arc<AtomicBool>,
}

impl Dev {
    pub fn from_env() -> Dev {
        Dev {
            shot: std::env::var_os("ZEZ_APP_SHOT").map(PathBuf::from),
            actions: std::env::var("ZEZ_APP_ACTION")
                .map(|text| text.split('+').map(str::to_string).collect())
                .unwrap_or_default(),
            ..Dev::default()
        }
    }
}

pub fn initial_view(app: &ZeezouApp) -> Option<View> {
    let text = std::env::var("ZEZ_APP_VIEW").ok()?;
    let (kind, rest) = text.split_once(':').unwrap_or((text.as_str(), ""));
    let inside = || app.layout.root.join(rest);
    Some(match kind {
        "services" => View::Services,
        "service" => View::Service(rest.to_string()),
        "sites" => View::Sites,
        "site" => View::Site(rest.to_string()),
        "packages" => View::Packages,
        "mail" => View::Mail,
        "backups" => View::Backups,
        "settings" => View::Settings,
        "php" => View::Php,
        "folder" => View::Folder(inside()),
        "file" => View::File(inside()),
        _ => View::Home,
    })
}

pub fn step(app: &mut ZeezouApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    app.dev.frames += 1;
    ctx.request_repaint();
    if app.dev.frames >= 3 && app.busy.is_none() && !app.checking && app.dev.next < app.dev.actions.len() {
        let action = app.dev.actions[app.dev.next].clone();
        app.dev.next += 1;
        run_action(app, &ctx, &action);
    }
    let Some(path) = app.dev.shot.clone() else { return };
    // Wait for a job to end, and for the page to settle.
    if app.busy.is_some() || app.checking || app.dev.next < app.dev.actions.len() || app.dev.frames < 40 {
        return;
    }
    if !app.dev.requested {
        app.dev.requested = true;
        let saved = app.dev.saved.clone();
        ctx.request_screenshot(move |image| {
            let _ = write_bmp(&path, &image);
            saved.store(true, Ordering::SeqCst);
        });
        return;
    }
    if app.dev.saved.load(Ordering::SeqCst) {
        app.quitting = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

fn run_action(app: &mut ZeezouApp, ctx: &egui::Context, action: &str) {
    let (kind, rest) = action.split_once(':').unwrap_or((action, ""));
    match kind {
        "start" => app.start(ctx),
        "backup" => app.backup(ctx),
        "language" => app.set_language(rest),
        "signin" => app.set_sign_in(rest == "on"),
        // Types text in the file that is open (\n is a new line), and saves it.
        "typefile" => app.file.text = rest.replace("\\n", "\n"),
        "savefile" => {
            app.save_file();
        }
        // The close button of the window, or Quit in the tray, and then the answer to the question: save, discard, or stay.
        "quitasking" => app.quit_asking(ctx),
        "leave" => app.resolve_leave(
            ctx,
            match rest {
                "save" => crate::app::Choice::Save,
                "discard" => crate::app::Choice::Discard,
                _ => crate::app::Choice::Stay,
            },
        ),
        // Tries to go to another page, as a click in the sidebar would.
        "goto" => app.go(match rest {
            "settings" => View::Settings,
            _ => View::Services,
        }),
        // Types this in the field for the editor in Settings and saves it.
        "editor" => {
            app.editor_text = rest.to_string();
            app.save_editor();
        }
        // Saves the icon of the tray and of the window as pictures in the folder that is named.
        "icon" => {
            for (name, dot) in
                [("none", crate::icon::Dot::None), ("some", crate::icon::Dot::Some), ("all", crate::icon::Dot::All)]
            {
                let size = 128;
                let mut rgba = crate::icon::render(size, dot);
                // The picture has no see-through parts, so the icon is put on light gray.
                for pixel in rgba.chunks_mut(4) {
                    let alpha = u16::from(pixel[3]);
                    for channel in &mut pixel[..3] {
                        *channel = ((u16::from(*channel) * alpha + 220 * (255 - alpha)) / 255) as u8;
                    }
                    pixel[3] = 255;
                }
                let image = egui::ColorImage::from_rgba_unmultiplied([size as usize, size as usize], &rgba);
                let _ = write_bmp(&std::path::Path::new(rest).join(format!("icon-{name}.bmp")), &image);
            }
        }
        // What a click on the icon or the menu would do: open, start, stop, quit. And hide, as closing the window does.
        "tray" if rest == "hide" => app.hide_to_tray(ctx),
        "tray" => {
            if let Some(command) = crate::tray::Command::named(rest) {
                app.tray.send(command);
            }
        }
        "checkupdates" => app.check_updates(ctx, true),
        "selfupdate" => app.update_now(ctx),
        "stop" => app.stop(ctx),
        "install" => {
            let (name, version) = rest.split_once(':').unwrap_or((rest, ""));
            let found = app.packages.iter().find(|r| r.manifest.name == name && r.manifest.version == version);
            if let Some(row) = found {
                let manifest = row.manifest.clone();
                app.install(ctx, manifest);
            }
        }
        "service" => {
            if let Some((how, id)) = rest.split_once(':') {
                app.service(ctx, id, how == "start");
            }
        }
        "site" => {
            app.new_site = rest.to_string();
            app.make_site();
        }
        "choose" => {
            let parts: Vec<&str> = rest.splitn(3, ':').collect();
            if let [package, value, site] = parts.as_slice() {
                app.choose_for_site(package, value, site);
            }
        }
        _ => {}
    }
}

fn write_bmp(path: &Path, image: &egui::ColorImage) -> std::io::Result<()> {
    let [w, h] = image.resolution();
    let row = (w * 3).div_ceil(4) * 4;
    let size = row * h;
    let mut out = Vec::with_capacity(54 + size);
    out.extend(b"BM");
    out.extend(((54 + size) as u32).to_le_bytes());
    out.extend([0u8; 4]);
    out.extend(54u32.to_le_bytes());
    out.extend(40u32.to_le_bytes());
    out.extend((w as i32).to_le_bytes());
    out.extend((h as i32).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(24u16.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((size as u32).to_le_bytes());
    out.extend([0u8; 16]);
    for y in (0..h).rev() {
        for x in 0..w {
            let c = image.pixels()[y * w + x];
            out.extend([c.b(), c.g(), c.r()]);
        }
        out.extend(std::iter::repeat_n(0u8, row - w * 3));
    }
    std::fs::write(path, out)
}
