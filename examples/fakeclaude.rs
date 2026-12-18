//! Stand-in for the short-lived Claude.exe Windows starts for a claude:// link: it just waits,
//! like the real hand-off process (about two seconds), so tests can catch it.
//! With `FAKE_CLAUDE_WINDOW=1` it also shows a small window, like the app itself.
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WINDOW_EX_STYLE, WS_POPUP, WS_VISIBLE};
use windows::core::w;

fn main() {
    if std::env::var_os("FAKE_CLAUDE_WINDOW").is_some() {
        // Titled and unowned, so it counts as a window; 1px, off screen, so nobody sees it.
        let made = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("Stand-in"),
                WS_POPUP | WS_VISIBLE,
                -10000,
                -10000,
                1,
                1,
                None,
                None,
                None,
                None,
            )
        };
        made.expect("a window");
    }
    let ms = std::env::var("FAKE_CLAUDE_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000);
    std::thread::sleep(std::time::Duration::from_millis(ms));
}
