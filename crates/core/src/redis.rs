//! Redis: its start, its first answer, and its shutdown.
//!
//! There is no official Redis for Windows. The package is a community build that runs on MSYS2, a layer with
//! Unix paths, so the server starts inside its data folder and gets relative paths.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::layout::Layout;
use crate::services::{self, App};
use crate::sys;

pub const LOG: &str = "redis.log";

/// The server. It listens on `127.0.0.1` only, has no password, and saves to `data/redis/dump.rdb`.
pub fn start(layout: &Layout, app: &App, port: u16) -> Result<Child> {
    let data = layout.redis_data();
    std::fs::create_dir_all(&data)?;
    std::fs::create_dir_all(layout.logs())?;
    let mut c = services::command(&app.dir.join(sys::exe("redis-server")), layout);
    c.current_dir(&data)
        .args(["--bind", "127.0.0.1", "--port", &port.to_string()])
        .args(["--dir", ".", "--dbfilename", "dump.rdb"])
        .args(["--logfile", &format!("../../logs/{LOG}")]);
    c.spawn().context("cannot run redis-server")
}

fn cli(layout: &Layout, dir: &Path, port: u16) -> Command {
    let mut c = services::command(&dir.join(sys::exe("redis-cli")), layout);
    c.args(["-h", "127.0.0.1", "-p", &port.to_string()]);
    c
}

/// Redis listens before it has read its data, and answers with an error until then.
pub fn wait_ready(layout: &Layout, app: &App, child: &mut Child, port: u16) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let answer = cli(layout, &app.dir, port).arg("ping").stdout(Stdio::piped()).output()?;
        if answer.stdout.starts_with(b"PONG") {
            return Ok(());
        }
        if let Some(status) = child.try_wait()? {
            bail!("Redis {} stopped while starting ({status}). See logs/{LOG}", app.version);
        }
        if Instant::now() > deadline {
            bail!("Redis {} did not become ready. See logs/{LOG}", app.version);
        }
        sleep(Duration::from_millis(300));
    }
}

/// Saves the data and ends the server.
pub fn shutdown_command(layout: &Layout, app: &App, port: u16) -> Command {
    let mut c = cli(layout, &app.dir, port);
    c.args(["shutdown", "save"]);
    c
}
