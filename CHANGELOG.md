# Changelog

All notable changes to Tandem. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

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
