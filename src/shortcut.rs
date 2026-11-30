//! Desktop and Start menu shortcuts.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink,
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

pub fn desktop_dir() -> Result<PathBuf> {
    known_folder(&FOLDERID_Desktop)
}

pub fn start_menu_dir() -> Result<PathBuf> {
    known_folder(&FOLDERID_Programs)
}

/// The shortcut's file name for an account, e.g. `Claude (Work).lnk`.
pub fn file_name(display_name: &str) -> String {
    let clean: String = display_name
        .chars()
        .map(|c| {
            if r#"\/:*?"<>|"#.contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    format!("Claude ({}).lnk", clean.trim())
}

pub struct Link<'a> {
    pub target: &'a Path,
    pub args: &'a str,
    pub icon: Option<&'a Path>,
    pub description: &'a str,
    pub workdir: &'a Path,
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
        let pf: IPersistFile = sl.cast()?;
        pf.Save(&HSTRING::from(lnk), true)
            .with_context(|| format!("saving {}", lnk.display()))?;
    }
    Ok(())
}

/// Read a shortcut's target and arguments back (used to check a shortcut is Tandem's).
pub fn read(lnk: &Path) -> Result<(String, String)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let pf: IPersistFile = sl.cast()?;
        pf.Load(&HSTRING::from(lnk), windows::Win32::System::Com::STGM(0))?;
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
        assert_eq!(file_name("Work"), "Claude (Work).lnk");
        assert_eq!(file_name("A/B: C?"), "Claude (A-B- C-).lnk");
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
            },
        )
        .unwrap();
        let (t, a) = read(&lnk).unwrap();
        assert!(t.to_lowercase().ends_with("notepad.exe"), "{t}");
        assert_eq!(a, "work");
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(desktop_dir().unwrap().is_absolute());
        assert!(start_menu_dir().unwrap().is_absolute());
    }
}
