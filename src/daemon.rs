//! The background `zez` process that owns the services, and how the CLI talks to it.
//!
//! The lock file shows that it is alive, `state.toml` reports what it runs,
//! and a `stop` file asks it to shut down. No network port is opened for control.

use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::process::{Child, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};

use crate::layout::Layout;
use crate::manifest::series;
use crate::mysql;
use crate::services::{self, Plan, Ports};
use crate::win::{self, Job};

#[derive(Serialize, Deserialize, Default)]
pub struct State {
    pub phase: Phase,
    #[serde(default)]
    pub error: String,
    /// Mailpit's web page, empty when Mailpit is not installed.
    #[serde(default)]
    pub mail_url: String,
    #[serde(default)]
    pub sites: Vec<SiteState>,
    #[serde(default)]
    pub skipped: Vec<String>,
    /// Things that were done for the user, such as a backup.
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub services: Vec<ServiceState>,
}

#[derive(Serialize, Deserialize, Default, PartialEq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Starting,
    Running,
    Failed,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SiteState {
    pub url: String,
    pub php: String,
    pub mysql: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ServiceState {
    pub name: String,
    pub version: String,
    pub port: u16,
    /// For MySQL: the file that holds the root password.
    #[serde(default)]
    pub password_file: String,
}

/// Only one holder at a time: the file is opened without sharing.
fn try_lock(layout: &Layout) -> Option<File> {
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .share_mode(0)
        .open(layout.run().join("daemon.lock"))
        .ok()
}

pub fn is_running(layout: &Layout) -> bool {
    layout.run().join("daemon.lock").exists() && try_lock(layout).is_none()
}

pub fn read_state(layout: &Layout) -> Option<State> {
    toml::from_str(&fs::read_to_string(layout.run().join("state.toml")).ok()?).ok()
}

fn write_state(layout: &Layout, state: &State) -> Result<()> {
    let temp = layout.run().join("state.tmp");
    fs::write(&temp, toml::to_string(state)?)?;
    fs::rename(temp, layout.run().join("state.toml"))?;
    Ok(())
}

/// CLI side: check what can be checked, launch the background process, and wait for it.
pub fn start(layout: &Layout) -> Result<State> {
    layout.create_dirs()?;
    if is_running(layout) {
        bail!("Zeezou is already running. See: zez status");
    }
    let plan = services::plan(layout)?;
    services::check_runtime(&plan)?;
    let ports = services::ports(&layout.settings()?.ports, plan.php.len(), plan.mysql.len())?;
    services::check_ports(&plan, &ports)?;
    let _ = fs::remove_file(layout.run().join("state.toml"));
    let _ = fs::remove_file(layout.run().join("stop"));

    win::keep_std_handles_private();
    let log = File::create(layout.logs().join("zez.log"))?;
    let mut daemon = std::process::Command::new(std::env::current_exe()?)
        .arg("daemon")
        .env("ZEZ_HOME", &layout.root)
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .spawn()
        .context("cannot start the background process")?;

    // The first MySQL start creates its data folder, which can take minutes.
    let deadline = Instant::now() + Duration::from_secs(300);
    loop {
        if let Some(state) = read_state(layout) {
            match state.phase {
                Phase::Running => return Ok(state),
                Phase::Failed => bail!("{}", state.error),
                Phase::Starting => {}
            }
        }
        if daemon.try_wait()?.is_some() {
            bail!("The background process stopped. See {}", layout.logs().join("zez.log").display());
        }
        if Instant::now() > deadline {
            let _ = daemon.kill();
            bail!("Services did not start within 5 minutes. See the logs folder.");
        }
        sleep(Duration::from_millis(200));
    }
}

/// CLI side. Returns `false` when nothing was running.
pub fn stop(layout: &Layout) -> Result<bool> {
    if !is_running(layout) {
        return Ok(false);
    }
    fs::write(layout.run().join("stop"), "")?;
    let deadline = Instant::now() + Duration::from_secs(90);
    while is_running(layout) {
        if Instant::now() > deadline {
            bail!("Zeezou did not stop in time. See {}", layout.logs().join("zez.log").display());
        }
        sleep(Duration::from_millis(200));
    }
    Ok(true)
}

#[derive(Clone, Copy)]
enum Kind {
    /// Position in `Plan::mysql`.
    Mysql(usize),
    Php,
    Nginx,
    Mailpit,
}

struct Running {
    kind: Kind,
    name: String,
    child: Child,
}

/// Background side. Returns when asked to stop.
pub fn run(layout: &Layout) -> Result<()> {
    let _lock = try_lock(layout).context("another zez is already running")?;
    let job = Job::enclose_self()?;
    let plan = services::plan(layout)?;
    let ports = services::ports(&layout.settings()?.ports, plan.php.len(), plan.mysql.len())?;
    let mut running = Vec::new();
    let mut state = State::default();
    write_state(layout, &state)?;

    if let Err(e) = start_services(layout, &plan, &ports, &job, &mut running, &mut state) {
        shut_down(layout, &plan, &mut running);
        state.phase = Phase::Failed;
        state.error = format!("{e:#}");
        write_state(layout, &state)?;
        return Err(e);
    }
    state.phase = Phase::Running;
    write_state(layout, &state)?;

    let stop_file = layout.run().join("stop");
    while !stop_file.exists() {
        sleep(Duration::from_millis(300));
        // Collect exit codes, so a dead service is visible in the log.
        for service in &mut running {
            let _ = service.child.try_wait();
        }
    }
    shut_down(layout, &plan, &mut running);
    let _ = fs::remove_file(stop_file);
    let _ = fs::remove_file(layout.run().join("state.toml"));
    Ok(())
}

/// Waits until a process of ours listens on the port. A live process alone proves nothing.
fn wait_listening(job: &Job, service: &mut Running, port: u16, log: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if win::listeners().iter().any(|&(p, pid)| p == port && job.contains(pid)) {
            return Ok(());
        }
        if let Some(status) = service.child.try_wait()? {
            bail!("{} stopped while starting ({status}). See logs/{log}", service.name);
        }
        if Instant::now() > deadline {
            bail!("{} did not listen on port {port}. See logs/{log}", service.name);
        }
        sleep(Duration::from_millis(200));
    }
}

/// Starts the MySQL of one series and waits until it answers.
fn start_mysql(
    layout: &Layout,
    plan: &Plan,
    index: usize,
    ports: &Ports,
    job: &Job,
    running: &mut Vec<Running>,
    state: &mut State,
) -> Result<()> {
    let (app, port) = (&plan.mysql[index], ports.mysql[index]);
    let log = mysql::log_name(&series(&app.version));
    let started = mysql::start(layout, app, port)?;
    if let Some(backup) = &started.backup {
        eprintln!("{}", backup.describe());
        state.notes.push(backup.describe());
    }
    running.push(Running { kind: Kind::Mysql(index), name: "MySQL".into(), child: started.child });
    let service = running.last_mut().context("MySQL was not started")?;
    // MySQL opens its port before it has run the init file, so wait for a real answer too.
    let ready = wait_listening(job, service, port, &log)
        .and_then(|()| mysql::wait_ready(layout, app, &mut service.child, started.first_run));
    mysql::discard_init_file(layout, app);
    ready?;
    mysql::finish(layout, app)?;
    state.services.push(ServiceState {
        name: "MySQL".into(),
        version: app.version.clone(),
        port,
        password_file: layout.mysql_client(&series(&app.version)).display().to_string(),
    });
    Ok(())
}

fn start_services(
    layout: &Layout,
    plan: &Plan,
    ports: &Ports,
    job: &Job,
    running: &mut Vec<Running>,
    state: &mut State,
) -> Result<()> {
    let clock = Instant::now();
    let note = |step: &str| eprintln!("{:6.1}s {step}", clock.elapsed().as_secs_f32());
    note("starting");
    services::check_ports(plan, ports)?;
    note("ports are free");
    services::write_configs(layout, plan, ports)?;

    for index in 0..plan.mysql.len() {
        start_mysql(layout, plan, index, ports, job, running, state)?;
        note(&format!("MySQL {} ready", plan.mysql[index].version));
    }

    if let Some(app) = &plan.mailpit {
        let data = layout.data().join("mailpit");
        fs::create_dir_all(&data)?;
        let mut mailpit = services::command(&app.dir.join("mailpit.exe"), layout);
        mailpit
            .args(["--smtp", &format!("127.0.0.1:{}", ports.smtp)])
            .args(["--listen", &format!("127.0.0.1:{}", ports.mail)])
            .arg("--database")
            .arg(data.join("mailpit.db"))
            .arg("--log-file")
            .arg(layout.logs().join("mailpit.log"))
            // Mailpit otherwise asks GitHub about new versions.
            .env("MP_DISABLE_VERSION_CHECK", "true")
            // Refuse other Host names, so that a web page cannot read the mail by DNS rebinding.
            // Versions of Mailpit without this setting ignore it.
            .env("MP_ALLOWED_HOSTS", "127.0.0.1,localhost");
        launch(job, running, state, Kind::Mailpit, "Mailpit", &app.version, ports.mail, "mailpit.log", mailpit)?;
        let service = running.last_mut().context("Mailpit was not started")?;
        wait_listening(job, service, ports.smtp, "mailpit.log")?;
        state.mail_url = format!("http://127.0.0.1:{}", ports.mail);
    }

    for (app, &port) in plan.php.iter().zip(&ports.php) {
        let mut php = services::command(&app.dir.join("php-cgi.exe"), layout);
        php.arg("-c")
            .arg(services::php_ini(layout, &app.version))
            .args(["-b", &format!("127.0.0.1:{port}")])
            .env("PHP_FCGI_CHILDREN", "4")
            .env("PHP_FCGI_MAX_REQUESTS", "0");
        launch(job, running, state, Kind::Php, "PHP", &app.version, port, "php.log", php)?;
    }

    note("PHP ready");
    let nginx = services::nginx_command(layout, plan);
    launch(job, running, state, Kind::Nginx, "Nginx", &plan.nginx.version, ports.http, "nginx-error.log", nginx)?;
    note("Nginx ready");
    state.sites = plan
        .sites
        .iter()
        .map(|s| SiteState {
            url: format!("http://{}.localhost:{}", s.name, ports.http),
            php: plan.php[s.php].version.clone(),
            mysql: plan.mysql[s.mysql].version.clone(),
        })
        .collect();
    state.skipped = plan.skipped.clone();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn launch(
    job: &Job,
    running: &mut Vec<Running>,
    state: &mut State,
    kind: Kind,
    name: &str,
    version: &str,
    port: u16,
    log: &str,
    mut command: std::process::Command,
) -> Result<()> {
    let child = command.spawn().with_context(|| format!("cannot run {name}"))?;
    let mut service = Running { kind, name: name.into(), child };
    let ready = wait_listening(job, &mut service, port, log);
    running.push(service);
    ready?;
    state.services.push(ServiceState {
        name: name.into(),
        version: version.into(),
        port,
        password_file: String::new(),
    });
    Ok(())
}

/// Asks each service to finish its work. Anything left dies with the Job Object.
fn shut_down(layout: &Layout, plan: &Plan, running: &mut [Running]) {
    // Newest first: stop taking requests before the database goes away.
    for service in running.iter_mut().rev() {
        let asked = match service.kind {
            Kind::Nginx => {
                services::nginx_command(layout, plan).args(["-s", "quit"]).status().is_ok_and(|s| s.success())
            }
            Kind::Mysql(index) => {
                mysql::shutdown_command(layout, &plan.mysql[index]).status().is_ok_and(|s| s.success())
            }
            // Mailpit and php-cgi have no shutdown command, so they are simply ended.
            Kind::Php | Kind::Mailpit => false,
        };
        let deadline = Instant::now() + Duration::from_secs(if asked { 30 } else { 0 });
        while matches!(service.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            sleep(Duration::from_millis(100));
        }
        if matches!(service.child.try_wait(), Ok(None)) {
            if !matches!(service.kind, Kind::Php | Kind::Mailpit) {
                eprintln!("{} did not shut down cleanly and was ended.", service.name);
            }
            let _ = service.child.kill();
            let _ = service.child.wait();
        }
    }
}
