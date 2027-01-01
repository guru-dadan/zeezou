//! The background `zez` process that owns the services, and how the programs talk to it.
//!
//! The lock file shows that it is alive, `state.toml` reports what it runs, and a `stop` file asks it to
//! shut down. A file in `commands/` asks it to start or stop one service, and its answer comes back as a
//! file next to it. No network port is opened for control.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::layout::Layout;
use crate::manifest::series;
use crate::mysql;
use crate::services::{self, Plan, Ports};
use crate::sys::{self, Job};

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
    /// Every service that ZeeZou could run, started or not.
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
    #[serde(default)]
    pub name: String,
    pub url: String,
    pub php: String,
    pub mysql: String,
}

#[derive(Serialize, Deserialize, Default, PartialEq, Eq, Clone, Copy, Debug)]
#[serde(rename_all = "lowercase")]
pub enum ServiceStatus {
    #[default]
    Stopped,
    Running,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ServiceState {
    /// `nginx`, `mailpit`, `php-8.4.14`, or `mysql-8.4`.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub version: String,
    pub port: u16,
    /// For MySQL: the file that holds the root password.
    #[serde(default)]
    pub password_file: String,
    #[serde(default)]
    pub status: ServiceStatus,
}

/// Only one holder at a time.
fn try_lock(layout: &Layout) -> Option<File> {
    sys::lock_file(&layout.run().join("daemon.lock"))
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

// ---- The side that asks: the command and the app.

#[derive(Serialize, Deserialize)]
struct Order {
    action: String,
    service: String,
}

#[derive(Serialize, Deserialize)]
struct Outcome {
    ok: bool,
    #[serde(default)]
    message: String,
}

fn commands_dir(layout: &Layout) -> PathBuf {
    layout.run().join("commands")
}

/// Starts the background process. With `idle` it starts no service.
fn launch_daemon(layout: &Layout, daemon_exe: &Path, idle: bool) -> Result<Child> {
    let _ = fs::remove_file(layout.run().join("state.toml"));
    let _ = fs::remove_file(layout.run().join("stop"));
    sys::keep_std_handles_private();
    let log = File::create(layout.logs().join("zez.log"))?;
    let mut command = std::process::Command::new(daemon_exe);
    command.arg("daemon");
    if idle {
        command.arg("--idle");
    }
    command.env("ZEZ_HOME", &layout.root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(log);
    sys::background(&mut command);
    command.spawn().context("cannot start the background process")
}

fn wait_until_ready(layout: &Layout, daemon: &mut Child) -> Result<State> {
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

fn running_state(layout: &Layout) -> Result<State> {
    read_state(layout)
        .filter(|state| state.phase == Phase::Running)
        .context("ZeeZou is still starting. Try again in a moment.")
}

/// Starts every service. When ZeeZou already runs, it starts the ones that were stopped.
/// `daemon_exe` is a program that has the hidden `daemon` command: `zez.exe`.
pub fn start(layout: &Layout, daemon_exe: &Path) -> Result<State> {
    layout.create_dirs()?;
    if is_running(layout) {
        let state = running_state(layout)?;
        for service in state.services.iter().filter(|s| s.status == ServiceStatus::Stopped) {
            send(layout, "start", &service.id)?;
        }
        return running_state(layout);
    }
    let plan = services::plan(layout)?;
    services::check_runtime(&plan)?;
    let ports = services::ports(&layout.settings()?.ports, plan.php.len(), plan.mysql.len())?;
    services::check_ports(&plan, &ports)?;
    let mut daemon = launch_daemon(layout, daemon_exe, false)?;
    wait_until_ready(layout, &mut daemon)
}

/// Ends the background process, and with it every service. Returns `false` when nothing was running.
pub fn stop(layout: &Layout) -> Result<bool> {
    if !is_running(layout) {
        return Ok(false);
    }
    fs::write(layout.run().join("stop"), "")?;
    let deadline = Instant::now() + Duration::from_secs(90);
    while is_running(layout) {
        if Instant::now() > deadline {
            bail!("ZeeZou did not stop in time. See {}", layout.logs().join("zez.log").display());
        }
        sleep(Duration::from_millis(200));
    }
    Ok(true)
}

/// The ids that the names stand for: `php` is every PHP, `php-8.4` is the PHP of that series.
pub fn matching_ids(state: &State, wanted: &[String]) -> Result<Vec<String>> {
    let mut found: Vec<String> = Vec::new();
    for name in wanted {
        let hits: Vec<&str> = state
            .services
            .iter()
            .map(|s| s.id.as_str())
            .filter(|id| *id == name || id.strip_prefix(name.as_str()).is_some_and(|rest| rest.starts_with(['-', '.'])))
            .collect();
        if hits.is_empty() {
            let all: Vec<&str> = state.services.iter().map(|s| s.id.as_str()).collect();
            bail!("there is no service called '{name}'. The services are: {}", all.join(", "));
        }
        for id in hits {
            if !found.iter().any(|f| f == id) {
                found.push(id.to_string());
            }
        }
    }
    Ok(found)
}

/// Starts the named services. If ZeeZou is not running, it first starts without any service.
/// Returns the ids that were started. A service that already runs is left alone.
pub fn start_services(layout: &Layout, daemon_exe: &Path, wanted: &[String]) -> Result<Vec<String>> {
    layout.create_dirs()?;
    if !is_running(layout) {
        let plan = services::plan(layout)?;
        services::check_runtime(&plan)?;
        let mut daemon = launch_daemon(layout, daemon_exe, true)?;
        wait_until_ready(layout, &mut daemon)?;
    }
    let state = running_state(layout)?;
    let mut started = Vec::new();
    for id in matching_ids(&state, wanted)? {
        let stopped = state.services.iter().any(|s| s.id == id && s.status == ServiceStatus::Stopped);
        if stopped {
            send(layout, "start", &id)?;
            started.push(id);
        }
    }
    Ok(started)
}

/// Stops the named services and leaves the rest. Returns the ids that were stopped.
pub fn stop_services(layout: &Layout, wanted: &[String]) -> Result<Vec<String>> {
    if !is_running(layout) {
        return Ok(Vec::new());
    }
    let state = running_state(layout)?;
    let mut stopped = Vec::new();
    for id in matching_ids(&state, wanted)? {
        let running = state.services.iter().any(|s| s.id == id && s.status == ServiceStatus::Running);
        if running {
            send(layout, "stop", &id)?;
            stopped.push(id);
        }
    }
    Ok(stopped)
}

/// Leaves an order for the background process, and waits for its answer.
fn send(layout: &Layout, action: &str, service: &str) -> Result<()> {
    let dir = commands_dir(layout);
    fs::create_dir_all(&dir)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let name = format!("{stamp}-{}", std::process::id());
    let (temp, order, done) =
        (dir.join(format!("{name}.tmp")), dir.join(format!("{name}.cmd")), dir.join(format!("{name}.done")));
    fs::write(&temp, toml::to_string(&Order { action: action.into(), service: service.into() })?)?;
    // The file appears whole or not at all.
    fs::rename(&temp, &order)?;
    let deadline = Instant::now() + Duration::from_secs(300);
    loop {
        if let Ok(text) = fs::read_to_string(&done) {
            let _ = fs::remove_file(&done);
            let outcome: Outcome = toml::from_str(&text).context("cannot read the answer of ZeeZou")?;
            if outcome.ok {
                return Ok(());
            }
            bail!("{}", outcome.message);
        }
        if !is_running(layout) {
            let _ = fs::remove_file(&order);
            bail!("ZeeZou stopped before it answered.");
        }
        if Instant::now() > deadline {
            bail!("ZeeZou did not answer in 5 minutes. See {}", layout.logs().join("zez.log").display());
        }
        sleep(Duration::from_millis(100));
    }
}

// ---- The background side.

#[derive(Clone, Copy)]
enum Kind {
    /// Position in `Plan::mysql`.
    Mysql(usize),
    /// Position in `Plan::php`.
    Php(usize),
    Nginx,
    Mailpit,
    Postgres,
    Redis,
}

struct Running {
    id: String,
    name: String,
    kind: Kind,
    child: Child,
}

/// A service that could run: what it is called, and where it listens.
struct Spec {
    id: String,
    name: &'static str,
    version: String,
    port: u16,
    kind: Kind,
}

struct Cx<'a> {
    layout: &'a Layout,
    plan: &'a Plan,
    ports: &'a Ports,
    job: &'a Job,
}

struct Live {
    running: Vec<Running>,
    state: State,
}

fn specs(plan: &Plan, ports: &Ports) -> Vec<Spec> {
    let mut list = Vec::new();
    for (i, app) in plan.mysql.iter().enumerate() {
        let id = format!("mysql-{}", series(&app.version));
        list.push(Spec { id, name: "MySQL", version: app.version.clone(), port: ports.mysql[i], kind: Kind::Mysql(i) });
    }
    if let Some(app) = &plan.postgres {
        list.push(Spec {
            id: format!("postgres-{}", crate::postgres::major(&app.version)),
            name: "PostgreSQL",
            version: app.version.clone(),
            port: ports.postgres,
            kind: Kind::Postgres,
        });
    }
    if let Some(app) = &plan.redis {
        list.push(Spec {
            id: "redis".into(),
            name: "Redis",
            version: app.version.clone(),
            port: ports.redis,
            kind: Kind::Redis,
        });
    }
    if let Some(app) = &plan.mailpit {
        list.push(Spec {
            id: "mailpit".into(),
            name: "Mailpit",
            version: app.version.clone(),
            port: ports.mail,
            kind: Kind::Mailpit,
        });
    }
    for (i, app) in plan.php.iter().enumerate() {
        let id = format!("php-{}", app.version);
        list.push(Spec { id, name: "PHP", version: app.version.clone(), port: ports.php[i], kind: Kind::Php(i) });
    }
    list.push(Spec {
        id: "nginx".into(),
        name: "Nginx",
        version: plan.nginx.version.clone(),
        port: ports.http,
        kind: Kind::Nginx,
    });
    list
}

/// What `state.toml` says before anything has started.
fn first_state(layout: &Layout, plan: &Plan, ports: &Ports, specs: &[Spec]) -> State {
    let mut state = State::default();
    for spec in specs {
        let password_file = match spec.kind {
            Kind::Mysql(_) => layout.mysql_client(&series(&spec.version)).display().to_string(),
            Kind::Postgres => {
                crate::postgres::pgpass(layout, &crate::postgres::major(&spec.version)).display().to_string()
            }
            _ => String::new(),
        };
        state.services.push(ServiceState {
            id: spec.id.clone(),
            name: spec.name.into(),
            version: spec.version.clone(),
            port: spec.port,
            password_file,
            status: ServiceStatus::Stopped,
        });
    }
    state.sites = plan
        .sites
        .iter()
        .map(|s| SiteState {
            name: s.name.clone(),
            url: format!("http://{}.localhost:{}", s.name, ports.http),
            php: plan.php[s.php].version.clone(),
            mysql: plan.mysql[s.mysql].version.clone(),
        })
        .collect();
    state.skipped = plan.skipped.clone();
    if plan.mailpit.is_some() {
        state.mail_url = format!("http://127.0.0.1:{}", ports.mail);
    }
    state
}

fn mark(live: &mut Live, id: &str, status: ServiceStatus) {
    if let Some(service) = live.state.services.iter_mut().find(|s| s.id == id) {
        service.status = status;
    }
}

/// Background side. Returns when asked to stop. With `idle`, no service starts until it is asked.
pub fn run(layout: &Layout, idle: bool) -> Result<()> {
    let _lock = try_lock(layout).context("another zez is already running")?;
    let job = Job::enclose_self()?;
    let plan = services::plan(layout)?;
    let ports = services::ports(&layout.settings()?.ports, plan.php.len(), plan.mysql.len())?;
    let cx = Cx { layout, plan: &plan, ports: &ports, job: &job };
    let specs = specs(&plan, &ports);
    let mut live = Live { running: Vec::new(), state: first_state(layout, &plan, &ports, &specs) };
    // Orders from an earlier run are no longer wanted.
    let _ = fs::remove_dir_all(commands_dir(layout));
    write_state(layout, &live.state)?;

    let started = services::write_configs(layout, &plan, &ports)
        .and_then(|()| if idle { Ok(()) } else { start_all(&cx, &mut live, &specs) });
    if let Err(e) = started {
        shut_down_all(&cx, &mut live);
        live.state.phase = Phase::Failed;
        live.state.error = format!("{e:#}");
        write_state(layout, &live.state)?;
        return Err(e);
    }
    live.state.phase = Phase::Running;
    write_state(layout, &live.state)?;

    let stop_file = layout.run().join("stop");
    while !stop_file.exists() {
        answer_orders(&cx, &mut live, &specs);
        sleep(Duration::from_millis(200));
        // Collect exit codes, so a dead service is visible in the log.
        for service in &mut live.running {
            let _ = service.child.try_wait();
        }
    }
    shut_down_all(&cx, &mut live);
    let _ = fs::remove_file(stop_file);
    let _ = fs::remove_file(layout.run().join("state.toml"));
    Ok(())
}

fn start_all(cx: &Cx, live: &mut Live, specs: &[Spec]) -> Result<()> {
    let clock = Instant::now();
    let note = |step: &str| eprintln!("{:6.1}s {step}", clock.elapsed().as_secs_f32());
    note("starting");
    services::check_ports(cx.plan, cx.ports)?;
    note("ports are free");
    for spec in specs {
        start_one(cx, live, spec)?;
        note(&format!("{} {} ready", spec.name, spec.version));
    }
    Ok(())
}

fn answer_orders(cx: &Cx, live: &mut Live, specs: &[Spec]) {
    let Ok(entries) = fs::read_dir(commands_dir(cx.layout)) else { return };
    let mut orders: Vec<PathBuf> =
        entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "cmd")).collect();
    orders.sort();
    for path in orders {
        let outcome = fs::read_to_string(&path)
            .map_err(anyhow::Error::from)
            .and_then(|text| toml::from_str::<Order>(&text).map_err(anyhow::Error::from))
            .and_then(|order| obey(cx, live, specs, &order));
        let answer = match outcome {
            Ok(()) => Outcome { ok: true, message: String::new() },
            Err(e) => {
                eprintln!("An order failed: {e:#}");
                Outcome { ok: false, message: format!("{e:#}") }
            }
        };
        let (temp, done) = (path.with_extension("tmp"), path.with_extension("done"));
        if let Ok(text) = toml::to_string(&answer) {
            // The answer appears whole or not at all, and only then does the order go.
            if fs::write(&temp, text).is_ok() {
                let _ = fs::rename(&temp, &done);
            }
        }
        let _ = fs::remove_file(&path);
        let _ = write_state(cx.layout, &live.state);
    }
}

fn obey(cx: &Cx, live: &mut Live, specs: &[Spec], order: &Order) -> Result<()> {
    let spec =
        specs.iter().find(|s| s.id == order.service).with_context(|| format!("no service '{}'", order.service))?;
    match order.action.as_str() {
        "start" => start_one(cx, live, spec),
        "stop" => {
            stop_one(cx, live, &spec.id, spec.port);
            Ok(())
        }
        other => bail!("unknown order '{other}'"),
    }
}

/// Waits until a process of ours listens on the port. A live process alone proves nothing.
fn wait_listening(job: &Job, service: &mut Running, port: u16, log: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if sys::listeners().iter().any(|&(p, pid)| p == port && job.contains(pid)) {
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

/// Takes a service that failed to start out again, so that nothing of it is left running.
fn drop_failed(live: &mut Live, id: &str) {
    if let Some(at) = live.running.iter().position(|r| r.id == id) {
        let mut service = live.running.remove(at);
        let _ = service.child.kill();
        let _ = service.child.wait();
    }
}

fn start_one(cx: &Cx, live: &mut Live, spec: &Spec) -> Result<()> {
    if live.running.iter().any(|r| r.id == spec.id) {
        return Ok(());
    }
    services::check_port(&format!("{} {}", spec.name, spec.version), spec.port)?;
    let started = match spec.kind {
        Kind::Mysql(index) => start_mysql(cx, live, spec, index),
        Kind::Mailpit => start_mailpit(cx, live, spec),
        Kind::Postgres => start_postgres(cx, live, spec),
        Kind::Redis => start_redis(cx, live, spec),
        Kind::Php(index) => start_php(cx, live, spec, index),
        Kind::Nginx => {
            let command = services::nginx_command(cx.layout, cx.plan);
            launch(cx, live, spec, command, "nginx-error.log")
        }
    };
    if let Err(e) = started {
        drop_failed(live, &spec.id);
        return Err(e);
    }
    mark(live, &spec.id, ServiceStatus::Running);
    Ok(())
}

/// Runs the command, and waits until the service listens on its port.
fn launch(cx: &Cx, live: &mut Live, spec: &Spec, mut command: std::process::Command, log: &str) -> Result<()> {
    let child = command.spawn().with_context(|| format!("cannot run {}", spec.name))?;
    live.running.push(Running { id: spec.id.clone(), name: spec.name.into(), kind: spec.kind, child });
    let service = live.running.last_mut().context("the service was not started")?;
    wait_listening(cx.job, service, spec.port, log)
}

fn start_mysql(cx: &Cx, live: &mut Live, spec: &Spec, index: usize) -> Result<()> {
    let app = &cx.plan.mysql[index];
    let log = mysql::log_name(&series(&app.version));
    let started = mysql::start(cx.layout, app, spec.port)?;
    if let Some(backup) = &started.backup {
        eprintln!("{}", backup.describe());
        live.state.notes.push(backup.describe());
    }
    live.running.push(Running { id: spec.id.clone(), name: "MySQL".into(), kind: spec.kind, child: started.child });
    let service = live.running.last_mut().context("MySQL was not started")?;
    // MySQL opens its port before it has run the init file, so wait for a real answer too.
    let ready = wait_listening(cx.job, service, spec.port, &log)
        .and_then(|()| mysql::wait_ready(cx.layout, app, &mut service.child, started.first_run));
    mysql::discard_init_file(cx.layout, app);
    ready?;
    mysql::finish(cx.layout, app)
}

fn start_postgres(cx: &Cx, live: &mut Live, spec: &Spec) -> Result<()> {
    let Some(app) = &cx.plan.postgres else { bail!("PostgreSQL is not installed") };
    let log = crate::postgres::log_name(&crate::postgres::major(&app.version));
    let started = crate::postgres::start(cx.layout, app, spec.port)?;
    live.running.push(Running {
        id: spec.id.clone(),
        name: "PostgreSQL".into(),
        kind: spec.kind,
        child: started.child,
    });
    let service = live.running.last_mut().context("PostgreSQL was not started")?;
    wait_listening(cx.job, service, spec.port, &log)
        .and_then(|()| crate::postgres::wait_ready(cx.layout, app, &mut service.child, spec.port))
}

fn start_redis(cx: &Cx, live: &mut Live, spec: &Spec) -> Result<()> {
    let Some(app) = &cx.plan.redis else { bail!("Redis is not installed") };
    let child = crate::redis::start(cx.layout, app, spec.port)?;
    live.running.push(Running { id: spec.id.clone(), name: "Redis".into(), kind: spec.kind, child });
    let service = live.running.last_mut().context("Redis was not started")?;
    wait_listening(cx.job, service, spec.port, crate::redis::LOG)
        .and_then(|()| crate::redis::wait_ready(cx.layout, app, &mut service.child, spec.port))
}

fn start_mailpit(cx: &Cx, live: &mut Live, spec: &Spec) -> Result<()> {
    let Some(app) = &cx.plan.mailpit else { bail!("Mailpit is not installed") };
    services::check_port("Mailpit SMTP", cx.ports.smtp)?;
    let data = cx.layout.data().join("mailpit");
    fs::create_dir_all(&data)?;
    let mut mailpit = services::command(&app.dir.join(sys::exe("mailpit")), cx.layout);
    mailpit
        .args(["--smtp", &format!("127.0.0.1:{}", cx.ports.smtp)])
        .args(["--listen", &format!("127.0.0.1:{}", cx.ports.mail)])
        .arg("--database")
        .arg(data.join("mailpit.db"))
        .arg("--log-file")
        .arg(cx.layout.logs().join("mailpit.log"))
        // Mailpit otherwise asks GitHub about new versions.
        .env("MP_DISABLE_VERSION_CHECK", "true")
        // Refuse other Host names, so that a web page cannot read the mail by DNS rebinding.
        // Versions of Mailpit without this setting ignore it.
        .env("MP_ALLOWED_HOSTS", "127.0.0.1,localhost");
    launch(cx, live, spec, mailpit, "mailpit.log")?;
    let service = live.running.last_mut().context("Mailpit was not started")?;
    wait_listening(cx.job, service, cx.ports.smtp, "mailpit.log")
}

fn start_php(cx: &Cx, live: &mut Live, spec: &Spec, index: usize) -> Result<()> {
    let app = &cx.plan.php[index];
    let mut php = services::command(&app.dir.join(sys::exe("php-cgi")), cx.layout);
    php.arg("-c")
        .arg(services::php_ini(cx.layout, &app.version))
        .args(["-b", &format!("127.0.0.1:{}", spec.port)])
        .env("PHP_FCGI_CHILDREN", "4")
        .env("PHP_FCGI_MAX_REQUESTS", "0");
    launch(cx, live, spec, php, "php.log")
}

fn stop_one(cx: &Cx, live: &mut Live, id: &str, port: u16) {
    if let Some(at) = live.running.iter().position(|r| r.id == id) {
        let mut service = live.running.remove(at);
        shut_down_one(cx, &mut service);
        // The workers of php-cgi may hold the port for a moment after their parent has ended.
        let deadline = Instant::now() + Duration::from_secs(10);
        while sys::listeners().iter().any(|(p, _)| *p == port) && Instant::now() < deadline {
            sleep(Duration::from_millis(100));
        }
    }
    mark(live, id, ServiceStatus::Stopped);
}

/// Asks the service to finish its work. Anything left is ended.
fn shut_down_one(cx: &Cx, service: &mut Running) {
    let asked =
        match service.kind {
            Kind::Nginx => {
                services::nginx_command(cx.layout, cx.plan).args(["-s", "quit"]).status().is_ok_and(|s| s.success())
            }
            Kind::Mysql(index) => {
                mysql::shutdown_command(cx.layout, &cx.plan.mysql[index]).status().is_ok_and(|s| s.success())
            }
            Kind::Postgres => cx.plan.postgres.as_ref().is_some_and(|app| {
                crate::postgres::shutdown_command(cx.layout, app).status().is_ok_and(|s| s.success())
            }),
            Kind::Redis => cx.plan.redis.as_ref().is_some_and(|app| {
                crate::redis::shutdown_command(cx.layout, app, cx.ports.redis).status().is_ok_and(|s| s.success())
            }),
            // Mailpit and php-cgi have no shutdown command, so they are simply ended.
            Kind::Php(_) | Kind::Mailpit => false,
        };
    let deadline = Instant::now() + Duration::from_secs(if asked { 30 } else { 0 });
    while matches!(service.child.try_wait(), Ok(None)) && Instant::now() < deadline {
        sleep(Duration::from_millis(100));
    }
    if matches!(service.child.try_wait(), Ok(None)) {
        if !matches!(service.kind, Kind::Php(_) | Kind::Mailpit) {
            eprintln!("{} did not shut down cleanly and was ended.", service.name);
        }
        let _ = service.child.kill();
        let _ = service.child.wait();
    }
}

/// Newest first: stop taking requests before the database goes away.
fn shut_down_all(cx: &Cx, live: &mut Live) {
    while let Some(mut service) = live.running.pop() {
        shut_down_one(cx, &mut service);
        mark(live, &service.id, ServiceStatus::Stopped);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(ids: &[&str]) -> State {
        let mut state = State::default();
        for id in ids {
            state.services.push(ServiceState {
                id: (*id).into(),
                name: String::new(),
                version: String::new(),
                port: 0,
                password_file: String::new(),
                status: ServiceStatus::Stopped,
            });
        }
        state
    }

    #[test]
    fn a_name_stands_for_the_services_of_its_kind() {
        let s = state(&["mysql-8.4", "mysql-9.7", "mailpit", "php-8.4.14", "php-8.3.19", "nginx"]);
        let ids = |names: &[&str]| matching_ids(&s, &names.iter().map(|n| n.to_string()).collect::<Vec<_>>()).unwrap();
        assert_eq!(ids(&["php"]), ["php-8.4.14", "php-8.3.19"]);
        assert_eq!(ids(&["mysql-9.7"]), ["mysql-9.7"]);
        assert_eq!(ids(&["php-8.4"]), ["php-8.4.14"]);
        assert_eq!(ids(&["nginx", "mailpit", "nginx"]), ["nginx", "mailpit"]);
        // "mail" is not the start of a kind, so it is no match.
        let err = matching_ids(&s, &["mail".to_string()]).unwrap_err().to_string();
        assert!(err.contains("no service called 'mail'") && err.contains("mailpit"), "{err}");
    }

    #[test]
    fn an_order_and_its_answer_survive_a_round_trip() {
        let order: Order =
            toml::from_str(&toml::to_string(&Order { action: "stop".into(), service: "php-8.4.14".into() }).unwrap())
                .unwrap();
        assert_eq!((order.action.as_str(), order.service.as_str()), ("stop", "php-8.4.14"));
        let answer: Outcome = toml::from_str(
            &toml::to_string(&Outcome { ok: false, message: "port 9000 is busy: \"x\"".into() }).unwrap(),
        )
        .unwrap();
        assert!(!answer.ok && answer.message.contains("busy"));
    }
}
