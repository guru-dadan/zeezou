//! `zez install`: download, verify, and extract.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig};

use crate::layout::Layout;
use crate::manifest::{self, Manifest};

pub fn install(layout: &Layout, spec: &str) -> Result<()> {
    install_manifest(layout, &manifest::find(&layout.packages(), spec)?)
}

pub fn install_manifest(layout: &Layout, m: &Manifest) -> Result<()> {
    let target = layout.apps().join(&m.name).join(&m.version);
    if target.exists() {
        println!("{} {} is already installed.", m.name, m.version);
        return Ok(());
    }
    let downloads = layout.root.join("downloads");
    fs::create_dir_all(&downloads)?;
    let archive = downloads.join(format!("{}-{}.zip", m.name, m.version));
    println!("Downloading {} {}...", m.name, m.version);
    download(m, &archive)?;

    // Extract beside the target and rename at the end, so a failure leaves no half package.
    let partial = target.with_file_name(format!("{}.partial", m.version));
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }
    println!("Extracting...");
    extract(&archive, &partial)?;
    fs::rename(&partial, &target)?;
    fs::remove_file(&archive)?;
    println!("Installed {} {}.", m.name, m.version);
    Ok(())
}

fn open_url(url: &str) -> Result<Box<dyn Read>> {
    if let Some(path) = url.strip_prefix("file:///") {
        return Ok(Box::new(File::open(path)?));
    }
    if !url.starts_with("https://") {
        bail!("only https:// and file:/// URLs are allowed");
    }
    // Trust what Windows trusts, as browsers do. Antivirus scanners and company proxies
    // add their own certificate there, and the built-in list would reject them.
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    let agent = ureq::Agent::config_builder().tls_config(tls).build().new_agent();
    Ok(Box::new(agent.get(url).call()?.into_body().into_reader()))
}

fn fetch(url: &str, to: &Path) -> Result<String> {
    let mut source = open_url(url)?;
    let mut file = File::create(to)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = source.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn download(m: &Manifest, to: &Path) -> Result<()> {
    let mut problems = Vec::new();
    for url in &m.urls {
        match fetch(url, to) {
            Ok(sum) if sum.eq_ignore_ascii_case(&m.sha256) => return Ok(()),
            Ok(sum) => problems.push(format!("{url}: checksum mismatch (got {sum})")),
            Err(e) => problems.push(format!("{url}: {e}")),
        }
        let _ = fs::remove_file(to);
    }
    bail!("could not download {} {}:\n  {}", m.name, m.version, problems.join("\n  "))
}

/// Extracts a ZIP. A single top folder, as in the Nginx and MySQL archives, is removed.
fn extract(archive: &Path, to: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(archive)?).context("not a ZIP file")?;
    let mut names = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i)?;
        let path = entry.enclosed_name().with_context(|| format!("unsafe path in archive, entry {i}"))?;
        names.push((path, entry.is_dir()));
    }
    let top = common_top(&names);
    fs::create_dir_all(to)?;
    for (i, (path, is_dir)) in names.iter().enumerate() {
        let relative = match &top {
            Some(top) => path.strip_prefix(top)?,
            None => path.as_path(),
        };
        let out = to.join(relative);
        if *is_dir {
            fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        std::io::copy(&mut zip.by_index(i)?, &mut File::create(&out)?)?;
    }
    Ok(())
}

fn common_top(names: &[(PathBuf, bool)]) -> Option<PathBuf> {
    let first = |p: &Path| match p.components().next() {
        Some(Component::Normal(c)) => Some(PathBuf::from(c)),
        _ => None,
    };
    let top = first(&names.first()?.0)?;
    let shared =
        names.iter().all(|(p, is_dir)| first(p).as_ref() == Some(&top) && (*is_dir || p.components().count() > 1));
    shared.then_some(top)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<(PathBuf, bool)> {
        list.iter().map(|n| (PathBuf::from(n), n.ends_with('/'))).collect()
    }

    #[test]
    fn strips_only_a_shared_top_folder() {
        assert_eq!(common_top(&names(&["a/", "a/x.exe", "a/b/y"])), Some(PathBuf::from("a")));
        assert_eq!(common_top(&names(&["php.exe", "ext/a.dll"])), None);
        assert_eq!(common_top(&names(&["only.exe"])), None);
    }
}
