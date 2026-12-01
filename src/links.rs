//! An app's links (`claude://…`) open in the window you're using.
//!
//! When the browser finishes a sign-in or connects a connector, it opens a link for the app, and
//! Windows gives every such link to the app's DEFAULT window. Tandem can be the program Windows
//! opens these links with instead (you choose it once, in Windows' Default apps): then
//! `tandem-open --link <url>` gets each link and hands it to the window of that app you used
//! last, which is the one highest in Windows' window stack. Nothing needs to be running, nothing
//! races the app, and when you last used the default window, the link goes there as before.
//!
//! Tandem only offers itself (in the registry, for this Windows user); the app's own handling is
//! left as it is, and comes back by itself if Tandem is removed.

use crate::apps::{self, App};
use crate::config::Profile;
use crate::{accounts, launch, paths, procs};
use anyhow::{Context, Result, anyhow};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteKeyValueW, RegDeleteKeyW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::{BOOL, HSTRING, PCWSTR};

/// Tandem's name in Windows' Default apps.
pub const REGISTERED_NAME: &str = "Tandem";
const CAPABILITIES: &str = r"Software\Tandem\Capabilities";

/// Windows' Default apps page, on Tandem.
pub const SETTINGS_URI: &str = "ms-settings:defaultapps?registeredAppUser=Tandem";

/// Open Windows' Default apps on Tandem, where you choose it for apps' links (only you can).
/// It's a link for Windows to open, as if clicked; Explorer, given it, opens a folder instead.
pub fn open_settings() -> Result<()> {
    let r = unsafe {
        ShellExecuteW(
            None,
            &HSTRING::from("open"),
            &HSTRING::from(SETTINGS_URI),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // Anything above 32 means it opened.
    if r.0 as isize <= 32 {
        return Err(anyhow!("couldn't open Windows' Default apps (error {})", r.0 as isize));
    }
    Ok(())
}

/// The registry name for an app's links opened by Tandem: "Tandem.claude".
pub fn prog_id(app: &dyn App) -> String {
    format!("Tandem.{}", app.key())
}

/// The app whose links these are.
pub fn app_for(url: &str) -> Option<&'static dyn App> {
    let scheme = url.split_once("://")?.0;
    apps::all()
        .into_iter()
        .find(|a| a.link_scheme().is_some_and(|s| s.eq_ignore_ascii_case(scheme)))
}

// ------------------------------------------------------------------ which window

/// Which app a process is, and its folder (None: the app's default window), from its command
/// line. Helpers and things that only share an app's name are not windows you use.
pub fn window_of(apps: &[&'static dyn App], args: &[String]) -> Option<(&'static str, Option<PathBuf>)> {
    let exe = Path::new(args.first()?)
        .file_name()?
        .to_string_lossy()
        .to_ascii_lowercase();
    let app = apps
        .iter()
        .find(|a| a.exe_names().iter().any(|n| n.eq_ignore_ascii_case(&exe)))?;
    if !app.is_own_process(args) || procs::is_helper(args) {
        return None;
    }
    Some((app.key(), procs::user_data_dir(args)))
}

/// The processes of the windows on screen, front to back (Windows lists windows in that order).
fn processes_front_to_back() -> Vec<u32> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let v = &mut *(l.0 as *mut Vec<u32>);
            let owned = matches!(GetWindow(h, GW_OWNER), Ok(o) if !o.is_invalid());
            if IsWindowVisible(h).as_bool() && !owned && GetWindowTextLengthW(h) > 0 {
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                v.push(pid);
            }
            BOOL(1)
        }
    }
    let mut v: Vec<u32> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut Vec<u32> as isize));
    }
    let mut seen = HashSet::new();
    v.retain(|p| seen.insert(*p));
    v
}

/// The app's window you used last: Some(None) is its default window, Some(Some(folder)) another
/// copy of it; None if none of its windows is open.
pub fn last_used(app: &'static dyn App) -> Option<Option<PathBuf>> {
    processes_front_to_back().into_iter().find_map(|pid| {
        let args = procs::split_command_line(&procs::command_line(pid)?);
        window_of(&[app], &args).map(|(_, dir)| dir)
    })
}

/// The account a link should go to: the one whose window you used last. None: the default window.
pub fn target(app: &'static dyn App) -> Option<Profile> {
    let dir = last_used(app)??;
    let (cfg, _) = accounts::load().ok()?;
    cfg.profiles
        .into_iter()
        .find(|p| p.app == app.key() && paths::same_path(&p.data_dir, &dir))
}

/// Open a link in the window you used last. Returns where it went ("Default" or the account's
/// name). If that fails, the link still goes to the default window, as it would without Tandem.
pub fn open(url: &str) -> Result<String> {
    let app = app_for(url).ok_or_else(|| anyhow!("Tandem doesn't know which app opens this link"))?;
    let install = app.find()?;
    // Let the app's window come to the front (Windows gave that right to whoever opened the link).
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    if let Some(p) = target(app)
        && launch::forward_link(app, &install, &p, url).is_ok()
    {
        return Ok(p.name);
    }
    let mut c = launch::command(app, &install, None);
    c.arg("--").arg(url);
    c.spawn()
        .with_context(|| format!("passing the link to {}", app.name()))?;
    Ok("Default".into())
}

// ------------------------------------------------------------------ the registry

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn create(path: &str) -> Result<Key> {
    let mut k = HKEY::default();
    let r = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut k,
            None,
        )
    };
    if r != ERROR_SUCCESS {
        return Err(anyhow!("couldn't write HKCU\\{path} ({r:?})"));
    }
    Ok(Key(k))
}

fn set(key: &Key, name: Option<&str>, value: &str) -> Result<()> {
    let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
    let name = name.map(HSTRING::from);
    let r = unsafe {
        RegSetValueExW(
            key.0,
            name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr())),
            None,
            REG_SZ,
            Some(bytes),
        )
    };
    if r != ERROR_SUCCESS {
        return Err(anyhow!("couldn't write a registry value ({r:?})"));
    }
    Ok(())
}

fn write(path: &str, values: &[(Option<&str>, &str)]) -> Result<()> {
    let k = create(path)?;
    for (n, v) in values {
        set(&k, *n, v)?;
    }
    Ok(())
}

/// A text value (`name` "" is the key's default value).
fn read(path: &str, name: &str) -> Option<String> {
    let path = HSTRING::from(path);
    let name = (!name.is_empty()).then(|| HSTRING::from(name));
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &path,
            name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr())),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

fn ok_or_absent(r: WIN32_ERROR, what: &str) -> Result<()> {
    if r == ERROR_SUCCESS || r == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(anyhow!("couldn't remove {what} ({r:?})"))
    }
}

/// Offer Tandem to Windows for every app's links, opened by `opener` (tandem-open). Safe to run
/// again: it keeps the path current after an update. It doesn't make Tandem the one Windows uses;
/// only you can choose that, in Default apps.
pub fn register(opener: &Path, icon: &Path) -> Result<()> {
    let command = format!("\"{}\" --link \"%1\"", opener.display());
    let icon = format!("\"{}\",0", icon.display());
    let description = "Opens links in the window you're using";
    write(
        CAPABILITIES,
        &[
            (Some("ApplicationName"), REGISTERED_NAME),
            (Some("ApplicationDescription"), description),
        ],
    )?;
    for app in apps::all() {
        let Some(scheme) = app.link_scheme() else { continue };
        let id = prog_id(app);
        let class = format!(r"Software\Classes\{id}");
        write(
            &class,
            &[(None, &format!("{} link", app.name())), (Some("URL Protocol"), "")],
        )?;
        write(
            &format!(r"{class}\Application"),
            &[
                (Some("ApplicationName"), REGISTERED_NAME),
                (Some("ApplicationDescription"), description),
                (Some("ApplicationIcon"), &icon),
            ],
        )?;
        write(&format!(r"{class}\DefaultIcon"), &[(None, &icon)])?;
        write(&format!(r"{class}\shell\open\command"), &[(None, &command)])?;
        write(&format!(r"{CAPABILITIES}\URLAssociations"), &[(Some(scheme), &id)])?;
    }
    write(
        r"Software\RegisteredApplications",
        &[(Some(REGISTERED_NAME), CAPABILITIES)],
    )?;
    Ok(())
}

/// Take back the offer (the uninstaller does the same, see `tray/installer-hooks.nsh`; a new app
/// with links needs its class added there too). Windows then opens the links with the app.
pub fn unregister() -> Result<()> {
    unsafe {
        ok_or_absent(
            RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(r"Software\RegisteredApplications"),
                &HSTRING::from(REGISTERED_NAME),
            ),
            "Tandem from Default apps",
        )?;
        ok_or_absent(
            RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(CAPABILITIES)),
            "Tandem's capabilities",
        )?;
        // Its parent too, if that was all that was in it (this fails if anything else is).
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(r"Software\Tandem"));
        for app in apps::all() {
            let class = format!(r"Software\Classes\{}", prog_id(app));
            ok_or_absent(
                RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(class)),
                "Tandem's link type",
            )?;
        }
    }
    Ok(())
}

/// Does Windows open this app's links with Tandem (you chose it in Default apps)?
pub fn is_handler(app: &dyn App) -> bool {
    let Some(scheme) = app.link_scheme() else {
        return false;
    };
    // Tests say for themselves ("on" or "off"), whatever this PC has chosen.
    if let Some(v) = std::env::var_os("TANDEM_LINKS_HANDLER") {
        return v == "on";
    }
    let id = prog_id(app);
    let base = format!(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\{scheme}");
    // Newer Windows 11 keeps the choice in UserChoiceLatest, as the "ProgId" value of a subkey
    // that is itself named ProgId (the value on UserChoiceLatest is empty); older ones in UserChoice.
    [
        r"UserChoiceLatest\ProgId",
        "UserChoiceLatest",
        "UserChoice",
    ]
    .iter()
    .find_map(|k| read(&format!(r"{base}\{k}"), "ProgId").filter(|p| !p.is_empty()))
    .is_some_and(|p| p.eq_ignore_ascii_case(&id))
}

/// The program Tandem is offered with for this app's links, if it is.
pub fn registered_opener(app: &dyn App) -> Option<PathBuf> {
    read(&format!(r"Software\Classes\{}\shell\open\command", prog_id(app)), "")
        .and_then(|c| c.split('"').nth(1).map(PathBuf::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::claude::CLAUDE;
    use crate::procs::split_command_line;

    #[test]
    fn knows_which_window_is_which() {
        let apps: Vec<&'static dyn App> = vec![&CLAUDE];
        let account = split_command_line(
            r#""C:\Users\h\AppData\Local\Microsoft\WindowsApps\claude-desktop.exe" --user-data-dir=C:\t\work\data"#,
        );
        assert_eq!(
            window_of(&apps, &account),
            Some(("claude", Some(PathBuf::from(r"C:\t\work\data"))))
        );
        let default = split_command_line(r#""C:\Program Files\WindowsApps\Claude_6\app\Claude.exe""#);
        assert_eq!(window_of(&apps, &default), Some(("claude", None)));
        let helper = split_command_line(r#""C:\Program Files\WindowsApps\Claude_6\app\Claude.exe" --type=renderer"#);
        assert_eq!(window_of(&apps, &helper), None);
        let code = split_command_line(r#"C:\Users\h\.local\bin\claude.exe --print"#);
        assert_eq!(window_of(&apps, &code), None, "Claude Code isn't a window");
        let browser = split_command_line(r#""C:\Program Files\Google\Chrome\Application\chrome.exe""#);
        assert_eq!(window_of(&apps, &browser), None);
    }

    #[test]
    fn knows_whose_links_they_are() {
        assert_eq!(app_for("claude://claude.ai/new").map(|a| a.key()), Some("claude"));
        assert_eq!(app_for("CLAUDE://login/x").map(|a| a.key()), Some("claude"));
        assert!(app_for("https://claude.ai").is_none());
        assert!(app_for("nonsense").is_none());
        assert_eq!(prog_id(&CLAUDE), "Tandem.claude");
    }
}
