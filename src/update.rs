//! `zez update`: install the newer versions that the manifests in `packages/` offer.
//!
//! An update only adds a folder to `apps/`. Sites, databases, and settings are never touched,
//! and the old version stays, so that it can be used again.

use std::collections::BTreeMap;

use anyhow::{Result, bail};

use crate::daemon;
use crate::install;
use crate::layout::Layout;
use crate::manifest::{self, Manifest, update_scope, version_key};
use crate::services;

const PACKAGES: [&str; 4] = ["php", "mysql", "nginx", "mailpit"];

pub fn update(layout: &Layout, names: &[String], check_only: bool) -> Result<()> {
    layout.create_dirs()?;
    for name in names {
        if !PACKAGES.contains(&name.as_str()) {
            bail!("unknown package '{name}'. Use php, mysql, nginx, or mailpit.");
        }
    }
    let offered = manifest::list(&layout.packages())?;
    let mut pending: Vec<Manifest> = Vec::new();

    for name in PACKAGES.iter().filter(|p| names.is_empty() || names.iter().any(|n| n == *p)) {
        let installed = services::installed(layout, name)?;
        if installed.is_empty() {
            if !names.is_empty() {
                println!("{name} is not installed. Run: zez install {name}");
            }
            continue;
        }
        // The newest installed version of each series. The list is oldest first.
        let mut newest: BTreeMap<String, String> = BTreeMap::new();
        for app in &installed {
            newest.insert(update_scope(name, &app.version), app.version.clone());
        }
        for (scope, current) in &newest {
            let best = offered
                .iter()
                .filter(|m| m.name == *name && update_scope(&m.name, &m.version) == *scope)
                .max_by_key(|m| version_key(&m.version));
            if let Some(best) = best.filter(|m| version_key(&m.version) > version_key(current)) {
                println!("{name} {scope}: {current} -> {}", best.version);
                pending.push(best.clone());
            }
        }
    }

    if pending.is_empty() {
        println!("Everything is up to date.");
        return Ok(());
    }
    if check_only {
        println!("\nRun zez update to install them.");
        return Ok(());
    }
    println!();
    for m in &pending {
        install::install_manifest(layout, m)?;
    }
    println!("\nYour sites, databases, and settings were not touched. Older versions stay in apps/.");
    if pending.iter().any(|m| m.name == "mysql") {
        println!("Before a new MySQL version opens a data folder, zez copies the data to data/backups/.");
    }
    if daemon::is_running(layout) {
        println!("Run zez stop, then zez start, to use the new versions.");
    }
    Ok(())
}
