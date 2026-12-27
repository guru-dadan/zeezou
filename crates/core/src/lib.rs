//! The core of Zeezou: everything that the `zez` command and the desktop app both do.

#[cfg(not(windows))]
compile_error!("Zeezou supports Windows only for now. Linux is planned for v0.4.");

pub mod daemon;
pub mod db;
pub mod install;
pub mod layout;
pub mod manifest;
pub mod mysql;
pub mod selfupdate;
pub mod services;
pub mod update;
pub mod win;
