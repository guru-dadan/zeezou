# MySQL in ZeeZou

ZeeZou can run several MySQL series at once, such as 8.4 and 9.7, and each site can use its own.

## Series, folders, and files

A series is the first two numbers of a version: `8.4` for `8.4.13`. Each series has its own files, so one never touches another:

| What | Where |
|---|---|
| Databases | `data/mysql-<series>/` |
| Root password | `config/mysql-client-<series>.ini` |
| Log | `logs/mysql-<series>.log` |

A series runs one version at a time. If two sites ask for different versions of the same series, `zez start` stops and says so.

## Choosing a version

```powershell
zez use mysql@8.4                  # the default, for every site
zez use mysql@9.7 --site shop      # only the site www/shop
zez use mysql@default --site shop  # undo the choice for that site
```

The choice is saved in `zeezou.toml`, and it applies after `zez stop` and `zez start`.

## Ports

The default series uses the `mysql` port of `zeezou.toml`, which is 3306. The other series in use take the next free ports, in order of version, such as 3307. That order can change when a series is added or removed, so a site should read its port from PHP instead of writing it down. Each site gets three variables, in `$_SERVER` and in `getenv()`:

```php
$db = new mysqli(
    getenv('ZEZ_MYSQL_HOST'),   // 127.0.0.1
    'root', $password, '',
    (int) getenv('ZEZ_MYSQL_PORT'),
);
// ZEZ_MYSQL_VERSION holds the version that this site uses, such as 9.7.4.1.
```

## Backup before a version change

MySQL changes its files when a different version opens them, and an older version may refuse to open them again. So when the version that starts is not the one that opened a data folder last, `zez start` first copies that folder to `data/backups/mysql-<series>-before-<version>-<date and time in UTC>/`. It does this once per change, it prints where the copy is, and it starts nothing if the copy fails. A copy is made under another name and renamed when it is complete, so a half-made copy is never taken for a good one.

ZeeZou remembers the last version in `data/zez/mysql-<series>.version`. If that file is missing, for example in a folder from before this feature, the first start makes one copy. ZeeZou never deletes backups. Delete old ones yourself when you do not need them.

## Updating

```powershell
zez update --check   # list what would be installed
zez update           # install it
zez update mysql     # only some packages
```

An update installs a newer version of what is installed, inside the same series, and only adds a folder to `apps/`. It never touches sites, databases, or settings, and the older version stays, so you can go back with `zez use`. A new MySQL series is not an update: it is another product with its own empty data folder, and you move your databases to it as shown below. The versions on offer come from the manifests in `packages/`, which each release updates.

## Moving databases to another series

```powershell
zez db export --series 8.4
zez db import data\exports\mysql-8.4-<date and time>.sql --series 9.7
zez use mysql@9.7 --site shop
```

- Only databases are moved, with their tables, rows, functions, triggers, and events. Users and passwords are not, so the new series keeps its own root password.
- An import never replaces a table that already exists. It stops at the first error, so import into an empty MySQL, or drop the table first.
- When ZeeZou runs that series, the command uses it. Otherwise it starts a MySQL for the length of the command, on a free port, and shuts it down at the end. A series that has no data yet is created by an import.
- Without a file name, an export is written to `data/exports/`. It refuses to overwrite a file.
