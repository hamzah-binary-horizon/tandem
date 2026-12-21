//! A `claude` command that follows the Claude window you used last.
//!
//! Apps set Claude Code up by running `claude mcp add …` and `claude mcp login …`. Claude Code
//! keeps what those write (the server, and its sign-in token) in the folder named by
//! `CLAUDE_CONFIG_DIR`, or in the default account's folder when it isn't set. With several
//! accounts, everything then lands in the default account.
//!
//! So Tandem puts a small `claude.exe` (this shim, built as `tandem-claude.exe`) in
//! `%LOCALAPPDATA%\Tandem\bin`, first on this Windows user's PATH. It sets `CLAUDE_CONFIG_DIR` to
//! the Claude Code folder of the Claude window you used last, then runs the real `claude` with
//! the same arguments, and ends with its exit code.
//!
//! - `CLAUDE_CONFIG_DIR` already set (say, in a Code tab of an account Tandem opened): kept.
//! - The default window used last, or no Claude window open: nothing set, as without Tandem.
//! - `tandem claude-shim --off`, or uninstalling Tandem, takes the folder off PATH.

use crate::{apps, links, paths};
use anyhow::{Context, Result, anyhow, bail};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use windows::core::w;

/// The shim's name in Tandem's `bin` folder: the name apps run.
pub const EXE: &str = "claude.exe";
/// The shim as Tandem installs it, next to Tandem's other programs.
pub const SOURCE: &str = "tandem-claude.exe";

/// `%LOCALAPPDATA%\Tandem\bin`, the folder Tandem puts first on PATH.
pub fn dir() -> Result<PathBuf> {
    Ok(paths::tandem_home()?.join("bin"))
}

/// The folder to give the real `claude` as `CLAUDE_CONFIG_DIR`. None: leave the environment as
/// it is (already set, the default window used last, or no Claude window open).
pub fn config_dir() -> Option<PathBuf> {
    if std::env::var_os("CLAUDE_CONFIG_DIR").is_some_and(|v| !v.is_empty()) {
        return None;
    }
    links::target(apps::get("claude").ok()?).map(|p| p.config_dir)
}

/// The real Claude Code: the first `claude.exe` or `claude.cmd` on PATH (then in
/// `%USERPROFILE%\.local\bin`, where its own installer puts it), leaving out the folder `skip`
/// (the shim's own) and any file for which `is_shim` says yes (another copy of the shim).
pub fn find_real(
    path_var: &OsStr,
    skip: &Path,
    user_profile: Option<&Path>,
    is_shim: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::split_paths(path_var).collect();
    if let Some(h) = user_profile {
        dirs.push(h.join(".local").join("bin"));
    }
    dirs.into_iter()
        .filter(|d| d.is_absolute() && !paths::same_path(d, skip))
        .flat_map(|d| ["claude.exe", "claude.cmd"].map(|n| d.join(n)))
        .find(|f| f.is_file() && !is_shim(f))
}

/// True when two files hold the same bytes.
pub fn same_contents(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) if x.len() == y.len() => {
            matches!((std::fs::read(a), std::fs::read(b)), (Ok(p), Ok(q)) if p == q)
        }
        _ => false,
    }
}

fn same_entry(entry: &str, dir: &str) -> bool {
    let clean = |s: &str| {
        let s = s.trim().trim_matches('"').replace('/', "\\");
        s.trim_end_matches('\\').to_lowercase()
    };
    !entry.trim().is_empty() && clean(entry) == clean(dir)
}

/// A PATH value with `dir` first. Every other entry stays exactly as it was. None: it is already
/// first, so there is nothing to write.
pub fn path_with_first(path: &str, dir: &str) -> Option<String> {
    if path.split(';').next().is_some_and(|e| same_entry(e, dir)) {
        return None;
    }
    let rest: Vec<&str> = path.split(';').filter(|e| !same_entry(e, dir)).collect();
    if rest.iter().all(|e| e.is_empty()) {
        return Some(dir.to_string());
    }
    Some(std::iter::once(dir).chain(rest).collect::<Vec<_>>().join(";"))
}

/// A PATH value without `dir`. None: it isn't there.
pub fn path_without(path: &str, dir: &str) -> Option<String> {
    if !path.split(';').any(|e| same_entry(e, dir)) {
        return None;
    }
    Some(
        path.split(';')
            .filter(|e| !same_entry(e, dir))
            .collect::<Vec<_>>()
            .join(";"),
    )
}

/// This user's PATH as stored (`%VARS%` not expanded), and its type. Missing: empty.
fn read_user_path() -> Result<(String, REG_VALUE_TYPE)> {
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let mut ty = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Environment"),
            w!("Path"),
            flags,
            Some(&mut ty),
            None,
            Some(&mut size),
        )
    };
    if r == ERROR_FILE_NOT_FOUND {
        return Ok((String::new(), REG_EXPAND_SZ));
    }
    if r != ERROR_SUCCESS {
        bail!("couldn't read HKCU\\Environment\\Path ({r:?})");
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Environment"),
            w!("Path"),
            flags,
            Some(&mut ty),
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if r != ERROR_SUCCESS {
        bail!("couldn't read HKCU\\Environment\\Path ({r:?})");
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Ok((String::from_utf16_lossy(&buf[..len]), ty))
}

fn write_user_path(value: &str, ty: REG_VALUE_TYPE) -> Result<()> {
    let ty = if ty == REG_SZ { REG_SZ } else { REG_EXPAND_SZ };
    let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let r = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w!("Environment"),
            w!("Path"),
            ty.0,
            Some(wide.as_ptr().cast()),
            (wide.len() * 2) as u32,
        )
    };
    if r != ERROR_SUCCESS {
        bail!("couldn't write HKCU\\Environment\\Path ({r:?})");
    }
    // Tell Windows (and so Explorer, which starts new apps) that the environment changed.
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("Environment").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            5000,
            None,
        );
    }
    Ok(())
}

/// Copy the shim into Tandem's `bin` folder (when it changed) and put that folder first on this
/// user's PATH. Tandem's tray app runs this at every start, so updates reach the copy.
pub fn install() -> Result<()> {
    if std::env::var_os("TANDEM_HOME").is_some() {
        return Ok(());
    }
    let source = std::env::current_exe()?.with_file_name(SOURCE);
    if !source.is_file() {
        bail!("{} isn't next to Tandem", SOURCE);
    }
    let d = dir()?;
    std::fs::create_dir_all(&d).with_context(|| format!("making {}", d.display()))?;
    let target = d.join(EXE);
    if !same_contents(&source, &target) {
        // A running copy can't be replaced, but it can be renamed: move it aside first.
        let new = d.join("claude.exe.new");
        let old = d.join("claude.exe.old");
        let _ = std::fs::remove_file(&old);
        std::fs::copy(&source, &new).with_context(|| format!("copying {}", source.display()))?;
        if target.exists() {
            std::fs::rename(&target, &old).with_context(|| format!("moving {} aside", target.display()))?;
        }
        std::fs::rename(&new, &target).with_context(|| format!("putting {} in place", target.display()))?;
        let _ = std::fs::remove_file(&old);
    }
    let (path, ty) = read_user_path()?;
    if let Some(v) = path_with_first(&path, &d.to_string_lossy()) {
        write_user_path(&v, ty)?;
    }
    Ok(())
}

/// Take Tandem's `bin` folder off this user's PATH, and remove the shim.
pub fn uninstall() -> Result<()> {
    let d = dir()?;
    let (path, ty) = read_user_path()?;
    if let Some(v) = path_without(&path, &d.to_string_lossy()) {
        write_user_path(&v, ty)?;
    }
    for n in [EXE, "claude.exe.new", "claude.exe.old"] {
        let _ = std::fs::remove_file(d.join(n));
    }
    let _ = std::fs::remove_dir(&d);
    Ok(())
}

/// Whether the shim is in place and first on this user's PATH.
pub fn status() -> Result<String> {
    let d = dir()?;
    let (path, _) = read_user_path()?;
    let first = path
        .split(';')
        .next()
        .is_some_and(|e| same_entry(e, &d.to_string_lossy()));
    let there = d.join(EXE).is_file();
    Ok(match (there, first) {
        (true, true) => format!("on: {} is first on your PATH", d.join(EXE).display()),
        (true, false) => format!("installed, but {} isn't first on your PATH", d.display()),
        (false, _) => "off".to_string(),
    })
}

/// For `tandem doctor`: is the shim first on this user's PATH? None when the shim isn't installed
/// (it is off, or Tandem is in test mode), so there is nothing to check.
pub fn path_check() -> Option<(bool, String)> {
    let d = dir().ok()?;
    if !d.join(EXE).is_file() {
        return None;
    }
    let (path, _) = read_user_path().ok()?;
    let first = path
        .split(';')
        .next()
        .is_some_and(|e| same_entry(e, &d.to_string_lossy()));
    Some(if first {
        (
            true,
            "The claude command follows the Claude window you used last".to_string(),
        )
    } else {
        (
            false,
            format!(
                "The claude shim is installed, but {} isn't first on your PATH (start Tandem again, or run `tandem claude-shim`)",
                d.display()
            ),
        )
    })
}

/// A line in `shim.log` (in Tandem's folder), for what went wrong while setting the shim up.
pub fn note(line: &str) {
    use std::io::Write;
    if let Ok(home) = paths::tandem_home()
        && let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join("shim.log"))
    {
        let _ = writeln!(f, "{line}");
    }
}

/// For the shim's own messages.
pub fn not_found() -> anyhow::Error {
    anyhow!("Claude Code (claude.exe) isn't on your PATH. Install it, then try again.")
}

#[cfg(test)]
mod tests {
    use super::*;

    const D: &str = r"C:\Users\a\AppData\Local\Tandem\bin";

    #[test]
    fn puts_the_folder_first_and_keeps_the_rest() {
        assert_eq!(
            path_with_first(r"C:\x;%USERPROFILE%\y", D).unwrap(),
            format!(r"{D};C:\x;%USERPROFILE%\y")
        );
        assert_eq!(path_with_first("", D).unwrap(), D);
        // Moved to the front, not added twice.
        assert_eq!(
            path_with_first(&format!(r"C:\x;{D}\;C:\z"), D).unwrap(),
            format!(r"{D};C:\x;C:\z")
        );
        // Already first: nothing to write, whatever the case or trailing slash.
        assert_eq!(path_with_first(&format!(r"{};C:\x", D.to_uppercase()), D), None);
        assert_eq!(path_with_first(&format!(r"{D}\;C:\x"), D), None);
    }

    #[test]
    fn takes_the_folder_out() {
        assert_eq!(path_without(&format!(r"{D};C:\x;;C:\y"), D).unwrap(), r"C:\x;;C:\y");
        assert_eq!(path_without(&format!(r"C:\x;{D}"), D).unwrap(), r"C:\x");
        assert_eq!(path_without(r"C:\x;C:\y", D), None);
    }

    #[test]
    fn finds_the_real_claude_and_skips_its_own_folder() {
        let root = std::env::temp_dir().join(format!("tandem-shim-test-{}", std::process::id()));
        let own = root.join("bin");
        let npm = root.join("npm");
        let real = root.join("real");
        let shim_copy = root.join("copy");
        for d in [&own, &npm, &real, &shim_copy] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(own.join("claude.exe"), b"shim").unwrap();
        std::fs::write(shim_copy.join("claude.exe"), b"shim").unwrap();
        std::fs::write(npm.join("claude.cmd"), b"npm").unwrap();
        std::fs::write(real.join("claude.exe"), b"real").unwrap();
        let is_shim = |f: &Path| same_contents(f, &own.join("claude.exe"));
        let path = std::env::join_paths([&own, &shim_copy, &real, &npm]).unwrap();
        assert_eq!(find_real(&path, &own, None, is_shim), Some(real.join("claude.exe")));
        let path = std::env::join_paths([&own, &npm, &real]).unwrap();
        assert_eq!(find_real(&path, &own, None, is_shim), Some(npm.join("claude.cmd")));
        // Only its own folder on PATH: falls back to %USERPROFILE%\.local\bin.
        let home = root.join("home");
        std::fs::create_dir_all(home.join(".local").join("bin")).unwrap();
        std::fs::write(home.join(".local").join("bin").join("claude.exe"), b"native").unwrap();
        let path = std::env::join_paths([&own]).unwrap();
        assert_eq!(
            find_real(&path, &own, Some(&home), is_shim),
            Some(home.join(".local").join("bin").join("claude.exe"))
        );
        assert_eq!(find_real(&path, &own, None, is_shim), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_a_config_dir_already_set() {
        // SAFETY: tests in this module don't read the environment concurrently.
        unsafe { std::env::set_var("CLAUDE_CONFIG_DIR", r"C:\somewhere") };
        assert_eq!(config_dir(), None);
        unsafe { std::env::remove_var("CLAUDE_CONFIG_DIR") };
    }

    #[test]
    fn the_message_names_claude_code() {
        assert!(not_found().to_string().contains("claude.exe"));
    }
}
