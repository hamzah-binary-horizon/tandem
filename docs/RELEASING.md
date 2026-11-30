# Releasing

Releases are built by GitHub Actions from a version tag. Each one has a single download, `Tandem-<version>-setup.exe`: a per-user installer, no admin, with a Start menu entry and an uninstaller. Its notes are a few lines on installing, plus a link to the changelog. GitHub shows the download's SHA-256 checksum on the release page.

## Cutting a release

1. Move the notes under `## [Unreleased]` in `CHANGELOG.md` into a new `## [x.y.z] - YYYY-MM-DD` section.
2. Set `version = "x.y.z"` in `Cargo.toml` (`[workspace.package]`), then run `cargo check` to update `Cargo.lock`.
3. Commit, then tag and push:
   ```powershell
   git commit -am "Release x.y.z"
   git tag vx.y.z
   git push origin main vx.y.z
   ```
4. The **Release** workflow tests, builds the installer, tries it on a fresh machine, and creates a **draft** GitHub release. Check it, then **Edit → Publish release**.

To build the installer locally, run `.\scripts\build-installer.ps1`. The output goes to `.\dist`.

Versions follow SemVer. The workflow refuses to run if the tag doesn't match the version in `Cargo.toml`.

## Plan

- **Now:** unsigned installer.
  - Windows SmartScreen warns on first run; the README and the release notes explain "More info → Run anyway".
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
- **Moving an install:** on start, the app points existing account shortcuts at its own copy of `tandem-open.exe`, so running a copy built from source (or reinstalling elsewhere) keeps shortcuts working.
