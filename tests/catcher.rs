//! The sign-in link catcher, against a stand-in process named Claude.exe.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tandem::apps::claude::CLAUDE;
use tandem::signin::Catcher;

/// The catcher sees every process on the machine, so these tests must not overlap.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// Copy the `fakeclaude` example to a temp folder as `Claude.exe`.
fn fake_claude(tag: &str) -> PathBuf {
    let test_exe = std::env::current_exe().unwrap();
    let example = test_exe
        .ancestors()
        .map(|a| a.join("examples").join("fakeclaude.exe"))
        .find(|p| p.exists())
        .expect("build the fakeclaude example first: cargo build --example fakeclaude");
    let dir = std::env::temp_dir().join(format!("tandem-fake-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("Claude.exe");
    std::fs::copy(&example, &exe).unwrap();
    exe
}

fn watch(c: &mut Catcher, for_ms: u64, early: Option<Instant>) -> (Option<String>, Option<Duration>) {
    let end = Instant::now() + Duration::from_millis(for_ms);
    while Instant::now() < end {
        if let Some(u) = c.poll() {
            return (Some(u), early.map(|t| t.elapsed()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    (None, None)
}

#[test]
fn catches_a_windows_style_launch_with_a_sign_in_link() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let exe = fake_claude("yes");
    let mut catcher = Catcher::new(&CLAUDE);
    let started = Instant::now();
    let mut child = Command::new(&exe)
        .args(["--", "claude://login/google-auth?code=TEST&state=TEST"])
        .spawn()
        .unwrap();
    let (url, took) = watch(&mut catcher, 5000, Some(started));
    let _ = child.wait();
    assert_eq!(url.as_deref(), Some("claude://login/google-auth?code=TEST&state=TEST"));
    println!("caught after {:?}", took.unwrap());
    assert!(took.unwrap() < Duration::from_millis(1500), "too slow: {took:?}");
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}

#[test]
fn ignores_tandem_launches_and_other_links() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let exe = fake_claude("no");
    let mut catcher = Catcher::new(&CLAUDE);
    // Tandem's own forwarding launch carries --user-data-dir: never caught.
    let mut a = Command::new(&exe)
        .env("FAKE_CLAUDE_MS", "800")
        .args([
            r"--user-data-dir=C:\x\data",
            "--",
            "claude://login/google-auth?code=TEST",
        ])
        .spawn()
        .unwrap();
    // A non-sign-in link stays with the main window.
    let mut b = Command::new(&exe)
        .env("FAKE_CLAUDE_MS", "800")
        .args(["--", "claude://claude.ai/new?q=hi"])
        .spawn()
        .unwrap();
    let (url, _) = watch(&mut catcher, 1500, None);
    let _ = (a.wait(), b.wait());
    assert_eq!(url, None);
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}
