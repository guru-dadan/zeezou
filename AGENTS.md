# AGENTS.md

Shared notes for anyone who works on ZeeZou, human or AI. Read this first. The [README](README.md) says what ZeeZou is for its users, and the [roadmap](ROADMAP.md) says what comes next. This file says how the project works inside, and how to change it without breaking it.

## What this is

ZeeZou is a free, portable local server manager. The command is `zez`. It downloads PHP, Nginx, MySQL, and Mailpit, checks each download against a SHA-256 checksum, and runs them from one folder. Today it runs on Windows only. Linux is planned for Phase 4 and macOS for v0.6. The core is Rust. The desktop app, `zeezou.exe`, uses egui, a Rust GUI library, so it is one program with no web view and no JavaScript.

These principles settle most arguments:

1. Free, with nothing locked.
2. Portable. Everything lives in one folder. No registry entries and no Windows service, except two that the person turns on: adding ZeeZou to the PATH in the setup, and opening the app at sign-in.
3. No admin rights by default. Features that need them are optional.
4. Every download has a known source and a checksum.
5. Native. No WSL, Docker, or virtual machine.
6. Services listen on `127.0.0.1` only.

## Versions and phases

- The crate version in `Cargo.toml` is the number of a build. It started at `0.0.1`. The release workflow refuses a version that is not higher than the last tag.
- The roadmap is divided into phases, from Phase 0 to Phase 7. A phase is a group of work and not a version: phase numbers and build numbers have nothing to do with each other. Only Phase 7 names a version, 1.0.

## Repository map

| Path | What it does |
|---|---|
| `crates/cli/src/main.rs` | `zez`, the command line (clap): `install`, `use`, `update`, `db`, `start`, `stop`, `status`, and a hidden `daemon`. |
| `crates/app/src/` | `zeezou`, the desktop app (egui). `app.rs` is the window, `views.rs` the pages, `tree.rs` the folder tree and the folder and file pages, `data.rs` what the pages read and the jobs that take a while, `theme.rs` the colors, `widgets.rs` the menu row, `i18n.rs` the words in English and Bahasa Indonesia, `tray.rs` the icon in the notification area and its menu, `glyph.rs` the small pictures of the menu and the tree, drawn with lines, `icon.rs` the icon, drawn in code (`build.rs` turns it into the icon inside `zeezou.exe` on Windows, with no other crate), and `devshot.rs` the debug-only screenshot hooks. |
| `crates/core/src/layout.rs` | The portable folder, `ZEZ_HOME`, and `zeezou.toml` (ports, chosen versions, per-site choices, the app's theme). |
| `crates/core/src/manifest.rs` | Package manifests and the version rules: `series`, `update_scope`, `version_key`. |
| `crates/core/src/install.rs` | Download, verify SHA-256, extract. A ZIP, a `.tar.gz`, or a `.tar.xz` is told apart by its first bytes. `tar.rs` is the small reader for tar: files, folders, and links to a file in the same folder, which become copies. It refuses other links and paths that climb out. |
| `crates/core/src/services.rs` | What is installed, `plan()` and `preview()`, port allocation, `create_site`, and the generated PHP and Nginx files. |
| `crates/core/src/terminal.rs` | `zez terminal` and the "Open terminal" buttons: a PowerShell window with the programs of the versions in use on its PATH (only there), `PHPRC` and `MYSQL_HOME` for a `php.ini` and a root sign-in that belong to the terminal (in `config/cli/`), and `ZEZ_HOME`. A site uses its own PHP and MySQL. Windows only so far. |
| `crates/core/src/mysql.rs` | One MySQL series: config, first start, backup, version record, shutdown. |
| `crates/core/src/postgres.rs`, `redis.rs` | The same for PostgreSQL (one major version) and Redis. |
| `crates/core/src/daemon.rs` | The background process, its state file, and how the programs talk to it. |
| `crates/core/src/db.rs` | `zez db export` and `zez db import`. |
| `crates/core/src/selfupdate.rs` | Asks the release feed of the repository whether a newer version of ZeeZou exists, and downloads, checks, and installs it. |
| `crates/core/src/update.rs` | `zez update`, and `pending()`, the list of updates that the app shows too. |
| `crates/core/src/sys_windows.rs`, `sys_unix.rs` | The calls of the operating system, with the same names in both, used as `sys::`: process control, listening ports, a free port, one window per folder, the language, the sign-in entry, and the names of program files (`sys::exe`). `sys_windows.rs` is the one that was run for real. `sys_unix.rs` (Linux and macOS) builds but has never run. |
| `packages/*.toml` | Package manifests. Every release ships them. |
| `installer/zeezou.iss` | The Inno Setup script for the setup program. |
| `.github/workflows/release.yml` | The manual release workflow. `.github/scripts/check-version.sh` is its version gate. |
| `docs/` | `mysql.md`, `releasing.md`, and `stage-0.md` (what the feasibility tests found). |

## The folder at run time

Both programs keep everything in the folder that holds them, or in the folder named by `ZEZ_HOME`. `zeezou.exe` starts the services through the `zez.exe` that sits next to it. An empty `ZEZ_HOME` counts as not set.

```text
zez.exe, zeezou.exe, packages/, README.md, LICENSE
zeezou.toml            optional settings
apps/<name>/<version>/ programs: php, nginx, mysql, mailpit. Several versions can sit side by side.
config/                generated on every start, except the MySQL password files
data/mysql-<series>/   databases, one folder per MySQL series
data/backups/          copies of MySQL data, made before another version opens it
data/exports/          SQL files from `zez db export`
data/mailpit/          caught email
data/zez/              daemon.lock, state.toml, stop, and MySQL version records
logs/  www/<site>/  downloads/  temp/
```

Updates only add folders to `apps/` and replace `zez.exe`, `zeezou.exe`, and `packages/`. They never touch `data/`, `config/`, `www/`, or `zeezou.toml`. Keep it that way.

## How it works

- `zez start` checks what it can, starts `zez daemon` hidden, and waits for `data/zez/state.toml` to say `running` or `failed`.
- The daemon holds `data/zez/daemon.lock`, opened without sharing, so "is it running?" is a lock test. It puts itself in a Windows Job Object that kills all its children when it ends, so nothing outlives it. It starts the services and waits until a process of its own listens on each port. A live process alone proves nothing.
- `zez stop` writes `data/zez/stop`. The daemon asks Nginx and MySQL to shut down cleanly. php-cgi and Mailpit have no shutdown command and are ended (on Linux and macOS, PHP-FPM and Mailpit are asked with SIGTERM first).
- Adminer is the same kind of package. Its download is one PHP file, so the manifest says `file = "index.php"` and the installer keeps the file under that name instead of unpacking it. Nginx serves it at `adminer.localhost` (the same block as phpMyAdmin), and Adminer answers with HTTP 403 on its login page when the address has a user name, which is normal.
- phpMyAdmin is a package, not a service. When `apps/phpmyadmin/<version>` exists, `write_configs` adds a server block for `phpmyadmin.localhost` (served by the default PHP) and writes `config.inc.php` inside that folder on every start, with one server for each MySQL series and cookie sign-in. Its secret is kept in `data/zez/phpmyadmin.secret`, and PHP sessions go to `temp/sessions`. A manifest has only Windows today, because PHP is not packaged for the other systems yet.
- PostgreSQL (package `postgresql`, service id `postgres-<major>`) runs one major version at a time, with its data in `data/postgres-<major>/`. The first start runs `initdb` into a `.init` folder, gives the user `postgres` a random password, and keeps it in `config/postgres-pgpass-<major>.conf` (the `PGPASSFILE` of the terminal), which must not be lost. It listens on `127.0.0.1`, port 5432 by default (`postgres` under `[ports]`), and stops with `pg_ctl stop -m fast`. A major version is its own update series. The port of the service is a single one, so there is no per-site choice yet.
- Redis (package and service id `redis`) listens on `127.0.0.1`, port 6379 by default (`redis` under `[ports]`), has no password, and keeps its data in `data/redis/dump.rdb`. The package is a community build (`redis-windows/redis-windows`), not signed, and made for MSYS2: it does not understand Windows paths on its command line. So `redis.rs` starts it inside its data folder and gives it relative paths. It stops with `redis-cli shutdown save`. The line in its log about "maximum open files" is normal on Windows.
- A PHP manifest for Windows can list `[[extensions]]`, such as `redis`, that PHP does not ship. Each has its own SHA-256 and URLs, and the DLL is saved as `ext/php_<name>.dll` after PHP is installed. A file that is already there is never replaced. An installed PHP that has the version of the manifest but lacks the file is listed by `zez update` and gets an "Add redis" button in Packages. An older version is not offered the extension, and must not be: a DLL can need functions that an older patch of the same series does not have (phpredis 6.4.0 for 8.4 does not load in PHP 8.4.14). So test the extension again when you change the PHP version of a manifest. `php.ini` is written when the background process starts, so the services must all be stopped and started.
- `zez start php` and `zez stop mysql-9.7` act on one service. Each service has an id (`nginx`, `mailpit`, `php-<version>`, `mysql-<series>`), and a name such as `php` stands for every service that starts with it. The program that asks writes an order file in `data/zez/commands/`, and the daemon answers with a `.done` file next to it. If ZeeZou is not running, the first start runs `zez daemon --idle`, which starts no service until it is asked. `state.toml` lists every service with its status.
- `services::plan()` reads `zeezou.toml` and `www/`. Each folder in `www/` is a site, served at `<name>.localhost:<port>`. Names use `a-z`, `0-9`, and `-`. A `public/index.php` makes `public/` the root.
- PHP runs with 4 workers, one port per PHP version, so sites can use different versions at once. On Windows it is `php-cgi`. On Linux and macOS it is PHP-FPM (`sys::PHP_SERVER`), with a generated `config/php-fpm-<version>.conf`, and it stops on SIGTERM. PHP-FPM has not run yet.
- MySQL runs one server per series (`8.4`, `9.7`). A series has one data folder and runs one version. The default series keeps the `mysql` port. The other series in use get the next free ports. Nginx hands each site `ZEZ_MYSQL_HOST`, `ZEZ_MYSQL_PORT`, and `ZEZ_MYSQL_VERSION` as FastCGI parameters, which is why sites should read the port instead of writing it down.
- When a different MySQL version is about to open a data folder, `mysql.rs` copies the folder to `data/backups/` first. The version that last opened it is recorded in `data/zez/mysql-<series>.version`.
- `update_scope` decides what an update is: MySQL and PHP inside a series, Mailpit inside a major version. A new series is another product with its own empty data. Moving databases is `zez db export` and `zez db import`.

More on MySQL: [docs/mysql.md](docs/mysql.md).

## Build and check

```powershell
cargo build --workspace
cargo fmt --check
cargo clippy --workspace --all-targets --locked
cargo test --locked --workspace
```

- `.cargo/config.toml` links the C runtime statically, so `zez.exe` starts on a PC without the Visual C++ runtime.
- `rustfmt.toml` sets `max_width = 120`. Run `cargo fmt` before you finish.
- Everything builds on Windows, Linux, and macOS (`.github/workflows/build.yml`). Only Windows has been run. On this PC the other two are checked with `cargo check --target x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`. A dependency that compiles C code needs a C compiler for the target, so a stand-in program that only writes the output file is used, through `CC_<target>` and `AR_<target>`. That proves types and names, not behavior. Do not put a Windows-only call outside `sys_windows.rs` without `#[cfg(windows)]`.
- The Linux build runs in an Ubuntu 22.04 container in both workflows, so the program needs glibc 2.35 or newer. Do not move it to a newer base without changing the requirement in the README. The minimum for Windows is Windows 10.
- CI runs `cargo test --locked --workspace` and `cargo build --release --locked`, so `Cargo.lock` must match the manifests.
- The first build of the app compiles egui and wgpu, which takes minutes. On a weak PC, run it at low priority with `CARGO_BUILD_JOBS=2`.

## Conventions

- Write docs and messages in plain English with short sentences. Say what to do next in an error.
- Errors use `anyhow` with context. Do not panic on bad input.
- Paths written into Nginx, PHP, and MySQL config files use forward slashes (`layout::slashes`).
- Never write outside the portable folder. Never bind to `0.0.0.0`.
- Downloads are `https://` only, except `file:///` for tests. Every manifest has a SHA-256 and at least one URL. Extra URLs must serve the same file.
- Tick a roadmap box only after the feature ran for real.
- Unit tests sit next to the code in `#[cfg(test)]` modules.

## Testing with real processes

Unit tests do not start services. To test `zez` for real:

1. Make a scratch folder outside the repository and point `ZEZ_HOME` at it. Set `zeezou.toml` to ports that nothing else uses.
2. Install packages by `file:///` manifests, or link existing program folders with directory junctions instead of copying hundreds of megabytes.
3. Give every step a time limit, and stop the services in a `finally` block. Stop only the processes you started.
4. Remove a junction with `cmd /c rmdir <link>`. Never delete it recursively, because that can delete the target.

## The desktop app

- It calls `zeezou-core` directly. A start or a stop runs on another thread, so the window never waits. The window reads the state again every 1.5 seconds, and the services keep running when the window is closed.
- It writes nothing outside its folder, with one exception that is off until the person turns it on: "Open ZeeZou when the computer starts" sets one value, `ZeeZou`, under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, and clearing the box removes it. `eframe`'s `persistence` feature is not on. The theme, the language, and starting the services when the app opens are kept in `zeezou.toml`.
- Every text that a person reads goes through `t("English text")` or `tf("... {} ...", &[args])` in `i18n.rs`, and needs an entry in its table. A test scans the source and fails for a text with no entry. Messages from the core stay in English.
- The app talks to the internet in one case: "Check for updates automatically" (on by default, and the person can turn it off; it asks once each time the app opens) and the "Check now" button read `releases.atom` of the repository on github.com. Only version numbers are read, and nothing about the person is sent. The feed is used instead of `releases/latest`, because that page skips pre-releases, and a version below 1.0.0 is usually marked as one. The page that the app opens is built from the version, never taken from the answer.
- There is one window of the app for each folder. A second start of `zeezou.exe` tells the first to show itself, through a named event, and ends. The icon in the tray has the menu Open, Start all, Stop all, and Quit, and a left click opens the window. With "Keep ZeeZou in the tray when the window is closed" (off by default), the close button hides the window, and the services and the app keep running. Quit ends the app, and the services keep running, as when the window is closed. The icon has a dot: none when no service runs, orange when some run, green when all run. The events of the tray come from other threads, so they go through a channel, and the window is woken to read it. A hidden window still gets that wake-up, and the tests show it.
- The app can update itself ("Update and restart" in the note about a new version). It downloads `SHA256SUMS.txt` and then the file of the release, and keeps the file only if the SHA-256 agrees. Every copy, whether the setup installed it or it was only unzipped, gets `update.zip`. Before anything is downloaded, and again before the services are stopped, it checks that the folder accepts files and that no file it will replace is held by another program, such as an antivirus program (a hold of a few seconds is waited out, and a longer one stops the update with a plain message and nothing changed). Only `zez.exe`, `zeezou.exe`, and manifests in `packages/` are unpacked (anything else makes it refuse), the new `zez.exe` must say that it is the version of the release, the services are stopped, and the old programs are renamed to `.old`, which Windows allows for a running program and the next start removes. If a step fails, the old programs come back. The new app is started with `--after <pid>` and waits for the old one to end, because there is one window for each folder. The files come from `https://github.com/guru-dadan/zeezou/releases/download/v<version>/`, and the checksums come from the same place, so they guard against a damaged or wrong file and not against a release that was changed on GitHub. Code signing would add that.
- The window opens maximized (debug builds with `ZEZ_APP_SIZE` keep that size). A file page is an editor for a text file: type, then Save (or Ctrl+S) or Revert. The line ends (`\n` or `\r\n`) are kept. A file that is not UTF-8 text, or bigger than 256 KB, is only shown. `zeezou.toml` is checked before it is saved, because a file that cannot be read would be replaced by the defaults. Going to another page, closing the window, or Quit in the tray with changes that are not saved asks first (when the window only hides in the tray, nothing is lost, so it does not ask), and an update refuses to start. Debug hooks: `typefile:<text>`, `savefile`, `goto:<page>`, `quitasking`, `leave:<save, discard, or stay>`.
- A file page has "Open in editor". The program is the `editor` setting in `zeezou.toml` (empty means the one that the system picks), typed in Settings. A folder always opens in the file manager.
- The footer shows the version and the button "Check for updates", on every page. The folder of ZeeZou is shown as "Computer" in the header and the tree, whatever its real name is.
- The look: `theme.rs` loads system fonts at run time (no download, nothing shipped) and makes a bold family, `theme::bold(text)`. Buttons are bold. The layout follows FlyEnv: a dark side panel (`SIDE_BG`, in both themes) with the name, a menu with sub menus (the services and the sites each open into a list, and each service has a small switch), colored squares for the pages and letter squares for the services and sites, the folder tree under "Files", and Settings at the bottom; a top bar with the path and Start all and Stop all; and a footer. The Dashboard and Services pages show one card per service, with a tile in the color of the program and a switch (`widgets::switch`). A card or a menu row opens the page of that service (`View::Service`), with its version, port, and buttons to its configuration files and logs, which are folder and file pages, so they can be edited. The menu and the tree have pictures (`glyph.rs`). Lists are boxes with rows (`list_box` in `views.rs`). "Computer" in the tree opens the folder of ZeeZou, and the Dashboard is the first page.
- Copy and paste need the `clipboard` feature of `eframe`. It is on. Without it Ctrl+V does nothing, which a test with a real keyboard found. The text box of a file has a fixed id (`id_salt`), because a message above it (such as "The file is saved.") would otherwise change its automatic id and take away its focus. When a message is set from an event that is not a click or a key, ask for a new frame with `ctx.request_repaint()`, because the window draws again only on events.
- A page for something that does not exist yet is shown dimmed with a short note, never as if it worked.
- Debug builds have hooks for testing without a mouse (`devshot.rs`). `ZEZ_APP_VIEW` opens a page, `ZEZ_APP_ACTION` runs `start`, `stop`, `backup`, `tray:<open, start, stop, quit, or hide>` (what the tray would do), `icon:<folder>` (saves the icons as pictures), `language:<en or id>`, `service:start:<id>`, `service:stop:<id>`, `site:<text>`, `choose:<package>:<value>:<site>`, or `install:<name>:<version>` (several can be joined by `+`), `ZEZ_APP_SIZE` sets the window size such as `760x560`, `ZEZ_UPDATE_URL` points the check for a newer version, and the download of it, at a server on this computer such as `http://127.0.0.1:18999`, `ZEZ_APP_VERSION` says which version the app thinks it is, so that a release counts as newer (and in a debug build the requests carry the process number in their name, so that a test can tell them apart), and `ZEZ_APP_SHOT` saves a `.bmp` picture and closes the app. Windows PowerShell can turn the picture into a PNG with `System.Drawing`. A release build has none of this.
- A click on a button is not covered by those hooks. The jobs behind the buttons are.

## Releasing

A release is built by hand from GitHub Actions and is refused when its version is not higher than the last tag. See [docs/releasing.md](docs/releasing.md). Never change `AppId` in `installer/zeezou.iss`: Windows uses it to know that a new setup is an update.

## Easy to get wrong

- On Windows a process can listen on `127.0.0.1:P` while another program holds `0.0.0.0:P`. A running process does not prove that it owns its port.
- `mysqladmin ping` succeeds even when the password is wrong. The first start proves the password with a real query.
- The MySQL init file holds the new root password until MySQL is ready. It must always be removed.
- MySQL refuses to go back to an older series after it upgraded the files. That is why each series has its own folder.
- Windows PowerShell 5.1 writes backslashes into zip entries with `Compress-Archive`. The runner uses PowerShell 7, which does not.
- Inno Setup's uninstall step type is `TUninstallStep`. The PATH code keeps a trailing `;` and every other entry, so that uninstalling restores the exact old text.
- Never test the app by starting it again while an earlier one still runs: the second one only wakes the first and ends, and the test sees nothing wrong. End the earlier one first.
- On the maintainer's PC, Avast starts a second copy of a new program in a sandbox for a few seconds, and that copy makes the same requests as the real one but leaves no files. A test that counts requests must tell them apart by the process number in the name of the client.
- Antivirus programs can slow the first start of a new unsigned `.exe` and can re-sign HTTPS traffic. Downloads use the Windows certificate store for this reason.
- A job that runs in a container (the Linux builds) runs its `run:` steps with `sh`, not bash, so arrays and `[[ ]]` fail with "Syntax error: ( unexpected". Such a job needs `defaults: run: shell: bash`. The release of 0.0.4 failed on this, and `build.yml` did not show it because its steps name `shell: bash` one by one.
- `.gitattributes` keeps `*.sh` files on LF. A CRLF script fails on the Linux runner.
