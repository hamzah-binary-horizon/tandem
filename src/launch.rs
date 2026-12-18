//! Opening an account's window: start it, or bring the running one to the front.

use crate::apps::{App, Install};
use crate::config::Profile;
use crate::procs;
use anyhow::{Context, Result};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use windows::Win32::Foundation::{HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation};
use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

/// Apps outlive Tandem. If one inherited Tandem's console or pipe handles, whatever started
/// Tandem (a script reading its output, later the tray app) would wait until the app quits.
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

/// The app, started for an account (its own folder), or for its default window (`None`), which
/// always gets the app's own default folders.
pub fn command(app: &dyn App, install: &Install, profile: Option<&Profile>) -> Command {
    keep_our_handles_to_ourselves();
    let mut c = Command::new(&install.program);
    match profile {
        Some(p) => {
            c.arg(format!("--user-data-dir={}", p.data_dir.display()));
            for (k, v) in app.account_env(p) {
                c.env(k, v);
            }
        }
        None => {
            for k in app.default_env_cleared() {
                c.env_remove(k);
            }
        }
    }
    // Fully detached: the app's own console chatter must not land in the user's terminal.
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    c
}

#[derive(Debug, PartialEq)]
pub enum Opened {
    /// It was open; its window is now in front.
    Focused,
    /// It was running without a window (closed to the tray); the app was asked to show it.
    AskedToShow,
    /// It wasn't running; it is starting now.
    Started,
}

/// The running copy for an account, or for the app's default window (`None`).
pub fn find(app: &dyn App, profile: Option<&Profile>) -> Option<procs::Instance> {
    match profile {
        Some(p) => procs::instance_for(app, &p.data_dir),
        None => procs::default_instance(app),
    }
}

pub fn open(app: &dyn App, install: &Install, profile: Option<&Profile>) -> Result<Opened> {
    // While an account is open, watch for an update closing it.
    if profile.is_some() {
        crate::keeper::ensure();
    }
    if let Some(inst) = find(app, profile) {
        if let Some(h) = procs::main_window(inst.pid) {
            procs::bring_to_front(h);
            return Ok(Opened::Focused);
        }
        unsafe {
            let _ = AllowSetForegroundWindow(inst.pid);
        }
        // A second launch with the same folder makes the app show its existing window.
        command(app, install, profile)
            .spawn()
            .with_context(|| format!("asking {} to show its window", app.name()))?;
        return Ok(Opened::AskedToShow);
    }
    command(app, install, profile)
        .spawn()
        .with_context(|| format!("starting {}", app.name()))?;
    Ok(Opened::Started)
}

/// Hand a link (a sign-in, a connector's) to one account's window.
pub fn forward_link(app: &dyn App, install: &Install, profile: &Profile, url: &str) -> Result<()> {
    let mut c = command(app, install, Some(profile));
    c.arg("--").arg(url);
    c.spawn().context("passing the link to the account's window")?;
    Ok(())
}
