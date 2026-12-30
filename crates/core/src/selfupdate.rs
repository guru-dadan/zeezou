//! Asks GitHub whether a newer version of ZeeZou was released.
//!
//! The release feed of the repository (`releases.atom`) lists every release, pre-releases too,
//! and the page `releases/latest` does not. Only the version numbers in it are read. Nothing about
//! the user is sent.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use ureq::tls::{RootCerts, TlsConfig};

use crate::layout::Layout;
use crate::manifest::version_key;
use crate::sys;

pub const REPO: &str = "https://github.com/guru-dadan/zeezou";

/// The biggest download that is accepted, and the biggest list of checksums.
const MAX_ASSET: u64 = 300 * 1024 * 1024;
const MAX_SUMS: u64 = 64 * 1024;

/// The feed of a repository with hundreds of releases is still far smaller than this.
const MOST_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Latest {
    pub version: String,
    /// The page of that release. It is built here from the version, never taken from the answer.
    pub url: String,
}

/// `0.0.2` from `v0.0.2`, the tag of a release. Anything else is `None`, so that nothing but
/// three numbers can get into the page that the app opens.
fn tag_version(tag: &str) -> Option<String> {
    let version = tag.strip_prefix('v')?;
    let parts: Vec<&str> = version.split('.').collect();
    let number = |p: &&str| !p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit());
    (parts.len() == 3 && parts.iter().all(number)).then(|| version.to_string())
}

/// The highest version among the release pages that the feed links to.
fn highest_version(feed: &str) -> Option<String> {
    feed.match_indices("/releases/tag/")
        .filter_map(|(at, marker)| {
            let rest = &feed[at + marker.len()..];
            let end = rest.find(['"', '\'', '<', '>', ' ', '\r', '\n', '?', '#', '/']).unwrap_or(rest.len());
            tag_version(&rest[..end])
        })
        .max_by_key(|version| version_key(version))
}

fn is_newer(latest: &str, current: &str) -> bool {
    version_key(latest) > version_key(current)
}

/// Words that a person can act on, instead of the name of an error of the library.
fn explain(error: ureq::Error) -> anyhow::Error {
    match error {
        ureq::Error::Timeout(_) => {
            anyhow::anyhow!("github.com did not answer in time. Check your internet connection.")
        }
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Io(_) => {
            anyhow::anyhow!("Cannot reach github.com. Check your internet connection.")
        }
        ureq::Error::StatusCode(code) => anyhow::anyhow!("github.com answered with the error {code}."),
        other => anyhow::anyhow!("{other}"),
    }
}

/// The address of the repository. Debug builds only: ZEZ_UPDATE_URL points everything at a server on
/// this computer, for testing.
fn base() -> String {
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("ZEZ_UPDATE_URL") {
        return base;
    }
    REPO.to_string()
}

/// The newest release, if it is newer than `current`.
pub fn check(current: &str) -> Result<Option<Latest>> {
    check_at(&base(), current)
}

/// The name that the app gives itself in a request. Debug builds add the number of the process, for tests.
fn client_name() -> String {
    #[cfg(debug_assertions)]
    return format!("zeezou-{}", std::process::id());
    #[cfg(not(debug_assertions))]
    "zeezou".to_string()
}

fn agent(seconds: u64, base: &str) -> Result<ureq::Agent> {
    // Plain http is for the tests, and only on this computer.
    if !(base.starts_with("https://") || base.starts_with("http://127.0.0.1:")) {
        bail!("only https:// addresses are allowed");
    }
    // Trust what Windows trusts, as the installer of packages does.
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    Ok(ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent(client_name())
        .build()
        .new_agent())
}

fn check_at(base: &str, current: &str) -> Result<Option<Latest>> {
    let agent = agent(15, base)?;
    let mut response = agent.get(format!("{base}/releases.atom")).call().map_err(explain)?;
    let feed = response.body_mut().with_config().limit(MOST_BYTES).read_to_string().map_err(explain)?;
    Ok(highest_version(&feed)
        .filter(|version| is_newer(version, current))
        .map(|version| Latest { url: format!("{REPO}/releases/tag/v{version}"), version }))
}

// ---- Downloading and installing a newer version

/// What the workflow of the release calls the file.
fn asset_name(version: &str) -> String {
    format!("zez-{version}-{}-update.zip", sys::PLATFORM)
}

fn release_url(base: &str, version: &str, file: &str) -> String {
    format!("{base}/releases/download/v{version}/{file}")
}

/// `name -> sha256` from the text of `SHA256SUMS.txt`. Lines that are not a checksum and a name are skipped.
fn parse_sums(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (hash, name) = line.trim().split_once(char::is_whitespace)?;
            let valid = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
            valid.then(|| (name.trim().trim_start_matches('*').to_string(), hash.to_ascii_lowercase()))
        })
        .collect()
}

/// Saves a file and returns its SHA-256. It stops at `limit` bytes.
fn download(base: &str, url: &str, to: &Path, limit: u64) -> Result<String> {
    let agent = agent(900, base)?;
    let response = agent.get(url).call().map_err(explain)?;
    let mut source = response.into_body().into_with_config().limit(limit).reader();
    let mut file = File::create(to)?;
    let (mut hash, mut buffer) = (Sha256::new(), vec![0u8; 64 * 1024]);
    loop {
        let n = source.read(&mut buffer).context("the download was cut off or is too big")?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n])?;
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn valid_version(version: &str) -> bool {
    tag_version(&format!("v{version}")).is_some()
}

/// Downloads the file of a release and the list of checksums next to it, and keeps the file only if they agree.
fn fetch(base: &str, version: &str, dir: &Path) -> Result<PathBuf> {
    if !valid_version(version) {
        bail!("'{version}' is not a version number");
    }
    fs::create_dir_all(dir)?;
    let sums_path = dir.join("SHA256SUMS.txt");
    download(base, &release_url(base, version, "SHA256SUMS.txt"), &sums_path, MAX_SUMS)?;
    let sums = parse_sums(&fs::read_to_string(&sums_path).context("the list of checksums is not text")?);
    let name = asset_name(version);
    let want = sums.get(&name).with_context(|| format!("the list of checksums of this release has no {name}"))?;
    let path = dir.join(&name);
    let got = download(base, &release_url(base, version, &name), &path, MAX_ASSET)?;
    if !got.eq_ignore_ascii_case(want) {
        let _ = fs::remove_file(&path);
        bail!("{name} does not match its checksum, so it was not used (got {got}, wanted {want})");
    }
    Ok(path)
}

/// Whether a name in the update zip is one that belongs to ZeeZou.
fn allowed_entry(name: &str) -> bool {
    match name {
        name if name == sys::exe("zez") || name == sys::exe("zeezou") => true,
        _ => name.strip_prefix("packages/").is_some_and(|file| {
            file.ends_with(".toml")
                && file.len() > 5
                && file.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
                && !file.starts_with('.')
        }),
    }
}

/// Unzips the update, and only what belongs to it: the two programs and manifests in `packages/`.
fn unpack(zip_path: &Path, to: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(zip_path)?).context("the update is not a ZIP file")?;
    let mut total = 0u64;
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i)?;
        let name = entry.name()?.replace('\\', "/");
        total += entry.size();
        if entry.is_dir() {
            if name != "packages/" {
                bail!("the update holds a folder that it should not: {name}");
            }
        } else if !allowed_entry(&name) {
            bail!("the update holds a file that it should not: {name}");
        }
    }
    if total > MAX_ASSET {
        bail!("the update is bigger than it should be");
    }
    fs::create_dir_all(to.join("packages"))?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.replace('\\', "/");
        std::io::copy(&mut entry, &mut File::create(to.join(&name))?)?;
    }
    for program in [sys::exe("zez"), sys::exe("zeezou")] {
        if !to.join(&program).is_file() {
            bail!("the update has no {program}");
        }
        // A new file has no permission to run on Linux and macOS, so it is given here.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(to.join(&program), fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}

/// The new `zez.exe` must say that it is the version that the release says. This catches a wrong file in the zip.
fn check_version(zez: &Path, version: &str) -> Result<()> {
    // A program that was just written is often held for a moment by an antivirus program that scans it.
    // Windows then refuses to start it, so it is tried again for a few seconds.
    let started = Instant::now();
    let mut child = loop {
        match Command::new(zez)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => break child,
            Err(e)
                if e.kind() == std::io::ErrorKind::PermissionDenied && started.elapsed() < Duration::from_secs(30) =>
            {
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(e) => {
                return Err(e).context(
                    "cannot run the new zez.exe to check its version. An antivirus program may be holding it",
                );
            }
        }
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            bail!("the new zez.exe did not answer");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut said = String::new();
    child.stdout.take().context("no output")?.read_to_string(&mut said)?;
    if said.trim() != format!("zez {version}") {
        bail!("the update says it is '{}', but the release is {version}", said.trim());
    }
    Ok(())
}

/// Whether Windows lets this file be replaced: another program may hold it, such as an antivirus program
/// that scans it, or a program that has it open. It opens the file with the right to delete it, the way a
/// rename needs, and changes nothing. A hold that lasts a few seconds is waited out.
#[cfg(windows)]
fn check_free(path: &Path, wait: Duration) -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    const SHARE_ALL: u32 = 7;
    if !path.exists() {
        return Ok(());
    }
    let started = Instant::now();
    loop {
        match fs::OpenOptions::new().access_mode(DELETE).share_mode(SHARE_ALL).open(path) {
            Ok(_) => return Ok(()),
            Err(_) if started.elapsed() < wait => std::thread::sleep(Duration::from_millis(250)),
            Err(e) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                return Err(e).with_context(|| {
                    format!(
                        "{name} cannot be replaced now. An antivirus program or another program may be holding it. \
                         Close that program, or wait a minute, and try again. Nothing was changed"
                    )
                });
            }
        }
    }
}

/// Linux and macOS let a file be replaced while another program holds it, so there is nothing to wait for.
#[cfg(not(windows))]
fn check_free(_path: &Path, _wait: Duration) -> Result<()> {
    Ok(())
}

/// Checks that the folder accepts new files, and that none of the files that an update replaces is held.
fn check_can_replace(dir: &Path, files: &[PathBuf], wait: Duration) -> Result<()> {
    fs::create_dir_all(dir)?;
    let probe = dir.join(".zez-write-test");
    File::create(&probe)
        .and_then(|_| fs::remove_file(&probe))
        .with_context(|| format!("cannot write in {}. Nothing was changed", dir.display()))?;
    files.iter().try_for_each(|file| check_free(file, wait))
}

const HOLD_WAIT: Duration = Duration::from_secs(10);

/// Puts the new programs and manifests in place. A running program can be renamed on Windows but not
/// deleted, so the old one is renamed to `.old`, which the next start removes. If anything fails, the old
/// programs come back.
pub fn install_files(exe_dir: &Path, packages: &Path, unpacked: &Path) -> Result<()> {
    let mut done: Vec<String> = Vec::new();
    let result = (|| -> Result<()> {
        for name in [sys::exe("zeezou"), sys::exe("zez")] {
            let name = name.as_str();
            let (target, old) = (exe_dir.join(name), exe_dir.join(format!("{name}.old")));
            if old.exists() {
                fs::remove_file(&old).with_context(|| format!("cannot remove the old {}", old.display()))?;
            }
            if target.exists() {
                fs::rename(&target, &old).with_context(|| format!("cannot move {name} out of the way"))?;
            }
            done.push(name.to_string());
            fs::copy(unpacked.join(name), &target).with_context(|| format!("cannot put the new {name} in place"))?;
        }
        fs::create_dir_all(packages)?;
        for entry in fs::read_dir(unpacked.join("packages"))?.flatten() {
            let (from, to) = (entry.path(), packages.join(entry.file_name()));
            let temp = packages.join(format!("{}.tmp", entry.file_name().to_string_lossy()));
            fs::copy(&from, &temp)?;
            // The manifest appears whole or not at all.
            fs::rename(&temp, &to)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        for name in done.into_iter().rev() {
            let (target, old) = (exe_dir.join(&name), exe_dir.join(format!("{name}.old")));
            if old.exists() {
                let _ = fs::remove_file(&target);
                let _ = fs::rename(&old, &target);
            }
        }
        return Err(e.context("the update was not installed, and the old version is back"));
    }
    Ok(())
}

/// Removes what an earlier update left: the old programs and the downloads. Nothing here may fail the start.
pub fn cleanup(layout: &Layout, exe_dir: &Path) {
    for name in [sys::exe("zeezou"), sys::exe("zez")] {
        let _ = fs::remove_file(exe_dir.join(format!("{name}.old")));
    }
    for entry in fs::read_dir(layout.root.join("temp")).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("update-") {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Downloads the release `latest`, checks it, and puts it in place. `current` is the version that runs now.
/// The caller then starts the new app with `restart` and ends this one.
pub fn apply(layout: &Layout, exe: &Path, latest: &Latest, current: &str) -> Result<()> {
    apply_from(&base(), layout, exe, latest, current)
}

fn apply_from(base: &str, layout: &Layout, exe: &Path, latest: &Latest, current: &str) -> Result<()> {
    if !is_newer(&latest.version, current) {
        bail!("this is already version {current}, and the release is {}", latest.version);
    }
    let exe_dir = exe.parent().context("cannot find the folder of the app")?;
    // Look first, so that a program that is held does not cost a download, and the services keep running.
    let programs: Vec<PathBuf> = [sys::exe("zeezou"), sys::exe("zez")]
        .iter()
        .flat_map(|name| [exe_dir.join(name), exe_dir.join(format!("{name}.old"))])
        .collect();
    check_can_replace(exe_dir, &programs, HOLD_WAIT)?;
    let work = layout.root.join("temp").join(format!("update-{}", latest.version));
    let _ = fs::remove_dir_all(&work);
    let file = fetch(base, &latest.version, &work)?;
    let new = work.join("new");
    unpack(&file, &new)?;
    let manifests: Vec<PathBuf> =
        fs::read_dir(new.join("packages"))?.flatten().map(|entry| layout.packages().join(entry.file_name())).collect();
    check_can_replace(&layout.packages(), &manifests, HOLD_WAIT)?;
    check_version(&new.join(sys::exe("zez")), &latest.version)?;
    // The services run from the old zez.exe, so they are stopped before it is replaced.
    crate::daemon::stop(layout)?;
    install_files(exe_dir, &layout.packages(), &new)?;
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

/// Starts the app again, to take over when the one that runs now has ended.
pub fn restart(exe: &Path) -> Result<()> {
    let mut command = Command::new(exe);
    command
        .arg("--after")
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    sys::new_group(&mut command);
    command.spawn().context("cannot start the new version")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    /// The names of the two programs on this system.
    const ZEZ: &str = if cfg!(windows) { "zez.exe" } else { "zez" };
    const ZEEZOU: &str = if cfg!(windows) { "zeezou.exe" } else { "zeezou" };

    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// A server on this computer that answers one request with `reply`. Returns its address.
    fn serve(reply: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut seen = Vec::new();
                let mut chunk = [0u8; 512];
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => seen.extend_from_slice(&chunk[..n]),
                    }
                }
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        base
    }

    /// A feed like the one of GitHub, with a release for each tag.
    fn feed(tags: &[&str]) -> String {
        let mut body = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<feed xmlns=\"http://www.w3.org/2005/Atom\">\n  <title>Release notes from zeezou</title>\n",
        );
        for tag in tags {
            body += &format!(
                "  <entry>\n    <id>tag:github.com,2008:Repository/1/{tag}</id>\n    <link rel=\"alternate\" type=\"text/html\" href=\"https://github.com/guru-dadan/zeezou/releases/tag/{tag}\"/>\n    <title>zez {tag}</title>\n  </entry>\n"
            );
        }
        body += "</feed>\n";
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/atom+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[test]
    fn the_highest_release_is_reported_with_a_page_that_we_build() {
        // Not in order, and 0.0.10 is above 0.0.9 by number, not by text.
        let found = check_at(&serve(feed(&["v0.0.9", "v0.0.2", "v0.0.10", "v0.0.1"])), "0.0.1").unwrap().unwrap();
        assert_eq!(found.version, "0.0.10");
        assert_eq!(found.url, "https://github.com/guru-dadan/zeezou/releases/tag/v0.0.10");
    }

    #[test]
    fn the_same_or_an_older_release_is_not_news() {
        assert_eq!(check_at(&serve(feed(&["v0.0.1"])), "0.0.1").unwrap(), None);
        assert_eq!(check_at(&serve(feed(&["v0.0.9", "v0.0.2"])), "0.0.9").unwrap(), None);
        assert_eq!(check_at(&serve(feed(&["v0.0.9"])), "0.1.0").unwrap(), None);
    }

    #[test]
    fn no_release_yet_or_strange_tags_are_not_news() {
        assert_eq!(check_at(&serve(feed(&[])), "0.0.1").unwrap(), None);
        assert_eq!(
            check_at(&serve(feed(&["v9.9.9-beta", "nightly", "v1.2", "v1.2.3.4", "9.9.9"])), "0.0.1").unwrap(),
            None
        );
        // A strange tag does not hide a good one.
        let found = check_at(&serve(feed(&["v9.9.9-beta", "v0.0.2"])), "0.0.1").unwrap().unwrap();
        assert_eq!(found.version, "0.0.2");
    }

    #[test]
    fn a_page_that_is_not_there_is_an_error_in_plain_words() {
        let reply = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string();
        let error = check_at(&serve(reply), "0.0.1").unwrap_err().to_string();
        assert_eq!(error, "github.com answered with the error 404.");
    }

    #[test]
    fn nobody_listening_is_an_error_in_plain_words() {
        // A port that was free a moment ago.
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let error = check_at(&format!("http://127.0.0.1:{port}"), "0.0.1").unwrap_err().to_string();
        assert!(error.contains("Cannot reach github.com"), "{error}");
    }

    #[test]
    fn only_https_or_this_computer_is_asked() {
        assert!(check_at("http://example.com", "0.0.1").is_err());
        assert!(check_at("ftp://example.com", "0.0.1").is_err());
    }

    #[test]
    fn versions_are_compared_by_number() {
        assert!(is_newer("0.0.10", "0.0.9"));
        assert!(is_newer("0.1.0", "0.0.99"));
        assert!(!is_newer("0.0.1", "0.0.1"));
        assert_eq!(tag_version("v1.22.3"), Some("1.22.3".into()));
        for bad in ["v1.2", "1.2.3", "v1.2.3-beta", "v1.2.3.4", "v1..3", "v1.2.<script>", "v1234567890.0.0", ""] {
            assert_eq!(tag_version(bad), None, "{bad}");
        }
    }

    // ---- download and install

    fn ok(body: &[u8]) -> Vec<u8> {
        let mut reply =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
        reply.extend_from_slice(body);
        reply
    }

    /// A server that answers each address with its own body, and 404 for the rest. It serves every request.
    fn serve_routes(routes: Vec<(String, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut seen = Vec::new();
                let mut chunk = [0u8; 512];
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => seen.extend_from_slice(&chunk[..n]),
                    }
                }
                let request = String::from_utf8_lossy(&seen).into_owned();
                let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
                let reply = match routes.iter().find(|(p, _)| *p == path) {
                    Some((_, body)) => ok(body),
                    None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                };
                let _ = stream.write_all(&reply);
            }
        });
        base
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in entries {
            writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    fn sha(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A folder of its own for one test.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zez-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_list_of_checksums_is_read_by_name() {
        let a = "a".repeat(64);
        let b = "B".repeat(64);
        let text = format!("{a}  one.zip\n{b} *two.exe\nnot a checksum  three\n{}  four\n\n", "c".repeat(63));
        let sums = parse_sums(&text);
        assert_eq!(sums["one.zip"], a);
        assert_eq!(sums["two.exe"], "b".repeat(64));
        assert_eq!(sums.len(), 2, "{sums:?}");
    }

    #[test]
    fn a_download_that_matches_its_checksum_is_kept() {
        let update = zip_of(&[(ZEZ, b"x"), (ZEEZOU, b"y")]);
        let name = asset_name("0.0.2");
        let sums = format!("{}  {name}\n{}  other.zip\n", sha(&update), "0".repeat(64));
        let base = serve_routes(vec![
            ("/releases/download/v0.0.2/SHA256SUMS.txt".into(), sums.into_bytes()),
            (format!("/releases/download/v0.0.2/{name}"), update.clone()),
        ]);
        let dir = folder("fetch-ok");
        let got = fetch(&base, "0.0.2", &dir).unwrap();
        assert_eq!(fs::read(&got).unwrap(), update);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_download_that_does_not_match_is_thrown_away() {
        let update = zip_of(&[(ZEZ, b"x")]);
        let name = asset_name("0.0.2");
        let sums = format!("{}  {name}\n", "0".repeat(64));
        let base = serve_routes(vec![
            ("/releases/download/v0.0.2/SHA256SUMS.txt".into(), sums.into_bytes()),
            (format!("/releases/download/v0.0.2/{name}"), update),
        ]);
        let dir = folder("fetch-bad");
        let error = fetch(&base, "0.0.2", &dir).unwrap_err().to_string();
        assert!(error.contains("does not match its checksum"), "{error}");
        assert!(!dir.join(&name).exists(), "the bad file must not stay");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_release_without_a_checksum_for_the_file_is_refused() {
        let base = serve_routes(vec![
            (
                "/releases/download/v0.0.2/SHA256SUMS.txt".into(),
                format!("{}  something-else.zip\n", "1".repeat(64)).into_bytes(),
            ),
            (format!("/releases/download/v0.0.2/{}", asset_name("0.0.2")), b"zip".to_vec()),
        ]);
        let dir = folder("fetch-none");
        let error = fetch(&base, "0.0.2", &dir).unwrap_err().to_string();
        assert!(error.contains(&format!("has no {}", asset_name("0.0.2"))), "{error}");
        // No list of checksums at all.
        let error = fetch(&serve_routes(vec![]), "0.0.2", &dir).unwrap_err().to_string();
        assert!(error.contains("404"), "{error}");
        // A version that is not three numbers never becomes part of an address.
        assert!(fetch(&base, "0.0.2/../../x", &dir).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn only_what_belongs_to_zeezou_is_unpacked() {
        let dir = folder("unpack");
        let good = dir.join("good.zip");
        fs::write(&good, zip_of(&[(ZEZ, b"1"), (ZEEZOU, b"2"), ("packages/php-8.4.30.toml", b"name")])).unwrap();
        unpack(&good, &dir.join("good")).unwrap();
        assert_eq!(fs::read(dir.join("good").join(ZEEZOU)).unwrap(), b"2");
        assert_eq!(fs::read(dir.join("good/packages/php-8.4.30.toml")).unwrap(), b"name");

        for (label, strange) in [
            ("a path out of the folder", "../evil.exe"),
            ("a path that goes out in the middle", "packages/../../evil.toml"),
            ("a program that is not ZeeZou", "evil.exe"),
            ("a deeper folder", "packages/sub/x.toml"),
            ("a program in packages", "packages/x.exe"),
            ("a hidden file", "packages/.x.toml"),
            ("an absolute path", "C:/Windows/evil.toml"),
            ("zeezou.toml, the settings of the person", "zeezou.toml"),
            ("data", "data/mysql/x"),
        ] {
            let bad = dir.join("bad.zip");
            fs::write(&bad, zip_of(&[(ZEZ, b"1"), (ZEEZOU, b"2"), (strange, b"x")])).unwrap();
            let error = unpack(&bad, &dir.join("bad")).unwrap_err().to_string();
            assert!(error.contains("should not"), "{label}: {error}");
            assert!(!dir.join("bad").join("evil.exe").exists());
        }
        // Without both programs it is not an update.
        let half = dir.join("half.zip");
        fs::write(&half, zip_of(&[(ZEZ, b"1")])).unwrap();
        assert!(unpack(&half, &dir.join("half")).unwrap_err().to_string().contains(&format!("no {ZEEZOU}")));
        assert!(unpack(&dir.join("missing.zip"), &dir.join("m")).is_err());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg(windows)]
    fn a_running_program_is_replaced_by_renaming_it() {
        use std::os::windows::process::CommandExt;
        let dir = folder("swap");
        let (exe_dir, packages, new) = (dir.join("app"), dir.join("app/packages"), dir.join("new"));
        fs::create_dir_all(&packages).unwrap();
        fs::create_dir_all(new.join("packages")).unwrap();
        // A real running program: Windows must allow the rename, and must not allow the delete.
        let ping = Path::new(&std::env::var("SystemRoot").unwrap()).join("System32/PING.EXE");
        fs::copy(&ping, exe_dir_file(&exe_dir, ZEEZOU)).unwrap();
        let mut running = Command::new(exe_dir.join(ZEEZOU))
            .args(["-n", "60", "127.0.0.1"])
            .creation_flags(0x0800_0000)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        assert!(fs::remove_file(exe_dir.join(ZEEZOU)).is_err(), "a running program cannot be deleted");
        fs::write(exe_dir.join(ZEZ), b"old zez").unwrap();
        fs::write(packages.join("php-8.4.29.toml"), b"old manifest").unwrap();
        fs::write(packages.join("my-own.toml"), b"mine").unwrap();
        fs::write(new.join(ZEEZOU), b"new app").unwrap();
        fs::write(new.join(ZEZ), b"new zez").unwrap();
        fs::write(new.join("packages/php-8.4.29.toml"), b"new manifest").unwrap();
        fs::write(new.join("packages/php-8.5.1.toml"), b"added").unwrap();

        let done = install_files(&exe_dir, &packages, &new);
        let _ = running.kill();
        let _ = running.wait();
        done.unwrap();
        assert_eq!(fs::read(exe_dir.join(ZEEZOU)).unwrap(), b"new app");
        assert_eq!(fs::read(exe_dir.join(ZEZ)).unwrap(), b"new zez");
        assert!(exe_dir.join(format!("{ZEEZOU}.old")).is_file() && exe_dir.join(format!("{ZEZ}.old")).is_file());
        assert_eq!(fs::read(packages.join("php-8.4.29.toml")).unwrap(), b"new manifest");
        assert_eq!(fs::read(packages.join("php-8.5.1.toml")).unwrap(), b"added");
        assert_eq!(fs::read(packages.join("my-own.toml")).unwrap(), b"mine", "a manifest of the person stays");
        assert!(!packages.join("php-8.5.1.toml.tmp").exists());

        // The next start removes the old programs, and what the update left in temp.
        let layout = Layout { root: dir.clone() };
        fs::create_dir_all(dir.join("temp/update-0.0.2")).unwrap();
        fs::create_dir_all(dir.join("temp/other")).unwrap();
        cleanup(&layout, &exe_dir);
        assert!(!exe_dir.join(format!("{ZEEZOU}.old")).exists() && !exe_dir.join(format!("{ZEZ}.old")).exists());
        assert!(!dir.join("temp/update-0.0.2").exists() && dir.join("temp/other").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    fn exe_dir_file(dir: &Path, name: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn when_the_install_fails_the_old_programs_come_back() {
        let dir = folder("rollback");
        let (exe_dir, packages, new) = (dir.join("app"), dir.join("app/packages"), dir.join("new"));
        fs::create_dir_all(&packages).unwrap();
        fs::create_dir_all(new.join("packages")).unwrap();
        fs::write(exe_dir.join(ZEEZOU), b"old app").unwrap();
        fs::write(exe_dir.join(ZEZ), b"old zez").unwrap();
        fs::write(new.join(ZEEZOU), b"new app").unwrap();
        fs::write(new.join(ZEZ), b"new zez").unwrap();
        // A leftover that cannot be removed: a folder with something in it, where zez.exe.old must go.
        fs::create_dir_all(exe_dir.join(format!("{ZEZ}.old"))).unwrap();
        fs::write(exe_dir.join(format!("{ZEZ}.old")).join("stuck"), b"x").unwrap();

        let error = format!("{:#}", install_files(&exe_dir, &packages, &new).unwrap_err());
        assert!(error.contains("the old version is back"), "{error}");
        assert_eq!(fs::read(exe_dir.join(ZEEZOU)).unwrap(), b"old app", "the first program was put back");
        assert_eq!(fs::read(exe_dir.join(ZEZ)).unwrap(), b"old zez");
        assert!(!exe_dir.join(format!("{ZEEZOU}.old")).exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg(windows)]
    fn the_new_program_must_say_that_it_is_the_version_of_the_release() {
        // A program that is not zez does not say "zez <version>".
        let ping = Path::new(&std::env::var("SystemRoot").unwrap()).join("System32/PING.EXE");
        let error = check_version(&ping, "0.0.2").unwrap_err().to_string();
        assert!(error.contains("but the release is 0.0.2"), "{error}");
    }

    #[test]
    fn nothing_is_downloaded_for_a_version_that_is_not_newer() {
        let dir = folder("older");
        let layout = Layout { root: dir.clone() };
        let latest = Latest { version: "0.0.1".into(), url: String::new() };
        let error = apply_from("http://127.0.0.1:1", &layout, &dir.join(ZEEZOU), &latest, "0.0.1").unwrap_err();
        assert!(error.to_string().contains("already version 0.0.1"), "{error}");
        assert!(!dir.join("temp").exists(), "nothing was started");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg(windows)]
    fn a_file_that_another_program_holds_is_found_before_anything_changes() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("held");
        let free = dir.join("free.exe");
        let held = dir.join("held.exe");
        fs::write(&free, b"x").unwrap();
        fs::write(&held, b"x").unwrap();
        let none = Duration::from_millis(0);
        // A file that is not there yet is fine, and so is one that nobody holds, even if it is open for reading.
        let _reading = fs::OpenOptions::new().read(true).share_mode(7).open(&free).unwrap();
        check_can_replace(&dir, &[free.clone(), dir.join("new.toml")], none).unwrap();
        // A file that is open without the right to delete it cannot be renamed, as with an antivirus program.
        let _lock = fs::OpenOptions::new().read(true).share_mode(1).open(&held).unwrap();
        let error = format!("{:#}", check_can_replace(&dir, &[free, held.clone()], none).unwrap_err());
        assert!(error.contains("held.exe cannot be replaced now") && error.contains("Nothing was changed"), "{error}");
        assert_eq!(fs::read(&held).unwrap(), b"x");
        drop(_lock);
        check_can_replace(&dir, &[held], none).unwrap();
        // The probe file does not stay.
        assert!(!dir.join(".zez-write-test").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    #[cfg(windows)]
    fn a_hold_that_ends_soon_is_waited_out() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("held-short");
        let file = dir.join("scan.exe");
        fs::write(&file, b"x").unwrap();
        let lock = fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            drop(lock);
        });
        check_free(&file, Duration::from_secs(5)).unwrap();
        release.join().unwrap();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_update_is_always_the_zip_of_the_release() {
        // The name holds the system that runs the app, so each system takes its own file.
        assert_eq!(asset_name("0.0.2"), format!("zez-0.0.2-{}-update.zip", sys::PLATFORM));
        if cfg!(windows) {
            assert_eq!(asset_name("0.0.2"), "zez-0.0.2-windows-x86_64-update.zip");
        }
    }
}
