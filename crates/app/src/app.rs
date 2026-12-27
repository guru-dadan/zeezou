//! The main window: the header, the sidebar, the footer, and the page in the middle.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Button, CentralPanel, Frame, Margin, Panel, RichText, ScrollArea, Stroke, Ui, vec2};
use zeezou_core::layout::{Layout, Settings};
use zeezou_core::manifest::Manifest;
use zeezou_core::selfupdate::Latest;
use zeezou_core::services;
use zeezou_core::sys;

use crate::data::{self, CheckResult, Done, Job, Overview, PackageRow};
use crate::i18n::{self, t, tf};
use crate::theme::{self, Palette};
use crate::tray::{Command, Tray};
use crate::{tree, views, widgets};

#[derive(Clone, PartialEq, Eq)]
pub enum View {
    Home,
    Services,
    Sites,
    Site(String),
    Packages,
    Mail,
    Backups,
    Settings,
    Php,
    Folder(PathBuf),
    File(PathBuf),
}

/// What the person was about to do when a file had changes that are not saved.
#[derive(Clone, PartialEq, Eq)]
pub enum Leave {
    /// Go to another page.
    Page(View),
    /// Close the window, or end the app.
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Save,
    Discard,
    Stay,
}

pub struct Banner {
    pub ok: bool,
    pub text: String,
}

pub struct ZeezouApp {
    pub layout: Layout,
    pub view: View,
    pub overview: Overview,
    pub packages: Vec<PackageRow>,
    pub settings: Settings,
    pub busy: Option<String>,
    pub banner: Option<Banner>,
    pub tree_open: HashSet<PathBuf>,
    pub dir_cache: HashMap<PathBuf, Vec<tree::Entry>>,
    /// The file that the page shows, with the changes that are typed in it.
    pub file: tree::OpenFile,
    /// What the person wanted to do while the file has changes that are not saved. It waits for an answer.
    pub leaving: Option<Leave>,
    pub new_site: String,
    pub port_text: String,
    /// What is typed in the field for the editor in Settings.
    pub editor_text: String,
    /// Windows opens the app at sign-in.
    pub sign_in: bool,
    pub tray: Tray,
    /// The icon of the app, shown in the header.
    logo: egui::TextureHandle,
    /// The window was hidden in the tray, and this is the app that runs there.
    pub hidden: bool,
    /// Set when the app is really to end, so that a request to close the window is not turned into hiding it.
    pub quitting: bool,
    /// A newer version of ZeeZou that GitHub told about.
    pub update: Option<Latest>,
    /// The person closed the note about it, until the app opens again.
    pub update_hidden: bool,
    /// A check for a newer version is on its way.
    pub checking: bool,
    auto_started: bool,
    update_asked: bool,
    check_tx: Sender<CheckResult>,
    check_rx: Receiver<CheckResult>,
    refreshed: Instant,
    #[cfg(debug_assertions)]
    pub dev: crate::devshot::Dev,
    done_tx: Sender<Done>,
    done_rx: Receiver<Done>,
}

impl ZeezouApp {
    pub fn new(cc: &eframe::CreationContext<'_>, layout: Layout, guard: &sys::Guard) -> Self {
        let (done_tx, done_rx) = channel();
        let (check_tx, check_rx) = channel();
        let settings = layout.settings().unwrap_or_default();
        theme::apply(&cc.egui_ctx, &settings.app.theme);
        i18n::set(i18n::resolve(&settings.app.language, &sys::system_language()));
        let tray = Tray::new(&cc.egui_ctx, guard);
        let logo = cc.egui_ctx.load_texture(
            "logo",
            egui::ColorImage::from_rgba_unmultiplied([64, 64], &crate::icon::render(64, crate::icon::Dot::None)),
            egui::TextureOptions::LINEAR,
        );
        let tree_open = ["", "apps", "apps/php", "www"].iter().map(|p| layout.root.join(p)).collect();
        let mut app = ZeezouApp {
            overview: Overview::default(),
            packages: Vec::new(),
            settings,
            view: View::Home,
            busy: None,
            banner: None,
            tree_open,
            dir_cache: HashMap::new(),
            file: tree::OpenFile::default(),
            leaving: None,
            new_site: String::new(),
            port_text: String::new(),
            editor_text: String::new(),
            sign_in: false,
            tray,
            logo,
            hidden: false,
            quitting: false,
            update: None,
            update_hidden: false,
            checking: false,
            auto_started: false,
            update_asked: false,
            check_tx,
            check_rx,
            refreshed: Instant::now(),
            #[cfg(debug_assertions)]
            dev: crate::devshot::Dev::from_env(),
            done_tx,
            done_rx,
            layout,
        };
        app.refresh();
        app.port_text = app.overview.http_port.to_string();
        app.editor_text = app.settings.app.editor.clone();
        #[cfg(debug_assertions)]
        if let Some(view) = crate::devshot::initial_view(&app) {
            app.view = view;
            app.refresh();
        }
        app
    }

    /// Reads again what the pages show.
    pub fn refresh(&mut self) {
        self.overview = data::overview(&self.layout);
        self.packages = data::packages(&self.layout);
        self.settings = self.layout.settings().unwrap_or_default();
        self.sign_in = data::sign_in_enabled();
        self.dir_cache.clear();
        // What is typed is never replaced by what is on the disk.
        if let View::File(path) = &self.view
            && !self.file.dirty()
        {
            self.file = tree::OpenFile::load(path);
        }
        self.refreshed = Instant::now();
    }

    pub fn set_sign_in(&mut self, on: bool) {
        match data::set_sign_in(on) {
            Ok(()) => self.refresh(),
            Err(e) => self.say(false, format!("{e:#}")),
        }
    }

    pub fn set_auto_start(&mut self, on: bool) {
        self.settings.app.auto_start = on;
        if let Err(e) = self.layout.save_settings(&self.settings) {
            self.say(false, format!("{e:#}"));
        }
    }

    pub fn set_check_updates(&mut self, on: bool) {
        self.settings.app.check_updates = on;
        if let Err(e) = self.layout.save_settings(&self.settings) {
            self.say(false, format!("{e:#}"));
        }
    }

    /// Asks GitHub whether a newer version exists. `manual` shows every answer.
    pub fn check_updates(&mut self, ctx: &egui::Context, manual: bool) {
        if self.checking {
            return;
        }
        self.checking = true;
        data::spawn_check(ctx, manual, &self.check_tx);
    }

    fn poll_check(&mut self) {
        while let Ok(result) = self.check_rx.try_recv() {
            self.checking = false;
            match result.outcome {
                Ok(Some(latest)) => {
                    // The note at the top of the page says it, and stays until it is closed.
                    self.update_hidden = false;
                    self.update = Some(latest);
                }
                Ok(None) if result.manual => self.say(true, t("You have the latest version.")),
                Err(e) if result.manual => self.say(false, tf("Could not check for updates: {}", &[&e])),
                // A check that nobody asked for says nothing when it finds nothing or fails.
                _ => {}
            }
        }
    }

    /// Saves the editor that is typed in Settings. Empty means the program that the system picks.
    pub fn save_editor(&mut self) {
        match data::clean_editor(&self.editor_text) {
            Some(editor) => {
                self.editor_text = editor.clone();
                self.settings.app.editor = editor;
                match self.layout.save_settings(&self.settings) {
                    Ok(()) => self.say(true, t("The editor is saved.")),
                    Err(e) => self.say(false, format!("{e:#}")),
                }
            }
            None => self.say(false, t("That file does not exist. Check the path of the program.")),
        }
    }

    /// Opens a file or a folder with the editor, or with the program that the system picks.
    pub fn open_file(&mut self, path: &std::path::Path) {
        if let Err(e) = data::open_path(path, &self.settings.app.editor) {
            self.say(false, tf("Could not open it: {}", &[&e.to_string()]));
        }
    }

    /// Writes the file that the page shows. It returns whether it was saved.
    pub fn save_file(&mut self) -> bool {
        let View::File(path) = self.view.clone() else { return false };
        if !self.file.editable {
            return false;
        }
        // A settings file that cannot be read would be replaced by the defaults the next time the app saves.
        if path == self.layout.root.join("zeezou.toml")
            && let Err(e) = Layout::check_settings(&self.file.text)
        {
            self.say(false, tf("This is not valid settings, so it was not saved: {}", &[&e.to_string()]));
            return false;
        }
        match std::fs::write(&path, self.file.to_disk()) {
            Ok(()) => {
                self.file.disk = self.file.text.clone();
                self.refresh();
                self.say(true, t("The file is saved."));
                true
            }
            Err(e) => {
                self.say(false, tf("Could not save the file: {}", &[&e.to_string()]));
                false
            }
        }
    }

    pub fn set_close_to_tray(&mut self, on: bool) {
        self.settings.app.close_to_tray = on;
        if let Err(e) = self.layout.save_settings(&self.settings) {
            self.say(false, format!("{e:#}"));
        }
    }

    /// Brings the window back from the tray, or from the taskbar.
    pub fn show_window(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Hides the window. The app, the icon, and the services stay.
    pub fn hide_to_tray(&mut self, ctx: &egui::Context) {
        self.hidden = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    /// Ends the app for real. The services keep running, as when the window is closed.
    pub fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Ends the app, but asks first when a file has changes that are not saved.
    pub fn quit_asking(&mut self, ctx: &egui::Context) {
        if self.file.dirty() {
            self.leaving = Some(Leave::Close);
            // The question is in the window, so the window must be seen.
            self.show_window(ctx);
        } else {
            self.quit(ctx);
        }
    }

    /// The answer to the question that waits in `leaving`.
    pub fn resolve_leave(&mut self, ctx: &egui::Context, choice: Choice) {
        let Some(leave) = self.leaving.clone() else { return };
        if choice == Choice::Stay {
            self.leaving = None;
            return;
        }
        if choice == Choice::Save {
            // A file that could not be saved keeps the question open, with the reason in the banner.
            if !self.save_file() {
                return;
            }
        } else {
            self.file.text = self.file.disk.clone();
        }
        self.leaving = None;
        match leave {
            Leave::Page(view) => self.go(view),
            Leave::Close => self.quit(ctx),
        }
    }

    pub fn tray_command(&mut self, ctx: &egui::Context, command: Command) {
        match command {
            Command::Open => self.show_window(ctx),
            Command::StartAll if self.busy.is_none() => self.start(ctx),
            Command::StopAll if self.busy.is_none() => self.stop(ctx),
            Command::StartAll | Command::StopAll => {}
            Command::Quit => self.quit_asking(ctx),
        }
    }

    /// What the tray asked, and the close button of the window.
    fn poll_tray(&mut self, ctx: &egui::Context) {
        for command in self.tray.commands() {
            self.tray_command(ctx, command);
        }
        let close_asked = ctx.input(|i| i.viewport().close_requested());
        if close_asked && !self.quitting {
            if self.settings.app.close_to_tray && self.tray.active() {
                // The window only hides, so what is typed stays where it is.
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.hide_to_tray(ctx);
            } else if self.file.dirty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.quit_asking(ctx);
            }
        }
        self.tray.show(self.overview.running_count(), self.overview.services.len(), self.overview.starting);
    }

    pub fn set_language(&mut self, setting: &str) {
        self.settings.app.language = setting.to_string();
        i18n::set(i18n::resolve(setting, &sys::system_language()));
        if let Err(e) = self.layout.save_settings(&self.settings) {
            self.say(false, format!("{e:#}"));
        }
    }

    pub fn go(&mut self, view: View) {
        // A file with changes that are not saved is not left without asking.
        if self.file.dirty() && view != self.view {
            self.leaving = Some(Leave::Page(view));
            return;
        }
        self.leaving = None;
        self.banner = None;
        self.view = view;
        self.refresh();
    }

    pub fn say(&mut self, ok: bool, text: impl Into<String>) {
        self.banner = Some(Banner { ok, text: text.into() });
    }

    fn work(&mut self, ctx: &egui::Context, label: &str, job: Job) {
        self.busy = Some(label.to_string());
        self.banner = None;
        data::spawn(ctx, &self.layout, job, &self.done_tx);
    }

    /// Makes the site that is typed in the field of the Sites page.
    pub fn make_site(&mut self) {
        match services::create_site(&self.layout, &self.new_site) {
            Ok(name) => {
                self.new_site.clear();
                self.refresh();
                self.say(true, tf("{} was added to the www folder.", &[&name]));
            }
            Err(e) => self.say(false, format!("{e:#}")),
        }
    }

    /// Saves the PHP version or the MySQL series of one site. `default` removes the choice.
    pub fn choose_for_site(&mut self, package: &str, value: &str, site: &str) {
        match services::use_version(&self.layout, package, value, Some(site)) {
            Ok(_) => {
                self.refresh();
                let later =
                    if self.overview.running { t(" Stop and start the services to use it.") } else { String::new() };
                self.say(true, tf("Saved.{}", &[&later]));
            }
            Err(e) => self.say(false, data::for_the_app(&format!("{e:#}"))),
        }
    }

    pub fn start(&mut self, ctx: &egui::Context) {
        self.work(ctx, &t("Starting the services..."), Job::Start);
    }

    pub fn stop(&mut self, ctx: &egui::Context) {
        self.work(ctx, &t("Stopping the services..."), Job::Stop);
    }

    /// Starts or stops one service. If ZeeZou is not running, it starts with that service only.
    pub fn service(&mut self, ctx: &egui::Context, id: &str, start: bool) {
        let label = if start { t("Starting a service...") } else { t("Stopping a service...") };
        self.work(ctx, &label, Job::Service { id: id.to_string(), start });
    }

    pub fn backup(&mut self, ctx: &egui::Context) {
        self.work(ctx, &t("Backing up the databases..."), Job::Backup);
    }

    /// Downloads the newer version that GitHub told about, puts it in place, and starts the app again.
    pub fn update_now(&mut self, ctx: &egui::Context) {
        // The app restarts at the end, and what is typed would be lost.
        if self.file.dirty() {
            self.say(false, t("Save or revert the file first. The update restarts ZeeZou."));
            return;
        }
        if let Some(latest) = self.update.clone() {
            self.work(ctx, &t("Updating ZeeZou..."), Job::SelfUpdate(latest));
        }
    }

    pub fn install(&mut self, ctx: &egui::Context, manifest: Manifest) {
        self.work(ctx, &t("Installing..."), Job::Install(Box::new(manifest)));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(done) = self.done_rx.try_recv() {
            self.busy = None;
            self.say(done.ok, done.text);
            self.refresh();
            if done.restart {
                // A new version takes over: it waits for this process to end.
                self.quit(ctx);
            }
        }
    }

    /// The path in the header: each part is a button that goes there.
    fn crumbs(&self) -> Vec<(String, View)> {
        let root = &self.layout.root;
        let home = t("Computer");
        let one = |text: &str, view: View| vec![(text.to_string(), view)];
        match &self.view {
            View::Home => one(&home, View::Home),
            View::Services => one(&t("Services"), View::Services),
            View::Sites => one(&t("Sites"), View::Sites),
            View::Site(name) => vec![(t("Sites"), View::Sites), (name.clone(), self.view.clone())],
            View::Packages => one(&t("Packages"), View::Packages),
            View::Mail => one(&t("Mail"), View::Mail),
            View::Backups => one(&t("Backups"), View::Backups),
            View::Settings => one(&t("Settings"), View::Settings),
            View::Php => vec![(home, View::Home), (t("PHP versions"), View::Php)],
            View::Folder(path) | View::File(path) => {
                let mut crumbs = vec![(home, View::Home)];
                let mut walked = root.clone();
                for part in path.strip_prefix(root).iter().flat_map(|r| r.components()) {
                    walked.push(part);
                    let view = if walked.is_dir() { View::Folder(walked.clone()) } else { View::File(walked.clone()) };
                    crumbs.push((part.as_os_str().to_string_lossy().into_owned(), view));
                }
                crumbs
            }
        }
    }

    fn header(&mut self, ui: &mut Ui, p: &Palette) {
        Panel::top("header")
            .frame(Frame::new().fill(p.header).inner_margin(Margin::symmetric(20, 10)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // A soft square behind the icon, because its own square has the color of the header.
                    Frame::new().fill(p.header_soft).corner_radius(10).inner_margin(4).show(ui, |ui| {
                        ui.add(egui::Image::new((self.logo.id(), vec2(32.0, 32.0))));
                    });
                    ui.label(RichText::new("ZeeZou").size(23.0).color(theme::ON_HEADER));
                    ui.add_space(8.0);
                    Frame::new().fill(p.header_soft).corner_radius(8).inner_margin(Margin::symmetric(8, 0)).show(
                        ui,
                        |ui| {
                            ui.set_min_height(theme::TARGET);
                            ui.horizontal_centered(|ui| {
                                for (i, (text, view)) in self.crumbs().into_iter().enumerate() {
                                    if i > 0 {
                                        ui.label(RichText::new("/").monospace().color(theme::ON_HEADER));
                                    }
                                    let label = RichText::new(text).monospace().color(theme::ON_HEADER);
                                    if ui.add(Button::new(label).frame(false)).clicked() {
                                        self.go(view);
                                    }
                                }
                            });
                        },
                    );
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let idle = self.busy.is_none();
                        let current = self.view == View::Settings;
                        let settings = Button::new(RichText::new(t("Settings")).color(theme::ON_HEADER))
                            .fill(if current { p.header_soft } else { egui::Color32::TRANSPARENT })
                            .stroke(Stroke::new(1.5, theme::ON_HEADER))
                            .min_size(vec2(0.0, theme::TARGET));
                        if ui.add(settings).clicked() {
                            self.go(View::Settings);
                        }
                        let stop = Button::new(RichText::new(t("Stop all")).color(theme::ON_HEADER))
                            .fill(egui::Color32::TRANSPARENT)
                            .stroke(Stroke::new(1.5, theme::ON_HEADER))
                            .min_size(vec2(0.0, theme::TARGET));
                        if ui.add_enabled(idle, stop).clicked() {
                            self.stop(ui.ctx());
                        }
                        if ui.add_enabled(idle, views::primary(&t("Start all"))).clicked() {
                            self.start(ui.ctx());
                        }
                    });
                });
            });
    }

    fn footer(&mut self, ui: &mut Ui, p: &Palette) {
        let mut check = false;
        Panel::bottom("footer").frame(Frame::new().fill(p.sidebar).inner_margin(Margin::symmetric(20, 6))).show(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    let o = &self.overview;
                    let (running, total) = (o.running_count(), o.services.len());
                    // A dot and the words say the same thing, so the color is never the only sign.
                    let dot = if total > 0 && running == total {
                        p.good
                    } else if running > 0 {
                        theme::WARN
                    } else {
                        p.muted
                    };
                    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 5.0, dot);
                    let text = if o.starting {
                        t("Starting...")
                    } else {
                        tf("{} of {} services running", &[&running.to_string(), &total.to_string()])
                    };
                    ui.label(RichText::new(text).color(p.text));
                    if let Some(busy) = &self.busy {
                        ui.spinner();
                        ui.label(RichText::new(busy).color(p.muted));
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let label = if self.checking { t("Checking...") } else { t("Check for updates") };
                        let button = Button::new(label).min_size(vec2(0.0, theme::TARGET));
                        check = ui.add_enabled(!self.checking, button).clicked();
                        ui.label(RichText::new(tf("Version {}", &[&data::current_version()])).color(p.muted));
                    });
                });
            },
        );
        if check {
            self.check_updates(ui.ctx(), true);
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, p: &Palette) {
        Panel::left("sidebar")
            .default_size(300.0)
            .size_range(220.0..=520.0)
            .frame(Frame::new().fill(p.sidebar).inner_margin(8))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (text, view) in [
                    ("Services", View::Services),
                    ("Sites", View::Sites),
                    ("Packages", View::Packages),
                    ("Mail", View::Mail),
                    ("Backups", View::Backups),
                ] {
                    if widgets::row(ui, p, &t(text), self.view == view, vec2(ui.available_width(), 38.0), None)
                        .clicked()
                    {
                        self.go(view);
                    }
                }
                ui.add_space(6.0);
                ui.separator();
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| tree::show(self, ui, p));
            });
    }
}

impl eframe::App for ZeezouApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll(ui.ctx());
        self.poll_check();
        self.poll_tray(ui.ctx());
        // With the setting on, the app asks once, when it opens, whether a newer version exists.
        if !self.update_asked {
            self.update_asked = true;
            if self.settings.app.check_updates {
                self.check_updates(ui.ctx(), false);
            }
        }
        // With the setting on, opening the app starts the services, once.
        if !self.auto_started {
            self.auto_started = true;
            if self.settings.app.auto_start && !self.overview.running && self.overview.problem.is_none() {
                self.start(ui.ctx());
            }
        }
        #[cfg(debug_assertions)]
        crate::devshot::step(self, ui);
        if self.refreshed.elapsed() > Duration::from_millis(1500) {
            self.refresh();
        }
        ui.ctx().request_repaint_after(Duration::from_millis(1500));
        let p = theme::palette(ui);
        self.header(ui, p);
        self.footer(ui, p);
        self.sidebar(ui, p);
        CentralPanel::default().frame(Frame::new().fill(p.page).inner_margin(Margin::symmetric(32, 24))).show(
            ui,
            |ui| {
                views::update_note(self, ui, p);
                views::leave_note(self, ui, p);
                if let Some(banner) = &self.banner {
                    let (fill, color) =
                        if banner.ok { (p.note, p.note_text) } else { (theme::ERROR_BG, egui::Color32::WHITE) };
                    let text = banner.text.clone();
                    let mut close = false;
                    Frame::new().fill(fill).corner_radius(8).inner_margin(12).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(text).color(color));
                            if ui.add(Button::new(RichText::new(t("Close")).color(color)).frame(false)).clicked() {
                                close = true;
                            }
                        });
                    });
                    if close {
                        self.banner = None;
                    }
                    ui.add_space(8.0);
                }
                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| views::show(self, ui, p));
            },
        );
    }
}
