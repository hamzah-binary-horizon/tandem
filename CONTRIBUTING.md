# Contributing

Thanks for helping. Small, focused pull requests are easiest to review.

## Setup

- Windows 10/11
- [Rust](https://rustup.rs), using the default MSVC toolchain
- Visual Studio Build Tools with the "Desktop development with C++" workload:
  `winget install Microsoft.VisualStudio.2022.BuildTools --override "--passive --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`
- Node.js 20+ for the UI tests and the installer
- Claude Desktop, if you want to try things for real

```powershell
cargo run -p tandem-tray       # the app (quit your installed Tandem first, or it hands over to it)
cargo run -- list              # the CLI
```

## Layout

| Path | What |
|---|---|
| `src/` | The core library, plus the `tandem` CLI and `tandem-open` (the no-console helper that shortcuts run) |
| `src/accounts.rs` | Everything you can do to an account; shared by the CLI and the app |
| `src/signin.rs` | Catches Claude's sign-in link and passes it to the right window |
| `src/identity.rs` | Reads who is signed in, from each account's Claude Code settings |
| `src/paths.rs` | Where things live, and the folders Tandem must never touch |
| `tray/` | The tray app (Tauri 2). `tray/ui` is plain HTML, CSS and JS, with no bundler |
| `tests/` | Integration tests (Rust) and `tests/ui/smoke.mjs` (UI) |
| `tools/spike0.ps1` | Re-checks the approach on a new Claude version, by hand |

## Tests

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node tests/ui/smoke.mjs
```

**The UI test** starts a separate copy of the app through WebView2's DevTools port. It runs against a throwaway home, made-up accounts and a stand-in for Claude Desktop, so your real Tandem and Claude are never touched.

To refresh the README screenshots, run `node tests/ui/smoke.mjs --screenshots docs/img`.

Test hooks are environment variables:

| Variable | Effect |
|---|---|
| `TANDEM_HOME` | Where Tandem keeps settings and accounts. Its Desktop, Start and taskbar shortcuts then go inside it too (`shell\`), so tests never touch yours |
| `TANDEM_CLAUDE_ALIAS` | The program started in place of Claude |
| `TANDEM_MAIN_CLAUDE_JSON` | Who the default window is signed in as |
| `TANDEM_TEST_INSTANCE` | Allows a second copy of the app |
| `TANDEM_DEVTOOLS_PORT` | Opens WebView2's DevTools port, so a test can drive the pages |

## Ground rules

- **Never write to the main Claude account's folders.** `paths::check_profile_dir` enforces this; keep every new path going through it.
- **Removing goes to the Recycle Bin**, and only for folders that carry Tandem's marker file.
- **Sign-in links:** never log, print or store them.
- **Keep the UI calm:** Material 3, one primary action per row, details in menus.
