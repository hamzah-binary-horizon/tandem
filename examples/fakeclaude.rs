//! Stand-in for the short-lived Claude.exe Windows starts for a claude:// link: it just waits,
//! like the real hand-off process (about two seconds), so tests can catch it.
fn main() {
    let ms = std::env::var("FAKE_CLAUDE_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000);
    std::thread::sleep(std::time::Duration::from_millis(ms));
}
