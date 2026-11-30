//! Finding Claude Desktop: its launch alias and its Store package.

use crate::paths;
use anyhow::{Result, bail};
use std::path::PathBuf;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
use windows::core::{HSTRING, PWSTR};

#[derive(Debug, Clone)]
pub struct Install {
    pub alias: PathBuf,
    /// e.g. `Claude_6.28899.6.0_x64__pzs8sxrjxfjjc`
    pub full_name: Option<String>,
    pub install_dir: Option<PathBuf>,
}

impl Install {
    pub fn version(&self) -> Option<&str> {
        self.full_name.as_deref()?.split('_').nth(1)
    }

    /// Claude's 256 px app logo, used to draw each account's icon.
    pub fn logo(&self) -> Option<PathBuf> {
        let p = self
            .install_dir
            .as_ref()?
            .join(r"assets\Square44x44Logo.targetsize-256_altform-unplated.png");
        p.exists().then_some(p)
    }
}

pub fn find() -> Result<Install> {
    let alias = paths::claude_alias()?;
    // The alias is a special link; symlink_metadata sees it without trying to open it.
    if std::fs::symlink_metadata(&alias).is_err() {
        bail!(
            "Claude Desktop isn't installed for this user (no {}). Install it from the Microsoft Store.",
            alias.display()
        );
    }
    let full_name = package_full_names(paths::CLAUDE_FAMILY)
        .into_iter()
        .max_by_key(|n| version_key(n.split('_').nth(1).unwrap_or("")));
    let install_dir = full_name.as_deref().and_then(package_path);
    Ok(Install {
        alias,
        full_name,
        install_dir,
    })
}

fn version_key(v: &str) -> Vec<u32> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

fn package_full_names(family: &str) -> Vec<String> {
    let fam = HSTRING::from(family);
    let (mut count, mut len) = (0u32, 0u32);
    unsafe {
        let _ = GetPackagesByPackageFamily(&fam, &mut count, None, &mut len, None);
        if count == 0 || len == 0 {
            return Vec::new();
        }
        let mut names = vec![PWSTR::null(); count as usize];
        let mut buf = vec![0u16; len as usize];
        let r = GetPackagesByPackageFamily(
            &fam,
            &mut count,
            Some(names.as_mut_ptr()),
            &mut len,
            Some(PWSTR(buf.as_mut_ptr())),
        );
        if r != ERROR_SUCCESS {
            return Vec::new();
        }
        names
            .iter()
            .take(count as usize)
            .filter_map(|p| p.to_string().ok())
            .collect()
    }
}

fn package_path(full_name: &str) -> Option<PathBuf> {
    let name = HSTRING::from(full_name);
    let mut len = 0u32;
    unsafe {
        let _ = GetPackagePathByFullName(&name, &mut len, None);
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        if GetPackagePathByFullName(&name, &mut len, Some(PWSTR(buf.as_mut_ptr()))) != ERROR_SUCCESS {
            return None;
        }
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..n])))
    }
}
