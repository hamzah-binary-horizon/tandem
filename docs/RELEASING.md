# Releasing

Releases are built by GitHub Actions from a version tag. Each one gets:

| File | For |
|---|---|
| `Tandem-<version>-setup.exe` | Most people. Per-user installer, no admin. Adds Start menu entries and an uninstaller |
| `Tandem-<version>-portable.zip` | Running without installing: `tandem-tray.exe`, `tandem.exe`, `tandem-open.exe` |
| `SHA256SUMS.txt` | Checking downloads |

## Cutting a release

1. Move the notes under `## [Unreleased]` in `CHANGELOG.md` into a new `## [x.y.z] - YYYY-MM-DD` section.
2. Set `version = "x.y.z"` in `Cargo.toml` (`[workspace.package]`), then run `cargo check` to update `Cargo.lock`.
3. Commit, then tag and push:
   ```powershell
   git commit -am "Release x.y.z"
   git tag vx.y.z
   git push origin main vx.y.z
   ```
4. The **Release** workflow tests, builds and creates a **draft** GitHub release. The notes come from that CHANGELOG section. Check the files, then **Publish**.

To build the same files locally, run `.\scripts\build-installer.ps1`. The output goes to `.\dist`.

Versions follow SemVer. The workflow refuses to run if the tag doesn't match the version in `Cargo.toml`.

## Plan

- **Now:** unsigned installer.
  - Windows SmartScreen warns on first run; the README explains "More info → Run anyway".
  - SHA256 sums let people check downloads.
- **Next: code signing**, which removes the SmartScreen warning. Options, cheapest first:
  - [SignPath Foundation](https://signpath.org): free for open-source projects; they sign in their pipeline.
  - [Azure Trusted Signing](https://learn.microsoft.com/azure/trusted-signing/): a few dollars a month, for an individual or a company.
  - A standard code-signing certificate from a CA.

  To wire one in, set `bundle.windows.signCommand` in `tray/tauri.bundle.conf.json` (or `certificateThumbprint`) and add the secret to the workflow.
- **Then: auto-update.** Use [Tauri's updater plugin](https://v2.tauri.app/plugin/updater/) with a signing key kept in GitHub secrets. The workflow already uploads the installer it would serve.
- **Then: winget.** Submit a manifest to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) pointing at the release installer, so people can run `winget install Tandem`.

## Notes

- **Install location:** the installer installs per user into `%LOCALAPPDATA%\Tandem`, beside the `profiles` folder.
- **Uninstalling** removes only the files it installed. Accounts in `profiles` are kept on purpose: they hold sign-ins.
  - Its "Delete app data" option removes only the WebView cache (`%LOCALAPPDATA%\local.tandem.tray`).
- **Moving an install:** on start, the app points existing account shortcuts at its own copy of `tandem-open.exe`, so moving from a portable copy to the installer (or back) keeps shortcuts working.
