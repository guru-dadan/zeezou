# ZeeZou roadmap

ZeeZou is a free, portable local server manager for Windows, Linux, and macOS. This page lists what will be built and in what order: Windows first, then Linux, then macOS. The work is divided into phases. A phase is a group of work, not a version number: a phase is done when its list is done, and new versions of ZeeZou come out along the way.

## Principles

1. **Free, with nothing locked.** No site limits, trials, or paid tier.
2. **Portable.** Everything lives in one folder.
3. **No admin rights by default.** Features that need them are optional.
4. **Verified downloads.** Every package has a known source and a SHA-256 checksum.
5. **Small.** The core is written in Rust and the desktop app uses egui, so it is one program with no web view.
6. **Native.** No WSL, Docker, or virtual machine. Services run directly on the operating system.

## Folder layout

```text
zeezou/
├── apps/       # programs, one folder per version (apps/php/8.4/)
├── config/     # generated configuration
├── data/       # database files, never touched by updates
├── logs/
├── packages/   # package manifests
└── www/        # your projects
```

## Phase 0: Feasibility (Windows)

Prove the riskiest parts before writing the app. Results are in [docs/stage-0.md](docs/stage-0.md).

- [x] Run PHP, Nginx, and MySQL by hand from one folder
- [x] Serve parallel requests through `php-cgi` workers on every PHP version to be supported
- [ ] Test on a clean Windows install and list missing libraries
- [x] Decide how to provide the Visual C++ runtime without admin rights
- [x] Decide what supervises services after `zez start` exits

**Done when:** a PHP page that reads from MySQL works on a clean Windows install without any installer.

## Phase 1: Basic CLI (Windows)

Packages:

- [x] Package manifest format: name, version, OS, architecture, SHA-256, and one or more URLs
- [x] Fallback URLs, because PHP moves old Windows releases to an archive folder
- [x] `zez install`: download, verify, and extract
- [x] First packages: PHP, Nginx, MySQL
- [x] Each release has a setup program, a portable zip, and an update zip (built by GitHub Actions: v0.0.1 to v0.0.3 for Windows, and v0.0.1 for Linux and macOS too)
- [x] Clear message when the Visual C++ runtime is missing

Services:

- [x] `zez start`, `zez stop`, and `zez status`
- [x] Process tracking, health checks, and cleanup of orphaned processes
- [x] MySQL first run: create the data folder and set up the root account
- [x] Clean MySQL shutdown, so data is not damaged
- [x] Clear messages when a port is already in use
- [x] Services listen on `127.0.0.1` only

Sites:

- [x] One site from `www/`, served at `name.localhost:8080`

**Done when:** someone new can run their first PHP site on Windows using only the README.

## Phase 2: Sites and PHP versions

- [x] `zez use php@8.3` to change the default version
- [x] A different PHP version for each site
- [x] `zez use mysql@9.7` to change the MySQL series, each with its own data folder
- [x] Two MySQL series running at once, on different ports, chosen per site
- [x] Per-site MySQL version in `zeezou.toml`, handed to PHP as `ZEZ_MYSQL_PORT`
- [x] Move databases to another MySQL series by export and import
- [x] Unlimited local sites at `name.localhost:8080`
- [x] Mailpit package, with PHP email routed to it automatically
- [x] Package updates that leave `data/` alone
- [x] Database backup before a MySQL update

**Done when:** two sites on different PHP versions run at the same time.

## Phase 3: Desktop app

- [x] Start all and Stop all buttons
- [x] Start and Stop for one service
- [x] Install and update packages from the app
- [x] Sites: create one, and choose its PHP and MySQL
- [x] Log viewer, and a view of the files in the ZeeZou folder
- [x] "Back up now" for MySQL
- [x] Tray icon, with a menu and a dot for the state of the services, and an option to keep the app in the tray
- [x] Start the services when the app opens
- [x] Tell the person when a newer version is released (asks github.com only when allowed)
- [x] Open at sign-in (seen on Windows 11: after a restart and a sign-in, Windows opened the installed app by itself)
- [x] phpMyAdmin as a package: served at `phpmyadmin.localhost` after a start, one server for each MySQL series, and an "Open phpMyAdmin" button on the MySQL page (installed, started, and signed in as root on Windows with a scratch folder; not yet on Linux or macOS, where PHP is not packaged)
- [x] Terminal that knows ZeeZou: "Open terminal" in the app and `zez terminal [site]`. PATH, `php.ini`, and the MySQL sign-in were checked on Windows by running what the terminal would run. A real person typing in the window was not tried
- [x] PostgreSQL 18.7 on Windows (package from EDB, first start with `initdb` and a random password, `psql` in the terminal, `pdo_pgsql` from PHP, and the data and password kept after a restart). Not yet: 17.12, the `db export` and `db import` commands, Linux, and macOS
- [x] Adminer 6.3.4 as a package (one PHP file, kept as `index.php`): served at `adminer.localhost`, with "Open Adminer" on the MySQL and PostgreSQL pages. Signed in to both on Windows, and a wrong password was refused. Not yet: Linux and macOS
- [x] Redis 8.12.2 on Windows, from a community build, because Redis publishes none for Windows. Started alone and with the others, saved in the background, kept its data after a restart, and answered PHP over a plain socket. Not yet: Linux and macOS
- [x] The PHP extension `redis` (phpredis 6.4.0) on Windows, added to PHP when it is installed, or later with "Add redis" or `zez update`. It ran with PHP 8.5.14 and 8.4.29: read, write, and PHP sessions in Redis. Not yet: Linux and macOS
- [x] English and Indonesian
- [x] Instructions for the SmartScreen warning, in the README (the files are still not signed)

**Done when:** everything in Phase 2 works without a terminal.

## Phase 4: Linux

- [x] Build on Windows, Linux, and macOS in GitHub Actions (`build.yml`): the build and the unit tests pass on all of them. No service has been started on Linux or macOS yet
- [ ] Choose the source of PHP and Nginx binaries: decided to build them ourselves in GitHub Actions (`packages.yml`, static PHP with static-php-cli, static Nginx), so that each has a checksum of ours. The workflow ran and published PHP 8.5.14 and Nginx 1.30.9 for Linux, and both have a manifest. `zez install` unpacked the two archives on Windows. Not yet: installing and running them on Linux, and macOS
- [ ] PHP-FPM in place of `php-cgi`: written, and checked only by the compiler and unit tests. The package for Linux is there, and it has not run with ZeeZou yet
- [ ] CLI and desktop app on at least two Linux distributions
- [ ] MySQL 9.7.4.1 and Mailpit 1.35.1 for Linux: both have a manifest, and `zez install` unpacked the official archives (`.tar.xz` and `.tar.gz`) on Windows. Not yet: MySQL 8.4, and installing and running them on Linux
- [ ] List missing libraries on each distribution (MySQL needs `libaio.so.1` and `libnuma.so.1`)

**Done when:** everything in Phase 3 works on two Linux distributions without system packages for PHP, Nginx, or MySQL.

## Phase 5: Apache, domains, and HTTPS

- [ ] Apache on Windows and Linux
- [ ] Apache builds for Linux through GitHub Actions
- [ ] Switching between Nginx and Apache
- [ ] `.test` domains (optional, needs admin rights)
- [ ] Local HTTPS with mkcert (optional)
- [ ] Reverse proxy to Node.js, Python, or Go apps

**Done when:** the same site works on Nginx and Apache, over HTTPS, at a `.test` domain.

## Phase 6: macOS

- [ ] macOS on Apple Silicon and Intel
- [ ] Apache builds for macOS through GitHub Actions
- [ ] Instructions for opening the app on macOS before it is notarized

**Done when:** everything in Phase 5 works on Apple Silicon and Intel.

## Phase 7: Stable (version 1.0)

- [ ] Manifest format and folder layout frozen, with migrations for any later change
- [x] Automated tests on all three systems (the unit tests run in `build.yml` and pass. They start no services)
- [x] In-app updates: tried against a real release on GitHub (a portable 0.0.3 copy found 0.0.5, downloaded and checked it, and came back as 0.0.5). Not yet tried: a copy that the setup installed, with services running
- [ ] Complete documentation and contributor guide

**Done when:** a folder from Phase 6 upgrades to version 1.0 on all three systems without losing sites or data.

## After Phase 7

Built according to demand:

| Area | Candidates |
|---|---|
| Databases | MariaDB, PostgreSQL, MongoDB |
| Cache | Memcached |
| Languages | Node.js, Python, Go |
| Web servers | Caddy, FrankenPHP |
| Tools | Cloudflare Tunnel, cron |
| Workflow | Service groups, project export and import |
| AI | MCP server for checking services and logs |

### Server mode (under consideration)

ZeeZou is a development tool. A separate, opt-in server mode would need all of the following before it could be recommended for public sites:

- [ ] Services that start at boot and restart after a crash
- [ ] Each service running as its own limited user
- [ ] Safe defaults: no blank database passwords, no visible PHP errors
- [ ] Trusted HTTPS certificates with automatic renewal
- [ ] Scheduled backups with a tested restore
- [ ] Fast security updates for every supported package

## Not planned

- Screenshot and image compression tools
- A built-in AI assistant

## Known technical challenges

| Challenge | Plan |
|---|---|
| PHP-FPM is not available on Windows | Use `php-cgi` with several workers on Windows and PHP-FPM elsewhere |
| Nginx for Windows is a beta, and only one worker does any work | Accept it for local development, and offer Apache from Phase 5 |
| PHP for Windows needs the Visual C++ runtime | Decide in Phase 0, and detect it before starting PHP |
| Old PHP downloads move to an archive folder | Several URLs per package, all checked against one SHA-256 |
| No official portable Nginx or Apache for Linux and macOS | Verified third-party binaries, or our own builds in GitHub Actions |
| Linux binaries can fail on a different glibc version | Static binaries, or builds made on an older distribution |
| Ports 80 and 443 usually need admin rights on Linux | Use port 8080 by default |
| MySQL data is hard to move back to an older version | Back up before every update |
