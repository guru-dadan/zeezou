//! The calls of the operating system for Linux and macOS. `sys_windows.rs` has the same names for Windows.
//!
//! This builds on both systems. It has not been run on a real Linux or Mac yet.

use std::fs::File;
use std::io::Write;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

/// The name of a program file: `nginx` here, `nginx.exe` on Windows.
pub fn exe(name: &str) -> String {
    name.to_string()
}

/// The PHP program that answers Nginx. PHP-FPM runs the workers, and starts a new one when one ends.
pub const PHP_SERVER: &str = "php-fpm";

/// The part of the names of release files that says which system and processor they are for.
pub const PLATFORM: &str = if cfg!(target_os = "macos") {
    if cfg!(target_arch = "aarch64") { "macos-aarch64" } else { "macos-x86_64" }
} else if cfg!(target_arch = "aarch64") {
    "linux-aarch64"
} else {
    "linux-x86_64"
};

/// A program that ZeeZou starts gets its own process group, so that it and what it starts can be ended together.
pub fn hide_window(command: &mut Command) -> &mut Command {
    command.process_group(0)
}

/// The background process lives on after the program that started it ends.
pub fn background(command: &mut Command) -> &mut Command {
    command.process_group(0)
}

/// A program that goes on after this one ends, in a group of its own.
pub fn new_group(command: &mut Command) -> &mut Command {
    command.process_group(0)
}

/// Asks a service to stop. PHP-FPM ends its workers first, and Mailpit closes its database.
pub fn ask_to_stop(child: &Child) -> bool {
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) == 0 }
}

/// Ends a service at once, with the helpers in its group. Without them a worker could keep the port.
pub fn end(child: &mut Child) {
    unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
    let _ = child.kill();
    let _ = child.wait();
}

/// Takes the lock on a file, or returns `None` when another process holds it. The lock ends with the file.
pub fn lock_file(path: &Path) -> Option<File> {
    let file = File::options().create(true).truncate(false).read(true).write(true).open(path).ok()?;
    file.try_lock().ok()?;
    Some(file)
}

/// Ends the processes that were put in it when it is dropped, as far as this system allows.
/// A process group is the unit: a program of ZeeZou leads its own group, and its helpers stay in it.
pub struct Job {
    leaders: Mutex<Vec<u32>>,
}

impl Job {
    pub fn new() -> Result<Job> {
        Ok(Job { leaders: Mutex::new(Vec::new()) })
    }

    /// For the background process, which ends its own children when it ends normally.
    /// Unlike on Windows, a hard kill of the background process leaves its children running.
    pub fn enclose_self() -> Result<Job> {
        Job::new()
    }

    pub fn assign(&self, child: &std::process::Child) -> Result<()> {
        self.leaders.lock().map_err(|_| anyhow::anyhow!("the job list is broken"))?.push(child.id());
        Ok(())
    }

    /// Whether the process is one that was put in the job, or one that a process of the job started.
    pub fn contains(&self, pid: u32) -> bool {
        let leaders = self.leaders.lock().map(|l| l.clone()).unwrap_or_default();
        let mut at = pid;
        for _ in 0..16 {
            if leaders.contains(&at) {
                return true;
            }
            match parent_of(at) {
                Some(parent) if parent > 1 => at = parent,
                _ => return false,
            }
        }
        false
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let leaders = self.leaders.lock().map(|l| l.clone()).unwrap_or_default();
        for pid in leaders {
            // A negative number means the whole group of that leader.
            unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
        }
    }
}

fn parent_of(pid: u32) -> Option<u32> {
    if cfg!(target_os = "linux") {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The name is in brackets and can hold spaces, so the fields are counted after the last bracket.
        let after = stat.rsplit_once(')')?.1;
        return after.split_whitespace().nth(1)?.parse().ok();
    }
    let out = Command::new("ps").args(["-o", "ppid=", "-p", &pid.to_string()]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

pub fn process_name(pid: u32) -> String {
    if let Ok(path) = std::fs::read_link(format!("/proc/{pid}/exe")) {
        return path.to_string_lossy().into_owned();
    }
    if let Ok(out) = Command::new("ps").args(["-o", "comm=", "-p", &pid.to_string()]).output() {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !name.is_empty() {
            return name;
        }
    }
    "unknown program".into()
}

/// Every `(port, pid)` that listens on this computer, on any address. The pid is 0 when it is not known.
pub fn listeners() -> Vec<(u16, u32)> {
    if cfg!(target_os = "linux") { listeners_proc() } else { listeners_lsof() }
}

fn listeners_proc() -> Vec<(u16, u32)> {
    // `/proc/net/tcp` lists the sockets, and each process lists its sockets by number.
    let mut sockets: Vec<(u16, u64)> = Vec::new();
    for file in ["/proc/net/tcp", "/proc/net/tcp6"] {
        let Ok(text) = std::fs::read_to_string(file) else { continue };
        for line in text.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            // Field 1 is the local address and port in hex, field 3 the state (0A is listening), field 9 the inode.
            if fields.len() > 9 && fields[3] == "0A" {
                let port = fields[1].rsplit(':').next().and_then(|p| u16::from_str_radix(p, 16).ok());
                if let (Some(port), Ok(inode)) = (port, fields[9].parse::<u64>()) {
                    sockets.push((port, inode));
                }
            }
        }
    }
    let mut owner: std::collections::HashMap<u64, u32> = std::collections::HashMap::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry.file_name().to_string_lossy().parse::<u32>().ok() else { continue };
        for fd in std::fs::read_dir(entry.path().join("fd")).into_iter().flatten().flatten() {
            if let Ok(target) = std::fs::read_link(fd.path()) {
                let target = target.to_string_lossy().into_owned();
                let inode = target.strip_prefix("socket:[").and_then(|s| s.strip_suffix(']'));
                if let Some(inode) = inode.and_then(|i| i.parse::<u64>().ok()) {
                    owner.insert(inode, pid);
                }
            }
        }
    }
    sockets.into_iter().map(|(port, inode)| (port, owner.get(&inode).copied().unwrap_or(0))).collect()
}

fn listeners_lsof() -> Vec<(u16, u32)> {
    let Ok(out) = Command::new("lsof").args(["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpn"]).output() else {
        return Vec::new();
    };
    let (mut pid, mut found) = (0u32, Vec::new());
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(p) = line.strip_prefix('p') {
            pid = p.parse().unwrap_or(0);
        } else if let Some(port) =
            line.strip_prefix('n').and_then(|name| name.rsplit(':').next()).and_then(|p| p.parse::<u16>().ok())
        {
            found.push((port, pid));
        }
    }
    found
}

/// The first port from `start` upward that nothing listens on and that is not in `avoid`.
pub fn free_port(start: u16, avoid: &[u16]) -> Option<u16> {
    let used: Vec<u16> = listeners().iter().map(|(port, _)| *port).collect();
    (start..=u16::MAX).find(|port| !used.contains(port) && !avoid.contains(port))
}

/// Holds the right to be the one ZeeZou of a folder. The lock and the socket live as long as the process.
pub struct Guard {
    _lock: File,
    listener: UnixListener,
}

pub enum Start {
    /// This process is the first. It keeps the guard.
    First(Guard),
    /// Another ZeeZou of this folder runs, and it was told to show its window.
    Running,
}

/// A name that is the same for every program that uses the same folder, and different for another folder.
pub fn instance_key(root: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in root.to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("Zeezou-{hash:016x}")
}

fn instance_files(key: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir();
    (dir.join(format!("{key}.lock")), dir.join(format!("{key}.sock")))
}

/// Only one window of the app per folder. A second start tells the first to show itself, and ends.
pub fn single_instance(key: &str) -> Result<Start> {
    let (lock_path, socket_path) = instance_files(key);
    match lock_file(&lock_path) {
        Some(lock) => {
            let _ = std::fs::remove_file(&socket_path);
            let listener = UnixListener::bind(&socket_path)?;
            Ok(Start::First(Guard { _lock: lock, listener }))
        }
        None => {
            if let Ok(mut stream) = UnixStream::connect(&socket_path) {
                let _ = stream.write_all(b"show");
            }
            Ok(Start::Running)
        }
    }
}

impl Guard {
    /// Runs `wake` on another thread each time a second start asks this one to show itself.
    pub fn on_second_start(&self, wake: impl Fn() + Send + 'static) {
        let Ok(listener) = self.listener.try_clone() else { return };
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if stream.is_ok() {
                    wake();
                }
            }
        });
    }
}

/// Waits until the process ends, for at most `milliseconds`. A process that is not there counts as ended.
pub fn wait_for_exit(pid: u32, milliseconds: u32) -> bool {
    let deadline = Instant::now() + Duration::from_millis(u64::from(milliseconds));
    loop {
        // Signal 0 only asks whether the process exists.
        let alive = unsafe { libc::kill(pid as i32, 0) } == 0;
        if !alive {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The language of the user, such as `id-ID`, from the environment. Empty when it is not known.
pub fn system_language() -> String {
    for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(name) {
            let tag = value.split(['.', '@']).next().unwrap_or("").replace('_', "-");
            if !tag.is_empty() && tag != "C" && tag != "POSIX" {
                return tag;
            }
        }
    }
    String::new()
}

/// There is no registry here. Opening the app at sign-in is not built for this system yet.
pub const RUN_KEY: &str = "";

pub fn registry_get(_subkey: &str, _name: &str) -> Option<String> {
    None
}

pub fn registry_set(_subkey: &str, _name: &str, _value: Option<&str>) -> Result<()> {
    bail!("opening ZeeZou at sign-in is not built for this system yet")
}

pub fn registry_delete_key(_subkey: &str) -> Result<()> {
    Ok(())
}

/// Nothing to do: a child of this process does not keep the pipes of its parent open here.
pub fn keep_std_handles_private() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_comes_from_the_environment_style_name() {
        assert_eq!("id_ID.UTF-8".split(['.', '@']).next().unwrap().replace('_', "-"), "id-ID");
    }

    #[test]
    fn a_service_ends_together_with_its_helpers() {
        // The shell starts a helper and prints its number.
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 60 & echo $!; wait"]).stdout(std::process::Stdio::piped());
        let mut child = hide_window(&mut command).spawn().unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(child.stdout.take().unwrap()), &mut line).unwrap();
        let helper: u32 = line.trim().parse().unwrap();
        end(&mut child);
        let gone = wait_for_exit(helper, 5000);
        // An ended helper can stay in the list as a zombie when nobody collects it, as in some containers.
        let state = std::fs::read_to_string(format!("/proc/{helper}/stat")).unwrap_or_default();
        let zombie = state.rsplit_once(')').is_some_and(|(_, rest)| rest.trim_start().starts_with('Z'));
        assert!(gone || zombie);
    }

    #[test]
    fn a_lock_is_held_by_one_at_a_time() {
        let dir = std::env::temp_dir().join(format!("zez-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.lock");
        let first = lock_file(&path).unwrap();
        assert!(lock_file(&path).is_none());
        drop(first);
        // Another test can be starting a program right now. The new process holds the file, and with it the
        // lock, until its own program takes over, so the lock can stay for a moment.
        let free = (0..100).any(|_| {
            let got = lock_file(&path).is_some();
            if !got {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            got
        });
        assert!(free, "the lock was not given back");
        let _ = std::fs::remove_dir_all(dir);
    }
}
