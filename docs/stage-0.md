# Phase 0 findings (Windows)

Tested on 2026-12-26 on Windows 11 Pro, with binaries copied from an existing Laragon install. All services ran from one test folder on ports 18080 (Nginx), 19000 (php-cgi), and 13306 (MySQL).

**Status:** not finished. Nothing has been tested on a clean Windows install.

## One-folder run

PHP 8.4.14, Nginx 1.28.2, and MySQL 8.4.3 served a PHP page that read a row from MySQL at `demo.localhost`.

Steps:

1. `mysqld --defaults-file=config/my.ini --initialize-insecure`, once, on an empty data folder.
2. Start `mysqld --defaults-file=config/my.ini`, then set the root password.
3. Start `php-cgi -c config/php.ini -b 127.0.0.1:19000` with `PHP_FCGI_CHILDREN=4` and `PHP_FCGI_MAX_REQUESTS=0`.
4. Start `nginx -p <root> -c config/nginx.conf`. The `logs/` and `temp/` folders must exist.
5. Stop with `nginx -s quit`, `mysqladmin shutdown`, and by ending the `php-cgi` parent.

The MySQL copy had no `lib/` folder and logged a warning about missing ICU data for regular expressions. The official MySQL 8.4.13 ZIP, installed by `zez`, has no such warning and `REGEXP_LIKE` works.

## Parallel requests

Each request slept for one second.

| PHP | 8 requests, no workers | 8 requests, 4 workers | 40 requests, 4 workers, recycled every 5 |
|---|---|---|---|
| 7.4.9 | 8.4 s | 2.3 s | all succeeded |
| 8.1.10 | 8.3 s | 2.3 s | all succeeded |
| 8.2.28 | 8.3 s | 2.4 s | all succeeded |
| 8.3.19 | 8.4 s | 2.3 s | all succeeded |
| 8.4.14 | 8.3 s | 2.3 s | all succeeded |
| 8.5.5 | 8.3 s | 2.2 s | all succeeded |

## Runtime libraries

| Program | Visual C++ files needed |
|---|---|
| PHP 7.4 | `vcruntime140.dll`, `msvcp140.dll` |
| PHP 8.1 to 8.5, MySQL 8.4 | `vcruntime140.dll`, `vcruntime140_1.dll`, `msvcp140.dll` |
| MySQL 9.7 | the same, plus `msvcp140_atomic_wait.dll` |
| Nginx, Mailpit | none |

PHP 8.4 loaded `vcruntime140.dll` from its own folder when a copy was placed there.

## Process behavior

| Test | Result |
|---|---|
| End only the `php-cgi` parent | Workers exit with it |
| End only the Nginx master | A worker stays running |
| End only the first `mysqld` process | A second `mysqld` process stays running |
| Start again after ending all processes | Page works, data intact |
| Start a second Nginx or `php-cgi` on a busy port | The process stays running |
| Start a second `mysqld` on the same data and port | It exits |
| Another program listens on `0.0.0.0:18080` | Nginx on `127.0.0.1:18080` still runs |

A running process therefore does not prove that a service owns its port.

## Decisions

Accepted on 2026-12-26. Supervision and port checks are implemented. For the runtime, Phase 1 only detects missing files; copying them waits for the license check.

**Supervision.** `zez start` launches one background `zez` process. It puts every service in a Windows Job Object, so no process is left behind if it dies. `zez stop` asks it to shut services down cleanly first, because ending a Job Object kills MySQL without a shutdown. No Windows service is used, since installing one needs admin rights.

**Ports.** Check the system's listener list before starting a service, then confirm that the listener belongs to the process just started.

**Visual C++ runtime.** Detect missing files and place copies next to the programs that need them. Before shipping them, check that the Visual Studio license terms allow it ([Microsoft guidance](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files)). Build `zez` with a static C runtime so it starts without these files.

## Still to do

- Test on a clean Windows install, such as a fresh virtual machine.
- Check the Visual C++ license terms.

## MySQL 9.7 LTS

Tested on 2026-12-26 with the official `mysql-9.7.4.1-winx64.zip` (the server reports version 9.7.4).

| Test | Result |
|---|---|
| New data folder: start, query, `REGEXP_LIKE`, stop | Works, no errors in the log |
| Login as `root` (`caching_sha2_password`) from PHP 7.4, 8.1, 8.2, 8.3, 8.4, and 8.5 | All connect |
| Start 9.7 on a data folder created by 8.4.13 | Upgraded automatically, test rows intact |
| Go back to 8.4.13 after that | MySQL refuses to start: downgrade is not permitted |

Because of this, `zez` gives each series its own data folder. Installing 9.7 does not switch away from a series that already has data. `zez use mysql@9.7` switches, and starts with an empty database. Tested by switching from 8.4 to 9.7 and back: the 8.4 rows were intact.

## Mailpit

Tested on 2026-12-27 with the official `mailpit-windows-amd64.zip` v1.35.1, installed by `zez install mailpit` (the SHA-256 in the manifest matched).

| Test | Result |
|---|---|
| `mail()` from PHP 8.4, 8.3, and 7.4, each served by its own site | All three caught, with the right sender and subject |
| Mail kept after `zez stop` and `zez start` | Kept |
| Database made by Mailpit 1.22.3, opened by 1.35.1 | Opened, old messages intact |
| Connections to hosts outside this computer | None. The version check is off (`latest='disabled'`) |
| Web page with another `Host` header, such as `evil.example` | `200` at first, so a web page could read mail by DNS rebinding. Now `403` with `MP_ALLOWED_HOSTS=127.0.0.1,localhost`, and `127.0.0.1` and `localhost` still work |

Mailpit versions that do not know `MP_ALLOWED_HOSTS` ignore it. The environment variable is used instead of a flag for that reason.
