//! `tandem-open <account>`: what the shortcuts run. No console window; errors show as a message box.
#![windows_subsystem = "windows"]

use anyhow::{Result, anyhow};
use tandem::config::Config;
use tandem::{claude, launch, paths};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

fn run() -> Result<()> {
    let key = std::env::args().nth(1).ok_or_else(|| {
        anyhow!("This shortcut doesn't say which account to open.\n\nMake it again with: tandem shortcut <name>")
    })?;
    let install = claude::find()?;
    if key.eq_ignore_ascii_case("main") {
        launch::open(&install.alias, None)?;
        return Ok(());
    }
    let cfg = Config::load(&paths::config_file()?)?;
    let p = cfg
        .find(&key)
        .ok_or_else(|| anyhow!("Tandem has no account called {key}.\n\nSee your accounts with: tandem list"))?;
    launch::open(&install.alias, Some(p))?;
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(format!("{e:#}")),
                w!("Tandem"),
                MB_OK | MB_ICONWARNING,
            );
        }
    }
}
