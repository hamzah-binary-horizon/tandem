//! `claude.exe` in Tandem's `bin` folder, first on PATH: runs the real Claude Code for the Claude
//! window you used last. See `tandem::shim`.

use anyhow::Result;
use std::process::Command;
use tandem::shim;
use windows::Win32::System::Console::SetConsoleCtrlHandler;

fn main() {
    match run() {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("Tandem's claude: {e:#}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<i32> {
    let me = std::env::current_exe()?;
    let own_dir = me.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
    let real = shim::find_real(
        &std::env::var_os("PATH").unwrap_or_default(),
        &own_dir,
        home.as_deref(),
        |f| shim::same_contents(f, &me),
    )
    .ok_or_else(shim::not_found)?;
    let mut c = Command::new(&real);
    c.args(std::env::args_os().skip(1));
    if let Some(d) = shim::config_dir() {
        c.env("CLAUDE_CONFIG_DIR", d);
    }
    // Ctrl+C reaches the real claude too (same console). Wait for it to finish, not end first.
    unsafe {
        let _ = SetConsoleCtrlHandler(None, true);
    }
    let status = c.status()?;
    Ok(status.code().unwrap_or(1))
}
