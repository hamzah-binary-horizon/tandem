//! `tandem-open <account>`: what the shortcuts run. No console window; errors show as a message box.
//! `<account>` is an account's id, "main" (Claude's default window) or "<app>:main".
//!
//! `tandem-open --link <url>`: what Windows runs for an app's links (`claude://…`) once you choose
//! Tandem for them in Default apps. The link goes to the window of that app you used last.
//!
//! `tandem-open --pin <account>`: asks Windows to pin the account to the taskbar (the tray app runs
//! this). Its exit code says how it went: see `taskbar::PinOutcome`.
//!
//! `tandem-open --keep`: started by Tandem itself while accounts are open. Opens again the
//! windows an app's update closes (see `keeper`).
#![windows_subsystem = "windows"]

use anyhow::{Result, anyhow};
use std::time::Duration;
use tandem::config::Profile;
use tandem::taskbar::{self, PinOutcome};
use tandem::{accounts, apps, keeper, launch, links};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

fn account(key: &str) -> Result<Profile> {
    accounts::find_any(key)
        .map_err(|e| anyhow!("Tandem has no account called {key} ({e:#}).\n\nSee your accounts with: tandem list"))
}

fn run() -> Result<()> {
    let key = std::env::args().nth(1).ok_or_else(|| {
        anyhow!("This shortcut doesn't say which account to open.\n\nMake it again with: tandem shortcut <name>")
    })?;
    let p = account(&key)?;
    let app = apps::of(&p)?;
    let install = app.find()?;
    launch::open(app, &install, (p.id != accounts::MAIN).then_some(&p))?;
    // Its own taskbar button (and the lit-up pin), as soon as its window shows.
    accounts::tag_when_open(&p, Duration::from_secs(30));
    Ok(())
}

fn pin(key: &str) -> Result<PinOutcome> {
    let p = account(key)?;
    let app = apps::of(&p)?;
    // Become the account's app before anything is shown: Windows pins "this app".
    taskbar::request::become_app(&taskbar::app_id(app.name(), &p.id))?;
    taskbar::request::pin_current_app()
}

fn complain(e: &anyhow::Error) {
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(format!("{e:#}")),
            w!("Tandem"),
            MB_OK | MB_ICONWARNING,
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--keep") {
        keeper::run();
        return;
    }
    if args.first().map(String::as_str) == Some("--link") {
        if let Some(url) = args.get(1)
            && let Err(e) = links::open(url)
        {
            complain(&e);
        }
        return;
    }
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
        complain(&e);
    }
}
