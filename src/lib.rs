//! Tandem: run several Claude Desktop accounts side by side on Windows.
//!
//! Each extra account is Claude Desktop started through its own Store alias with its own
//! `--user-data-dir` (sign-in, settings) and `CLAUDE_CONFIG_DIR` (Claude Code settings).
//! The main account's folders are only ever read.

pub mod accounts;
pub mod claude;
pub mod config;
pub mod icon;
pub mod identity;
pub mod launch;
pub mod paths;
pub mod procs;
pub mod recycle;
pub mod shortcut;
pub mod signin;
pub mod taskbar;
