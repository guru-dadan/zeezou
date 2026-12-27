//! Asks GitHub whether a newer version of Zeezou was released.
//!
//! The release feed of the repository (`releases.atom`) lists every release, pre-releases too,
//! and the page `releases/latest` does not. Only the version numbers in it are read. Nothing about
//! the user is sent.

use std::time::Duration;

use anyhow::{Result, bail};
use ureq::tls::{RootCerts, TlsConfig};

use crate::manifest::version_key;

pub const REPO: &str = "https://github.com/guru-dadan/zeezou";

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

/// The newest release, if it is newer than `current`.
pub fn check(current: &str) -> Result<Option<Latest>> {
    // Debug builds only: ZEZ_UPDATE_URL points the check at a server on this computer, for testing.
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("ZEZ_UPDATE_URL") {
        return check_at(&base, current);
    }
    check_at(REPO, current)
}

fn check_at(base: &str, current: &str) -> Result<Option<Latest>> {
    // Plain http is for the tests, and only on this computer.
    if !(base.starts_with("https://") || base.starts_with("http://127.0.0.1:")) {
        bail!("only https:// addresses are allowed");
    }
    // Trust what Windows trusts, as the installer of packages does.
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent("zeezou")
        .build()
        .new_agent();
    let mut response = agent.get(format!("{base}/releases.atom")).call().map_err(explain)?;
    let feed = response.body_mut().with_config().limit(MOST_BYTES).read_to_string().map_err(explain)?;
    Ok(highest_version(&feed)
        .filter(|version| is_newer(version, current))
        .map(|version| Latest { url: format!("{REPO}/releases/tag/v{version}"), version }))
}

#[cfg(test)]
mod tests {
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
}
