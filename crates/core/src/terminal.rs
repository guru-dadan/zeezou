//! A terminal that knows ZeeZou: the programs of the versions in use are on its PATH, and only there.
//! Nothing is written to the registry or to the PATH of the system.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::layout::Layout;
use crate::services::{self, App};

/// What a terminal for one place would use.
pub struct Setup {
    /// Folders to put in front of PATH.
    pub path: Vec<PathBuf>,
    /// The folder where the terminal starts.
    pub dir: PathBuf,
    /// Set in the terminal only: `PHPRC`, `MYSQL_HOME`, and `ZEZ_HOME`.
    pub env: Vec<(String, PathBuf)>,
}

fn present(app: &App) -> bool {
    !app.version.is_empty() && app.dir.is_dir()
}

/// Works out the PATH and the settings for a terminal. With a site, its PHP and MySQL are used,
/// otherwise the default ones. Writes a `php.ini` and a MySQL client file that belong to the terminal only.
pub fn setup(layout: &Layout, site: Option<&str>) -> Result<Setup> {
    let plan = services::preview(layout)?;
    let settings = layout.settings()?;
    let ports = services::ports(&settings.ports, plan.php.len(), plan.mysql.len())?;
    let (mut php, mut mysql) = (0, 0);
    let mut dir = layout.www();
    if let Some(name) = site {
        let found = plan.sites.iter().find(|s| s.name == name).with_context(|| format!("there is no site {name}"))?;
        (php, mysql) = (found.php, found.mysql);
        dir = layout.www().join(name);
    }
    if !dir.is_dir() {
        dir = layout.root.clone();
    }
    let mut path = vec![layout.root.clone()];
    let mut env = vec![("ZEZ_HOME".to_string(), layout.root.clone())];
    let cli = layout.config().join("cli");
    let php_app = &plan.php[php];
    if present(php_app) {
        let home = cli.join(format!("php-{}", php_app.version));
        fs::create_dir_all(&home)?;
        fs::write(home.join("php.ini"), services::php_ini_text(layout, &plan, &ports, php_app)?)?;
        path.push(php_app.dir.clone());
        env.push(("PHPRC".into(), home));
    }
    let mysql_app = &plan.mysql[mysql];
    if present(mysql_app) {
        path.push(mysql_app.dir.join("bin"));
        let client = layout.mysql_client(&crate::manifest::series(&mysql_app.version));
        if client.is_file() {
            // The client reads my.ini in MYSQL_HOME, so "mysql" signs in as root without a password to type.
            let home = cli.join(format!("mysql-{}", crate::manifest::series(&mysql_app.version)));
            fs::create_dir_all(&home)?;
            fs::copy(&client, home.join("my.ini"))?;
            env.push(("MYSQL_HOME".into(), home));
        }
    }
    if let Some(app) = plan.postgres.as_ref().filter(|a| present(a)) {
        let major = crate::postgres::major(&app.version);
        path.push(app.dir.join("bin"));
        let pass = crate::postgres::pgpass(layout, &major);
        if pass.is_file() {
            // psql signs in as postgres with the password in this file, so nothing is typed.
            env.push(("PGPASSFILE".into(), pass));
            env.push(("PGHOST".into(), PathBuf::from("127.0.0.1")));
            env.push(("PGPORT".into(), PathBuf::from(ports.postgres.to_string())));
            env.push(("PGUSER".into(), PathBuf::from("postgres")));
        }
    }
    for app in [Some(&plan.nginx), plan.mailpit.as_ref(), plan.redis.as_ref()].into_iter().flatten() {
        if present(app) {
            path.push(app.dir.clone());
        }
    }
    Ok(Setup { path, dir, env })
}

/// PATH with the folders of ZeeZou in front of what the system has.
pub fn joined_path(dirs: &[PathBuf], old: &std::ffi::OsStr) -> Result<std::ffi::OsString> {
    let mut all: Vec<PathBuf> = dirs.to_vec();
    all.extend(std::env::split_paths(old));
    std::env::join_paths(all).context("a folder name has a character that PATH cannot hold")
}

/// Opens a terminal window for the folder of the site, or for `www`.
pub fn open(layout: &Layout, site: Option<&str>) -> Result<()> {
    let setup = setup(layout, site)?;
    let path = joined_path(&setup.path, &std::env::var_os("PATH").unwrap_or_default())?;
    launch(&setup.dir, &path, &setup.env)
}

#[cfg(windows)]
fn launch(dir: &Path, path: &std::ffi::OsStr, env: &[(String, PathBuf)]) -> Result<()> {
    let mut c = std::process::Command::new("powershell.exe");
    c.args(["-NoLogo", "-NoExit", "-Command", "$Host.UI.RawUI.WindowTitle = 'ZeeZou'"]);
    c.current_dir(dir).env("PATH", path).envs(env.iter().map(|(k, v)| (k, v)));
    crate::sys::new_console(&mut c);
    c.spawn().context("cannot open PowerShell")?;
    Ok(())
}

#[cfg(not(windows))]
fn launch(_dir: &Path, _path: &std::ffi::OsStr, _env: &[(String, PathBuf)]) -> Result<()> {
    anyhow::bail!("Opening a terminal is built for Windows only so far.")
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use super::joined_path;

    #[test]
    fn zeezou_comes_first_and_the_old_path_is_kept() {
        let old = std::env::join_paths(["/usr/bin", "/bin"]).unwrap();
        let got = joined_path(&[PathBuf::from("/zez"), PathBuf::from("/zez/php")], &old).unwrap();
        let parts: Vec<PathBuf> = std::env::split_paths(&got).collect();
        assert_eq!(parts, ["/zez", "/zez/php", "/usr/bin", "/bin"].map(PathBuf::from));
        let _: OsString = got;
    }
}
