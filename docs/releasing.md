# Releasing

A release is built by hand from GitHub Actions. Nothing is built when you push.

1. Raise `version` in `Cargo.toml`. The first build is `0.0.1`. Run `cargo build` so that `Cargo.lock` follows, then commit and push to `main`.
2. On GitHub, open **Actions**, choose **Release**, pick the `main` branch, and click **Run workflow**.

## What the workflow does

1. **Check the version.** The version must be three numbers, such as `0.0.2`, and higher than the last build. The last build is the highest tag named `v<number>.<number>.<number>`. If the version is the same or lower, the run stops here with a message and nothing is built.
2. **Build for Windows.** It runs the tests, builds `zez.exe` and the app `zeezou.exe`, and confirms that `zez.exe --version` matches `Cargo.toml`.
3. **Make the downloads and their checksums.** See the table below.
4. **Publish.** It checks the files against their checksums, creates the tag `v<version>`, and creates a GitHub release with the files. It does not mark the release as a pre-release. Set that label by hand on GitHub when it fits, which is usual below `1.0.0`. The files of a build are kept as workflow artifacts for one day only, because the release holds them.

## The downloads

| File | What it holds | Built with |
|---|---|---|
| `zez-<version>-windows-x86_64-setup.exe` | The installer, for the current user only | Inno Setup, from [installer/zeezou.iss](../installer/zeezou.iss) |
| `zez-<version>-windows-x86_64-portable.zip` | One folder with `zez.exe`, `zeezou.exe`, `packages/`, `README.md`, and `LICENSE` | PowerShell |
| `zez-<version>-windows-x86_64-update.zip` | `zez.exe`, `zeezou.exe`, and `packages/` only, with no folder around them | PowerShell |
| `SHA256SUMS.txt` | The SHA-256 of the three files above | PowerShell |

**Setup.** It installs to `%LOCALAPPDATA%\Programs\zeezou` and asks for no admin rights, because ZeeZou keeps its sites, databases, and downloaded programs next to `zez.exe`. It puts ZeeZou in the Start menu, and it can add the folder to the user's PATH. It runs `zez stop` and closes the app of that folder (and only that one: a ZeeZou in another folder is left alone) before it replaces or removes files, and uninstalling removes only the files it installed, never the user's data. Running a newer setup over an older install is an update.

**Update.** Unzipping it over a ZeeZou folder replaces `zez.exe`, `zeezou.exe`, and the manifests in `packages/`. It holds no `data/`, `apps/`, `config/`, `www/`, or `zeezou.toml`, so those are never touched, and a manifest that the user added to `packages/` stays. The programs cannot be replaced while they run, so use Stop all, or `zez stop`, and close the app first.

## How the app learns about a new release

The app reads `https://github.com/guru-dadan/zeezou/releases.atom` and takes the highest tag of the form `v<number>.<number>.<number>`. The workflow already names tags like that. Keep it so, or the app will not see a release. Pre-releases count, which is why the app does not use the "latest release" page of GitHub: that page leaves them out, and a version below `1.0.0` is usually marked as one by hand. If the repository is renamed or moved, change `REPO` in `crates/core/src/selfupdate.rs`. The note about a new version has an "Update and restart" button. Every copy, whether the setup installed it or it was only unzipped, unpacks `update.zip` over its folder. The release needs `SHA256SUMS.txt` with a line for that file (the workflow makes it), and the file must keep its name: `zez-<version>-windows-x86_64-update.zip`. The entry for the app in the list of programs of Windows keeps the version of the setup until the person runs a newer setup. The check of the checksum guards against a damaged or wrong file. It does not guard against someone who changes the release on GitHub, because the checksums are in the same place. Signing the files would.

## Good to know

- A run that fails before the publish step leaves no tag. Fix the problem and run it again with the same version.
- A version that was built cannot be built again, even if its release is deleted, as long as its tag exists. Raise the version instead.
- Only the `main` branch can be released.
- The installer script keeps the same `AppId` forever. Changing it makes Windows treat a new setup as a different program, and the old one would stay installed.
- Inno Setup comes with the `windows-latest` runner image. If a run says that it is missing, the image changed.
- Nothing is code-signed yet, so Windows SmartScreen may warn about the setup and the programs. The README tells people what to click ("Opening ZeeZou the first time").

## Packages for Linux and macOS

The workflow `.github/workflows/packages.yml` ("Build packages") builds the programs that ZeeZou downloads on Linux and macOS, because no trusted source offers them with a checksum. It runs by hand, like the release. It builds static PHP and php-fpm with static-php-cli (Linux and macOS), and a static Nginx from the source of nginx.org (Linux only). MySQL is not built, because Oracle has official downloads.

- The form starts with the versions in use. Change them when needed, tick the systems, and for Nginx give the SHA-256 of the source file `nginx-<version>.tar.gz`. The workflow stops when the file does not match.
- Each version gets a release named `php-<version>` or `nginx-<version>`, with one `.sha256` file next to every archive. Running it again for the same version only adds a missing system and never replaces a file.
- The job summary lists the `sha256` and `url` lines to copy into a manifest in `packages/`. Manifests are written by hand.
- PHP is built from source, but the builder (`spc`) is the nightly build of static-php-cli, which cannot be pinned. Its checksum is written to the log.
- The list of PHP extensions in the workflow is a first guess. Static PHP cannot load extensions later.
- PHP 8.5.14 and Nginx 1.30.9 were built for Linux this way. macOS has not been built yet.
- Name a manifest `<name>-<version>-<os>-<arch>.toml`, because the one for Windows has the short name.
- Never delete or replace a file that a released ZeeZou points to. Installing that package would fail.

## Which Linux versions work

The Linux build runs inside an Ubuntu 22.04 container (`container: ubuntu:22.04` in `release.yml` and `build.yml`). The program asks for the glibc of the system it was built on, so the build system sets the oldest Linux that can run it: glibc 2.35. To support older systems, build on an older base, but check that its package servers still exist (Debian 11 moved to the archive in 2026). The PHP and Nginx built by `packages.yml` are static and do not depend on this. MySQL for Linux is the `minimal` archive of Oracle, for glibc 2.28. It brings most of its libraries, but it takes `libaio.so.1`, `libnuma.so.1`, and for the `mysql` program `libncurses.so.6` and `libtinfo.so.6` from the system. ZeeZou does not check for them yet. This has not run on GitHub yet.
