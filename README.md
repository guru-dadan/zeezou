# ZeeZou

**Your dev stack, unzipped and ready.**

ZeeZou is a free, portable local server manager for Windows, Linux, and macOS. Download PHP, Nginx, MySQL, and other tools, run them from one folder, and switch versions when you need to. No installer is needed, and there are no license keys.

> **Status: early development.** Releases are available, and ZeeZou has been tried on Windows 11. Linux and macOS builds exist, but nothing has been run on them yet. See the [roadmap](ROADMAP.md) for progress.

**[Download the latest release](https://github.com/guru-dadan/zeezou/releases/latest)** · **[Read the wiki](https://github.com/guru-dadan/zeezou/wiki)**

## Why ZeeZou

- **Free, with nothing locked.** No site limits, trials, or paid tier.
- **Portable.** Everything lives in one folder. Delete the folder and it is gone.
- **No admin rights by default.** Features that need them are optional.
- **Verified downloads.** Every package has a known source and a SHA-256 checksum.
- **Small.** The core is written in Rust.
- **Native.** No WSL, Docker, or virtual machine.

## Quick start (Windows)

Get the setup or the portable ZIP from the [latest release](https://github.com/guru-dadan/zeezou/releases/latest). Open ZeeZou, install PHP, Nginx, and MySQL in **Packages**, then press **Start all**.

ZeeZou is the name of the app. `zez` is the command you type:

```sh
zez install php@8.4 nginx mysql mailpit   # download and verify packages
zez start                                 # start all services
zez status                                # see what is running
zez use php@8.5                           # switch the PHP version
zez stop                                  # stop all services
```

Sites in `www/<name>/` are served at `http://<name>.localhost:8080`, and email sent by PHP is caught by Mailpit instead of being delivered. The [wiki](https://github.com/guru-dadan/zeezou/wiki/Getting-Started) has the steps.

## Build from source (Windows)

You need [Rust](https://rustup.rs) with the MSVC toolchain.

```powershell
cargo build --release
```

This makes two programs in `target\release`: `zez.exe`, the command, and `zeezou.exe`, the desktop app. The app does what the command does, in a window: it starts and stops the services (all together, or one by one), lists the sites, installs packages, backs up the databases, and shows the ZeeZou folder. It speaks English and Bahasa Indonesia, and the language of Windows is the default. Run it with `.\target\release\zeezou.exe`. It can tell you when a newer version is released: it checks once each time it opens (you can turn this off in Settings), or you can press "Check now". It then asks github.com for the newest version number, and sends nothing about you. When there is a new version, the note has a button "Update and restart": it downloads the new version, checks its checksum, stops the services, replaces the program, and starts it again by itself. Your sites, databases, and settings are not touched. It puts an icon in the notification area, with a dot that is green when all the services run. A click on it opens the window, and its menu can start and stop the services and quit the app. In Settings you can choose that closing the window keeps ZeeZou in the tray. There is one window for each folder: starting it again shows the one that runs.

The command can start and stop one service too:

```powershell
.\target\release\zez.exe stop php
.\target\release\zez.exe start php
```

A name stands for every service of that kind, such as `php`. Use `zez status` to see the exact names, such as `mysql-9.7`.

Both programs keep everything in the folder that holds them, or in the folder named by `ZEZ_HOME`. That folder needs the manifests from `packages/`. Put your site in `www/<name>/` and it is served at `http://<name>.localhost:8080`.

Then install and start:

```powershell
.\target\release\zez.exe install php@8.4 nginx mysql mailpit
```

```powershell
.\target\release\zez.exe start
```

Run these with `ZEZ_HOME` set to the repository folder, which already holds `packages/`.

To use other ports, add `zeezou.toml` next to the programs, or use Settings in the app for the web port:

```toml
[ports]
http = 8080
php = 9000
mysql = 3306
smtp = 1025
mail = 8025
```

A manifest describes one package version:

```toml
name = "php"
version = "8.4.29"
os = "windows"
arch = "x86_64"
sha256 = "..."
urls = ["https://..."]
```

To choose a version that is installed, use `zez use`:

```powershell
.\target\release\zez.exe use mysql@9.7
```

Every folder in `www/` is a site, and each can use its own PHP version:

```powershell
.\target\release\zez.exe use php@8.3 --site blog
```

Folder names may use `a-z`, `0-9`, and `-`. If a site has a `public/index.php`, only `public/` is served. Use `php@default` to remove a choice. Changes apply after `zez stop` and `zez start`.

**Terminal.** Press "Open terminal" in the app, or run `zez terminal` (or `zez terminal my-site`). It opens PowerShell with PHP, MySQL, Nginx, Mailpit, and `zez` on the PATH, using the versions in use (or the ones that the site chose). Typing `mysql` signs in as root without a password. Only that window is changed: the PATH of Windows and the registry are not touched. Windows only for now.

Adminer is a second web tool for databases. It speaks to MySQL and PostgreSQL. Install it in Packages, then open it from the MySQL or PostgreSQL page, or at `http://adminer.localhost:8080`. Its login page has the server and the user filled in when you come from the app. PostgreSQL's password is in `config/postgres-pgpass-<major>.conf`.

Redis is optional. Install it in Packages, and it listens on `127.0.0.1`, port `6379`, with no password. Redis does not publish programs for Windows, so this one is a community build from [redis-windows](https://github.com/redis-windows/redis-windows). The PHP extension `redis` is installed together with PHP 8.4 and 8.5. If you installed PHP before this was added, press "Add redis" in Packages, or run `zez update`, then stop and start the services.

phpMyAdmin is optional too. Install it in Packages, start the services, and open it from the MySQL page, or at `http://phpmyadmin.localhost:8080`. Sign in as `root` with the password in `config/mysql-client-<series>.ini`.

Email is caught by Mailpit, which is optional. Read it at `http://127.0.0.1:8025`, or `http://localhost:8025`. Other host names are refused. PHP's `mail()` is routed there automatically. Frameworks that speak SMTP themselves, such as Laravel, need host `127.0.0.1` and port `1025`, with no username or password.

Each MySQL series has its own data folder, such as `data/mysql-9.7`, and its own root password in `config/mysql-client-9.7.ini`. Changing series never upgrades or moves your databases: a new series starts empty.

Several series can run at once, and each site can use its own:

```powershell
.\target\release\zez.exe use mysql@9.7 --site shop
```

The site reads its MySQL port from `ZEZ_MYSQL_PORT` in PHP. To move databases to another series, use `zez db export` and `zez db import`. Before a different MySQL version opens a data folder, a copy of the data is saved in `data/backups/`. `zez update` installs newer versions of what is installed, and never touches your data. See [docs/mysql.md](docs/mysql.md).

## Packages

| Package | Windows | Linux | macOS |
|---|---|---|---|
| PHP | 8.4, 8.5 | 8.5, not run yet | Phase 6 |
| Nginx | Yes | Not run yet | Phase 6 |
| MySQL | 8.4, 9.7 | 9.7, not run yet | Phase 6 |
| Mailpit | Yes | Not run yet | Phase 6 |
| PostgreSQL | 17, 18 | Not yet | Not yet |
| Redis | Yes | Not yet | Not yet |
| phpMyAdmin, Adminer | Yes | Not yet | Not yet |
| Apache | Phase 5 | Phase 5 | Phase 6 |

Linux packages are in the source code and come with the release after 0.1.3. What comes next is in the [roadmap](ROADMAP.md).

## System requirements

| System | Needs | Status |
|---|---|---|
| Windows | Windows 10 or 11, 64-bit. Windows 7 and 8 do not work, because the tools it is built with and the programs it runs have dropped them. | Tried on Windows 11 only. A clean Windows machine has not been tried. |
| Linux | 64-bit Intel or AMD (x86_64) with glibc 2.35 or newer, such as Ubuntu 22.04, Debian 12, or Fedora 36 and later. Older systems fail with a message about `GLIBC`. | Builds in GitHub Actions. Nobody has run it yet. |
| macOS | Apple silicon or Intel. The oldest macOS version that works has not been checked. | Builds in GitHub Actions. Nobody has run it yet. |

A GPU driver that supports Vulkan, Direct3D, or OpenGL is needed for the desktop app. The `zez` command does not need it.

## Releases

Versions start at 0.0.1. A release is built by hand from GitHub Actions, and a version that was already built is refused. Each release has these downloads for Windows. Linux and macOS have a `portable.tar.gz` and an `update.zip` in the same style:

| File | Use it to |
|---|---|
| `zez-<version>-windows-x86_64-setup.exe` | Install ZeeZou for your user account. No admin rights are needed. It can add `zez` to your PATH. |
| `zez-<version>-windows-x86_64-portable.zip` | Run ZeeZou from any folder. Nothing is installed. |
| `zez-<version>-windows-x86_64-update.zip` | Upgrade an older copy. |

To upgrade, run `zez stop`, then either run the newer setup, or unzip the update file over your ZeeZou folder and replace the files. Your sites, databases, downloaded programs, and settings are kept. The files are not signed yet, so Windows SmartScreen may show a warning. Each release also lists a SHA-256 checksum for every file. See [docs/releasing.md](docs/releasing.md).

## Opening ZeeZou the first time

The files are not signed yet, because a code-signing certificate costs money and ZeeZou is free. Each system may warn you about that. The warning is about who made the file, not about what is in it. You can check the file yourself: each release has `SHA256SUMS.txt` with the checksum of every file.

- **Windows.** SmartScreen may show "Windows protected your PC". Choose **More info**, then **Run anyway**. If your antivirus program holds a new file for a few seconds, wait for it.
- **Linux.** Unpack the `.tar.gz` and start `zeezou`. If it does not start, make it runnable with `chmod +x zeezou zez`.
- **macOS.** The system may say that it cannot check the app. Open **System Settings**, then **Privacy & Security**, and choose **Open Anyway** next to the message about ZeeZou. This has not been tried on a Mac yet.

## Contributing

The project is at an early stage, so ideas and testing on different systems are especially useful. Open an issue to report a problem or suggest a package.

## License

ZeeZou is licensed under GPL-3.0. Packages that ZeeZou downloads keep their own licenses.
