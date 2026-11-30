//! Opening an account's window: start it, or bring the running one to the front.

use crate::config::Profile;
use crate::procs;
use anyhow::{Context, Result};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use windows::Win32::Foundation::{HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation};
use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

/// Claude outlives Tandem. If it inherited Tandem's console or pipe handles, whatever started
/// Tandem (a script reading its output, later the tray app) would wait until Claude quits.
fn keep_our_handles_to_ourselves() {
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        unsafe {
            if let Ok(h) = GetStdHandle(which)
                && !h.is_invalid()
                && !h.0.is_null()
            {
                let _ = SetHandleInformation(h, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
            }
        }
    }
}

/// Claude, launched through its alias. `None` is the main account, which always gets
/// Claude's own default folders.
pub fn claude_command(alias: &Path, profile: Option<&Profile>) -> Command {
    keep_our_handles_to_ourselves();
    let mut c = Command::new(alias);
    match profile {
        Some(p) => {
            c.arg(format!("--user-data-dir={}", p.data_dir.display()));
            c.env("CLAUDE_CONFIG_DIR", &p.config_dir);
        }
        None => {
            c.env_remove("CLAUDE_CONFIG_DIR");
        }
    }
    // Fully detached: Claude's own console chatter must not land in the user's terminal.
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    c
}

#[derive(Debug, PartialEq)]
pub enum Opened {
    /// It was open; its window is now in front.
    Focused,
    /// It was running without a window (closed to the tray); Claude was asked to show it.
    AskedToShow,
    /// It wasn't running; it is starting now.
    Started,
}

pub fn find(profile: Option<&Profile>) -> Option<procs::Instance> {
    match profile {
        Some(p) => procs::instance_for(&p.data_dir),
        None => procs::main_instance(),
    }
}

pub fn open(alias: &Path, profile: Option<&Profile>) -> Result<Opened> {
    if let Some(inst) = find(profile) {
        if let Some(h) = procs::main_window(inst.pid) {
            procs::bring_to_front(h);
            return Ok(Opened::Focused);
        }
        unsafe {
            let _ = AllowSetForegroundWindow(inst.pid);
        }
        // A second launch with the same folder makes Claude show its existing window.
        claude_command(alias, profile)
            .spawn()
            .context("asking Claude to show its window")?;
        return Ok(Opened::AskedToShow);
    }
    claude_command(alias, profile).spawn().context("starting Claude")?;
    Ok(Opened::Started)
}

/// Hand a `claude://` link to one account's window.
pub fn forward_link(alias: &Path, profile: &Profile, url: &str) -> Result<()> {
    let mut c = claude_command(alias, Some(profile));
    c.arg("--").arg(url);
    c.spawn().context("passing the sign-in link to the account's window")?;
    Ok(())
}
