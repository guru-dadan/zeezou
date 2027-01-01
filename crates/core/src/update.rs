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

pub const PACKAGES: [&str; 8] = ["php", "mysql", "nginx", "mailpit", "phpmyadmin", "postgresql", "adminer", "redis"];

/// A newer version than the one installed, inside the same series, or the same version with extensions to add.
#[derive(Clone)]
pub struct Pending {
    pub manifest: Manifest,
    /// Such as `8.4`: what the new version replaces.
    pub scope: String,
    /// The newest version of that series that is installed now.
    pub current: String,
}

/// What `zez update` would install. `names` is empty for every package.
pub fn pending(layout: &Layout, names: &[String]) -> Result<Vec<Pending>> {
    for name in names {
        if !PACKAGES.contains(&name.as_str()) {
            bail!("unknown package '{name}'. Use php, mysql, nginx, or mailpit.");
        }
    }
    let offered = manifest::list(&layout.packages())?;
    let mut found = Vec::new();
    for name in PACKAGES.iter().filter(|p| names.is_empty() || names.iter().any(|n| n == *p)) {
        // The newest installed version of each series. The list is oldest first.
        let mut newest: BTreeMap<String, String> = BTreeMap::new();
        for app in services::installed(layout, name)? {
            newest.insert(update_scope(name, &app.version), app.version);
        }
        for (scope, current) in newest {
            let best = offered
                .iter()
                .filter(|m| m.name == *name && update_scope(&m.name, &m.version) == scope)
                .max_by_key(|m| version_key(&m.version));
            let adds = |m: &Manifest| {
                m.version == current && !m.missing_extensions(&layout.apps().join(name).join(&current)).is_empty()
            };
            if let Some(best) = best.filter(|m| version_key(&m.version) > version_key(&current) || adds(m)) {
                found.push(Pending { manifest: best.clone(), scope, current });
            }
        }
    }
    Ok(found)
}

pub fn update(layout: &Layout, names: &[String], check_only: bool) -> Result<()> {
    layout.create_dirs()?;
    let pending = pending(layout, names)?;
    for name in names {
        if services::installed(layout, name)?.is_empty() {
            println!("{name} is not installed. Run: zez install {name}");
        }
    }
    for p in &pending {
        if p.manifest.version == p.current {
            let dir = layout.apps().join(&p.manifest.name).join(&p.current);
            let names: Vec<&str> = p.manifest.missing_extensions(&dir).iter().map(|e| e.name.as_str()).collect();
            println!("{} {}: add the extension {}", p.manifest.name, p.current, names.join(", "));
        } else {
            println!("{} {}: {} -> {}", p.manifest.name, p.scope, p.current, p.manifest.version);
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
    for p in &pending {
        install::install_manifest(layout, &p.manifest)?;
    }
    println!("\nYour sites, databases, and settings were not touched. Older versions stay in apps/.");
    if pending.iter().any(|p| p.manifest.name == "mysql") {
        println!("Before a new MySQL version opens a data folder, zez copies the data to data/backups/.");
    }
    if daemon::is_running(layout) {
        println!("Run zez stop, then zez start, to use the new versions.");
    }
    Ok(())
}
