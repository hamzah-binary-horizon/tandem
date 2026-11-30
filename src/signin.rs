//! Signing an extra account in with Google.
//!
//! The browser's "Open Claude" link reaches Windows, which starts a short-lived Claude.exe with
//! the link on its command line; that process hands the link to the MAIN window, which ignores
//! it. Tandem watches for that process, reads the link, and hands it to the right window too.

use crate::config::Profile;
use crate::launch;
use crate::procs;
use anyhow::Result;
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Only sign-in links are ever redirected; every other `claude://` link stays with the main window.
pub fn is_login_link(url: &str) -> bool {
    let l = url.to_ascii_lowercase();
    l == "claude://login" || l.starts_with("claude://login/") || l.starts_with("claude://login?")
}

/// A sign-in link from a launch Windows made. Tandem's own launches always carry
/// `--user-data-dir`, so they are never picked up.
pub fn link_from_launch(command_line: &str) -> Option<String> {
    let args = procs::split_command_line(command_line);
    if args
        .iter()
        .any(|a| a.starts_with("--user-data-dir") || a.starts_with("--type="))
    {
        return None;
    }
    procs::claude_link(&args).filter(|u| is_login_link(u))
}

pub struct Catcher {
    known: HashSet<u32>,
    names: Vec<String>,
}

impl Catcher {
    pub fn new() -> Catcher {
        Catcher::watching(&["claude.exe", "claude-desktop.exe"])
    }

    /// Watch processes with these file names (tests use a stand-in).
    pub fn watching(names: &[&str]) -> Catcher {
        Catcher {
            known: procs::snapshot().into_iter().map(|p| p.pid).collect(),
            names: names.iter().map(|n| n.to_ascii_lowercase()).collect(),
        }
    }

    /// Look at processes started since the last call; return a sign-in link if one appeared.
    /// Windows' hand-off process lives about two seconds, so calling this every ~20 ms is plenty.
    pub fn poll(&mut self) -> Option<String> {
        let procs = procs::snapshot();
        let live: HashSet<u32> = procs.iter().map(|p| p.pid).collect();
        let mut found = None;
        for p in procs {
            if !self.known.insert(p.pid) || !self.names.contains(&p.exe.to_ascii_lowercase()) {
                continue;
            }
            if let Some(url) = procs::command_line(p.pid).as_deref().and_then(link_from_launch) {
                found = Some(url);
            }
        }
        self.known.retain(|pid| live.contains(pid)); // process ids get reused
        found
    }
}

impl Default for Catcher {
    fn default() -> Self {
        Catcher::new()
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum SignIn {
    SignedIn,
    SignedOut,
    Unknown,
}

/// What Claude's own log says, last word wins. Returns the time of the deciding line too.
pub fn state_from_log(text: &str) -> (SignIn, Option<String>) {
    let mut state = (SignIn::Unknown, None);
    for line in text.lines() {
        let s = if line.contains("account active and logged in") || line.contains("left the sign in pages") {
            SignIn::SignedIn
        } else if line.contains("at the login page") {
            SignIn::SignedOut
        } else {
            continue;
        };
        let when = line
            .get(..19)
            .filter(|t| t.as_bytes().get(4) == Some(&b'-'))
            .map(str::to_string);
        state = (s, when);
    }
    state
}

pub fn log_file(data_dir: &Path) -> PathBuf {
    data_dir.join(r"logs\main.log")
}

/// The account's last known sign-in state, from the tail of its log.
pub fn sign_in_state(data_dir: &Path) -> (SignIn, Option<String>) {
    let Ok(mut f) = std::fs::File::open(log_file(data_dir)) else {
        return (SignIn::Unknown, None);
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(1 << 20)));
    let mut bytes = Vec::new();
    let _ = f.read_to_end(&mut bytes);
    state_from_log(&String::from_utf8_lossy(&bytes))
}

/// Reads only what a log gains after it was opened.
pub struct LogFollower {
    path: PathBuf,
    offset: u64,
}

impl LogFollower {
    pub fn new(path: PathBuf) -> LogFollower {
        let offset = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        LogFollower { path, offset }
    }

    pub fn read_new(&mut self) -> String {
        let Ok(mut f) = std::fs::File::open(&self.path) else {
            return String::new();
        };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len < self.offset {
            self.offset = 0; // the log was rotated
        }
        let mut bytes = Vec::new();
        if f.seek(SeekFrom::Start(self.offset)).is_ok() && f.read_to_end(&mut bytes).is_ok() {
            self.offset += bytes.len() as u64;
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Outcome {
    SignedIn,
    TimedOut,
    WindowClosed,
    /// Someone asked to stop waiting (another sign-in started, or the app is quitting).
    Stopped,
}

/// Progress while waiting, for whoever shows it.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Progress {
    /// A sign-in link arrived from the browser and went to the account's window.
    LinkPassedOn,
}

/// Wait for the account to sign in, passing any browser sign-in link to its window.
pub fn wait_for_sign_in(
    alias: &Path,
    profile: &Profile,
    timeout: Duration,
    stop: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Result<Outcome> {
    let mut catcher = Catcher::new();
    let mut log = LogFollower::new(log_file(&profile.data_dir));
    let start = Instant::now();
    let mut last_look = Instant::now();
    let mut seen_window = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(Outcome::Stopped);
        }
        if let Some(url) = catcher.poll() {
            launch::forward_link(alias, profile, &url)?;
            progress(Progress::LinkPassedOn);
        }
        if last_look.elapsed() >= Duration::from_millis(700) {
            last_look = Instant::now();
            if state_from_log(&log.read_new()).0 == SignIn::SignedIn {
                return Ok(Outcome::SignedIn);
            }
            match launch::find(Some(profile)) {
                Some(_) => seen_window = true,
                // Give a freshly started window time to appear before calling it closed.
                None if seen_window || start.elapsed() > Duration::from_secs(60) => return Ok(Outcome::WindowClosed),
                None => {}
            }
        }
        if start.elapsed() > timeout {
            return Ok(Outcome::TimedOut);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sign_in_links_are_taken() {
        assert!(is_login_link("claude://login/google-auth?code=abc&state=def"));
        assert!(is_login_link("CLAUDE://LOGIN/magic-link#x"));
        assert!(!is_login_link("claude://claude.ai/new?q=hello"));
        assert!(!is_login_link("claude://loginx/evil"));
    }

    #[test]
    fn takes_links_only_from_windows_own_launch() {
        let windows =
            r#""C:\Program Files\WindowsApps\Claude_6\app\Claude.exe" -- "claude://login/google-auth?code=1""#;
        assert_eq!(
            link_from_launch(windows).as_deref(),
            Some("claude://login/google-auth?code=1")
        );
        let ours = r#""C:\x\claude-desktop.exe" --user-data-dir=C:\p\data -- claude://login/google-auth?code=1"#;
        assert_eq!(link_from_launch(ours), None);
        let other = r#""C:\Program Files\WindowsApps\Claude_6\app\Claude.exe" -- "claude://claude.ai/new""#;
        assert_eq!(link_from_launch(other), None);
        assert_eq!(
            link_from_launch(r#""C:\Program Files\WindowsApps\Claude_6\app\Claude.exe""#),
            None
        );
    }

    #[test]
    fn reads_state_from_claude_log() {
        let signed_in = "2026-11-29 03:14:24 [info] [account] User is logged out, skipping account ID wait\n\
                         2026-11-29 03:14:24 [info] [signin] window 1 left the sign in pages\n\
                         2026-11-29 03:14:25 [info] claude.ai account active and logged in\n";
        assert_eq!(
            state_from_log(signed_in),
            (SignIn::SignedIn, Some("2026-11-29 03:14:25".into()))
        );
        let out = "2026-11-29 01:44:20 [info] [signin] window 1 at the login page (stepUp: no)\n";
        assert_eq!(state_from_log(out).0, SignIn::SignedOut);
        assert_eq!(state_from_log("nothing here").0, SignIn::Unknown);
        let back_out = format!("{signed_in}2026-11-30 09:00:00 [info] [signin] window 1 at the login page\n");
        assert_eq!(state_from_log(&back_out).0, SignIn::SignedOut);
    }

    #[test]
    fn follower_reads_only_new_text() {
        let dir = std::env::temp_dir().join(format!("tandem-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("main.log");
        std::fs::write(&f, "old line\n").unwrap();
        let mut follow = LogFollower::new(f.clone());
        assert_eq!(follow.read_new(), "");
        std::fs::write(&f, "old line\nnew line\n").unwrap();
        assert_eq!(follow.read_new(), "new line\n");
        std::fs::write(&f, "rotated\n").unwrap();
        assert_eq!(follow.read_new(), "rotated\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
