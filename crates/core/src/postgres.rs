//! One PostgreSQL major version: its data folder, first start, sign-in file, and shutdown.
//!
//! A major version has its own data folder, because PostgreSQL cannot open the files of another major version.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::layout::{Layout, slashes};
use crate::services::{self, App};
use crate::sys;

/// `18` for `18.7`: the part that decides which data folder a version uses.
pub fn major(version: &str) -> String {
    version.split('.').next().unwrap_or(version).to_string()
}

pub fn log_name(major: &str) -> String {
    format!("postgres-{major}.log")
}

/// The file that `psql` reads through `PGPASSFILE`. It holds the password of the user `postgres`.
pub fn pgpass(layout: &Layout, major: &str) -> PathBuf {
    layout.config().join(format!("postgres-pgpass-{major}.conf"))
}

fn bin(app: &App, name: &str) -> PathBuf {
    app.dir.join("bin").join(sys::exe(name))
}

fn random_password() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("cannot create a password: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// The password in the file, which is the last field of the line.
fn read_password(file: &Path) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    let line = text.lines().find(|l| !l.trim().is_empty())?;
    line.rsplit(':').next().map(str::to_string)
}

/// The port is written again on every start, because it may change in `zeezou.toml`.
fn write_pgpass(file: &Path, port: u16, password: &str) -> Result<()> {
    fs::write(file, format!("127.0.0.1:{port}:*:postgres:{password}\n"))?;
    Ok(())
}

/// Creates the data folder on the first run, with a password for the user `postgres`.
/// An existing folder is never touched. Returns whether it was made now.
fn prepare(layout: &Layout, app: &App, port: u16) -> Result<bool> {
    let major = major(&app.version);
    let data = layout.postgres_data(&major);
    let pass_file = pgpass(layout, &major);
    if data.exists() {
        if !pass_file.is_file() {
            bail!(
                "PostgreSQL {major} has data but ZeeZou lost its password file {}. Restore that file, or move the data folder away.",
                pass_file.display()
            );
        }
        let password = read_password(&pass_file).context("the PostgreSQL password file is empty")?;
        write_pgpass(&pass_file, port, &password)?;
        return Ok(false);
    }
    // Initialize elsewhere first, so an interrupted run leaves no half data folder.
    let fresh = layout.data().join(format!("postgres-{major}.init"));
    if fresh.exists() {
        fs::remove_dir_all(&fresh)?;
    }
    let password = random_password()?;
    let pwfile = layout.run().join(format!("postgres-{major}-password.tmp"));
    fs::create_dir_all(layout.run())?;
    fs::write(&pwfile, &password)?;
    let status = services::command(&bin(app, "initdb"), layout)
        .arg("-D")
        .arg(&fresh)
        .args(["-U", "postgres", "-E", "UTF8", "--no-locale", "--auth=scram-sha-256"])
        .arg(format!("--pwfile={}", slashes(&pwfile)))
        .status();
    // The password must not stay in a file.
    let _ = fs::remove_file(&pwfile);
    let status = status.context("cannot run initdb")?;
    if !status.success() {
        let _ = fs::remove_dir_all(&fresh);
        bail!("PostgreSQL could not create its data folder ({status}).");
    }
    write_pgpass(&pass_file, port, &password)?;
    fs::rename(fresh, data)?;
    Ok(true)
}

pub struct Started {
    pub child: Child,
    pub first_run: bool,
}

/// Prepares the data folder if needed, and starts the server. It listens on `127.0.0.1` only.
pub fn start(layout: &Layout, app: &App, port: u16) -> Result<Started> {
    let major = major(&app.version);
    let first_run = prepare(layout, app, port)?;
    fs::create_dir_all(layout.logs())?;
    let mut c = services::command(&bin(app, "postgres"), layout);
    c.arg("-D")
        .arg(layout.postgres_data(&major))
        .args(["-c", "listen_addresses=127.0.0.1"])
        .args(["-c", &format!("port={port}")])
        .args(["-c", "logging_collector=on"])
        .args(["-c", &format!("log_directory={}", slashes(&layout.logs()))])
        .args(["-c", &format!("log_filename={}", log_name(&major))]);
    if !cfg!(windows) {
        // On Linux and macOS the server also makes a socket file. Keep it inside the data folder.
        c.args(["-c", &format!("unix_socket_directories={}", slashes(&layout.postgres_data(&major)))]);
    }
    let child = c.spawn().context("cannot run postgres")?;
    Ok(Started { child, first_run })
}

/// The server answers connections.
pub fn wait_ready(layout: &Layout, app: &App, child: &mut Child, port: u16) -> Result<()> {
    let major = major(&app.version);
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let ready = services::command(&bin(app, "pg_isready"), layout)
            .args(["-h", "127.0.0.1", "-p", &port.to_string()])
            .status()
            .is_ok_and(|s| s.success());
        if ready {
            return Ok(());
        }
        if let Some(status) = child.try_wait()? {
            bail!("PostgreSQL {} stopped while starting ({status}). See logs/{}", app.version, log_name(&major));
        }
        if Instant::now() > deadline {
            bail!("PostgreSQL {} did not become ready. See logs/{}", app.version, log_name(&major));
        }
        sleep(Duration::from_millis(300));
    }
}

/// A fast shutdown: connections are closed, and nothing is lost.
pub fn shutdown_command(layout: &Layout, app: &App) -> Command {
    let mut c = services::command(&bin(app, "pg_ctl"), layout);
    c.arg("stop").arg("-D").arg(layout.postgres_data(&major(&app.version))).args(["-m", "fast", "-t", "30"]);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_major_version_names_the_data_folder() {
        assert_eq!(major("18.7"), "18");
        assert_eq!(major("17.12"), "17");
        assert_eq!(major("9"), "9");
    }

    #[test]
    fn the_password_file_keeps_the_password_when_the_port_changes() {
        let dir = std::env::temp_dir().join(format!("zez-test-pgpass-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("pgpass.conf");
        write_pgpass(&file, 5432, "abc123").unwrap();
        assert_eq!(read_password(&file).as_deref(), Some("abc123"));
        write_pgpass(&file, 5433, "abc123").unwrap();
        assert!(fs::read_to_string(&file).unwrap().starts_with("127.0.0.1:5433:*:postgres:abc123"));
        fs::remove_dir_all(dir).unwrap();
    }
}
