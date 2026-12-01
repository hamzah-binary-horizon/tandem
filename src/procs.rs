//! Finding apps' processes, reading their command lines, and their windows.

use crate::apps::App;
use crate::paths;
use std::path::PathBuf;
use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, UNICODE_STRING};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::{KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_MENU, keybd_event};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SW_RESTORE, SetForegroundWindow, ShowWindow,
};
use windows::core::BOOL;

pub struct Proc {
    pub pid: u32,
    pub exe: String,
}

/// Every process on the machine, cheaply (no command lines).
pub fn snapshot() -> Vec<Proc> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                out.push(Proc {
                    pid: e.th32ProcessID,
                    exe: String::from_utf16_lossy(&e.szExeFile[..len]),
                });
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// The full command line of a process run by this user, or None if it is gone or protected.
pub fn command_line(pid: u32) -> Option<String> {
    const PROCESS_COMMAND_LINE_INFORMATION: i32 = 60;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        // u64s keep the buffer aligned for the UNICODE_STRING header at its start.
        let mut buf = vec![0u64; 1024];
        let mut ret = 0u32;
        let query = |buf: &mut Vec<u64>, ret: &mut u32| {
            NtQueryInformationProcess(
                h,
                PROCESSINFOCLASS(PROCESS_COMMAND_LINE_INFORMATION),
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                ret,
            )
        };
        let mut status = query(&mut buf, &mut ret);
        if status.0 == STATUS_INFO_LENGTH_MISMATCH && ret as usize > buf.len() * 8 {
            buf = vec![0u64; (ret as usize).div_ceil(8)];
            status = query(&mut buf, &mut ret);
        }
        let _ = CloseHandle(h);
        if status.is_err() {
            return None;
        }
        let us = &*(buf.as_ptr() as *const UNICODE_STRING);
        if us.Buffer.is_null() {
            return Some(String::new());
        }
        let text = std::slice::from_raw_parts(us.Buffer.0, (us.Length / 2) as usize);
        Some(String::from_utf16_lossy(text))
    }
}

/// Split a command line the way Windows programs do (quotes, and backslashes before quotes).
pub fn split_command_line(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let (mut args, mut i, n) = (Vec::new(), 0, chars.len());
    loop {
        while i < n && (chars[i] == ' ' || chars[i] == '\t') {
            i += 1;
        }
        if i >= n {
            break;
        }
        let (mut cur, mut quoted) = (String::new(), false);
        while i < n {
            let c = chars[i];
            if c == '\\' {
                let mut slashes = 0;
                while i < n && chars[i] == '\\' {
                    slashes += 1;
                    i += 1;
                }
                if i < n && chars[i] == '"' {
                    cur.extend(std::iter::repeat_n('\\', slashes / 2));
                    if slashes % 2 == 1 {
                        cur.push('"');
                        i += 1;
                    }
                } else {
                    cur.extend(std::iter::repeat_n('\\', slashes));
                }
                continue;
            }
            if c == '"' {
                if quoted && i + 1 < n && chars[i + 1] == '"' {
                    cur.push('"');
                    i += 2;
                } else {
                    quoted = !quoted;
                    i += 1;
                }
                continue;
            }
            if !quoted && (c == ' ' || c == '\t') {
                break;
            }
            cur.push(c);
            i += 1;
        }
        args.push(cur);
    }
    args
}

pub fn user_data_dir(args: &[String]) -> Option<PathBuf> {
    args.iter()
        .find_map(|a| a.strip_prefix("--user-data-dir="))
        .map(PathBuf::from)
}

pub fn is_helper(args: &[String]) -> bool {
    args.iter().any(|a| a.starts_with("--type="))
}

/// A link with this scheme among the arguments (`claude://…`), as Windows passes links to apps.
pub fn link_in(args: &[String], scheme: Option<&str>) -> Option<String> {
    let prefix = format!("{}://", scheme?).to_ascii_lowercase();
    args.iter()
        .find(|a| a.to_ascii_lowercase().starts_with(&prefix))
        .cloned()
}

/// One running copy of an app (its main process, not helpers).
#[derive(Debug, Clone)]
pub struct Instance {
    pub pid: u32,
    /// None for the app's default window (its default folder).
    pub user_data_dir: Option<PathBuf>,
}

/// Every running copy of an app.
pub fn instances(app: &dyn App) -> Vec<Instance> {
    let names = app.exe_names();
    let found: Vec<(Instance, bool)> = snapshot()
        .into_iter()
        .filter(|p| names.iter().any(|n| n.eq_ignore_ascii_case(&p.exe)))
        .filter_map(|p| {
            let args = split_command_line(&command_line(p.pid)?);
            if !app.is_own_process(&args) || is_helper(&args) {
                return None; // something else of that name, or a helper process
            }
            let from_link = link_in(&args, app.link_scheme()).is_some();
            Some((
                Instance {
                    pid: p.pid,
                    user_data_dir: user_data_dir(&args),
                },
                from_link,
            ))
        })
        .collect();
    // A process started by a link is a hand-off to a copy that is already running that folder,
    // unless nothing else runs it: then Windows started the app with that link and it *is* the
    // window (its command line keeps the link for as long as it lives).
    let same_dir = |a: &Instance, b: &Instance| match (&a.user_data_dir, &b.user_data_dir) {
        (None, None) => true,
        (Some(x), Some(y)) => paths::same_path(x, y),
        _ => false,
    };
    let mut out: Vec<Instance> = Vec::new();
    for (inst, from_link) in &found {
        let owned_elsewhere = *from_link && found.iter().any(|(o, l)| !*l && same_dir(o, inst));
        if !owned_elsewhere && !out.iter().any(|o| same_dir(o, inst)) {
            out.push(inst.clone());
        }
    }
    out
}

/// The copy of an app running on this folder.
pub fn instance_for(app: &dyn App, dir: &std::path::Path) -> Option<Instance> {
    instances(app)
        .into_iter()
        .find(|i| i.user_data_dir.as_deref().is_some_and(|d| paths::same_path(d, dir)))
}

/// The app's default window's copy.
pub fn default_instance(app: &dyn App) -> Option<Instance> {
    instances(app).into_iter().find(|i| i.user_data_dir.is_none())
}

/// A process's visible, titled, top-level windows: the ones that get a taskbar button.
pub fn windows_of(pid: u32) -> Vec<HWND> {
    struct Search {
        pid: u32,
        found: Vec<HWND>,
    }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let s = &mut *(l.0 as *mut Search);
            let mut wpid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut wpid));
            let owned = matches!(GetWindow(h, GW_OWNER), Ok(o) if !o.is_invalid());
            if wpid == s.pid && IsWindowVisible(h).as_bool() && !owned && GetWindowTextLengthW(h) > 0 {
                s.found.push(h);
            }
            BOOL(1)
        }
    }
    let mut s = Search { pid, found: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut s as *mut Search as isize));
    }
    s.found
}

/// The process's main window (the first of `windows_of`).
pub fn main_window(pid: u32) -> Option<HWND> {
    windows_of(pid).into_iter().next()
}

pub fn bring_to_front(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        if SetForegroundWindow(h).as_bool() {
            return;
        }
        // Windows lets a process that just sent input move another window to the front.
        keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        let _ = SetForegroundWindow(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn splits_like_windows() {
        assert_eq!(
            split_command_line(
                r#""C:\Program Files\WindowsApps\Claude_6\app\Claude.exe" -- "claude://login/google-auth?code=x""#
            ),
            s(&[
                r"C:\Program Files\WindowsApps\Claude_6\app\Claude.exe",
                "--",
                "claude://login/google-auth?code=x"
            ])
        );
        assert_eq!(
            split_command_line(r#""C:\a\claude-desktop.exe"  --user-data-dir="C:\Users\h\.tandem-spike0\data""#),
            s(&[
                r"C:\a\claude-desktop.exe",
                r"--user-data-dir=C:\Users\h\.tandem-spike0\data"
            ])
        );
        assert_eq!(
            split_command_line(r#"a "b \"c\" d" e\\f"#),
            s(&["a", r#"b "c" d"#, r"e\\f"])
        );
        assert_eq!(split_command_line("  "), Vec::<String>::new());
    }

    #[test]
    fn reads_chromium_arguments() {
        let a = split_command_line(
            r#""C:\Users\h\AppData\Local\Microsoft\WindowsApps\claude-desktop.exe" --user-data-dir=C:\x\data"#,
        );
        assert!(!is_helper(&a));
        assert_eq!(user_data_dir(&a), Some(PathBuf::from(r"C:\x\data")));
        let helper = split_command_line(r#""C:\Program Files\WindowsApps\C\app\Claude.exe" --type=renderer"#);
        assert!(is_helper(&helper));
        let link = s(&["x.exe", "--", "Claude://login/a"]);
        assert_eq!(link_in(&link, Some("claude")).as_deref(), Some("Claude://login/a"));
        assert_eq!(link_in(&link, Some("slack")), None);
        assert_eq!(link_in(&link, None), None);
    }

    #[test]
    fn this_process_has_a_command_line() {
        let me = command_line(std::process::id()).expect("own command line");
        assert!(me.to_lowercase().contains(".exe"));
        assert!(snapshot().iter().any(|p| p.pid == std::process::id()));
    }
}
