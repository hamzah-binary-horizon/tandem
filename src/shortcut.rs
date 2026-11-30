//! Desktop and Start menu shortcuts.

use crate::taskbar;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile,
};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_RoamingAppData, IShellLinkW, KF_FLAG_DEFAULT, SHCNE_UPDATEITEM,
    SHCNF_PATHW, SHChangeNotify, SHGetKnownFolderPath, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface};

fn known_folder(id: &GUID) -> Result<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let s = p.to_string();
        CoTaskMemFree(Some(p.0 as *const _));
        Ok(PathBuf::from(s?))
    }
}

/// With a throwaway Tandem home (`TANDEM_HOME`, for tests), shortcuts go inside it too, so tests
/// never touch the real Desktop, Start menu or taskbar.
fn test_dir(name: &str) -> Option<PathBuf> {
    let home = std::env::var_os("TANDEM_HOME").filter(|h| !h.is_empty())?;
    let d = PathBuf::from(home).join("shell").join(name);
    let _ = std::fs::create_dir_all(&d);
    Some(d)
}

pub fn desktop_dir() -> Result<PathBuf> {
    match test_dir("Desktop") {
        Some(d) => Ok(d),
        None => known_folder(&FOLDERID_Desktop),
    }
}

pub fn start_menu_dir() -> Result<PathBuf> {
    match test_dir("Start") {
        Some(d) => Ok(d),
        None => known_folder(&FOLDERID_Programs),
    }
}

/// What an account's shortcut and pin are called: `Claude (Work)`.
pub fn title(app_name: &str, display_name: &str) -> String {
    format!("{app_name} ({})", display_name.trim())
}

/// The shortcut's file name for an account, e.g. `Claude (Work).lnk`.
pub fn file_name(app_name: &str, display_name: &str) -> String {
    let clean: String = title(app_name, display_name)
        .chars()
        .map(|c| {
            if r#"\/:*?"<>|"#.contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    format!("{clean}.lnk")
}

/// Where the taskbar keeps its pinned shortcuts.
pub fn pinned_dir() -> Result<PathBuf> {
    match test_dir(r"User Pinned\TaskBar") {
        Some(d) => Ok(d),
        None => Ok(known_folder(&FOLDERID_RoamingAppData)?
            .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")),
    }
}

pub struct Link<'a> {
    pub target: &'a Path,
    pub args: &'a str,
    pub icon: Option<&'a Path>,
    pub description: &'a str,
    pub workdir: &'a Path,
    /// The taskbar identity it opens (see `taskbar::app_id`), so a pin of it groups with its windows.
    pub app_id: Option<&'a str>,
}

pub fn save(lnk: &Path, link: &Link) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        sl.SetPath(&HSTRING::from(link.target))?;
        sl.SetArguments(&HSTRING::from(link.args))?;
        if let Some(icon) = link.icon {
            sl.SetIconLocation(&HSTRING::from(icon), 0)?;
        }
        sl.SetDescription(&HSTRING::from(link.description))?;
        sl.SetWorkingDirectory(&HSTRING::from(link.workdir))?;
        if let Some(id) = link.app_id {
            let ps: IPropertyStore = sl.cast()?;
            taskbar::set_prop(&ps, &PKEY_AppUserModel_ID, Some(id))?;
            ps.Commit()?;
        }
        let pf: IPersistFile = sl.cast()?;
        pf.Save(&HSTRING::from(lnk), true)
            .with_context(|| format!("saving {}", lnk.display()))?;
    }
    Ok(())
}

fn load(lnk: &Path) -> Result<IShellLinkW> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let pf: IPersistFile = sl.cast()?;
        pf.Load(&HSTRING::from(lnk), windows::Win32::System::Com::STGM(0))?;
        Ok(sl)
    }
}

/// The taskbar identity a shortcut opens, if it names one.
pub fn app_id(lnk: &Path) -> Option<String> {
    let ps: IPropertyStore = load(lnk).ok()?.cast().ok()?;
    taskbar::get_prop(&ps, &PKEY_AppUserModel_ID)
}

/// Change a shortcut's icon in place (a pinned shortcut must keep its file).
pub fn set_icon(lnk: &Path, icon: &Path) -> Result<()> {
    let sl = load(lnk)?;
    unsafe {
        sl.SetIconLocation(&HSTRING::from(icon), 0)?;
        let pf: IPersistFile = sl.cast()?;
        pf.Save(&HSTRING::from(lnk), true)?;
        let path = HSTRING::from(lnk);
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(path.as_ptr() as *const _), None);
    }
    Ok(())
}

/// Read a shortcut's target and arguments back (used to check a shortcut is Tandem's).
pub fn read(lnk: &Path) -> Result<(String, String)> {
    unsafe {
        let sl = load(lnk)?;
        let mut target = [0u16; 1024];
        sl.GetPath(&mut target, std::ptr::null_mut(), 0)?;
        let mut args = [0u16; 1024];
        sl.GetArguments(&mut args)?;
        let s = |b: &[u16]| String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]);
        Ok((s(&target), s(&args)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_file_names() {
        assert_eq!(file_name("Claude", "Work"), "Claude (Work).lnk");
        assert_eq!(file_name("Claude", "A/B: C?"), "Claude (A-B- C-).lnk");
        assert_eq!(file_name("Sample", " Home "), "Sample (Home).lnk");
    }

    #[test]
    fn saves_and_reads_back_a_shortcut() {
        let dir = std::env::temp_dir().join(format!("tandem-lnk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lnk = dir.join("t.lnk");
        let target = PathBuf::from(std::env::var("SystemRoot").unwrap()).join(r"System32\notepad.exe");
        save(
            &lnk,
            &Link {
                target: &target,
                args: "work",
                icon: None,
                description: "test",
                workdir: &dir,
                app_id: Some("Tandem.Claude.work"),
            },
        )
        .unwrap();
        let (t, a) = read(&lnk).unwrap();
        assert!(t.to_lowercase().ends_with("notepad.exe"), "{t}");
        assert_eq!(a, "work");
        assert_eq!(app_id(&lnk).as_deref(), Some("Tandem.Claude.work"));
        set_icon(&lnk, &target).unwrap();
        assert_eq!(read(&lnk).unwrap().1, "work", "changing the icon keeps the rest");
        assert!(pinned_dir().unwrap().ends_with(r"User Pinned\TaskBar"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(desktop_dir().unwrap().is_absolute());
        assert!(start_menu_dir().unwrap().is_absolute());
    }
}
