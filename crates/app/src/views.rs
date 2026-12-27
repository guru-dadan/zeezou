//! The pages in the middle of the window.

use eframe::egui::{self, Button, ComboBox, Frame, Grid, RichText, Stroke, Ui, vec2};
use zeezou_core::manifest::series;
use zeezou_core::services;

use crate::app::{Choice, Leave, View, ZeezouApp};
use crate::data::{self, Status};
use crate::i18n::{t, tf};
use crate::theme::{self, Palette};
use crate::tree;

/// A note at the top of every page when a newer version of ZeeZou was released.
pub fn update_note(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette) {
    let Some(latest) = app.update.clone() else { return };
    if app.update_hidden {
        return;
    }
    let (mut update, mut open, mut close) = (false, false, false);
    let idle = app.busy.is_none();
    Frame::new().fill(p.note).corner_radius(8).inner_margin(12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tf("Version {} is available.", &[&latest.version])).color(p.note_text));
            update = ui.add_enabled(idle, primary(&t("Update and restart"))).clicked();
            open = ui.add(plain(&t("Open the download page"))).clicked();
            close = ui.add(Button::new(RichText::new(t("Close")).color(p.note_text)).frame(false)).clicked();
        });
        ui.label(
            RichText::new(t("The services are stopped, and ZeeZou starts again by itself."))
                .size(13.0)
                .color(p.note_text),
        );
    });
    ui.add_space(8.0);
    if update {
        app.update_now(ui.ctx());
    }
    if open {
        open_link(ui, &latest.url);
    }
    if close {
        app.update_hidden = true;
    }
}

/// A note when the person leaves the file, or closes ZeeZou, while it has changes that are not saved.
pub fn leave_note(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette) {
    let Some(leave) = app.leaving.clone() else { return };
    let mut choice = None;
    Frame::new().fill(p.note).corner_radius(8).inner_margin(12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t("This file has changes that are not saved.")).color(p.note_text));
            let save = if leave == Leave::Close { t("Save and close") } else { t("Save and leave") };
            if ui.add(primary(&save)).clicked() {
                choice = Some(Choice::Save);
            }
            if ui.add(plain(&t("Discard changes"))).clicked() {
                choice = Some(Choice::Discard);
            }
            if ui.add(plain(&t("Stay"))).clicked() {
                choice = Some(Choice::Stay);
            }
        });
    });
    ui.add_space(8.0);
    if let Some(choice) = choice {
        app.resolve_leave(ui.ctx(), choice);
    }
}

pub fn show(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette) {
    match app.view.clone() {
        View::Home => {
            services_page(app, ui, p);
            ui.add_space(20.0);
            sites_page(app, ui, p, false);
        }
        View::Services => services_page(app, ui, p),
        View::Sites => sites_page(app, ui, p, true),
        View::Site(name) => site_page(app, ui, p, &name),
        View::Packages => packages_page(app, ui, p),
        View::Mail => mail_page(app, ui, p),
        View::Backups => backups_page(app, ui, p),
        View::Settings => settings_page(app, ui, p),
        View::Php => php_page(app, ui, p),
        View::Folder(path) => tree::folder_page(app, ui, p, &path),
        View::File(path) => tree::file_page(app, ui, p, &path),
    }
}

/// The main button, in the yellow of the design.
pub fn primary(text: &str) -> Button<'static> {
    Button::new(RichText::new(text.to_string()).color(theme::ON_AMBER))
        .fill(theme::AMBER)
        .stroke(Stroke::NONE)
        .corner_radius(8)
        .min_size(vec2(0.0, theme::TARGET))
}

/// A one-line text field, 44 px high, with its text in the middle.
fn field(text: &mut String, width: f32) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).desired_width(width).margin(egui::Margin::symmetric(12, 11))
}

/// A box with a soft background around one group of settings.
fn card(ui: &mut Ui, p: &Palette, width: f32, side_by_side: bool, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(p.faint).stroke(Stroke::new(1.0, p.border)).corner_radius(12).inner_margin(16).show(ui, |ui| {
        // The margin and the line are drawn outside the width that was asked for, so they are taken off.
        ui.set_width(width - 34.0);
        if side_by_side {
            // Cards in a row have the same height.
            ui.set_min_height(350.0);
        }
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), add);
    });
}

/// A button that is as wide as its text, also inside a column that stretches its children.
fn small_button(ui: &mut Ui, enabled: bool, text: &str) -> bool {
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| ui.add_enabled(enabled, plain(text))).inner.clicked()
}

fn plain(text: &str) -> Button<'static> {
    Button::new(text.to_string()).min_size(vec2(0.0, theme::TARGET))
}

fn title(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).size(26.0).color(p.text));
}

fn muted(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).color(p.muted));
}

fn open_link(ui: &Ui, url: &str) {
    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
}

/// A folder always opens in the file manager of the system, not in the editor.
fn open_folder(path: &std::path::Path) {
    let _ = data::open_path(path, "");
}

/// A box that says something that needs attention.
fn note(ui: &mut Ui, p: &Palette, text: &str) {
    Frame::new().fill(p.note).corner_radius(8).inner_margin(12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(text).color(p.note_text));
    });
}

fn services_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette) {
    title(ui, p, &t("Services"));
    let o = &app.overview;
    if o.starting {
        ui.horizontal(|ui| {
            ui.spinner();
            muted(ui, p, &t("The services are starting."));
        });
    }
    if let Some(problem) = o.problem.clone() {
        note(ui, p, &tf("The services cannot start yet: {}", &[&problem]));
        if ui.add(plain(&t("Open Packages"))).clicked() {
            app.go(View::Packages);
        }
        return;
    }
    let rows: Vec<_> =
        o.services.iter().map(|s| (s.id.clone(), s.name.clone(), s.version.clone(), s.port, s.status)).collect();
    let idle = app.busy.is_none();
    let mut asked = None;
    Grid::new("services").num_columns(5).spacing([36.0, 14.0]).show(ui, |ui| {
        for head in ["Name", "Version", "Port", "Status", ""] {
            ui.label(RichText::new(t(head)).size(14.0).color(p.muted));
        }
        ui.end_row();
        for (id, name, version, port, status) in &rows {
            ui.label(RichText::new(name).color(p.text));
            ui.label(RichText::new(version).color(p.text));
            ui.label(RichText::new(port.to_string()).color(p.text));
            let (text, color) = match status {
                Status::Running => (t("Running"), p.good),
                Status::Stopped => (t("Stopped"), p.muted),
                Status::Down => (t("Not responding"), p.bad),
            };
            ui.label(RichText::new(text).color(color));
            // A service that should run but does not answer can be stopped, and then started again.
            let running = *status != Status::Stopped;
            let button = if running { plain(&t("Stop")) } else { primary(&t("Start")) };
            let button = button.min_size(vec2(88.0, 40.0));
            if ui.add_enabled(idle, button).on_hover_text(id.as_str()).clicked() {
                asked = Some((id.clone(), !running));
            }
            ui.end_row();
        }
    });
    if let Some((id, start)) = asked {
        app.service(ui.ctx(), &id, start);
    }
    muted(ui, p, &t("Start all and Stop all are at the top. Each service also has a button of its own."));
}

/// One site of the Sites page: its name, address, versions, and two buttons.
fn site_card(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette, site: &(String, String, String, String)) {
    let (name, url, php, mysql) = site;
    Frame::new().fill(p.page).stroke(Stroke::new(1.0, p.border)).corner_radius(10).inner_margin(16).show(ui, |ui| {
        ui.set_width(260.0);
        // Its parts go top to bottom, whatever the layout of the row around the card.
        ui.vertical(|ui| {
            if ui.add(Button::new(RichText::new(name).size(18.0).color(p.text)).frame(false)).clicked() {
                app.go(View::Site(name.clone()));
            }
            ui.label(RichText::new(url).monospace().size(13.0).color(p.muted));
            ui.label(RichText::new(format!("PHP {php}    MySQL {mysql}")).color(p.text));
            ui.horizontal(|ui| {
                if ui.add(plain(&t("Open"))).clicked() {
                    open_link(ui, url);
                }
                if ui.add(plain(&t("Settings"))).clicked() {
                    app.go(View::Site(name.clone()));
                }
            });
        });
    });
}

fn sites_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette, with_form: bool) {
    title(ui, p, &t("Sites"));
    let sites: Vec<_> =
        app.overview.sites.iter().map(|s| (s.name.clone(), s.url.clone(), s.php.clone(), s.mysql.clone())).collect();
    if sites.is_empty() {
        muted(ui, p, &t("There are no sites yet. Create one below, or put a folder in www."));
    }
    // A card is 260 wide, plus its margins. Rows are made here, because a row of framed cards does not wrap by itself.
    let card_width = 260.0 + 2.0 * 16.0 + 2.0;
    let per_row = (((ui.available_width() + ui.spacing().item_spacing.x) / (card_width + ui.spacing().item_spacing.x))
        as usize)
        .max(1);
    for row in sites.chunks(per_row) {
        ui.horizontal_top(|ui| {
            for site in row {
                site_card(app, ui, p, site);
            }
        });
    }
    if !with_form {
        return;
    }
    ui.add_space(12.0);
    ui.label(RichText::new(t("New site name")).color(p.text));
    ui.horizontal(|ui| {
        ui.add(field(&mut app.new_site, 300.0));
        if ui.add(primary(&t("Create site"))).clicked() {
            app.make_site();
        }
    });
}

/// A choice between "the default" and each installed series.
fn series_choice(
    ui: &mut Ui,
    id: &str,
    label: &str,
    options: &[String],
    current: &mut String,
    default_label: &str,
) -> bool {
    let before = current.clone();
    ui.label(label);
    let shown = if current == "default" { default_label.to_string() } else { current.clone() };
    ComboBox::from_id_salt(id).selected_text(shown).width(260.0).show_ui(ui, |ui| {
        ui.selectable_value(current, "default".to_string(), default_label);
        for option in options {
            ui.selectable_value(current, option.clone(), option.as_str());
        }
    });
    *current != before
}

fn site_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette, name: &str) {
    title(ui, p, name);
    let found =
        app.overview.sites.iter().find(|s| s.name == name).map(|s| (s.url.clone(), s.php.clone(), s.mysql.clone()));
    if let Some((url, _, _)) = &found
        && ui.link(RichText::new(url).monospace()).clicked()
    {
        open_link(ui, url);
    }
    ui.add_space(8.0);
    let choice = app.settings.sites.get(name);
    let mut php = choice.and_then(|c| c.php.clone()).unwrap_or_else(|| "default".into());
    let mut mysql = choice.and_then(|c| c.mysql.clone()).unwrap_or_else(|| "default".into());
    let php_options = data::installed_series(&app.layout, "php");
    let mysql_options = data::installed_series(&app.layout, "mysql");
    let default_php =
        app.overview.version_of("PHP").map_or_else(|| t("the default"), |v| tf("Default (PHP {})", &[&series(v)]));
    let default_mysql =
        app.overview.version_of("MySQL").map_or_else(|| t("the default"), |v| tf("Default (MySQL {})", &[&series(v)]));
    let mut changed = Vec::new();
    if series_choice(ui, "site-php", &t("PHP version for this site"), &php_options, &mut php, &default_php) {
        changed.push(("php", php));
    }
    ui.add_space(8.0);
    if series_choice(ui, "site-mysql", &t("MySQL series for this site"), &mysql_options, &mut mysql, &default_mysql) {
        changed.push(("mysql", mysql));
    }
    for (package, value) in changed {
        app.choose_for_site(package, &value, name);
    }
    ui.add_space(8.0);
    muted(ui, p, &t("A MySQL series has its own databases. To move them, use zez db export and zez db import."));
}

fn php_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette) {
    title(ui, p, &t("PHP versions"));
    muted(ui, p, &t("The version in use applies to every site that has not chosen its own."));
    let in_use = app.overview.version_of("PHP").map(series);
    let options = data::installed_series(&app.layout, "php");
    if options.is_empty() {
        note(ui, p, &t("PHP is not installed. Install it in Packages."));
    }
    for option in options {
        let current = in_use.as_deref() == Some(option.as_str());
        Frame::new().fill(if current { p.note } else { p.faint }).corner_radius(10).inner_margin(14).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let color = if current { p.note_text } else { p.text };
                    ui.label(RichText::new(format!("PHP {option}")).size(20.0).color(color));
                    ui.label(RichText::new(if current { t("In use") } else { t("Installed") }).color(color));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !current && ui.add(plain(&t("Use this version"))).clicked() {
                        match services::use_version(&app.layout, "php", &option, None) {
                            Ok(_) => {
                                app.refresh();
                                let later = if app.overview.running {
                                    t(" Stop and start the services to use it.")
                                } else {
                                    String::new()
                                };
                                app.say(true, tf("PHP {} is the default.{}", &[&option, &later]));
                            }
                            Err(e) => app.say(false, format!("{e:#}")),
                        }
                    }
                });
            });
        });
    }
}

fn packages_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette) {
    title(ui, p, &t("Packages"));
    muted(ui, p, &t("Every download is checked against a SHA-256 checksum before it is used."));
    let mut install = None;
    let idle = app.busy.is_none();
    for (key, label, kind) in data::PACKAGE_NOTES {
        let rows: Vec<_> = app.packages.iter().filter(|r| r.manifest.name == key).collect();
        if rows.is_empty() {
            continue;
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(18.0).color(p.text));
            ui.label(RichText::new(t(kind)).color(p.muted));
        });
        for row in rows {
            ui.horizontal(|ui| {
                ui.set_min_height(44.0);
                ui.label(RichText::new(&row.manifest.version).monospace().color(p.text));
                if row.installed {
                    ui.label(RichText::new(t("Installed")).color(p.good));
                } else {
                    if row.update {
                        ui.label(RichText::new(t("Update")).color(p.link));
                    }
                    if ui.add_enabled(idle, plain(&t("Install"))).clicked() {
                        install = Some(row.manifest.clone());
                    }
                }
            });
        }
    }
    if app.packages.is_empty() {
        note(
            ui,
            p,
            &t("No package list was found. The packages folder should hold the .toml files that come with ZeeZou."),
        );
    }
    if let Some(manifest) = install {
        app.install(ui.ctx(), manifest);
    }
}

fn mail_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette) {
    title(ui, p, &t("Mail"));
    muted(ui, p, &t("Email sent by your sites is caught here and never leaves this computer."));
    ui.add_space(8.0);
    let o = &app.overview;
    if !o.mail_installed {
        note(ui, p, &t("Mailpit is not installed. Install it in Packages to catch email."));
        if ui.add(plain(&t("Open Packages"))).clicked() {
            app.go(View::Packages);
        }
        return;
    }
    let (url, running) = (o.mail_url.clone(), o.mail_running);
    if running {
        ui.label(RichText::new(t("Mailpit is running.")).size(18.0).color(p.good));
        if ui.add(primary(&t("Open Mailpit"))).clicked() {
            open_link(ui, &url);
        }
        ui.label(RichText::new(&url).monospace().color(p.muted));
    } else {
        ui.label(RichText::new(t("Mailpit is stopped.")).size(18.0).color(p.text));
        if ui.add_enabled(app.busy.is_none(), primary(&t("Start Mailpit"))).clicked() {
            app.service(ui.ctx(), "mailpit", true);
        }
    }
    ui.add_space(8.0);
    muted(
        ui,
        p,
        &t("A framework that sends email by SMTP uses host 127.0.0.1 and port 1025, with no user name or password."),
    );
}

fn backups_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette) {
    title(ui, p, &t("Backups"));
    muted(
        ui,
        p,
        &t(
            "Updates never touch your database files. Before a different MySQL version opens them, a copy is saved here.",
        ),
    );
    ui.add_space(8.0);
    if ui.add_enabled(app.busy.is_none(), primary(&t("Back up now"))).clicked() {
        app.backup(ui.ctx());
    }
    muted(ui, p, &t("Saves every database as a SQL file in the exports folder. Users and passwords are not saved."));
    for (heading, dir) in [
        ("Copies made before a MySQL version change", app.layout.backups()),
        ("Exported databases", app.layout.exports()),
    ] {
        ui.add_space(14.0);
        ui.label(RichText::new(t(heading)).size(18.0).color(p.text));
        let list = tree::entries(app, &dir);
        if list.is_empty() {
            muted(ui, p, &t("None yet."));
        }
        for entry in list {
            ui.label(RichText::new(&entry.name).monospace().color(p.text));
        }
        if dir.is_dir() && ui.add(plain(&t("Open this folder"))).clicked() {
            open_folder(&dir);
        }
    }
    ui.add_space(14.0);
    muted(ui, p, &t("To export your databases, use zez db export. To bring them back, use zez db import."));
}

fn settings_page(app: &mut ZeezouApp, ui: &mut Ui, p: &Palette) {
    title(ui, p, &t("Settings"));
    muted(ui, p, &t("Changes are saved as you make them. Settings that are not ready are dimmed."));
    ui.add_space(16.0);
    let later = |ui: &mut Ui, label: &str, detail: &str| {
        ui.add_enabled(false, egui::Checkbox::new(&mut false, label));
        ui.label(RichText::new(detail).size(13.0).color(p.muted));
    };
    // Three cards side by side when there is room, and one under the other when there is not.
    let wide = ui.available_width() >= 812.0;
    let width = if wide { (ui.available_width() - 32.0) / 3.0 } else { ui.available_width() };
    let layout =
        if wide { egui::Layout::left_to_right(egui::Align::Min) } else { egui::Layout::top_down(egui::Align::Min) };
    ui.with_layout(layout, |ui| {
        ui.spacing_mut().item_spacing = vec2(16.0, 16.0);
        card(ui, p, width, wide, |ui| {
            ui.label(RichText::new(t("General")).size(19.0).color(p.text));
            ui.label(t("Language"));
            let mut language = app.settings.app.language.clone();
            let language_before = language.clone();
            ComboBox::from_id_salt("language")
                .selected_text(match language.as_str() {
                    "en" => "English".to_string(),
                    "id" => "Bahasa Indonesia".to_string(),
                    _ => t("Same as Windows"),
                })
                .width(220.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut language, String::new(), t("Same as Windows"));
                    ui.selectable_value(&mut language, "en".to_string(), "English");
                    ui.selectable_value(&mut language, "id".to_string(), "Bahasa Indonesia");
                });
            if language != language_before {
                app.set_language(&language);
            }
            ui.label(t("Theme"));
            let mut theme_value =
                if app.settings.app.theme.is_empty() { "light".to_string() } else { app.settings.app.theme.clone() };
            let before = theme_value.clone();
            ComboBox::from_id_salt("theme")
                .selected_text(match theme_value.as_str() {
                    "system" => t("Same as system"),
                    "dark" => t("Dark"),
                    _ => t("Light"),
                })
                .width(220.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut theme_value, "system".to_string(), t("Same as system"));
                    ui.selectable_value(&mut theme_value, "light".to_string(), t("Light"));
                    ui.selectable_value(&mut theme_value, "dark".to_string(), t("Dark"));
                });
            if theme_value != before {
                ui.ctx().set_theme(theme::preference(&theme_value));
                app.settings.app.theme = theme_value;
                if let Err(e) = app.layout.save_settings(&app.settings) {
                    app.say(false, format!("{e:#}"));
                }
            }
            let mut sign_in = app.sign_in;
            if ui.checkbox(&mut sign_in, t("Open ZeeZou when the computer starts")).changed() {
                app.set_sign_in(sign_in);
            }
            let mut to_tray = app.settings.app.close_to_tray;
            if ui.checkbox(&mut to_tray, t("Keep ZeeZou in the tray when the window is closed")).changed() {
                app.set_close_to_tray(to_tray);
            }
            let mut auto_start = app.settings.app.auto_start;
            if ui.checkbox(&mut auto_start, t("Start services when ZeeZou opens")).changed() {
                app.set_auto_start(auto_start);
            }
        });

        card(ui, p, width, wide, |ui| {
            ui.label(RichText::new(t("Sites")).size(19.0).color(p.text));
            ui.label(t("Web port"));
            ui.add(field(&mut app.port_text, 120.0));
            if small_button(ui, true, &t("Save port")) {
                match app.port_text.trim().parse::<u16>() {
                    Ok(port) if port >= 1024 => {
                        app.settings.ports.http = port;
                        match app.layout.save_settings(&app.settings) {
                            Ok(()) => {
                                app.refresh();
                                let later = if app.overview.running {
                                    t(" Stop and start the services to use it.")
                                } else {
                                    String::new()
                                };
                                app.say(true, tf("The web port is {}.{}", &[&port.to_string(), &later]));
                            }
                            Err(e) => app.say(false, format!("{e:#}")),
                        }
                    }
                    _ => app.say(false, t("Use a number from 1024 to 65535 for the web port.")),
                }
            }
            later(ui, &t("Site addresses ending in .test"), &t("Needs admin rights. Planned for version 0.5."));
            later(ui, &t("Use HTTPS"), &t("Needs admin rights. Planned for version 0.5."));
        });

        card(ui, p, width, wide, |ui| {
            ui.label(RichText::new(t("Files and updates")).size(19.0).color(p.text));
            ui.label(t("Editor"));
        ui.add(field(&mut app.editor_text, 260.0));
        ui.label(RichText::new(t("Leave it empty to use the program that the system picks for each file. A full path or a name such as code works.")).size(13.0).color(p.muted));
        if small_button(ui, true, &t("Save editor")) {
            app.save_editor();
        }
            let mut check = app.settings.app.check_updates;
            if ui.checkbox(&mut check, t("Check for updates automatically")).changed() {
                app.set_check_updates(check);
            }
            ui.label(
                RichText::new(t("This asks github.com for the newest version. Nothing about you is sent."))
                    .size(13.0)
                    .color(p.muted),
            );
            if small_button(ui, !app.checking, &t("Check now")) {
                app.check_updates(ui.ctx(), true);
            }
        });
    });
}
