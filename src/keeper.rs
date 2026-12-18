//! Reopening windows an app's own update closed.
//!
//! An app's updater closes every one of its windows, then starts only the plain app again, so
//! added accounts stay closed. While any account is open, a small hidden `tandem-open --keep`
//! watches, and opens again the windows that were closed for an update. It goes by what the app's
//! log says, so a window you close (or quit) yourself stays closed. It ends on its own once no
//! account is open.

use crate::apps::{self, App};
use crate::config::Profile;
use crate::signin::LogFollower;
use crate::{accounts, launch, paths, procs};
use std::collections::HashMap;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

/// How close to its end a window must have been seen, and its app have said it was closing for
/// an update.
const RECENT: Duration = Duration::from_secs(60);
/// After the new version appears, let the app settle (it starts itself again) before reopening.
const SETTLE: Duration = Duration::from_secs(15);
/// No new version by then (the update failed, say): reopen anyway.
const GIVE_UP_WAITING: Duration = Duration::from_secs(180);
const EVERY: Duration = Duration::from_secs(2);
/// End once nothing has needed watching for this long.
const IDLE: Duration = Duration::from_secs(30);

/// What one look at an account found.
pub struct Seen<'a> {
    pub key: &'a str,
    pub running: bool,
    /// It has a window (not only sitting in the app's tray).
    pub window: bool,
    /// Its app's log has just said it is closing for an update.
    pub ending: bool,
    /// The app's installed version.
    pub version: Option<&'a str>,
}

#[derive(Default)]
struct State {
    running: bool,
    version: Option<String>,
    window_at: Option<Instant>,
    ending_at: Option<Instant>,
    closed: Option<Closed>,
}

/// Closed for an update, and waiting to be opened again.
struct Closed {
    at: Instant,
    version: Option<String>,
    reopen_at: Option<Instant>,
}

/// Decides which windows to open again, from one look after another.
#[derive(Default)]
pub struct Keeper {
    states: HashMap<String, State>,
}

impl Keeper {
    /// Takes in one look at an account. True: open its window again now.
    pub fn see(&mut self, now: Instant, seen: Seen) -> bool {
        let s = self.states.entry(seen.key.to_string()).or_default();
        let recent = |t: Option<Instant>| t.is_some_and(|t| now.duration_since(t) <= RECENT);
        if seen.ending {
            s.ending_at = Some(now);
        }
        if seen.running {
            s.running = true;
            // Back again: what the log said before is about the window that closed.
            if s.closed.take().is_some() {
                s.ending_at = None;
            }
            if seen.window {
                s.window_at = Some(now);
            }
            // The version it is running: not the one that is replacing it.
            if !recent(s.ending_at) {
                s.version = seen.version.map(str::to_string);
            }
            return false;
        }
        if std::mem::take(&mut s.running) && recent(s.ending_at) && recent(s.window_at) {
            s.closed = Some(Closed {
                at: now,
                version: s.version.clone(),
                reopen_at: None,
            });
        }
        let Some(c) = &mut s.closed else { return false };
        // (While the package is being swapped there can be no version at all.)
        if c.reopen_at.is_none() && seen.version.is_some() && seen.version != c.version.as_deref() {
            c.reopen_at = Some(now + SETTLE);
        }
        let due = c.reopen_at.is_some_and(|t| now >= t) || now.duration_since(c.at) >= GIVE_UP_WAITING;
        if due {
            s.closed = None;
        }
        due
    }

    /// Is this account's window waiting to be opened again?
    pub fn waiting(&self, key: &str) -> bool {
        self.states.get(key).is_some_and(|s| s.closed.is_some())
    }
}

/// The `Keeper`, fed from the running processes and the apps' logs.
#[derive(Default)]
pub struct Watch {
    keeper: Keeper,
    logs: HashMap<String, LogFollower>,
}

/// One look around: what to open again, and whether there is still something to watch.
pub struct Look {
    pub reopen: Vec<Profile>,
    pub busy: bool,
}

impl Watch {
    pub fn look(&mut self, now: Instant, version: impl Fn(&dyn App) -> Option<String>) -> Look {
        let mut out = Look {
            reopen: Vec::new(),
            busy: false,
        };
        // Settings being written this instant: look again next time.
        let Ok(all) = accounts::everything() else {
            out.busy = true;
            return out;
        };
        for app in apps::all() {
            let running = procs::instances(app);
            let installed = version(app);
            for p in all.iter().filter(|p| p.app == app.key()) {
                let main = p.id == accounts::MAIN;
                let inst = running.iter().find(|i| match &i.user_data_dir {
                    None => main,
                    Some(d) => !main && paths::same_path(d, &p.data_dir),
                });
                let key = accounts::key_of(p);
                if inst.is_some() && !self.logs.contains_key(&key) {
                    let dir = if main {
                        app.default_data_dir().ok()
                    } else {
                        Some(p.data_dir.clone())
                    };
                    if let Some(file) = dir.and_then(|d| app.log_file(&d)) {
                        self.logs.insert(key.clone(), LogFollower::new(file));
                    }
                }
                let ending = self
                    .logs
                    .get_mut(&key)
                    .is_some_and(|l| app.closed_for_update(&l.read_new()));
                let seen = Seen {
                    key: &key,
                    running: inst.is_some(),
                    window: inst.is_some_and(|i| procs::main_window(i.pid).is_some()),
                    ending,
                    version: installed.as_deref(),
                };
                if self.keeper.see(now, seen) {
                    out.reopen.push(p.clone());
                }
                // A default window alone doesn't keep the watch going.
                out.busy |= (!main && inst.is_some()) || self.keeper.waiting(&key);
            }
        }
        out
    }
}

fn note(line: &str) {
    let Ok(home) = paths::tandem_home() else { return };
    let t = unsafe { GetLocalTime() };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.join("keeper.log"))
    {
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {line}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        );
    }
}

fn reopen(p: &Profile) {
    let done = apps::of(p).and_then(|app| {
        let install = app.find()?;
        let profile = (p.id != accounts::MAIN).then_some(p);
        // Already back (the app or you opened it): leave it where it is.
        if launch::find(app, profile).is_none() {
            launch::open(app, &install, profile)?;
        }
        Ok(())
    });
    match done {
        Ok(()) => note(&format!("opened {} again after an update closed it", p.name)),
        Err(e) => note(&format!("couldn't open {} again: {e:#}", p.name)),
    }
    let p = p.clone();
    std::thread::spawn(move || accounts::tag_when_open(&p, Duration::from_secs(60)));
}

/// `tandem-open --keep`: watch until no account is open. One watcher per Tandem.
pub fn run() {
    let Ok(home) = paths::tandem_home() else { return };
    let id: String = home
        .to_string_lossy()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    // Held until this process ends.
    let held = unsafe { CreateMutexW(None, false, &HSTRING::from(format!(r"Local\Tandem.Keeper.{id}"))) };
    if held.is_err() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }
    let mut watch = Watch::default();
    let mut busy_at = Instant::now();
    loop {
        let now = Instant::now();
        let look = watch.look(now, |a| a.find().ok().and_then(|i| i.version));
        for p in &look.reopen {
            reopen(p);
        }
        if look.busy || !look.reopen.is_empty() {
            busy_at = now;
        } else if now.duration_since(busy_at) >= IDLE {
            return;
        }
        std::thread::sleep(EVERY);
    }
}

/// Make sure the watcher is running (it ends at once if one already is). Best effort.
pub fn ensure() {
    // Test copies start their own, when a test wants one.
    if std::env::var_os("TANDEM_TEST_INSTANCE").is_some() {
        return;
    }
    let Ok(exe) = accounts::opener_exe() else { return };
    let mut c = Command::new(&exe);
    c.arg("--keep")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = exe.parent() {
        c.current_dir(dir);
    }
    // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    c.creation_flags(0x0000_0008 | 0x0000_0200);
    let _ = c.spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds, running, window, ending, version → was it opened again at that look?
    fn play(looks: &[(u64, bool, bool, bool, Option<&str>)]) -> Vec<u64> {
        let (mut k, start) = (Keeper::default(), Instant::now());
        looks
            .iter()
            .filter(|(t, running, window, ending, version)| {
                k.see(
                    start + Duration::from_secs(*t),
                    Seen {
                        key: "a",
                        running: *running,
                        window: *window,
                        ending: *ending,
                        version: *version,
                    },
                )
            })
            .map(|l| l.0)
            .collect()
    }

    const V1: Option<&str> = Some("1");
    const V2: Option<&str> = Some("2");

    #[test]
    fn reopens_once_the_new_version_has_settled() {
        let opened = play(&[
            (0, true, true, false, V1),
            (2, true, false, true, V1), // quitting: its window goes first
            (4, false, false, false, V1),
            (6, false, false, false, None),
            (36, false, false, false, V2),
            (44, false, false, false, V2),
            (52, false, false, false, V2),
            (54, false, false, false, V2),
        ]);
        assert_eq!(opened, [52]);
    }

    #[test]
    fn a_window_you_close_stays_closed() {
        let opened = play(&[
            (0, true, true, false, V1),
            (2, false, false, false, V1),
            (4, false, false, false, V2),
            (600, false, false, false, V2),
        ]);
        assert!(opened.is_empty());
    }

    #[test]
    fn leaves_one_that_was_only_in_the_tray() {
        let opened = play(&[
            (0, true, true, false, V1),
            (100, true, false, false, V1),
            (200, true, false, true, V1),
            (202, false, false, false, V1),
            (900, false, false, false, V2),
        ]);
        assert!(opened.is_empty());
    }

    #[test]
    fn reopens_even_if_no_new_version_turns_up() {
        let opened = play(&[
            (0, true, true, false, V1),
            (2, false, false, true, V1),
            (100, false, false, false, V1),
            (182, false, false, false, V1),
            (400, false, false, false, V1),
        ]);
        assert_eq!(opened, [182]);
    }

    #[test]
    fn leaves_it_if_it_is_back_already() {
        let opened = play(&[
            (0, true, true, false, V1),
            (2, false, false, true, V1),
            (8, true, true, false, V2),
            (10, false, false, false, V2), // closed by you
            (300, false, false, false, V2),
        ]);
        assert!(opened.is_empty());
    }
}
