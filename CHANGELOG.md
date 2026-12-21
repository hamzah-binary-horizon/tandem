# Changelog

All notable changes to Tandem. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.5.0] - 2026-12-20

### Added
- **`claude` follows the Claude window you used last.** Apps set Claude Code up by running `claude mcp add` and `claude mcp login`, and those went to the default account's folder. Tandem now puts a small `claude.exe` first on your user PATH (`%LOCALAPPDATA%\Tandem\bin`). It sets `CLAUDE_CONFIG_DIR` to the Claude Code folder of the Claude window you used last, then runs the real Claude Code. A `CLAUDE_CONFIG_DIR` that is already set is kept, and with the default window (or no Claude window) nothing changes. The tray app turns it on at each start; `tandem claude-shim --off` and uninstalling take it off. Apps already running see it after a restart.

## [0.4.0] - 2026-12-17

### Added
- **Accounts come back after Claude updates.** Claude's updater closes every window and starts only the default one. While an account is open, a small hidden helper now watches and reopens the windows an update closed, once the new version is in (or after 3 minutes). Windows you close yourself stay closed, the helper ends when no account is open, and it records what it reopened in `keeper.log`.

## [0.3.1] - 2026-12-01

### Fixed
- A default window that Windows started from a link (a sign-in or connector callback) now counts as the default window. Before, Tandem ignored it, so opening your default window from its pin gave a second, plain taskbar button.
- Tandem no longer asks you to set up links when you already have. On newer Windows 11 it read your choice from the wrong place.

## [0.3.0] - 2026-12-01

### Added
- **Links open in the window you're using.** Connecting a connector (or signing in) in an account's window no longer ends in Claude's default window. Choose Tandem for Claude links once (Settings → General → Links, or `tandem links`), and Tandem hands each link the browser sends back to the Claude window you were last using. Nothing needs to be running. Tandem suggests this after an account signs in, and on the Accounts page until you set it up or say Not now. `tandem links --off` (or uninstalling) gives the links back to Claude.

### Fixed
- Signing an account in with single sign-on: its link back from the browser now reaches the account's window too.

## [0.2.0] - 2026-11-30

### Changed
- **Ready for more apps than Claude.** Tandem's core now works through an `App` interface, with Claude Desktop as the first app. Apps are listed in the settings window's drawer; with only Claude, the window looks as before. Nothing changes for your accounts: shortcuts and pins keep working.
- **The settings file only grows.** Accounts now record their app, and other apps' default windows get their own sections. Everything older versions read stays where it was, so older and newer Tandems read the same file. (An older Tandem that saves drops what it doesn't know, such as which app an account belongs to.) If the format ever has to change in a way older versions can't read, the old file is first kept as `tandem.toml.v<n>.bak`.
- **Accounts' folders** now live in `profiles\<app>\`. Existing ones move there the next time they're closed, keeping their id.

### Added
- `tools\check-app.ps1`: tries whether a desktop app can run as two accounts side by side, before it's added.
- `tandem add --app` and `tandem adopt --app`; `tandem list` groups accounts by app.

## [0.1.0] - 2026-11-30

First release.

### Added
- **Tray app.** One click by the clock lists your Claude accounts. Click one, or press 1–9, to open it or bring its window forward.
- **Separate accounts.** Each account runs in its own Claude Desktop window, with its own sign-in and its own Claude Code settings. Your default Claude is never changed.
- **One-click Google sign-in for extra accounts.** Tandem passes the browser's "Open Claude" link to the right window.
- **Accounts are recognised automatically.** Tandem shows the signed-in email and plan for every window, including Claude's default one, and names new accounts after their organisation or person.
- **Its own taskbar button for each account,** so accounts don't share Claude's.
- **Pin to taskbar** from an account's ⋯ menu. Windows asks to confirm, and the pin lights up when that account is open.
- **The default Claude can be named, coloured, given shortcuts and pinned,** like any account. Claude itself is left as it is.
- **Settings window** (Material 3, light and dark): add, rename, recolour, sign in again, pin, shortcuts, show folder and remove. Removed accounts go to the Recycle Bin. Avatars show initials, the way Claude shows yours.
- **Desktop and Start shortcuts** for each account, with an icon in the account's colour.
- **Stay in the tray, or not.** Tandem can wait by the clock, or quit when its window closes; pins and shortcuts work either way. Optional start with Windows.
- **`tandem` command-line tool:** `list`, `add`, `open`, `signin`, `rename`, `color`, `move`, `remove`, `shortcut`, `adopt` and `doctor`.
- **Per-user installer.** No admin rights, and nothing else to install: it runs on a fresh Windows 10 or 11.
