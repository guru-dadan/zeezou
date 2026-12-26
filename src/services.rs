//! How to find, configure, and check PHP, Nginx, and MySQL.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::layout::{Layout, Ports, slashes};
use crate::manifest::{series, version_key, version_matches};
use crate::win;

pub struct App {
    pub version: String,
    pub dir: PathBuf,
}

pub struct Apps {
    pub mysql: App,
    pub php: App,
    pub nginx: App,
}

pub struct Site {
    pub name: String,
    pub root: PathBuf,
}

fn program(name: &str) -> Result<&'static str> {
    match name {
        "mysql" => Ok("bin/mysqld.exe"),
        "php" => Ok("php-cgi.exe"),
        "nginx" => Ok("nginx.exe"),
        _ => bail!("unknown service '{name}'. Use mysql, php, or nginx."),
    }
}

/// Installed versions of a package, oldest first.
fn installed(layout: &Layout, name: &str) -> Result<Vec<App>> {
    let program = program(name)?;
    let mut found: Vec<App> = fs::read_dir(layout.apps().join(name))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| App { version: e.file_name().to_string_lossy().into_owned(), dir: e.path() })
        .filter(|a| !a.version.ends_with(".partial") && a.dir.join(program).is_file())
        .collect();
    found.sort_by_key(|a| version_key(&a.version));
    Ok(found)
}

/// The index of the version to run, from a list sorted oldest first.
/// A chosen version wins. Otherwise the newest one that already has data, then the newest.
fn choose(versions: &[&str], wanted: Option<&str>, has_data: impl Fn(&str) -> bool) -> Option<usize> {
    match wanted {
        Some(w) => versions.iter().rposition(|v| version_matches(v, w)),
        None => versions.iter().rposition(|v| has_data(v)).or(versions.len().checked_sub(1)),
    }
}

fn selected(layout: &Layout, name: &str, wanted: Option<&str>) -> Result<App> {
    let mut found = installed(layout, name)?;
    let versions: Vec<&str> = found.iter().map(|a| a.version.as_str()).collect();
    // So that installing a newer MySQL does not switch away from the databases in use.
    let has_data = |v: &str| name == "mysql" && layout.mysql_data(&series(v)).is_dir();
    let missing = || match wanted {
        Some(w) => format!("{name} {w} is not installed. Run: zez install {name}@{w}"),
        None => format!("{name} is not installed. Run: zez install {name}"),
    };
    let index = choose(&versions, wanted, has_data).with_context(missing)?;
    Ok(found.swap_remove(index))
}

pub fn apps(layout: &Layout) -> Result<Apps> {
    let wanted = layout.settings()?.versions;
    let pick = |name: &str| selected(layout, name, wanted.get(name).map(String::as_str));
    Ok(Apps { mysql: pick("mysql")?, php: pick("php")?, nginx: pick("nginx")? })
}

/// `zez use name@version`. Returns the version that will run.
pub fn use_version(layout: &Layout, name: &str, wanted: &str) -> Result<String> {
    let version = selected(layout, name, Some(wanted))?.version;
    let mut settings = layout.settings()?;
    settings.versions.insert(name.into(), wanted.into());
    layout.save_settings(&settings)?;
    Ok(version)
}

/// PHP and MySQL need the Visual C++ runtime, from Windows or from their own folder.
pub fn check_runtime(apps: &Apps) -> Result<()> {
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32");
    let mut missing = Vec::new();
    for (name, app, dir) in
        [("PHP", &apps.php, apps.php.dir.clone()), ("MySQL", &apps.mysql, apps.mysql.dir.join("bin"))]
    {
        let mut needed = vec!["vcruntime140.dll", "msvcp140.dll"];
        if name != "PHP" || version_key(&app.version) >= vec![8] {
            needed.push("vcruntime140_1.dll");
        }
        if name == "MySQL" && version_key(&app.version) >= vec![9] {
            needed.push("msvcp140_atomic_wait.dll");
        }
        for dll in needed {
            if !system.join(dll).is_file() && !dir.join(dll).is_file() {
                missing.push(format!("{name} {} needs {dll}", app.version));
            }
        }
    }
    if !missing.is_empty() {
        bail!(
            "The Visual C++ runtime is missing:\n  {}\nGet it from https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist",
            missing.join("\n  ")
        );
    }
    Ok(())
}

pub fn check_ports(ports: &Ports) -> Result<()> {
    if ports.http == ports.php || ports.http == ports.mysql || ports.php == ports.mysql {
        bail!("The http, php, and mysql ports in zeezou.toml must be different.");
    }
    let listening = win::listeners();
    let busy: Vec<String> = [("Nginx", ports.http), ("PHP", ports.php), ("MySQL", ports.mysql)]
        .into_iter()
        .filter_map(|(name, port)| {
            let (_, pid) = listening.iter().find(|(p, _)| *p == port)?;
            Some(format!("port {port} ({name}) is used by {} (pid {pid})", win::process_name(*pid)))
        })
        .collect();
    if !busy.is_empty() {
        bail!("Cannot start:\n  {}\nStop that program, or set other ports in zeezou.toml.", busy.join("\n  "));
    }
    Ok(())
}

/// v0.1 serves one site: the first folder in `www/`. A demo is created when there is none.
pub fn site(layout: &Layout) -> Result<Site> {
    let valid =
        |n: &str| !n.starts_with('-') && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    let mut names: Vec<String> = fs::read_dir(layout.www())?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| valid(n))
        .collect();
    names.sort();
    let name = match names.into_iter().next() {
        Some(name) => name,
        None => {
            let dir = layout.www().join("demo");
            fs::create_dir_all(&dir)?;
            fs::write(dir.join("index.php"), "<?php\necho 'Zeezou is running PHP ', PHP_VERSION;\n")?;
            "demo".into()
        }
    };
    let dir = layout.www().join(&name);
    let public = dir.join("public");
    let root = if public.join("index.php").is_file() { public } else { dir };
    Ok(Site { name, root })
}

pub fn write_configs(layout: &Layout, apps: &Apps, ports: &Ports, site: &Site) -> Result<()> {
    let note = "# Generated by zez on every start. Changes are lost.\n";
    let php = slashes(&apps.php.dir);
    let mut ini = String::from("; Generated by zez on every start. Changes are lost.\n[PHP]\n");
    ini += &format!("extension_dir=\"{php}/ext\"\n");
    for ext in ["curl", "fileinfo", "gd", "intl", "mbstring", "mysqli", "openssl", "pdo_mysql", "zip"] {
        if apps.php.dir.join("ext").join(format!("php_{ext}.dll")).is_file() {
            ini += &format!("extension={ext}\n");
        }
    }
    ini += &format!("display_errors=On\nlog_errors=On\nerror_log=\"{}\"\n", slashes(&layout.logs().join("php.log")));
    fs::write(layout.config().join("php.ini"), ini)?;

    let my = format!(
        "{note}[mysqld]\nbasedir=\"{}\"\ndatadir=\"{}\"\nport={}\nbind-address=127.0.0.1\nmysqlx=0\nlog-error=\"{}\"\n",
        slashes(&apps.mysql.dir),
        slashes(&layout.mysql_data(&series(&apps.mysql.version))),
        ports.mysql,
        slashes(&layout.logs().join("mysql.log")),
    );
    fs::write(layout.config().join("my.ini"), my)?;

    let nginx = slashes(&apps.nginx.dir);
    let conf = format!(
        r#"{note}worker_processes 1;
error_log logs/nginx-error.log;
pid logs/nginx.pid;
events {{ worker_connections 256; }}
http {{
  include "{nginx}/conf/mime.types";
  default_type application/octet-stream;
  access_log logs/access.log;

  # Other host names are refused, so that a web page cannot reach the site by DNS tricks.
  server {{
    listen 127.0.0.1:{http} default_server;
    return 444;
  }}

  server {{
    listen 127.0.0.1:{http};
    server_name {name}.localhost;
    root "{root}";
    index index.php index.html;
    location / {{ try_files $uri $uri/ /index.php?$query_string; }}
    location ~ \.php$ {{
      try_files $uri =404;
      include "{nginx}/conf/fastcgi_params";
      fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;
      fastcgi_pass 127.0.0.1:{php_port};
    }}
    location ~ /\. {{ deny all; }}
  }}
}}
"#,
        http = ports.http,
        name = site.name,
        root = slashes(&site.root),
        php_port = ports.php,
    );
    fs::write(layout.config().join("nginx.conf"), conf)?;
    Ok(())
}

/// A program of a service, without a console window or inherited output.
pub fn command(program: &Path, layout: &Layout) -> Command {
    let mut c = Command::new(program);
    c.current_dir(&layout.root)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

pub fn nginx_command(layout: &Layout, apps: &Apps) -> Command {
    let mut c = command(&apps.nginx.dir.join("nginx.exe"), layout);
    c.arg("-p").arg(&layout.root).args(["-e", "logs/nginx-error.log", "-c", "config/nginx.conf"]);
    c
}

#[cfg(test)]
mod tests {
    use super::choose;

    #[test]
    fn a_newer_mysql_does_not_take_over_existing_data() {
        let installed = ["8.4.13", "9.7.4.1"];
        let data_in_84 = |v: &str| v.starts_with("8.4");
        assert_eq!(choose(&installed, None, data_in_84), Some(0));
        assert_eq!(choose(&installed, Some("9.7"), data_in_84), Some(1));
        assert_eq!(choose(&installed, None, |_| false), Some(1));
        assert_eq!(choose(&installed, Some("8.0"), data_in_84), None);
        assert_eq!(choose(&[], None, |_| false), None);
    }
}
