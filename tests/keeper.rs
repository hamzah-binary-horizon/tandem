//! A window closed for an update comes back, against stand-in processes and a real log file.

use std::path::Path;
use std::time::{Duration, Instant};
use tandem::accounts;
use tandem::apps::{self, App};
use tandem::keeper::Watch;
use tandem::{launch, procs};

fn running(data: &Path) -> Option<procs::Instance> {
    procs::instance_for(apps::get("claude").unwrap(), data)
}

fn wait_until(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < end, "timed out waiting until {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn kill(pid: u32) {
    let done = std::process::Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .output()
        .unwrap();
    assert!(done.status.success());
}

#[test]
fn a_window_closed_for_an_update_comes_back() {
    let tmp = std::env::temp_dir().join(format!("tandem-keeper-test-{}", std::process::id()));
    // Claude Desktop is told apart by running from a WindowsApps folder.
    let bin = tmp.join("WindowsApps");
    std::fs::create_dir_all(&bin).unwrap();
    let test_exe = std::env::current_exe().unwrap();
    let example = test_exe
        .ancestors()
        .map(|a| a.join("examples").join("fakeclaude.exe"))
        .find(|p| p.exists())
        .expect("build the fakeclaude example first: cargo build --example fakeclaude");
    let exe = bin.join("Claude.exe");
    std::fs::copy(example, &exe).unwrap();
    // This file runs in its own process, so these are safe here.
    unsafe {
        std::env::set_var("TANDEM_HOME", tmp.join("home"));
        std::env::set_var("TANDEM_CLAUDE_ALIAS", &exe);
        std::env::set_var("TANDEM_TEST_INSTANCE", "1");
        std::env::set_var("FAKE_CLAUDE_WINDOW", "1");
        std::env::set_var("FAKE_CLAUDE_MS", "60000");
    }
    let claude = apps::get("claude").unwrap();
    let p = accounts::create("claude", Some("Keeper Test"), None).unwrap();
    let log = claude.log_file(&p.data_dir).unwrap();
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::fs::write(&log, "an earlier beforeQuitForUpdate handler fired\n").unwrap();
    let install = claude.find().unwrap();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let version = |v: &'static str| move |_: &dyn App| Some(v.to_string());
    let open = |data: &Path| running(data).is_some_and(|i| procs::main_window(i.pid).is_some());
    let mut watch = Watch::default();

    // Closed by you: it stays closed.
    launch::open(claude, &install, Some(&p)).unwrap();
    wait_until("it opens", || open(&p.data_dir));
    assert!(watch.look(at(0), version("1")).busy);
    kill(running(&p.data_dir).unwrap().pid);
    wait_until("it closes", || running(&p.data_dir).is_none());
    let look = watch.look(at(2), version("2"));
    assert!(look.reopen.is_empty() && !look.busy);

    // Closed for an update: back once the new version has settled.
    launch::open(claude, &install, Some(&p)).unwrap();
    wait_until("it opens", || open(&p.data_dir));
    watch.look(at(10), version("1"));
    let mut text = std::fs::read_to_string(&log).unwrap();
    text.push_str("2026-12-17 17:08:04 [info] beforeQuitForUpdate handler fired, going down for update\n");
    std::fs::write(&log, text).unwrap();
    kill(running(&p.data_dir).unwrap().pid);
    wait_until("it closes", || running(&p.data_dir).is_none());
    assert!(watch.look(at(12), version("1")).busy, "waiting for the update");
    assert!(watch.look(at(20), version("2")).reopen.is_empty(), "not settled");
    let look = watch.look(at(40), version("2"));
    assert_eq!(look.reopen.iter().map(|p| &p.id).collect::<Vec<_>>(), [&p.id]);

    launch::open(claude, &install, Some(&look.reopen[0])).unwrap();
    wait_until("it is back", || open(&p.data_dir));
    kill(running(&p.data_dir).unwrap().pid);
    wait_until("it closes", || running(&p.data_dir).is_none());
    let _ = std::fs::remove_dir_all(&tmp);
}
