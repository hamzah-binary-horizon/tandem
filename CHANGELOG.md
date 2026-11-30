# Changelog

All notable changes to Tandem. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- **Its own taskbar button for each account,** so accounts no longer share Claude's.
- **Pin to taskbar** from an account's ⋯ menu. Windows asks to confirm, and the pin lights up when that account is open.
- **The default Claude can be named, coloured, given shortcuts and pinned,** like any account. Claude itself is left as it is.
- **Avatars show initials,** the way Claude shows yours.

### Fixed
- An account whose Claude is running only in the tray now shows "In the tray", not "Open".

## [0.1.0] - 2026-11-29

First release.

### Added
- **Tray app.** One click by the clock lists your Claude accounts. Click one, or press 1–9, to open it or bring its window forward.
- **Separate accounts.** Each account runs in its own Claude Desktop window, with its own sign-in and its own Claude Code settings. Your default Claude is never changed.
- **One-click Google sign-in for extra accounts.** Tandem passes the browser's "Open Claude" link to the right window.
- **Accounts are recognised automatically.** Tandem shows the signed-in email and plan for every window, including Claude's default one, and names new accounts after their organisation or person.
- **Settings window** (Material 3, light and dark): add, rename, recolour, sign in again, shortcuts, show folder and remove. Removed accounts go to the Recycle Bin.
- **Desktop and Start shortcuts** for each account, with an icon in the account's colour.
- **Optional start with Windows.**
- **`tandem` command-line tool:** `list`, `add`, `open`, `signin`, `rename`, `color`, `move`, `remove`, `shortcut`, `adopt` and `doctor`.
- **Per-user installer.** No admin rights needed.
