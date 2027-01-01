//! How to find, configure, and check PHP, Nginx, and MySQL.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::layout::{Layout, slashes};
use crate::manifest::{series, version_key, version_matches};
use crate::sys;

#[derive(Clone)]
pub struct App {
    pub version: String,
    pub dir: PathBuf,
}

/// What one start runs: the programs, and the sites they serve.
pub struct Plan {
    /// Each MySQL series in use once, because a series has one data folder. The default is first.
    pub mysql: Vec<App>,
    pub nginx: App,
    /// Optional: nothing catches mail when it is not installed.
    pub mailpit: Option<App>,
    /// Optional: the PostgreSQL that runs. One major version runs at a time.
    pub postgres: Option<App>,
    /// Optional: Redis.
    pub redis: Option<App>,
    /// Optional: phpMyAdmin, served at `phpmyadmin.localhost` when it is installed.
    pub phpmyadmin: Option<App>,
    /// Optional: Adminer, served at `adminer.localhost` when it is installed. It speaks to MySQL and PostgreSQL.
    pub adminer: Option<App>,
    /// Each PHP version in use once. The default version is first.
    pub php: Vec<App>,
    pub sites: Vec<Site>,
    /// Folders in `www/` that cannot be served because of their names.
    pub skipped: Vec<String>,
    /// Programs that are not installed. Only a `preview` can have any: a `plan` fails instead.
    pub missing: Vec<String>,
}

pub struct Site {
    pub name: String,
    pub root: PathBuf,
    /// Position in `Plan::php`.
    pub php: usize,
    /// Position in `Plan::mysql`.
    pub mysql: usize,
}

/// A port for each PHP version, and a MySQL port for each MySQL series.
pub struct Ports {
    pub http: u16,
    pub smtp: u16,
    pub mail: u16,
    pub php: Vec<u16>,
    pub mysql: Vec<u16>,
    pub postgres: u16,
    pub redis: u16,
}

fn program(name: &str) -> Result<String> {
    match name {
        "mysql" => Ok(format!("bin/{}", sys::exe("mysqld"))),
        "php" => Ok(sys::exe(sys::PHP_SERVER)),
        "nginx" => Ok(sys::exe("nginx")),
        "mailpit" => Ok(sys::exe("mailpit")),
        "phpmyadmin" | "adminer" => Ok("index.php".to_string()),
        "postgresql" => Ok(format!("bin/{}", sys::exe("postgres"))),
        "redis" => Ok(sys::exe("redis-server")),
        _ => bail!("unknown service '{name}'. Use mysql, php, nginx, or mailpit."),
    }
}

/// Installed versions of a package, oldest first.
pub fn installed(layout: &Layout, name: &str) -> Result<Vec<App>> {
    let program = program(name)?;
    let mut found: Vec<App> = fs::read_dir(layout.apps().join(name))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| App { version: e.file_name().to_string_lossy().into_owned(), dir: e.path() })
        .filter(|a| !a.version.ends_with(".partial") && a.dir.join(&program).is_file())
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

pub fn selected(layout: &Layout, name: &str, wanted: Option<&str>) -> Result<App> {
    let mut found = installed(layout, name)?;
    let versions: Vec<&str> = found.iter().map(|a| a.version.as_str()).collect();
    // So that installing a newer MySQL does not switch away from the databases in use.
    let has_data = |v: &str| match name {
        "mysql" => layout.mysql_data(&series(v)).is_dir(),
        "postgresql" => layout.postgres_data(&crate::postgres::major(v)).is_dir(),
        _ => false,
    };
    let missing = || match wanted {
        Some(w) => format!("{name} {w} is not installed. Run: zez install {name}@{w}"),
        None => format!("{name} is not installed. Run: zez install {name}"),
    };
    let index = choose(&versions, wanted, has_data).with_context(missing)?;
    Ok(found.swap_remove(index))
}

/// Host names allow letters, digits, and hyphens. Lowercase only, so that a URL names one folder.
fn is_site_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Every folder in `www/`, split into usable site names and the rest.
/// With `create_demo`, a demo site is created when there is none.
fn site_folders(layout: &Layout, create_demo: bool) -> Result<(Vec<String>, Vec<String>)> {
    let mut all: Vec<String> = fs::read_dir(layout.www())?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    all.sort();
    let (mut names, skipped): (Vec<_>, Vec<_>) = all.into_iter().partition(|n| is_site_name(n));
    if names.is_empty() && create_demo {
        let dir = layout.www().join("demo");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("index.php"), "<?php\necho 'ZeeZou is running PHP ', PHP_VERSION;\n")?;
        names.push("demo".into());
    }
    Ok((names, skipped))
}

/// Turns what a person typed into a site name: lowercase letters and digits, with single hyphens between them.
pub fn clean_site_name(text: &str) -> String {
    let mut name = String::new();
    for c in text.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            name.push(c);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    name.trim_end_matches('-').to_string()
}

/// Makes the folder `www/<name>` with a first page, and returns the name that it got.
pub fn create_site(layout: &Layout, text: &str) -> Result<String> {
    let name = clean_site_name(text);
    if name.is_empty() {
        bail!("Type a name first. Use letters and digits.");
    }
    let dir = layout.www().join(&name);
    if dir.exists() {
        bail!("{name} already exists. Choose another name.");
    }
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("index.php"), "<?php\n\necho 'Hello from ZeeZou';\n")?;
    Ok(name)
}

/// A series has one data folder, so it can run one version only.
fn add_by_series(list: &mut Vec<App>, app: App) -> Result<()> {
    let wanted = series(&app.version);
    match list.iter().find(|a| series(&a.version) == wanted) {
        Some(a) if a.version == app.version => {}
        Some(a) => bail!(
            "MySQL {} and {} are both series {wanted}. A series has one data folder, so only one version can run. Choose {wanted} for both.",
            a.version,
            app.version
        ),
        None => list.push(app),
    }
    Ok(())
}

/// What one start would run. Creates a demo site when there are no sites.
pub fn plan(layout: &Layout) -> Result<Plan> {
    build_plan(layout, true, false)
}

/// Like `plan`, but creates nothing and does not fail when PHP, Nginx, or MySQL is not installed,
/// so that a screen can still show the sites. What is not installed is listed in `missing`.
pub fn preview(layout: &Layout) -> Result<Plan> {
    build_plan(layout, false, true)
}

fn build_plan(layout: &Layout, create_demo: bool, lenient: bool) -> Result<Plan> {
    let settings = layout.settings()?;
    let mut missing: Vec<String> = Vec::new();
    let mut pick = |name: &str| -> Result<App> {
        match selected(layout, name, settings.versions.get(name).map(String::as_str)) {
            Ok(app) => Ok(app),
            Err(_) if lenient => {
                missing.push(name.to_string());
                Ok(App { version: String::new(), dir: layout.apps().join(name) })
            }
            Err(e) => Err(e),
        }
    };
    let mut php = vec![pick("php")?];
    let mut mysql = vec![pick("mysql")?];
    let (names, skipped) = site_folders(layout, create_demo)?;
    let mut chosen = Vec::new();
    for name in names {
        let site = settings.sites.get(&name);
        let php_app = match site.and_then(|s| s.php.as_deref()) {
            Some(wanted) => Some(selected(layout, "php", Some(wanted)).with_context(|| format!("site {name}"))?),
            None => None,
        };
        let php_index = match php_app {
            None => 0,
            Some(app) => php.iter().position(|p| p.version == app.version).unwrap_or_else(|| {
                php.push(app);
                php.len() - 1
            }),
        };
        let mysql_app = match site.and_then(|s| s.mysql.as_deref()) {
            Some(wanted) => {
                let app = selected(layout, "mysql", Some(wanted)).with_context(|| format!("site {name}"))?;
                add_by_series(&mut mysql, app.clone()).with_context(|| format!("site {name}"))?;
                Some(app)
            }
            None => None,
        };
        let dir = layout.www().join(&name);
        let public = dir.join("public");
        let root = if public.join("index.php").is_file() { public } else { dir };
        chosen.push((name, root, php_index, mysql_app));
    }
    // The order of the other series does not depend on site names, so their ports stay put.
    mysql[1..].sort_by_key(|a| version_key(&a.version));
    let sites = chosen
        .into_iter()
        .map(|(name, root, php, app)| {
            let mysql =
                app.map_or(0, |app| mysql.iter().position(|a| series(&a.version) == series(&app.version)).unwrap_or(0));
            Site { name, root, php, mysql }
        })
        .collect();
    let has_mailpit = settings.versions.contains_key("mailpit") || !installed(layout, "mailpit")?.is_empty();
    let mailpit = has_mailpit.then(|| pick("mailpit")).transpose()?;
    let nginx = pick("nginx")?;
    let phpmyadmin = if installed(layout, "phpmyadmin")?.is_empty() { None } else { Some(pick("phpmyadmin")?) };
    let postgres = if installed(layout, "postgresql")?.is_empty() { None } else { Some(pick("postgresql")?) };
    let adminer = if installed(layout, "adminer")?.is_empty() { None } else { Some(pick("adminer")?) };
    let redis = if installed(layout, "redis")?.is_empty() { None } else { Some(pick("redis")?) };
    Ok(Plan { mysql, nginx, mailpit, postgres, redis, phpmyadmin, adminer, php, sites, skipped, missing })
}

/// `zez use name@version`, for everything or for one site. `default` removes the choice.
/// Returns the version that will run.
pub fn use_version(layout: &Layout, name: &str, wanted: &str, site: Option<&str>) -> Result<String> {
    program(name)?;
    let choice = (wanted != "default").then_some(wanted);
    let mut settings = layout.settings()?;
    match site {
        Some(site) => {
            if !matches!(name, "php" | "mysql") {
                bail!("only PHP and MySQL can be chosen per site.");
            }
            if !is_site_name(site) || !layout.www().join(site).is_dir() {
                bail!("there is no site folder www/{site}");
            }
            let wanted_here = choice.or_else(|| settings.versions.get(name).map(String::as_str));
            let version = selected(layout, name, wanted_here)?.version;
            let entry = settings.sites.entry(site.into()).or_default();
            let slot = if name == "php" { &mut entry.php } else { &mut entry.mysql };
            *slot = choice.map(str::to_string);
            if entry.php.is_none() && entry.mysql.is_none() {
                settings.sites.remove(site);
            }
            layout.save_settings(&settings)?;
            Ok(version)
        }
        None => {
            let version = selected(layout, name, choice)?.version;
            match choice {
                Some(c) => settings.versions.insert(name.into(), c.into()),
                None => settings.versions.remove(name),
            };
            layout.save_settings(&settings)?;
            Ok(version)
        }
    }
}

/// Gives each PHP version and each extra MySQL series its own port, counting up from the ones in `zeezou.toml`.
/// The default MySQL keeps the port of `zeezou.toml`.
pub fn ports(base: &crate::layout::Ports, php_versions: usize, mysql_versions: usize) -> Result<Ports> {
    let mut all = [base.http, base.php, base.mysql, base.smtp, base.mail, base.postgres, base.redis];
    all.sort();
    if all.windows(2).any(|pair| pair[0] == pair[1]) {
        bail!("The ports in zeezou.toml must all be different.");
    }
    let mut used = vec![base.http, base.mysql, base.smtp, base.mail, base.postgres, base.redis];
    let mut take = |from: u16, count: usize, what: &str| -> Result<Vec<u16>> {
        let found: Vec<u16> = (from..=u16::MAX).filter(|port| !used.contains(port)).take(count).collect();
        if found.len() < count {
            bail!("Not enough ports above {from} for {what}.");
        }
        used.extend(&found);
        Ok(found)
    };
    let php = take(base.php, php_versions, "PHP")?;
    let mut mysql = vec![base.mysql];
    mysql.extend(take(base.mysql.saturating_add(1), mysql_versions.saturating_sub(1), "MySQL")?);
    Ok(Ports {
        http: base.http,
        smtp: base.smtp,
        mail: base.mail,
        php,
        mysql,
        postgres: base.postgres,
        redis: base.redis,
    })
}

/// PHP and MySQL need the Visual C++ runtime, from Windows or from their own folder.
pub fn check_runtime(plan: &Plan) -> Result<()> {
    // Only Windows has this runtime. Without this line every start on Linux and macOS would say that DLLs are missing.
    if !cfg!(windows) {
        return Ok(());
    }
    let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32");
    let mut missing = Vec::new();
    let php = plan.php.iter().map(|app| ("PHP", app, app.dir.clone()));
    let mysql = plan.mysql.iter().map(|app| ("MySQL", app, app.dir.join("bin")));
    for (name, app, dir) in php.chain(mysql) {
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

/// Fails when another program listens on the port.
pub fn check_port(label: &str, port: u16) -> Result<()> {
    match sys::listeners().iter().find(|(p, _)| *p == port) {
        Some((_, pid)) => bail!(
            "port {port} ({label}) is used by {} (pid {pid}). Stop that program, or set another port.",
            sys::process_name(*pid)
        ),
        None => Ok(()),
    }
}

pub fn check_ports(plan: &Plan, ports: &Ports) -> Result<()> {
    let listening = sys::listeners();
    let mut needed = vec![("Nginx".to_string(), ports.http)];
    needed.extend(plan.mysql.iter().zip(&ports.mysql).map(|(app, port)| (format!("MySQL {}", app.version), *port)));
    if let Some(app) = &plan.postgres {
        needed.push((format!("PostgreSQL {}", app.version), ports.postgres));
    }
    if let Some(app) = &plan.redis {
        needed.push((format!("Redis {}", app.version), ports.redis));
    }
    if plan.mailpit.is_some() {
        needed.push(("Mailpit SMTP".into(), ports.smtp));
        needed.push(("Mailpit web page".into(), ports.mail));
    }
    needed.extend(plan.php.iter().zip(&ports.php).map(|(app, port)| (format!("PHP {}", app.version), *port)));
    let busy: Vec<String> = needed
        .into_iter()
        .filter_map(|(name, port)| {
            let (_, pid) = listening.iter().find(|(p, _)| *p == port)?;
            Some(format!("port {port} ({name}) is used by {} (pid {pid})", sys::process_name(*pid)))
        })
        .collect();
    if !busy.is_empty() {
        bail!("Cannot start:\n  {}\nStop that program, or set other ports in zeezou.toml.", busy.join("\n  "));
    }
    Ok(())
}

/// The biggest upload that Nginx and PHP accept. A local computer has no reason to stop a large file.
const UPLOAD_LIMIT: &str = "2048M";

pub fn php_ini(layout: &Layout, version: &str) -> PathBuf {
    layout.config().join(format!("php-{version}.ini"))
}

pub fn fpm_conf(layout: &Layout, version: &str) -> PathBuf {
    layout.config().join(format!("php-fpm-{version}.conf"))
}

/// The settings of PHP-FPM for one PHP version: four workers, as with `php-cgi`, that only this computer can reach.
fn fpm_conf_text(layout: &Layout, port: u16) -> String {
    format!(
        "; Generated by zez on every start. Changes are lost.\n\
         [global]\n\
         daemonize = no\n\
         error_log = \"{}\"\n\
         \n\
         [www]\n\
         listen = 127.0.0.1:{port}\n\
         listen.allowed_clients = 127.0.0.1\n\
         pm = static\n\
         pm.max_children = 4\n\
         clear_env = no\n\
         catch_workers_output = yes\n",
        slashes(&layout.logs().join("php.log"))
    )
}

/// The command that serves one PHP version on its port: PHP-FPM, or `php-cgi` on Windows.
pub fn php_command(layout: &Layout, app: &App, port: u16) -> Command {
    let mut php = command(&app.dir.join(sys::exe(sys::PHP_SERVER)), layout);
    php.arg("-c").arg(php_ini(layout, &app.version));
    if sys::PHP_SERVER == "php-fpm" {
        php.arg("--nodaemonize").arg("--fpm-config").arg(fpm_conf(layout, &app.version));
    } else {
        php.args(["-b", &format!("127.0.0.1:{port}")]).env("PHP_FCGI_CHILDREN", "4").env("PHP_FCGI_MAX_REQUESTS", "0");
    }
    php
}

/// The `php.ini` for one PHP version: the extensions that it ships, errors on, mail to Mailpit, and sessions.
pub fn php_ini_text(layout: &Layout, plan: &Plan, ports: &Ports, app: &App) -> Result<String> {
    let mut ini = String::from("; Generated by zez on every start. Changes are lost.\n[PHP]\n");
    ini += &format!("extension_dir=\"{}/ext\"\n", slashes(&app.dir));
    for ext in [
        "curl",
        "fileinfo",
        "gd",
        "intl",
        "mbstring",
        "mysqli",
        "openssl",
        "pdo_mysql",
        "pdo_pgsql",
        "pgsql",
        "redis",
        "zip",
    ] {
        // PHP 7 names the GD library php_gd2.dll.
        let file = if ext == "gd" && version_key(&app.version) < vec![8] { "gd2" } else { ext };
        if app.dir.join("ext").join(format!("php_{file}.dll")).is_file() {
            ini += &format!("extension={file}\n");
        }
    }
    // Big uploads, such as a SQL file for phpMyAdmin. Nginx accepts the same size.
    ini += &format!(
        "upload_max_filesize={UPLOAD_LIMIT}\npost_max_size={UPLOAD_LIMIT}\nmemory_limit=512M\nmax_execution_time=300\nmax_input_time=300\n"
    );
    ini += &format!("display_errors=On\nlog_errors=On\nerror_log=\"{}\"\n", slashes(&layout.logs().join("php.log")));
    // PHP's mail() on Windows speaks SMTP, so point it at Mailpit.
    if plan.mailpit.is_some() {
        ini += &format!("SMTP=127.0.0.1\nsmtp_port={}\nsendmail_from=php@zeezou.localhost\n", ports.smtp);
    }
    // Without this, PHP keeps sessions in a folder that may not accept files, and phpMyAdmin cannot sign in.
    let sessions = layout.temp().join("sessions");
    fs::create_dir_all(&sessions)?;
    ini += &format!("session.save_path=\"{}\"\n", slashes(&sessions));
    Ok(ini)
}

pub fn write_configs(layout: &Layout, plan: &Plan, ports: &Ports) -> Result<()> {
    let note = "# Generated by zez on every start. Changes are lost.\n";
    for (app, port) in plan.php.iter().zip(&ports.php) {
        fs::write(php_ini(layout, &app.version), php_ini_text(layout, plan, ports, app)?)?;
        if sys::PHP_SERVER == "php-fpm" {
            fs::write(fpm_conf(layout, &app.version), fpm_conf_text(layout, *port))?;
        }
    }
    if let Some(app) = &plan.phpmyadmin {
        write_phpmyadmin_config(layout, plan, ports, app)?;
    }

    let nginx = slashes(&plan.nginx.dir);
    let mut conf = format!(
        r#"{note}worker_processes 1;
error_log logs/nginx-error.log;
pid logs/nginx.pid;
events {{ worker_connections 256; }}
http {{
  include "{nginx}/conf/mime.types";
  default_type application/octet-stream;
  access_log logs/access.log;
  server_names_hash_bucket_size 128;
  client_max_body_size {UPLOAD_LIMIT};
  fastcgi_read_timeout 300s;

  # Other host names are refused, so that a web page cannot reach the sites by DNS tricks.
  server {{
    listen 127.0.0.1:{http} default_server;
    return 444;
  }}
"#,
        http = ports.http,
    );
    for site in &plan.sites {
        conf += &format!(
            r#"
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
      # The MySQL that this site is set to use, as $_SERVER or getenv() in PHP.
      fastcgi_param ZEZ_MYSQL_HOST 127.0.0.1;
      fastcgi_param ZEZ_MYSQL_PORT {mysql_port};
      fastcgi_param ZEZ_MYSQL_VERSION {mysql_version};
      fastcgi_pass 127.0.0.1:{php_port};
    }}
    location ~ /\. {{ deny all; }}
  }}
"#,
            http = ports.http,
            name = site.name,
            root = slashes(&site.root),
            php_port = ports.php[site.php],
            mysql_port = ports.mysql[site.mysql],
            mysql_version = plan.mysql[site.mysql].version,
        );
    }
    // The web tools for databases, each at its own name, served by the default PHP.
    for (name, app) in [("phpmyadmin", &plan.phpmyadmin), ("adminer", &plan.adminer)] {
        let Some(app) = app else { continue };
        conf += &format!(
            r#"
  server {{
    listen 127.0.0.1:{http};
    server_name {name}.localhost;
    root "{root}";
    index index.php;
    location ~ \.php$ {{
      try_files $uri =404;
      include "{nginx}/conf/fastcgi_params";
      fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;
      fastcgi_pass 127.0.0.1:{php_port};
    }}
    location ~ /\. {{ deny all; }}
  }}
"#,
            http = ports.http,
            root = slashes(&app.dir),
            php_port = ports.php[0],
        );
    }
    conf += "}\n";
    fs::write(layout.config().join("nginx.conf"), conf)?;
    Ok(())
}

/// Writes `config.inc.php` inside the phpMyAdmin folder, on every start, with one server for each MySQL series.
/// The person signs in with a MySQL user. The root password is in `config/mysql-<series>.cnf`.
fn write_phpmyadmin_config(layout: &Layout, plan: &Plan, ports: &Ports, app: &App) -> Result<()> {
    let secret_file = layout.run().join("phpmyadmin.secret");
    let secret = match fs::read_to_string(&secret_file) {
        Ok(text) if text.trim().len() >= 32 => text.trim().to_string(),
        _ => {
            let mut bytes = [0u8; 16];
            getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("cannot create a secret: {e}"))?;
            let text: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            fs::create_dir_all(layout.run())?;
            fs::write(&secret_file, &text)?;
            text
        }
    };
    let tmp = layout.temp().join("phpmyadmin");
    fs::create_dir_all(&tmp)?;
    let mut text = format!(
        "<?php\n// Generated by zez on every start. Changes are lost.\n\
         $cfg['blowfish_secret'] = '{secret}';\n\
         $cfg['TempDir'] = '{}';\n\
         $cfg['VersionCheck'] = false;\n\
         $cfg['AllowNoPassword'] = false;\n",
        slashes(&tmp)
    );
    for (i, mysql) in plan.mysql.iter().enumerate() {
        let n = i + 1;
        text += &format!(
            "$cfg['Servers'][{n}]['host'] = '127.0.0.1';\n\
             $cfg['Servers'][{n}]['port'] = {};\n\
             $cfg['Servers'][{n}]['auth_type'] = 'cookie';\n\
             $cfg['Servers'][{n}]['verbose'] = 'MySQL {}';\n",
            ports.mysql[i], mysql.version
        );
    }
    fs::write(app.dir.join("config.inc.php"), text)?;
    Ok(())
}

/// A program of a service, without a console window or inherited output.
pub fn command(program: &Path, layout: &Layout) -> Command {
    let mut c = Command::new(program);
    c.current_dir(&layout.root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    sys::hide_window(&mut c);
    c
}

pub fn nginx_command(layout: &Layout, plan: &Plan) -> Command {
    let mut c = command(&plan.nginx.dir.join(sys::exe("nginx")), layout);
    c.arg("-p").arg(&layout.root).args(["-e", "logs/nginx-error.log", "-c", "config/nginx.conf"]);
    c
}

#[cfg(test)]
mod tests {
    use super::{App, add_by_series, choose, clean_site_name, is_site_name, ports};
    use crate::layout::Ports;

    #[test]
    fn a_preview_lists_the_sites_even_when_nginx_is_not_installed() {
        let dir = std::env::temp_dir().join(format!("zez-preview-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("www/blog")).unwrap();
        let layout = crate::layout::Layout { root: dir.clone() };
        let plan = super::preview(&layout).unwrap();
        assert_eq!(plan.sites.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["blog"]);
        assert_eq!(plan.missing, ["php", "mysql", "nginx"]);
        // A real start still refuses.
        assert!(super::plan(&layout).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn php_fpm_listens_on_this_computer_only() {
        let layout = crate::layout::Layout { root: "/home/a user/zeezou".into() };
        let text = super::fpm_conf_text(&layout, 9001);
        assert!(text.contains("\nlisten = 127.0.0.1:9001\n"), "{text}");
        // A folder name can have a space, so the path is in quotes.
        assert!(text.contains("error_log = \"/home/a user/zeezou/logs/php.log\""), "{text}");
        assert!(text.lines().all(|line| !line.starts_with(' ')), "{text}");
    }

    #[test]
    fn site_names_are_host_names() {
        assert!(is_site_name("my-blog2"));
        for bad in ["", "-x", "My_App", "a.b", "a b"] {
            assert!(!is_site_name(bad), "{bad}");
        }
    }

    #[test]
    fn typed_text_becomes_a_site_name() {
        assert_eq!(clean_site_name("My Blog!"), "my-blog");
        assert_eq!(clean_site_name("  --a__b  "), "a-b");
        assert_eq!(clean_site_name("school-app"), "school-app");
        assert_eq!(clean_site_name("???"), "");
        assert!(is_site_name(&clean_site_name("Toko Kopi #2")));
    }

    #[test]
    fn php_ports_skip_the_other_services() {
        let base = Ports { http: 9001, php: 9000, mysql: 9002, ..Ports::default() };
        assert_eq!(ports(&base, 3, 1).unwrap().php, [9000, 9003, 9004]);
        assert!(ports(&Ports { http: 80, php: 80, ..Ports::default() }, 1, 1).is_err());
    }

    #[test]
    fn the_default_mysql_keeps_its_port_and_the_others_follow() {
        let base = Ports { http: 8080, php: 3307, mysql: 3306, ..Ports::default() };
        let got = ports(&base, 2, 3).unwrap();
        assert_eq!(got.php, [3307, 3308]);
        assert_eq!(got.mysql, [3306, 3309, 3310]);
        assert_eq!(ports(&Ports::default(), 1, 1).unwrap().mysql, [3306]);
    }

    #[test]
    fn a_series_runs_one_version_only() {
        let app = |v: &str| App { version: v.into(), dir: v.into() };
        let mut list = vec![app("8.4.13")];
        add_by_series(&mut list, app("8.4.13")).unwrap();
        add_by_series(&mut list, app("9.7.4.1")).unwrap();
        assert_eq!(list.len(), 2);
        let err = add_by_series(&mut list, app("8.4.14")).unwrap_err().to_string();
        assert!(err.contains("8.4.13") && err.contains("8.4.14") && err.contains("one data folder"), "{err}");
    }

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
