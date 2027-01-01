//! What the screens show, read from the core, and the jobs that take a while.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::thread;

use anyhow::{Result, bail};
use eframe::egui;
use zeezou_core::layout::Layout;
use zeezou_core::manifest::{self, Manifest, series, version_key};
use zeezou_core::selfupdate::{self, Latest};
use zeezou_core::{daemon, db, install, services, sys, update};

use crate::i18n::{t, tf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Running,
    Stopped,
    /// It should be running, but nothing listens on its port.
    Down,
}

pub struct ServiceRow {
    /// `nginx`, `mailpit`, `php-8.4.14`, or `mysql-8.4`: what `zez start` and `zez stop` call it.
    pub id: String,
    pub name: String,
    pub version: String,
    pub port: u16,
    pub status: Status,
}

pub struct SiteRow {
    pub name: String,
    pub url: String,
    pub php: String,
    pub mysql: String,
}

#[derive(Default)]
pub struct Overview {
    /// The background process is alive.
    pub running: bool,
    /// It is alive, but not ready yet.
    pub starting: bool,
    pub services: Vec<ServiceRow>,
    pub sites: Vec<SiteRow>,
    pub mail_installed: bool,
    /// Mailpit is installed and its service runs.
    pub mail_running: bool,
    pub mail_url: String,
    /// What the web server listens on, for the settings page.
    pub http_port: u16,
    /// Why nothing can start, in words for the person.
    pub problem: Option<String>,
    /// Programs that are not installed (`php`, `nginx`, `mysql`). The sites are still listed.
    pub missing: Vec<String>,
    /// phpMyAdmin is installed. It is served at `phpmyadmin.localhost` after the next start.
    pub phpmyadmin: bool,
    /// Adminer is installed. It is served at `adminer.localhost` after the next start.
    pub adminer: bool,
}

impl Overview {
    pub fn running_count(&self) -> usize {
        self.services.iter().filter(|s| s.status == Status::Running).count()
    }

    pub fn version_of(&self, name: &str) -> Option<&str> {
        self.services.iter().find(|s| s.name == name).map(|s| s.version.as_str())
    }
}

/// The core tells a person to type a command. In the app the way is the Packages page.
pub fn for_the_app(text: &str) -> String {
    match text.find(". Run: zez ") {
        Some(end) => format!("{}. {}", &text[..end], t("Open Packages to install it.")),
        None => text.to_string(),
    }
}

/// Reads what is running now, or what a start would run.
pub fn overview(layout: &Layout) -> Overview {
    let mut o = Overview { running: daemon::is_running(layout), ..Overview::default() };
    let settings = match layout.settings() {
        Ok(settings) => settings,
        Err(e) => {
            o.problem = Some(for_the_app(&format!("{e:#}")));
            return o;
        }
    };
    o.http_port = settings.ports.http;
    o.phpmyadmin = services::installed(layout, "phpmyadmin").is_ok_and(|found| !found.is_empty());
    o.adminer = services::installed(layout, "adminer").is_ok_and(|found| !found.is_empty());
    if o.running {
        match daemon::read_state(layout) {
            Some(state) if state.phase == daemon::Phase::Running => {
                let listening = sys::listeners();
                o.services = state
                    .services
                    .iter()
                    .map(|s| ServiceRow {
                        id: s.id.clone(),
                        name: s.name.clone(),
                        version: s.version.clone(),
                        port: s.port,
                        status: match s.status {
                            daemon::ServiceStatus::Stopped => Status::Stopped,
                            daemon::ServiceStatus::Running if listening.iter().any(|(port, _)| *port == s.port) => {
                                Status::Running
                            }
                            daemon::ServiceStatus::Running => Status::Down,
                        },
                    })
                    .collect();
                o.sites = state
                    .sites
                    .iter()
                    .map(|s| SiteRow {
                        name: s.name.clone(),
                        url: s.url.clone(),
                        php: s.php.clone(),
                        mysql: s.mysql.clone(),
                    })
                    .collect();
                o.mail_installed = !state.mail_url.is_empty();
                o.mail_running = o.services.iter().any(|s| s.id == "mailpit" && s.status == Status::Running);
                o.mail_url = state.mail_url;
                return o;
            }
            _ => {
                o.starting = true;
                return o;
            }
        }
    }
    let plan = match services::preview(layout) {
        Ok(plan) => plan,
        Err(e) => {
            o.problem = Some(for_the_app(&format!("{e:#}")));
            return o;
        }
    };
    let ports = match services::ports(&settings.ports, plan.php.len(), plan.mysql.len()) {
        Ok(ports) => ports,
        Err(e) => {
            o.problem = Some(for_the_app(&format!("{e:#}")));
            return o;
        }
    };
    o.missing = plan.missing.clone();
    let mut row = |id: String, name: &str, version: &str, port: u16| {
        if version.is_empty() {
            return; // not installed: no card for it
        }
        let (name, version) = (name.into(), version.into());
        o.services.push(ServiceRow { id, name, version, port, status: Status::Stopped });
    };
    for (app, port) in plan.mysql.iter().zip(&ports.mysql) {
        row(format!("mysql-{}", series(&app.version)), "MySQL", &app.version, *port);
    }
    if let Some(app) = &plan.postgres {
        row(
            format!("postgres-{}", zeezou_core::postgres::major(&app.version)),
            "PostgreSQL",
            &app.version,
            ports.postgres,
        );
    }
    if let Some(app) = &plan.redis {
        row("redis".into(), "Redis", &app.version, ports.redis);
    }
    if let Some(app) = &plan.mailpit {
        row("mailpit".into(), "Mailpit", &app.version, ports.mail);
    }
    for (app, port) in plan.php.iter().zip(&ports.php) {
        row(format!("php-{}", app.version), "PHP", &app.version, *port);
    }
    row("nginx".into(), "Nginx", &plan.nginx.version, ports.http);
    o.mail_installed = plan.mailpit.is_some();
    o.mail_url = format!("http://127.0.0.1:{}", ports.mail);
    o.sites = plan
        .sites
        .iter()
        .map(|s| SiteRow {
            name: s.name.clone(),
            url: format!("http://{}.localhost:{}", s.name, ports.http),
            php: plan.php[s.php].version.clone(),
            mysql: plan.mysql[s.mysql].version.clone(),
        })
        .collect();
    o
}

pub struct PackageRow {
    pub manifest: Manifest,
    pub installed: bool,
    /// A newer version of what is installed, inside the same series.
    pub update: bool,
    /// Extensions that ZeeZou offers and that the installed PHP does not have yet, such as `redis`.
    pub missing: Vec<String>,
}

pub const PACKAGE_NOTES: [(&str, &str, &str); 8] = [
    ("nginx", "Nginx", "Web server"),
    ("php", "PHP", "Programming language"),
    ("mysql", "MySQL", "Database"),
    ("postgresql", "PostgreSQL", "Database"),
    ("redis", "Redis", "Cache"),
    ("mailpit", "Mailpit", "Email testing"),
    ("phpmyadmin", "phpMyAdmin", "Database manager"),
    ("adminer", "Adminer", "Database manager"),
];

/// Every package that the manifests offer, newest first.
pub fn packages(layout: &Layout) -> Vec<PackageRow> {
    let pending = update::pending(layout, &[]).unwrap_or_default();
    let mut rows: Vec<PackageRow> = manifest::list(&layout.packages())
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let dir = layout.apps().join(&m.name).join(&m.version);
            let installed = dir.is_dir();
            let missing = if installed { m.missing_extensions(&dir) } else { Vec::new() };
            PackageRow {
                installed,
                update: pending.iter().any(|p| p.manifest.name == m.name && p.manifest.version == m.version),
                missing: missing.iter().map(|e| e.name.clone()).collect(),
                manifest: m,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        let order = |n: &str| PACKAGE_NOTES.iter().position(|(k, _, _)| *k == n).unwrap_or(usize::MAX);
        order(&a.manifest.name)
            .cmp(&order(&b.manifest.name))
            .then(version_key(&b.manifest.version).cmp(&version_key(&a.manifest.version)))
    });
    rows
}

/// The MySQL series that have data and a program that can read it.
pub fn series_with_data(layout: &Layout) -> Vec<String> {
    installed_series(layout, "mysql").into_iter().filter(|s| layout.mysql_data(s).is_dir()).collect()
}

/// Exports the databases of each MySQL series to `data/exports`.
fn backup_all(layout: &Layout) -> Result<String> {
    let all = series_with_data(layout);
    if all.is_empty() {
        bail!("{}", t("There is no MySQL data to back up yet."));
    }
    let (mut lines, mut failed) = (Vec::new(), false);
    for series in all {
        match db::export(layout, Some(&series), None) {
            Ok(path) => {
                let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                lines.push(format!("MySQL {series}: {name}"));
            }
            Err(e) if format!("{e:#}").contains(db::NOTHING_TO_EXPORT) => {
                lines.push(tf("MySQL {}: no databases yet.", &[&series]));
            }
            Err(e) => {
                failed = true;
                lines.push(format!("MySQL {series}: {e:#}"));
            }
        }
    }
    if failed {
        bail!("{}", lines.join("\n"))
    } else {
        Ok(format!("{}\n{}", t("Saved in data/exports."), lines.join("\n")))
    }
}

/// The installed series of a package, such as `8.4`, newest first.
pub fn installed_series(layout: &Layout, name: &str) -> Vec<String> {
    let mut found: Vec<String> =
        services::installed(layout, name).unwrap_or_default().iter().map(|a| series(&a.version)).collect();
    found.sort_by_key(|s| std::cmp::Reverse(version_key(s)));
    found.dedup();
    found
}

const SIGN_IN_NAME: &str = "Zeezou";

/// What Windows is told to run at sign-in: this program, in quotes.
fn sign_in_command() -> Option<String> {
    std::env::current_exe().ok().map(|exe| format!("\"{}\"", exe.display()))
}

/// Windows opens this app when the user signs in.
/// Cleans what a person typed as the editor: no spaces around it, and no quotes, as Explorer adds them
/// when a path is copied. A path must be a file that exists. A bare name such as `code` is looked up
/// by the system when it is used. `None` is a path that does not exist.
pub fn clean_editor(text: &str) -> Option<String> {
    let text = text.trim().trim_matches('"').trim();
    let is_path = text.contains(['/', '\\']);
    (text.is_empty() || !is_path || std::path::Path::new(text).is_file()).then(|| text.to_string())
}

/// Opens a file or a folder. With an editor, that program gets the path. Without one, the system picks.
pub fn open_path(path: &std::path::Path, editor: &str) -> std::io::Result<()> {
    let opener = if !editor.is_empty() {
        editor
    } else if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener).arg(path).spawn().map(|_| ())
}

pub fn sign_in_enabled() -> bool {
    sign_in_command().is_some_and(|command| sys::registry_get(sys::RUN_KEY, SIGN_IN_NAME).as_deref() == Some(&command))
}

pub fn set_sign_in(on: bool) -> Result<()> {
    let command = sign_in_command();
    let value = if on { Some(command.ok_or_else(|| anyhow::anyhow!("cannot find this program"))?) } else { None };
    sys::registry_set(sys::RUN_KEY, SIGN_IN_NAME, value.as_deref())
}

pub enum Job {
    Start,
    Stop,
    Install(Box<Manifest>),
    /// Save every database of every MySQL series as a SQL file.
    Backup,
    /// Download a newer version of ZeeZou, check it, put it in place, and ask the app to start again.
    SelfUpdate(Latest),
    /// Start or stop one service, by its id.
    Service {
        id: String,
        start: bool,
    },
}

pub struct Done {
    pub ok: bool,
    pub text: String,
    /// The app must end now, because a new version takes over.
    pub restart: bool,
}

/// The version that runs. Debug builds can say another one with ZEZ_APP_VERSION, to try an update.
pub fn current_version() -> String {
    #[cfg(debug_assertions)]
    if let Ok(version) = std::env::var("ZEZ_APP_VERSION") {
        return version;
    }
    env!("CARGO_PKG_VERSION").to_string()
}

fn zez_exe() -> Result<PathBuf> {
    let exe = std::env::current_exe()?.with_file_name(sys::exe("zez"));
    if !exe.is_file() {
        bail!("{} was not found next to the app: {}", sys::exe("zez"), exe.display());
    }
    Ok(exe)
}

/// What a check for a newer version of ZeeZou found.
pub struct CheckResult {
    /// The person asked for it, so every answer is shown, also "nothing new" and a failure.
    pub manual: bool,
    pub outcome: Result<Option<Latest>, String>,
}

/// Asks GitHub for the newest version on another thread. The app stays free meanwhile.
pub fn spawn_check(ctx: &egui::Context, manual: bool, tx: &Sender<CheckResult>) {
    let (ctx, tx) = (ctx.clone(), tx.clone());
    thread::spawn(move || {
        let outcome = selfupdate::check(&current_version()).map_err(|e| format!("{e:#}"));
        let _ = tx.send(CheckResult { manual, outcome });
        ctx.request_repaint();
    });
}

/// Runs a job on another thread, and sends what came of it.
pub fn spawn(ctx: &egui::Context, layout: &Layout, job: Job, tx: &Sender<Done>) {
    let (ctx, layout, tx) = (ctx.clone(), layout.clone(), tx.clone());
    thread::spawn(move || {
        let mut restart = false;
        let outcome: Result<String> = match job {
            Job::SelfUpdate(latest) => std::env::current_exe().map_err(Into::into).and_then(|exe| {
                // The path is taken now, before the file is renamed.
                selfupdate::apply(&layout, &exe, &latest, &current_version())?;
                selfupdate::restart(&exe)?;
                restart = true;
                Ok(tf("ZeeZou {} is installed.", &[&latest.version]))
            }),
            Job::Start => zez_exe().and_then(|exe| daemon::start(&layout, &exe)).map(|state| {
                let mut text = t("The services are running.");
                for note in &state.notes {
                    text.push('\n');
                    text.push_str(note);
                }
                text
            }),
            Job::Stop => daemon::stop(&layout).map(|was_running| {
                if was_running { t("The services are stopped.") } else { t("ZeeZou was not running.") }
            }),
            Job::Backup => backup_all(&layout),
            Job::Service { id, start } => zez_exe().and_then(|exe| {
                if start {
                    let started = daemon::start_services(&layout, &exe, std::slice::from_ref(&id))?;
                    Ok(if started.is_empty() {
                        tf("{} was already running.", &[&id])
                    } else {
                        tf("Started {}.", &[&id])
                    })
                } else {
                    let stopped = daemon::stop_services(&layout, std::slice::from_ref(&id))?;
                    Ok(if stopped.is_empty() {
                        tf("{} was already stopped.", &[&id])
                    } else {
                        tf("Stopped {}.", &[&id])
                    })
                }
            }),
            Job::Install(m) => {
                let had_it = layout.apps().join(&m.name).join(&m.version).is_dir();
                install::install_manifest(&layout, &m).map(|()| {
                    if had_it && !m.extensions.is_empty() {
                        t("The extension is added. Press Stop all, then Start all, to use it.")
                    } else {
                        tf("Installed {} {}.", &[&m.name, &m.version])
                    }
                })
            }
        };
        let done = match outcome {
            Ok(text) => Done { ok: true, text, restart },
            Err(e) => Done { ok: false, text: for_the_app(&format!("{e:#}")), restart: false },
        };
        let _ = tx.send(done);
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::{clean_editor, for_the_app, open_path};

    #[test]
    fn the_editor_is_cleaned_and_a_missing_file_is_refused() {
        assert_eq!(clean_editor("  code  ").as_deref(), Some("code"));
        assert_eq!(clean_editor("").as_deref(), Some(""));
        let here = std::env::current_exe().unwrap();
        let typed = format!("  \"{}\"  ", here.display());
        assert_eq!(clean_editor(&typed).as_deref(), Some(here.to_str().unwrap()));
        assert_eq!(clean_editor("C:/nowhere/at/all/editor.exe"), None);
    }

    /// A stand-in editor that writes down the file that it was given.
    #[cfg(windows)]
    fn stand_in_editor(dir: &std::path::Path, log: &std::path::Path) -> std::path::PathBuf {
        let editor = dir.join("editor.bat");
        std::fs::write(&editor, format!("@echo %~1>> \"{}\"\r\n", log.display())).unwrap();
        editor
    }

    #[cfg(unix)]
    fn stand_in_editor(dir: &std::path::Path, log: &std::path::Path) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let editor = dir.join("editor.sh");
        std::fs::write(&editor, format!("#!/bin/sh\necho \"$1\" >> '{}'\n", log.display())).unwrap();
        std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o755)).unwrap();
        editor
    }

    #[test]
    fn a_file_is_given_to_the_editor_that_was_chosen() {
        let dir = std::env::temp_dir().join(format!("zez-editor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log.txt");
        let editor = stand_in_editor(&dir, &log);
        let target = dir.join("some file.php");
        open_path(&target, editor.to_str().unwrap()).unwrap();
        // The editor runs on its own, so wait for it, but not for long.
        let started = std::time::Instant::now();
        while !log.exists() && started.elapsed() < std::time::Duration::from_secs(10) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(std::fs::read_to_string(&log).unwrap().trim(), target.to_str().unwrap());
        // A program that is not there is an error that can be shown.
        assert!(open_path(&target, "C:/nowhere/at/all/editor.exe").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_command_hint_becomes_a_pointer_to_packages() {
        assert_eq!(
            for_the_app("php is not installed. Run: zez install php"),
            "php is not installed. Open Packages to install it."
        );
        assert_eq!(for_the_app("Nothing to change."), "Nothing to change.");
    }
}
