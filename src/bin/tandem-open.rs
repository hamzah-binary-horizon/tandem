//! `tandem-open <account>`: what the shortcuts run. No console window; errors show as a message box.
//!
//! `tandem-open --pin <account>`: asks Windows to pin the account to the taskbar (the tray app runs
//! this). Its exit code says how it went: see `taskbar::PinOutcome`.
#![windows_subsystem = "windows"]

use anyhow::{Result, anyhow};
use std::time::Duration;
use tandem::config::{Config, Profile};
use tandem::taskbar::{self, PinOutcome};
use tandem::{accounts, claude, launch, paths};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

fn account(key: &str) -> Result<Profile> {
    if accounts::is_main(key) {
        return accounts::main_profile();
    }
    let cfg = Config::load(&paths::config_file()?)?;
    cfg.find(key)
        .cloned()
        .ok_or_else(|| anyhow!("Tandem has no account called {key}.\n\nSee your accounts with: tandem list"))
}

fn run() -> Result<()> {
    let key = std::env::args().nth(1).ok_or_else(|| {
        anyhow!("This shortcut doesn't say which account to open.\n\nMake it again with: tandem shortcut <name>")
    })?;
    let install = claude::find()?;
    let p = account(&key)?;
    launch::open(&install.alias, (p.id != accounts::MAIN).then_some(&p))?;
    // Its own taskbar button (and the lit-up pin), as soon as its window shows.
    accounts::tag_when_open(&p, Duration::from_secs(30));
    Ok(())
}

fn pin(key: &str) -> Result<PinOutcome> {
    let p = account(key)?;
    // Become the account's app before anything is shown: Windows pins "this app".
    taskbar::request::become_app(&taskbar::app_id(&p.id))?;
    taskbar::request::pin_current_app()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--pin") {
        let code = match args.get(1).map(|k| pin(k)) {
            Some(Ok(outcome)) => outcome as i32,
            Some(Err(e)) => {
                println!("{e:#}");
                1
            }
            None => 2,
        };
        std::process::exit(code);
    }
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
