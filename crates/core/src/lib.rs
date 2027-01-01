//! The core of ZeeZou: everything that the `zez` command and the desktop app both do.

pub mod daemon;
pub mod db;
pub mod install;
pub mod layout;
pub mod manifest;
pub mod mysql;
pub mod postgres;
pub mod redis;
pub mod selfupdate;
pub mod services;
#[cfg(unix)]
#[path = "sys_unix.rs"]
pub mod sys;
#[cfg(windows)]
#[path = "sys_windows.rs"]
pub mod sys;
mod targz;
pub mod terminal;
pub mod update;
