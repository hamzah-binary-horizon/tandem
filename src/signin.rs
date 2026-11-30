//! Signing an extra account in.
//!
//! Signing in with Google ends in the browser opening a link for the app (`claude://login/…`).
//! Windows starts a short-lived copy of the app with the link on its command line; that copy
//! hands the link to the app's DEFAULT window, which ignores it. Tandem watches for that
//! process, reads the link, and hands it to the right window too.

use crate::apps::{App, Install};
use crate::config::Profile;
use crate::launch;
use crate::procs;
use anyhow::Result;
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A sign-in link from a launch Windows made. Tandem's own launches always carry
/// `--user-data-dir`, so they are never picked up.
pub fn link_from_launch(app: &dyn App, command_line: &str) -> Option<String> {
    let args = procs::split_command_line(command_line);
    if args
        .iter()
        .any(|a| a.starts_with("--user-data-dir") || a.starts_with("--type="))
    {
        return None;
    }
    procs::link_in(&args, app.link_scheme()).filter(|u| app.is_sign_in_link(u))
}

pub struct Catcher {
    app: &'static dyn App,
    known: HashSet<u32>,
    names: Vec<String>,
}

impl Catcher {
    pub fn new(app: &'static dyn App) -> Catcher {
        Catcher {
            app,
            known: procs::snapshot().into_iter().map(|p| p.pid).collect(),
            names: app.exe_names().iter().map(|n| n.to_ascii_lowercase()).collect(),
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
            if let Some(url) = procs::command_line(p.pid)
                .as_deref()
                .and_then(|c| link_from_launch(self.app, c))
            {
                found = Some(url);
            }
        }
        self.known.retain(|pid| live.contains(pid)); // process ids get reused
        found
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum SignIn {
    SignedIn,
    SignedOut,
    Unknown,
}

/// The account's last known sign-in state, from the tail of the app's log, if it keeps one.
pub fn sign_in_state(app: &dyn App, data_dir: &Path) -> (SignIn, Option<String>) {
    let Some(Ok(mut f)) = app.log_file(data_dir).map(std::fs::File::open) else {
        return (SignIn::Unknown, None);
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(1 << 20)));
    let mut bytes = Vec::new();
    let _ = f.read_to_end(&mut bytes);
    app.sign_in_from_log(&String::from_utf8_lossy(&bytes))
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

/// Wait for the account to sign in, passing any browser sign-in link to its window. Signed in
/// is what the app's log says, or (for an app without one) the app recording who signed in.
pub fn wait_for_sign_in(
    app: &'static dyn App,
    install: &Install,
    profile: &Profile,
    timeout: Duration,
    stop: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Result<Outcome> {
    let mut catcher = app.link_scheme().map(|_| Catcher::new(app));
    let mut log = app.log_file(&profile.data_dir).map(LogFollower::new);
    let start = Instant::now();
    let mut last_look = Instant::now();
    let mut seen_window = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(Outcome::Stopped);
        }
        if let Some(url) = catcher.as_mut().and_then(Catcher::poll) {
            launch::forward_link(app, install, profile, &url)?;
            progress(Progress::LinkPassedOn);
        }
        if last_look.elapsed() >= Duration::from_millis(700) {
            last_look = Instant::now();
            let signed_in = match log.as_mut() {
                Some(l) => app.sign_in_from_log(&l.read_new()).0 == SignIn::SignedIn,
                None => app.identity(profile).is_some(),
            };
            if signed_in {
                return Ok(Outcome::SignedIn);
            }
            match launch::find(app, Some(profile)) {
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
    use crate::apps::claude::CLAUDE;

    #[test]
    fn takes_links_only_from_windows_own_launch() {
        let windows =
            r#""C:\Program Files\WindowsApps\Claude_6\app\Claude.exe" -- "claude://login/google-auth?code=1""#;
        assert_eq!(
            link_from_launch(&CLAUDE, windows).as_deref(),
            Some("claude://login/google-auth?code=1")
        );
        let ours = r#""C:\x\claude-desktop.exe" --user-data-dir=C:\p\data -- claude://login/google-auth?code=1"#;
        assert_eq!(link_from_launch(&CLAUDE, ours), None);
        let other = r#""C:\Program Files\WindowsApps\Claude_6\app\Claude.exe" -- "claude://claude.ai/new""#;
        assert_eq!(link_from_launch(&CLAUDE, other), None);
        assert_eq!(
            link_from_launch(&CLAUDE, r#""C:\Program Files\WindowsApps\Claude_6\app\Claude.exe""#),
            None
        );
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
