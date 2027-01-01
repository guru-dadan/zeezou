//! The portable folder: where everything lives, and the optional settings file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Clone)]
pub struct Layout {
    pub root: PathBuf,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(default, deny_unknown_fields)]
pub struct Ports {
    pub http: u16,
    pub php: u16,
    pub mysql: u16,
    /// Mailpit receives mail here.
    pub smtp: u16,
    /// Mailpit's web page.
    pub mail: u16,
    /// PostgreSQL, when it is installed.
    pub postgres: u16,
    /// Redis, when it is installed.
    pub redis: u16,
}

impl Default for Ports {
    fn default() -> Self {
        Ports { http: 8080, php: 9000, mysql: 3306, smtp: 1025, mail: 8025, postgres: 5432, redis: 6379 }
    }
}

/// The content of `zeezou.toml`. Everything in it is optional.
#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub ports: Ports,
    /// Chosen versions, such as `mysql = "8.4"`. Set by `zez use`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub versions: BTreeMap<String, String>,
    /// Choices for one site, keyed by its folder name in `www/`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub sites: BTreeMap<String, SiteSettings>,
    /// Choices of the desktop app.
    #[serde(skip_serializing_if = "AppSettings::is_default")]
    pub app: AppSettings,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct AppSettings {
    /// `system`, `light`, or `dark`. Empty means light, as in the design.
    pub theme: String,
    /// Start the services when the app opens.
    pub auto_start: bool,
    /// `en`, `id`, or empty for the language of Windows.
    pub language: String,
    /// Ask GitHub for a newer version of ZeeZou each time the app opens. On unless the person turns it off.
    pub check_updates: bool,
    /// Closing the window hides it in the tray, and ZeeZou keeps running there.
    pub close_to_tray: bool,
    /// The program that opens a file from the app. Empty means the one that the system picks for the file.
    pub editor: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            theme: String::new(),
            auto_start: false,
            language: String::new(),
            check_updates: true,
            close_to_tray: false,
            editor: String::new(),
        }
    }
}

impl AppSettings {
    fn is_default(&self) -> bool {
        *self == AppSettings::default()
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct SiteSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub php: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mysql: Option<String>,
}

impl Layout {
    /// `ZEZ_HOME` if it has a value, otherwise the folder that holds `zez.exe`.
    pub fn discover() -> Result<Self> {
        let root = match std::env::var_os("ZEZ_HOME").filter(|home| !home.is_empty()) {
            Some(home) => PathBuf::from(home),
            None => std::env::current_exe()?.parent().context("zez has no parent folder")?.to_path_buf(),
        };
        let root = std::path::absolute(root)?;
        // These characters would change the meaning of the generated Nginx config.
        if root.to_string_lossy().contains(['$', '"', ';', '{', '}']) {
            bail!("The folder path {} contains a character that Nginx cannot handle. Move ZeeZou.", root.display());
        }
        Ok(Layout { root })
    }

    pub fn settings(&self) -> Result<Settings> {
        let path = self.root.join("zeezou.toml");
        if !path.exists() {
            return Ok(Settings::default());
        }
        let text = std::fs::read_to_string(&path)?;
        toml::from_str(&text).with_context(|| format!("cannot read {}", path.display()))
    }

    /// Whether this text could be `zeezou.toml`. The settings page of the app uses it before it saves an edit.
    pub fn check_settings(text: &str) -> Result<()> {
        toml::from_str::<Settings>(text).map(|_| ()).map_err(|e| anyhow::anyhow!("{}", e.message()))
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        std::fs::write(self.root.join("zeezou.toml"), toml::to_string(settings)?)?;
        Ok(())
    }

    /// Each MySQL series has its own data folder, so one never upgrades the data of another.
    pub fn mysql_data(&self, series: &str) -> PathBuf {
        self.data().join(format!("mysql-{series}"))
    }

    pub fn mysql_client(&self, series: &str) -> PathBuf {
        self.config().join(format!("mysql-client-{series}.ini"))
    }

    pub fn mysql_config(&self, series: &str) -> PathBuf {
        self.config().join(format!("my-{series}.ini"))
    }

    /// Which MySQL version last opened the data folder of a series.
    pub fn mysql_version_record(&self, series: &str) -> PathBuf {
        self.run().join(format!("mysql-{series}.version"))
    }

    pub fn redis_data(&self) -> PathBuf {
        self.data().join("redis")
    }

    /// Each PostgreSQL major version has its own data folder.
    pub fn postgres_data(&self, major: &str) -> PathBuf {
        self.data().join(format!("postgres-{major}"))
    }

    /// Copies of MySQL data, made before another version opens it.
    pub fn backups(&self) -> PathBuf {
        self.data().join("backups")
    }

    /// Database dumps made by `zez db export`.
    pub fn exports(&self) -> PathBuf {
        self.data().join("exports")
    }

    pub fn apps(&self) -> PathBuf {
        self.root.join("apps")
    }
    pub fn config(&self) -> PathBuf {
        self.root.join("config")
    }
    pub fn data(&self) -> PathBuf {
        self.root.join("data")
    }
    pub fn run(&self) -> PathBuf {
        self.root.join("data").join("zez")
    }
    pub fn temp(&self) -> PathBuf {
        self.root.join("temp")
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
    pub fn packages(&self) -> PathBuf {
        self.root.join("packages")
    }
    pub fn www(&self) -> PathBuf {
        self.root.join("www")
    }

    pub fn create_dirs(&self) -> Result<()> {
        for dir in [self.apps(), self.config(), self.run(), self.logs(), self.www(), self.root.join("temp")] {
            std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
        }
        Ok(())
    }
}

/// Path with forward slashes, as Nginx, PHP, and MySQL config files expect.
pub fn slashes(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_choices_are_not_written() {
        let text = toml::to_string(&Settings::default()).unwrap();
        assert!(text.contains("[ports]"));
        for empty in ["versions", "sites", "app"] {
            assert!(!text.contains(empty), "{empty} should not be written: {text}");
        }
        let mut settings = Settings::default();
        settings.sites.entry("blog".into()).or_default().php = Some("8.3".into());
        let again: Settings = toml::from_str(&toml::to_string(&settings).unwrap()).unwrap();
        assert_eq!(again.sites["blog"].php.as_deref(), Some("8.3"));
        assert_eq!(again.sites["blog"].mysql, None);
    }
}
