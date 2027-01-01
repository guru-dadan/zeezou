//! Package manifests: one TOML file per package version in `packages/`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub sha256: String,
    /// Tried in order. Every one must serve the same file.
    pub urls: Vec<String>,
    /// For a download that is one file and not an archive: the name that it gets in the package folder.
    #[serde(default)]
    pub file: Option<String>,
    /// PHP extensions that PHP does not ship. They are added to the package folder after it is installed.
    #[serde(default)]
    pub extensions: Vec<Extension>,
}

/// One PHP extension for Windows, made for the PHP version of its manifest.
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Extension {
    /// Such as `redis`. It is saved as `ext/php_redis.dll`.
    pub name: String,
    pub version: String,
    pub sha256: String,
    /// Tried in order. Every one must serve the same ZIP file.
    pub urls: Vec<String>,
    /// The name of the DLL inside the ZIP file.
    pub dll: String,
}

impl Extension {
    /// Where the extension lives inside the folder of a PHP version.
    pub fn path(&self, php: &Path) -> PathBuf {
        php.join("ext").join(format!("php_{}.dll", self.name))
    }
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self> {
        let m: Manifest = toml::from_str(text)?;
        // Name and version become folder names, so they must not contain path parts.
        let safe = |s: &str| {
            !s.is_empty() && !s.starts_with('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        };
        if !safe(&m.name) || !safe(&m.version) {
            bail!("invalid package name or version");
        }
        let hash = |s: &str| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit());
        if !hash(&m.sha256) || !m.extensions.iter().all(|e| hash(&e.sha256)) {
            bail!("sha256 must be 64 hexadecimal characters");
        }
        if let Some(file) = &m.file
            && !safe(file)
        {
            bail!("invalid file name");
        }
        if !m.extensions.iter().all(|e| safe(&e.name) && safe(&e.version)) {
            bail!("invalid extension name or version");
        }
        if m.urls.is_empty() || m.extensions.iter().any(|e| e.urls.is_empty()) {
            bail!("at least one URL is required");
        }
        Ok(m)
    }

    /// The extensions that the PHP in `dir` does not have yet. One that the person added is left alone.
    pub fn missing_extensions(&self, dir: &Path) -> Vec<&Extension> {
        self.extensions.iter().filter(|e| !e.path(dir).is_file()).collect()
    }
}

/// Compares versions number by number, so that 8.10 is newer than 8.9.
pub fn version_key(version: &str) -> Vec<u64> {
    version.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).collect()
}

/// `8.4` matches `8.4` and `8.4.14`, but not `8.40`.
pub fn version_matches(version: &str, wanted: &str) -> bool {
    version == wanted || version.starts_with(&format!("{wanted}."))
}

/// The release series of a version: `9.7` for `9.7.4.1`.
pub fn series(version: &str) -> String {
    version.split('.').take(2).collect::<Vec<_>>().join(".")
}

/// Which versions replace each other. MySQL and PHP update inside a series, such as `8.4`,
/// because a new series is a different product with its own data. Mailpit updates inside a major version.
pub fn update_scope(name: &str, version: &str) -> String {
    // PostgreSQL has a new data format with each major version, so a major version is its own series.
    let parts = if matches!(name, "mailpit" | "postgresql" | "redis") { 1 } else { 2 };
    version.split('.').take(parts).collect::<Vec<_>>().join(".")
}

/// Every manifest in `dir` that is for this computer.
pub fn list(dir: &Path) -> Result<Vec<Manifest>> {
    let entries = std::fs::read_dir(dir).with_context(|| format!("no package folder at {}", dir.display()))?;
    let mut found = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let m = Manifest::parse(&std::fs::read_to_string(&path)?)
            .with_context(|| format!("bad manifest {}", path.display()))?;
        if m.os == std::env::consts::OS && m.arch == std::env::consts::ARCH {
            found.push(m);
        }
    }
    Ok(found)
}

/// The newest manifest in `dir` for this computer that matches `name` or `name@version`.
pub fn find(dir: &Path, spec: &str) -> Result<Manifest> {
    let (name, wanted) = match spec.split_once('@') {
        Some((n, v)) => (n, Some(v)),
        None => (spec, None),
    };
    list(dir)?
        .into_iter()
        .filter(|m| m.name == name && wanted.is_none_or(|w| version_matches(&m.version, w)))
        .max_by_key(|m| version_key(&m.version))
        .with_context(|| format!("no package matches '{spec}'"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_file_package_names_the_file_and_it_cannot_climb_out() {
        let text = |file: &str| {
            format!(
                "name = \"adminer\"\nversion = \"6.3.4\"\nos = \"windows\"\narch = \"x86_64\"\nsha256 = \"{}\"\nfile = \"{file}\"\nurls = [\"https://example.com/a.php\"]\n",
                "a".repeat(64)
            )
        };
        assert_eq!(Manifest::parse(&text("index.php")).unwrap().file.as_deref(), Some("index.php"));
        assert!(Manifest::parse(&text("../index.php")).is_err());
        assert!(Manifest::parse(&text("a/b.php")).is_err());
    }

    #[test]
    fn version_prefix_stops_at_dots() {
        assert!(version_matches("8.4.14", "8.4"));
        assert!(!version_matches("8.40.1", "8.4"));
        assert!(version_key("8.10.0") > version_key("8.9.9"));
        assert_eq!(series("9.7.4.1"), "9.7");
        assert_eq!(update_scope("mysql", "8.4.13"), "8.4");
        assert_eq!(update_scope("php", "8.5.14"), "8.5");
        assert_eq!(update_scope("mailpit", "1.35.1"), "1");
        assert_eq!(update_scope("postgresql", "18.7"), "18");
        assert_eq!(update_scope("redis", "8.12.2"), "8");
    }

    #[test]
    fn an_extension_cannot_climb_out_and_needs_a_hash() {
        let make = |name: &str, sha: &str| {
            let good = "a".repeat(64);
            Manifest::parse(&format!(
                "name='php'\nversion='8.5.14'\nos='windows'\narch='x86_64'\nsha256='{good}'\nurls=['https://x/y.zip']\n\
                 [[extensions]]\nname='{name}'\nversion='6.4.0'\nsha256='{sha}'\nurls=['https://x/r.zip']\ndll='r.dll'"
            ))
        };
        let good = "b".repeat(64);
        let m = make("redis", &good).unwrap();
        assert_eq!(m.extensions[0].path(Path::new("php")), Path::new("php").join("ext").join("php_redis.dll"));
        assert!(make("../redis", &good).is_err());
        assert!(make("redis", "abc").is_err());
    }

    /// A mistake in a manifest would hide every package from the person, so the real ones are read here.
    #[test]
    fn every_manifest_in_the_repository_is_valid() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let mut seen = std::collections::HashSet::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let m = Manifest::parse(&std::fs::read_to_string(&path).unwrap())
                .unwrap_or_else(|e| panic!("{}: {e:#}", path.display()));
            // A wrong system would hide the package, and two manifests for one package would hide each other.
            assert!(["windows", "linux", "macos"].contains(&m.os.as_str()), "{}", path.display());
            assert!(m.urls.iter().all(|u| u.starts_with("https://")), "{}", path.display());
            assert!(
                seen.insert((m.name.clone(), m.version.clone(), m.os.clone(), m.arch.clone())),
                "{}",
                path.display()
            );
            if m.name == "php" && m.os == "windows" {
                // An extension works only with the PHP series that it was built for.
                let built_for = format!("-{}-nts-", series(&m.version));
                assert!(m.extensions.iter().any(|e| e.name == "redis"), "{}", path.display());
                assert!(m.extensions.iter().all(|e| e.dll.contains(&built_for)), "{}", path.display());
            }
        }
    }

    #[test]
    fn rejects_path_tricks_and_bad_hashes() {
        let make = |name: &str, sha: &str| {
            Manifest::parse(&format!(
                "name='{name}'\nversion='1.0'\nos='windows'\narch='x86_64'\nsha256='{sha}'\nurls=['https://x/y.zip']"
            ))
        };
        let good = "a".repeat(64);
        assert!(make("php", &good).is_ok());
        assert!(make("..", &good).is_err());
        assert!(make("a/b", &good).is_err());
        assert!(make("php", "abc").is_err());
    }
}
