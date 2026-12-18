# Contributing

Thanks for helping. Small, focused pull requests are easiest to review.

## Setup

- Windows 10/11
- [Rust](https://rustup.rs), using the default MSVC toolchain
- Visual Studio Build Tools with the "Desktop development with C++" workload:
  `winget install Microsoft.VisualStudio.2022.BuildTools --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`
- Node.js 20+ for the UI tests and the installer
- Claude Desktop (the app Tandem supports today), if you want to try things for real

```powershell
cargo run -p tandem-tray       # the app (quit your installed Tandem first, or it hands over to it)
cargo run -- list              # the CLI
```

## Layout

| Path | What |
|---|---|
| `src/` | The core library, plus the `tandem` CLI and `tandem-open` (the no-console helper that shortcuts run) |
| `src/apps/` | The apps Tandem works with, behind one `App` interface. `claude.rs` is Claude Desktop; `sample.rs` is a stand-in that only exists in tests |
| `src/accounts.rs` | Everything you can do to an account, for any app; shared by the CLI and the tray app |
| `src/signin.rs` | Catches an app's sign-in link and passes it to the right window |
| `src/links.rs` | Opens apps' links (`claude://…`) in the window you used last, once you choose Tandem for them in Windows' Default apps; and offering Tandem for them (registry, this user only). `tray/installer-hooks.nsh` takes the offer back on uninstall |
| `src/keeper.rs` | Reopens windows an app's update closed, going by the app's log. Runs as `tandem-open --keep` while accounts are open; `tray/installer-hooks.nsh` ends it before installing or uninstalling |
| `src/taskbar.rs` | Each account's own taskbar button, and pinning |
| `src/config.rs` | The settings file (`tandem.toml`). It only grows, so older and newer Tandems read the same file |
| `src/paths.rs` | Where things live, and the folders Tandem must never touch |
| `tray/` | The tray app (Tauri 2). `tray/ui` is plain HTML, CSS and JS, with no bundler |
| `tests/` | Integration tests (Rust) and `tests/ui/smoke.mjs` (UI) |
| `tools/check-app.ps1` | Tries whether a desktop app can run side by side, before adding it |
| `tools/spike0.ps1` | Re-checks Claude specifically on a new Claude version, by hand |

## Tests

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node tests/ui/smoke.mjs
```

**The UI test** starts a separate copy of the app through WebView2's DevTools port. It runs against a throwaway home, made-up accounts and stand-ins for Claude Desktop and a second app, so your real Tandem and Claude are never touched, and every check runs with two apps.

**The installer test**, `scripts/test-installer.ps1`, installs, starts and uninstalls Tandem. It runs in CI on a fresh machine; on your own PC it needs `-Force`, since it uninstalls your copy at the end.

To refresh the README screenshots, run `node tests/ui/smoke.mjs --screenshots docs/img`.

Test hooks are environment variables:

| Variable | Effect |
|---|---|
| `TANDEM_HOME` | Where Tandem keeps settings and accounts. Its Desktop, Start and taskbar shortcuts then go inside it too (`shell\`), so tests never touch yours |
| `TANDEM_CLAUDE_ALIAS` | The program started in place of Claude |
| `TANDEM_MAIN_CLAUDE_JSON` | Who Claude's default window is signed in as |
| `TANDEM_SAMPLE_APP` | Turns on the test-only sample app, started as this program |
| `TANDEM_TEST_INSTANCE` | Allows a second copy of the app |
| `TANDEM_LINKS_HANDLER` | `on` or `off`: whether Windows opens apps' links with Tandem, whatever this PC chose |
| `TANDEM_DEVTOOLS_PORT` | Opens WebView2's DevTools port, so a test can drive the pages |

## Adding an app

Tandem's core (accounts, folders, shortcuts, taskbar buttons and pins, the sign-in link catcher) works the same for every app. An app answers a few questions through the `App` trait in `src/apps/mod.rs`. The defaults are those of a Chromium app (Electron or WebView2) started with `--user-data-dir`, so most apps only need the first few:

| Method | Claude's answer |
|---|---|
| `key`, `name`, `color` | `claude`, `Claude`, its coral |
| `find` | Its app package and launch alias, version and logo |
| `default_data_dir`, `protected_dirs` | Its own folders, which Tandem never writes to |
| `exe_names`, `is_own_process` | `claude.exe`, run from WindowsApps (not Claude Code's) |
| `account_env`, `config_folder_name` | `CLAUDE_CONFIG_DIR`, in `claude-config` |
| `link_scheme`, `is_sign_in_link`, `sign_in_steps` | `claude`, `claude://login/…`, and what to tell people. An app with a `link_scheme` gets its links opened in the right window (add its class to `tray/installer-hooks.nsh`) |
| `identity`, `default_identity` | Who is signed in, from `.claude.json` (optional) |
| `log_file`, `sign_in_from_log`, `closed_for_update` | Its log, for signed in or out, and for whether an update closed it (optional) |

1. **Check the app first** with `tools\check-app.ps1 -Program <path to its .exe>`. It tries two copies side by side with separate folders, and tells you what to expect. An app that already switches accounts itself doesn't need Tandem.
2. Add `src/apps/<app>.rs`, list it in `apps::all()`, and give it a logo if it has one.
3. Run the tests. They already run every multi-app path with the sample app; add what is particular to the new one.

Account ids are unique across apps, and an app's default window is `<app>:main` ("main" alone is Claude's, as before Tandem knew other apps). Claude's taskbar IDs stay `Tandem.Claude.<id>`, so existing pins keep working.

## Ground rules

- **Never write to an app's default folders.** `paths::check_profile_dir` enforces this with each app's `protected_dirs`; keep every new path going through it.
- **Removing goes to the Recycle Bin**, and only for folders that carry Tandem's marker file.
- **Sign-in links:** never log, print or store them.
- **Keep the UI calm:** Material 3, one primary action per row, details in menus.
