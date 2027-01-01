//! `zez install`: download, verify, and extract.

use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig};

use crate::layout::Layout;
use crate::manifest::{self, Extension, Manifest};

pub fn install(layout: &Layout, spec: &str) -> Result<()> {
    install_manifest(layout, &manifest::find(&layout.packages(), spec)?)
}

pub fn install_manifest(layout: &Layout, m: &Manifest) -> Result<()> {
    let target = layout.apps().join(&m.name).join(&m.version);
    if target.exists() {
        println!("{} {} is already installed.", m.name, m.version);
        return add_extensions(layout, m, &target);
    }
    let downloads = layout.root.join("downloads");
    fs::create_dir_all(&downloads)?;
    // The name says nothing about the format. It is found from the first bytes, because the sources differ.
    let archive = downloads.join(format!("{}-{}.archive", m.name, m.version));
    println!("Downloading {} {}...", m.name, m.version);
    download(&format!("{} {}", m.name, m.version), &m.urls, &m.sha256, &archive)?;

    // Extract beside the target and rename at the end, so a failure leaves no half package.
    let partial = target.with_file_name(format!("{}.partial", m.version));
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }
    match &m.file {
        // One file, such as adminer.php, is kept as it is.
        Some(name) => {
            fs::create_dir_all(&partial)?;
            fs::rename(&archive, partial.join(name))?;
        }
        None => {
            println!("Extracting...");
            extract(&archive, &partial)?;
        }
    }
    fs::rename(&partial, &target)?;
    let _ = fs::remove_file(&archive);
    println!("Installed {} {}.", m.name, m.version);
    add_extensions(layout, m, &target)
}

/// Adds the extensions that the PHP in `target` does not have yet. PHP itself is complete at this point,
/// so a failure here leaves a PHP that works, and installing it again tries the extensions again.
fn add_extensions(layout: &Layout, m: &Manifest, target: &Path) -> Result<()> {
    for e in m.missing_extensions(target) {
        add_extension(layout, m, e, target).with_context(|| {
            format!(
                "{} {} is installed, but without the extension {}. Install it again to try once more",
                m.name, m.version, e.name
            )
        })?;
        println!("Added the extension {} {} to {} {}.", e.name, e.version, m.name, m.version);
    }
    Ok(())
}

fn add_extension(layout: &Layout, m: &Manifest, e: &Extension, target: &Path) -> Result<()> {
    let downloads = layout.root.join("downloads");
    fs::create_dir_all(&downloads)?;
    let archive = downloads.join(format!("{}-{}-{}-{}.archive", m.name, m.version, e.name, e.version));
    println!("Downloading the extension {} {}...", e.name, e.version);
    download(&format!("the extension {} {}", e.name, e.version), &e.urls, &e.sha256, &archive)?;
    let dll = e.path(target);
    if let Some(parent) = dll.parent() {
        fs::create_dir_all(parent)?;
    }
    // Write beside the target and rename at the end, so a failure leaves no half file for PHP to load.
    let partial = dll.with_extension("partial");
    {
        let mut zip = zip::ZipArchive::new(File::open(&archive)?).context("not a ZIP file")?;
        let mut entry = zip.by_name(&e.dll).with_context(|| format!("{} is not in the download", e.dll))?;
        std::io::copy(&mut entry, &mut File::create(&partial)?)?;
    }
    fs::rename(&partial, &dll)?;
    let _ = fs::remove_file(&archive);
    Ok(())
}

/// The path in a `file:///` URL: `D:/a.zip` on Windows, and `/home/a.zip` elsewhere.
fn file_url(url: &str) -> Option<&str> {
    let path = url.strip_prefix("file://").filter(|path| path.starts_with('/'))?;
    Some(if cfg!(windows) { &path[1..] } else { path })
}

fn open_url(url: &str) -> Result<Box<dyn Read>> {
    if let Some(path) = file_url(url) {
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

fn download(what: &str, urls: &[String], sha256: &str, to: &Path) -> Result<()> {
    let mut problems = Vec::new();
    for url in urls {
        match fetch(url, to) {
            Ok(sum) if sum.eq_ignore_ascii_case(sha256) => return Ok(()),
            Ok(sum) => problems.push(format!("{url}: checksum mismatch (got {sum})")),
            Err(e) => problems.push(format!("{url}: {e}")),
        }
        let _ = fs::remove_file(to);
    }
    bail!("could not download {what}:\n  {}", problems.join("\n  "))
}

/// Extracts a ZIP, a .tar.gz, or a .tar.xz, which are told apart by their first bytes.
fn extract(archive: &Path, to: &Path) -> Result<()> {
    let mut magic = [0u8; 2];
    File::open(archive)?.read_exact(&mut magic).context("the download is empty")?;
    match magic {
        [0x1f, 0x8b] => extract_tar(|| Ok(flate2::read::GzDecoder::new(File::open(archive)?)), to),
        [0xfd, b'7'] => extract_tar(|| Ok(lzma_rust2::XzReader::new(BufReader::new(File::open(archive)?), true)), to),
        [b'P', b'K'] => extract_zip(archive, to),
        _ => bail!("the download is not a ZIP, a .tar.gz, or a .tar.xz file"),
    }
}

/// Lets a person and the group read and run what the archive says is a program. Windows has no such bit.
fn set_mode(path: &Path, mode: Option<u32>) -> Result<()> {
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::PermissionsExt;
        // The owner can always read and write what was unpacked, so that it can be updated and removed.
        fs::set_permissions(path, fs::Permissions::from_mode((mode & 0o777) | 0o600))?;
    }
    #[cfg(not(unix))]
    let _ = (path, mode);
    Ok(())
}

/// Extracts a tar, which `open` reads from its start. A single top folder is removed, as for a ZIP.
///
/// A link becomes a copy of its file. That works on every disk, also on a USB drive that knows no
/// links, and nothing can be written through a link later.
fn extract_tar<R: Read>(open: impl Fn() -> Result<R>, to: &Path) -> Result<()> {
    let mut names = Vec::new();
    crate::tar::walk(open()?, |entry, _| {
        names.push((entry.path.clone(), entry.is_dir));
        Ok(())
    })?;
    let top = common_top(&names);
    fs::create_dir_all(to)?;
    let inside = |path: &Path| -> Result<PathBuf> {
        Ok(match &top {
            Some(top) => path.strip_prefix(top)?.to_path_buf(),
            None => path.to_path_buf(),
        })
    };
    let mut links = Vec::new();
    crate::tar::walk(open()?, |entry, data| {
        let relative = inside(&entry.path)?;
        if relative.as_os_str().is_empty() {
            return Ok(());
        }
        let out = to.join(relative);
        if let Some(link) = &entry.link {
            links.push((out, to.join(inside(link)?)));
            return Ok(());
        }
        if entry.is_dir {
            fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            std::io::copy(data, &mut File::create(&out)?)?;
        }
        set_mode(&out, Some(entry.mode))
    })?;
    copy_links(links)
}

/// Makes each link, given as (link, file), a copy of its file. A link can stand for another link,
/// so this goes around until nothing is left.
fn copy_links(mut links: Vec<(PathBuf, PathBuf)>) -> Result<()> {
    while !links.is_empty() {
        let (ready, waiting): (Vec<_>, Vec<_>) = links.into_iter().partition(|(_, file)| file.is_file());
        if ready.is_empty() {
            let (link, file) = &waiting[0];
            bail!("the archive holds a link to a file that is not there: {} -> {}", link.display(), file.display());
        }
        for (link, file) in ready {
            if let Some(parent) = link.parent() {
                fs::create_dir_all(parent)?;
            }
            // This copies the permissions too.
            fs::copy(&file, &link)?;
        }
        links = waiting;
    }
    Ok(())
}

/// Extracts a ZIP. A single top folder, as in the Nginx and MySQL archives, is removed.
fn extract_zip(archive: &Path, to: &Path) -> Result<()> {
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
        let mut entry = zip.by_index(i)?;
        let mode = entry.unix_mode();
        std::io::copy(&mut entry, &mut File::create(&out)?)?;
        set_mode(&out, mode)?;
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

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zez-install-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_url_keeps_the_first_slash_outside_windows() {
        let expected = if cfg!(windows) { "srv/a.zip" } else { "/srv/a.zip" };
        assert_eq!(file_url("file:///srv/a.zip"), Some(expected));
        assert_eq!(file_url("file://server/a.zip"), None);
        assert_eq!(file_url("https://example.com/a.zip"), None);
    }

    fn gz(tar: &[u8]) -> Vec<u8> {
        let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        out.write_all(tar).unwrap();
        out.finish().unwrap()
    }

    #[test]
    fn a_tar_xz_is_unpacked_and_its_links_become_copies() {
        let dir = scratch("tarxz");
        let archive = dir.join("a.archive");
        let pack = |entries: &[(&str, u8, &[u8], u32)]| {
            let mut out = lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
            out.write_all(&crate::tar::testing::archive(entries)).unwrap();
            fs::write(&archive, out.finish().unwrap()).unwrap();
        };
        // The links come before their files, and one link stands for another.
        pack(&[
            ("mysql-1/lib/a.so", b'2', b"a.so.3", 0o777),
            ("mysql-1/lib/a.so.3", b'2', b"a.so.3.1", 0o777),
            ("mysql-1/lib/a.so.3.1", b'0', b"library", 0o755),
        ]);
        let to = dir.join("out");
        extract(&archive, &to).unwrap();
        for name in ["a.so", "a.so.3", "a.so.3.1"] {
            let path = to.join("lib").join(name);
            assert_eq!(fs::read(&path).unwrap(), b"library", "{name}");
            assert!(fs::symlink_metadata(&path).unwrap().is_file(), "{name}");
        }
        // Links that go around in a circle end with an error, and not with a hang.
        pack(&[("x/a", b'2', b"b", 0o777), ("x/b", b'2', b"a", 0o777)]);
        let error = format!("{:#}", extract(&archive, &dir.join("circle")).unwrap_err());
        assert!(error.contains("not there"), "{error}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_tar_gz_is_unpacked_without_its_top_folder() {
        let dir = scratch("targz");
        let archive = dir.join("a.archive");
        fs::write(
            &archive,
            gz(&crate::tar::testing::archive(&[
                ("nginx-1.0/", b'5', b"", 0o755),
                ("nginx-1.0/nginx", b'0', b"program", 0o755),
                ("nginx-1.0/conf/", b'5', b"", 0o755),
                ("nginx-1.0/conf/mime.types", b'0', b"types", 0o644),
            ])),
        )
        .unwrap();
        let to = dir.join("out");
        extract(&archive, &to).unwrap();
        assert_eq!(fs::read(to.join("nginx")).unwrap(), b"program");
        assert_eq!(fs::read(to.join("conf").join("mime.types")).unwrap(), b"types");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(to.join("nginx")).unwrap().permissions().mode() & 0o777, 0o755);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_download_that_is_neither_a_zip_nor_a_tar_gz_is_refused() {
        let dir = scratch("neither");
        let archive = dir.join("a.archive");
        fs::write(&archive, b"<html>an error page</html>").unwrap();
        let error = format!("{:#}", extract(&archive, &dir.join("out")).unwrap_err());
        assert!(error.contains("not a ZIP, a .tar.gz"), "{error}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn strips_only_a_shared_top_folder() {
        assert_eq!(common_top(&names(&["a/", "a/x.exe", "a/b/y"])), Some(PathBuf::from("a")));
        assert_eq!(common_top(&names(&["php.exe", "ext/a.dll"])), None);
        assert_eq!(common_top(&names(&["only.exe"])), None);
    }
}
