//! Tandem: run several accounts of a desktop app side by side on Windows. Claude Desktop is
//! the first app (see `apps`).
//!
//! Each extra account is the app started with its own `--user-data-dir` (sign-in, settings),
//! plus whatever else the app needs (Claude: `CLAUDE_CONFIG_DIR` for Claude Code's settings).
//! Each app's default window is left as it is: its folders are only ever read.

pub mod accounts;
pub mod apps;
pub mod config;
pub mod icon;
pub mod identity;
pub mod keeper;
pub mod launch;
pub mod links;
pub mod paths;
pub mod procs;
pub mod recycle;
pub mod shim;
pub mod shortcut;
pub mod signin;
pub mod taskbar;
