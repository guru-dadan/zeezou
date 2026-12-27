# Releasing

A release is built by hand from GitHub Actions. Nothing is built when you push.

1. Raise `version` in `Cargo.toml`. The first build is `0.0.1`. Run `cargo build` so that `Cargo.lock` follows, then commit and push to `main`.
2. On GitHub, open **Actions**, choose **Release**, pick the `main` branch, and click **Run workflow**.

## What the workflow does

1. **Check the version.** The version must be three numbers, such as `0.0.2`, and higher than the last build. The last build is the highest tag named `v<number>.<number>.<number>`. If the version is the same or lower, the run stops here with a message and nothing is built.
2. **Build for Windows.** It runs the tests, builds `zez.exe` and the app `zeezou.exe`, and confirms that `zez.exe --version` matches `Cargo.toml`.
3. **Make the downloads and their checksums.** See the table below.
4. **Publish.** It checks the files against their checksums, creates the tag `v<version>`, and creates a GitHub release with the files. Versions below `1.0.0` are marked as pre-releases.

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

The app reads `https://github.com/guru-dadan/zeezou/releases.atom` and takes the highest tag of the form `v<number>.<number>.<number>`. The workflow already names tags like that. Keep it so, or the app will not see a release. Pre-releases count, which is why the app does not use the "latest release" page of GitHub: that page leaves them out, and every version below `1.0.0` is a pre-release. If the repository is renamed or moved, change `REPO` in `crates/core/src/selfupdate.rs`. The note about a new version has an "Update and restart" button. Every copy, whether the setup installed it or it was only unzipped, unpacks `update.zip` over its folder. The release needs `SHA256SUMS.txt` with a line for that file (the workflow makes it), and the file must keep its name: `zez-<version>-windows-x86_64-update.zip`. The entry for the app in the list of programs of Windows keeps the version of the setup until the person runs a newer setup. The check of the checksum guards against a damaged or wrong file. It does not guard against someone who changes the release on GitHub, because the checksums are in the same place. Signing the files would.

## Good to know

- A run that fails before the publish step leaves no tag. Fix the problem and run it again with the same version.
- A version that was built cannot be built again, even if its release is deleted, as long as its tag exists. Raise the version instead.
- Only the `main` branch can be released.
- The installer script keeps the same `AppId` forever. Changing it makes Windows treat a new setup as a different program, and the old one would stay installed.
- Inno Setup comes with the `windows-latest` runner image. If a run says that it is missing, the image changed.
- Nothing is code-signed yet, so Windows SmartScreen may warn about the setup and the programs.
