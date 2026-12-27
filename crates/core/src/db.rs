//! `zez db export` and `zez db import`: move databases between MySQL series with a SQL file.
//!
//! Only databases are moved. Users and passwords live in the `mysql` schema, which is left out,
//! so the new series keeps its own root password. An import never overwrites a table that exists.

use std::fs::{self, File};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::daemon;
use crate::layout::{Layout, slashes};
use crate::manifest::series;
use crate::mysql;
use crate::services::{self, App};
use crate::win::{self, Job};

/// The end of the error that says that a series has nothing to export. A program that exports everything can tell it from a real failure.
pub const NOTHING_TO_EXPORT: &str = "has no databases of yours to export";

const SYSTEM_SCHEMAS: &str = "'mysql','sys','information_schema','performance_schema'";

/// A MySQL to talk to: the running one, or one that lives only as long as the command.
struct Server {
    app: App,
    port: u16,
    client: PathBuf,
    /// Dropping it shuts the server down.
    _temp: Option<TempServer>,
}

struct TempServer {
    layout: Layout,
    app: App,
    child: Child,
    _job: Job,
}

impl Drop for TempServer {
    fn drop(&mut self) {
        let asked = mysql::shutdown_command(&self.layout, &self.app).status().is_ok_and(|s| s.success());
        let deadline = Instant::now() + Duration::from_secs(if asked { 60 } else { 0 });
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            sleep(Duration::from_millis(100));
        }
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// The server of a series. When Zeezou runs it, that server is used. Otherwise one is started on a free port,
/// and a series that has no data yet is created if `create` says so.
fn connect(layout: &Layout, wanted: Option<&str>, create: bool) -> Result<Server> {
    let settings = layout.settings()?;
    let wanted = wanted.or_else(|| settings.versions.get("mysql").map(String::as_str));
    let app = services::selected(layout, "mysql", wanted)?;
    let wanted_series = series(&app.version);

    if daemon::is_running(layout)
        && let Some(state) = daemon::read_state(layout)
        && let Some(running) = state.services.iter().find(|s| s.name == "MySQL" && series(&s.version) == wanted_series)
    {
        let dir = layout.apps().join("mysql").join(&running.version);
        return Ok(Server {
            app: App { version: running.version.clone(), dir },
            port: running.port,
            client: layout.mysql_client(&wanted_series),
            _temp: None,
        });
    }

    if !create && !layout.mysql_data(&wanted_series).is_dir() {
        bail!("MySQL {wanted_series} has no data yet, so there is nothing to export.");
    }
    let ports = &settings.ports;
    let port = win::free_port(ports.mysql.saturating_add(200), &[ports.http, ports.php, ports.smtp, ports.mail])
        .context("no free port for MySQL")?;
    // If this program is stopped, the job ends the server that it started. Only the server is in the job,
    // so that nothing else that this program starts later (the services of Zeezou) is ended with it.
    let job = Job::new()?;
    println!("Starting MySQL {} on port {port} for this command...", app.version);
    let mut started = mysql::start(layout, &app, port)?;
    if let Err(e) = job.assign(&started.child) {
        let _ = started.child.kill();
        return Err(e);
    }
    if let Some(backup) = &started.backup {
        println!("{}", backup.describe());
    }
    let ready = mysql::wait_ready(layout, &app, &mut started.child, started.first_run);
    mysql::discard_init_file(layout, &app);
    let temp = TempServer { layout: layout.clone(), app: app.clone(), child: started.child, _job: job };
    ready?;
    mysql::finish(layout, &app)?;
    Ok(Server { client: layout.mysql_client(&wanted_series), app, port, _temp: Some(temp) })
}

/// A MySQL tool of the server's version, aimed at the server.
fn tool(server: &Server, name: &str) -> Command {
    let mut c = Command::new(server.app.dir.join("bin").join(name));
    c.arg(format!("--defaults-file={}", slashes(&server.client))).arg(format!("--port={}", server.port));
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

/// Runs a tool and returns what it printed. Its error text becomes ours when it fails.
fn run(mut command: Command) -> Result<String> {
    let output = command.output().context("cannot run the MySQL tool")?;
    if !output.status.success() {
        let text = String::from_utf8_lossy(&output.stderr);
        let lines: Vec<&str> =
            text.lines().filter(|l| !l.contains("Using a password on the command line")).take(6).collect();
        bail!("{}", lines.join("\n"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn export(layout: &Layout, wanted: Option<&str>, file: Option<PathBuf>) -> Result<PathBuf> {
    let server = connect(layout, wanted, false)?;
    let name = series(&server.app.version);
    let listed = run({
        let mut c = tool(&server, "mysql.exe");
        c.args(["-N", "-B", "-e"]).arg(format!(
            "SELECT schema_name FROM information_schema.schemata WHERE schema_name NOT IN ({SYSTEM_SCHEMAS}) ORDER BY schema_name"
        ));
        c
    })?;
    let databases: Vec<&str> = listed.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if databases.is_empty() {
        bail!("MySQL {name} {NOTHING_TO_EXPORT}.");
    }

    let file = match file {
        Some(file) => std::path::absolute(file)?,
        None => {
            fs::create_dir_all(layout.exports())?;
            layout.exports().join(format!("mysql-{name}-{}.sql", mysql::timestamp(SystemTime::now())))
        }
    };
    if file.exists() {
        bail!("{} already exists. Choose another file name.", file.display());
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut dump = tool(&server, "mysqldump.exe");
    dump.args([
        "--routines",
        "--events",
        "--triggers",
        "--single-transaction",
        // So that importing never replaces a table that already exists.
        "--skip-add-drop-table",
        "--set-gtid-purged=OFF",
        "--default-character-set=utf8mb4",
    ])
    .arg(format!("--result-file={}", file.display()))
    .arg("--databases")
    .args(&databases);
    if let Err(e) = run(dump) {
        let _ = fs::remove_file(&file);
        return Err(e.context("the export failed"));
    }
    let size = fs::metadata(&file).map_or(0, |m| m.len());
    println!("Exported {} database(s) of MySQL {name}: {}", databases.len(), databases.join(", "));
    println!("{} ({} KB)", file.display(), size.div_ceil(1024));
    Ok(file)
}

pub fn import(layout: &Layout, file: &Path, wanted: Option<&str>) -> Result<()> {
    let file = std::path::absolute(file)?;
    if !file.is_file() {
        bail!("{} does not exist.", file.display());
    }
    let server = connect(layout, wanted, true)?;
    let mut client = tool(&server, "mysql.exe");
    client.arg("--default-character-set=utf8mb4").stdin(File::open(&file)?);
    run(client).with_context(|| {
        "the import stopped at the first error. A table that already exists is never replaced, so import into an empty MySQL, or drop it first"
    })?;
    println!("Imported {} into MySQL {}.", file.display(), series(&server.app.version));
    Ok(())
}
