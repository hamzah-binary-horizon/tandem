//! Where things live, and the folders Tandem must never touch.

use anyhow::{Result, anyhow, bail};
use std::path::{Path, PathBuf};

fn env_dir(var: &str) -> Result<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("{var} is not set"))
}

pub fn local_app_data() -> Result<PathBuf> {
    env_dir("LOCALAPPDATA")
}

/// Tandem's own folder: `%LOCALAPPDATA%\Tandem`, or `TANDEM_HOME` when set (used by tests).
pub fn tandem_home() -> Result<PathBuf> {
    match env_dir("TANDEM_HOME") {
        Ok(p) => Ok(p),
        Err(_) => Ok(local_app_data()?.join("Tandem")),
    }
}

pub fn config_file() -> Result<PathBuf> {
    Ok(tandem_home()?.join("tandem.toml"))
}

/// Accounts' folders: `profiles\<app>\<account>`. (Accounts from before Tandem knew more than
/// one app sit directly in `profiles`, and move into their app's folder while closed.)
pub fn profiles_root() -> Result<PathBuf> {
    Ok(tandem_home()?.join("profiles"))
}

pub fn app_profiles(app_key: &str) -> Result<PathBuf> {
    Ok(profiles_root()?.join(app_key))
}

pub fn icons_dir() -> Result<PathBuf> {
    Ok(tandem_home()?.join("icons"))
}

/// Folders that belong to an app's default window or to an app itself (see `apps`). A profile
/// folder may not be one of these, sit inside one, or contain one.
pub fn protected_dirs() -> Vec<PathBuf> {
    crate::apps::protected_dirs()
}

/// Folders too broad to hand to an app as a profile (they hold far more than one profile).
pub fn too_broad_dirs() -> Result<Vec<PathBuf>> {
    let mut v = vec![local_app_data()?, tandem_home()?, profiles_root()?];
    for app in crate::apps::all() {
        v.push(app_profiles(app.key())?);
    }
    for var in [
        "USERPROFILE",
        "APPDATA",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "SystemRoot",
    ] {
        if let Ok(p) = env_dir(var) {
            v.push(p);
        }
    }
    Ok(v)
}

/// A comparable form of a path: absolute, backslashes, no `\\?\`, no trailing slash, lowercase.
pub fn norm(p: &Path) -> String {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut s = abs.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s.to_lowercase()
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    norm(a) == norm(b)
}

/// True when `child` is `parent` or anywhere below it.
pub fn is_same_or_inside(child: &Path, parent: &Path) -> bool {
    let c = norm(child);
    let p = norm(parent);
    c == p || c.starts_with(&format!("{}\\", p.trim_end_matches('\\')))
}

/// Refuse folders that would touch a default window, an app's install, or far too much.
pub fn check_profile_dir_against(dir: &Path, protected: &[PathBuf], too_broad: &[PathBuf]) -> Result<()> {
    if !dir.is_absolute() {
        bail!("{} is not a full path", dir.display());
    }
    if dir.parent().is_none() || norm(dir).len() <= 3 {
        bail!("{} is a whole drive", dir.display());
    }
    for b in too_broad {
        if same_path(dir, b) {
            bail!("{} is too broad to use as an account folder", dir.display());
        }
    }
    for p in protected {
        if is_same_or_inside(dir, p) {
            bail!(
                "{} belongs to an app's default window or to the app itself",
                dir.display()
            );
        }
        if is_same_or_inside(p, dir) {
            bail!(
                "{} contains {}, which belongs to an app's default window",
                dir.display(),
                p.display()
            );
        }
    }
    Ok(())
}

pub fn check_profile_dir(dir: &Path) -> Result<()> {
    check_profile_dir_against(dir, &protected_dirs(), &too_broad_dirs()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn norm_ignores_case_slashes_and_trailing_separators() {
        assert_eq!(norm(&p(r"C:\Users\A\Data\")), norm(&p("c:/users/a/data")));
        assert_eq!(norm(&p(r"\\?\C:\X")), r"c:\x");
    }

    #[test]
    fn inside_checks_whole_components() {
        assert!(is_same_or_inside(&p(r"C:\a\b\c"), &p(r"C:\a\b")));
        assert!(is_same_or_inside(&p(r"C:\a\b"), &p(r"c:\A\B\")));
        assert!(!is_same_or_inside(&p(r"C:\a\bc"), &p(r"C:\a\b")));
        assert!(!is_same_or_inside(&p(r"C:\a"), &p(r"C:\a\b")));
    }

    #[test]
    fn refuses_main_account_and_claude_folders() {
        let protected = vec![p(r"C:\U\h\AppData\Local\Claude-Data"), p(r"C:\U\h\.claude")];
        let broad = vec![p(r"C:\U\h")];
        let ok = |s: &str| check_profile_dir_against(&p(s), &protected, &broad).is_ok();
        assert!(ok(r"C:\U\h\AppData\Local\Tandem\profiles\claude\work\data"));
        assert!(ok(r"C:\U\h\.tandem-spike0\data"));
        assert!(!ok(r"C:\U\h\AppData\Local\Claude-Data\claude_pzs8sxrjxfjjc"));
        assert!(!ok(r"C:\U\h\AppData\Local\claude-data"));
        assert!(!ok(r"C:\U\h\.claude"));
        assert!(!ok(r"C:\U\h\AppData\Local"), "contains a protected folder");
        assert!(!ok(r"C:\U\h"), "too broad");
        assert!(!ok(r"C:\"), "a drive");
        assert!(!ok(r"relative\dir"));
    }

    #[test]
    fn every_app_protects_its_own_folders() {
        let all = protected_dirs();
        assert!(all.iter().any(|d| d.ends_with("Claude-Data")));
        assert!(all.iter().any(|d| d.ends_with("WindowsApps")));
    }
}
