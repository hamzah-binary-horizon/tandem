//! The desktop apps Tandem runs side by side, each behind one interface.
//!
//! Tandem's core (accounts, folders, shortcuts, taskbar buttons and pins, the sign-in link
//! catcher) works the same for every app. What differs is asked of the app: where it is, which
//! folder it uses by default, how to start it, which processes are its own, which of its links
//! are sign-ins, and (optionally) who is signed in.
//!
//! Most apps that need this are Chromium-based (Electron or WebView2), so the defaults below
//! are those of a Chromium app started with `--user-data-dir`. An app overrides what differs.

pub mod claude;
pub mod sample;

use crate::config::Profile;
use crate::identity::Identity;
use crate::signin::SignIn;
use anyhow::{Result, anyhow};
use std::path::{Path, PathBuf};

/// Where an app is installed.
#[derive(Debug, Clone)]
pub struct Install {
    /// What to start: an app execution alias or an .exe.
    pub program: PathBuf,
    pub version: Option<String>,
    /// A large square logo, drawn under each account's colour dot.
    pub logo: Option<PathBuf>,
}

pub trait App: Sync {
    /// Its short key, in settings files, commands and folder names: "claude".
    fn key(&self) -> &'static str;
    /// Its name, as people know it: "Claude".
    fn name(&self) -> &'static str;
    /// Its own colour (hex), for its default window when you haven't picked one.
    fn color(&self) -> &'static str;
    /// Where it's installed, or why it isn't.
    fn find(&self) -> Result<Install>;
    /// The folder its default window uses. Tandem only ever reads it.
    fn default_data_dir(&self) -> Result<PathBuf>;
    /// Folders that belong to it or its default window. No account folder may be, contain or
    /// sit inside one of these.
    fn protected_dirs(&self) -> Vec<PathBuf>;
    /// File names of its processes (its main process, and any Windows starts to hand it a link).
    fn exe_names(&self) -> Vec<String>;

    /// Is this process (by its command line) the app itself, and not something sharing its name?
    fn is_own_process(&self, args: &[String]) -> bool {
        let _ = args;
        true
    }
    /// Each account's second folder, beside `data`, if the app has one (Claude: Claude Code's
    /// settings).
    fn config_folder_name(&self) -> &'static str {
        "config"
    }
    /// Extra environment for an account's window.
    fn account_env(&self, p: &Profile) -> Vec<(&'static str, PathBuf)> {
        let _ = p;
        Vec::new()
    }
    /// Environment variables to clear when starting its default window.
    fn default_env_cleared(&self) -> &'static [&'static str] {
        &[]
    }
    /// The URL scheme of the links it is sent (Claude: "claude"), if any.
    fn link_scheme(&self) -> Option<&'static str> {
        None
    }
    /// Is this link a sign-in, which Tandem should hand to the account being signed in?
    fn is_sign_in_link(&self, url: &str) -> bool {
        let _ = url;
        false
    }
    /// What to tell people while they sign in, in order.
    fn sign_in_steps(&self) -> Vec<String> {
        vec![format!("In its {} window, sign in as you normally do", self.name())]
    }
    /// Who is signed in to an account, if the app keeps that where Tandem can read it.
    fn identity(&self, p: &Profile) -> Option<Identity> {
        let _ = p;
        None
    }
    /// Who is signed in to its default window.
    fn default_identity(&self) -> Option<Identity> {
        None
    }
    /// A log that says when an account signs in or out.
    fn log_file(&self, data_dir: &Path) -> Option<PathBuf> {
        let _ = data_dir;
        None
    }
    /// What a stretch of that log says about signing in (last word wins), and when.
    fn sign_in_from_log(&self, text: &str) -> (SignIn, Option<String>) {
        let _ = text;
        (SignIn::Unknown, None)
    }
    /// Does this stretch of that log say the app is closing so an update can be installed?
    fn closed_for_update(&self, text: &str) -> bool {
        let _ = text;
        false
    }
}

/// The app accounts belong to when their settings don't say (version 1 settings).
pub const DEFAULT: &str = "claude";

/// Every app this Tandem knows. The sample app only exists for tests (`TANDEM_SAMPLE_APP`).
pub fn all() -> Vec<&'static dyn App> {
    let mut v: Vec<&'static dyn App> = vec![&claude::CLAUDE];
    if sample::enabled() {
        v.push(&sample::SAMPLE);
    }
    v
}

pub fn get(key: &str) -> Result<&'static dyn App> {
    all()
        .into_iter()
        .find(|a| a.key().eq_ignore_ascii_case(key.trim()))
        .ok_or_else(|| {
            let known: Vec<_> = all().iter().map(|a| a.key()).collect();
            anyhow!(
                "Tandem doesn't know an app called {key}. It knows: {}",
                known.join(", ")
            )
        })
}

/// The app an account belongs to.
pub fn of(p: &Profile) -> Result<&'static dyn App> {
    get(&p.app)
}

/// Folders no account may use: every app's own, plus where Windows keeps installed apps.
pub fn protected_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = all().iter().flat_map(|a| a.protected_dirs()).collect();
    if let Some(lad) = std::env::var_os("LOCALAPPDATA") {
        v.push(PathBuf::from(lad).join(r"Microsoft\WindowsApps"));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        v.push(PathBuf::from(pf).join("WindowsApps"));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_is_always_there() {
        assert_eq!(get("claude").unwrap().name(), "Claude");
        assert_eq!(get(" CLAUDE ").unwrap().key(), "claude");
        assert!(get("nope").is_err());
        assert_eq!(all()[0].key(), DEFAULT);
    }
}
