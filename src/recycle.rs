//! Removing goes to the Recycle Bin, never straight to deletion.

use anyhow::{Result, bail};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::UI::Shell::{SHFILEOPSTRUCTW, SHFileOperationW};
use windows::core::PCWSTR;

const FO_DELETE: u32 = 3;
const FOF_SILENT: u16 = 0x0004;
const FOF_NOCONFIRMATION: u16 = 0x0010;
const FOF_ALLOWUNDO: u16 = 0x0040;
const FOF_NOERRORUI: u16 = 0x0400;

pub fn to_recycle_bin(path: &Path) -> Result<()> {
    if !path.is_absolute() {
        bail!("{} is not a full path", path.display());
    }
    if !path.exists() {
        return Ok(());
    }
    // The shell wants a list ending in two NULs.
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI,
        ..Default::default()
    };
    let r = unsafe { SHFileOperationW(&mut op) };
    if r != 0 || op.fAnyOperationsAborted.as_bool() {
        bail!("Windows couldn't move {} to the Recycle Bin (code {r})", path.display());
    }
    if path.exists() {
        bail!("{} is still there; is something using it?", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_a_folder_away() {
        let dir = std::env::temp_dir().join(format!("tandem-recycle-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("inner")).unwrap();
        std::fs::write(dir.join("inner").join("f.txt"), "x").unwrap();
        to_recycle_bin(&dir).unwrap();
        assert!(!dir.exists());
        assert!(to_recycle_bin(&dir).is_ok(), "already gone is fine");
    }
}
