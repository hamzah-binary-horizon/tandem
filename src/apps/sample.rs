//! A stand-in second app, for tests only. It exists when `TANDEM_SAMPLE_APP` names a program
//! (the tests use a tiny one that just waits), so every multi-app path runs with two apps
//! before a real second app is added. It behaves like a plain Chromium app: its own folder per
//! account, no links to catch, and no way to read who is signed in.

use super::{App, Install};
use anyhow::{Result, anyhow};
use std::path::PathBuf;

pub struct Sample;
pub static SAMPLE: Sample = Sample;

fn program() -> Option<PathBuf> {
    std::env::var_os("TANDEM_SAMPLE_APP")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn enabled() -> bool {
    program().is_some()
}

impl App for Sample {
    fn key(&self) -> &'static str {
        "sample"
    }

    fn name(&self) -> &'static str {
        "Sample"
    }

    fn color(&self) -> &'static str {
        "#6d5bd0"
    }

    fn find(&self) -> Result<Install> {
        let program = program()
            .filter(|p| p.exists())
            .ok_or_else(|| anyhow!("the sample app's program isn't there"))?;
        Ok(Install {
            program,
            version: Some("1.0".into()),
            logo: None,
        })
    }

    fn default_data_dir(&self) -> Result<PathBuf> {
        Ok(crate::paths::tandem_home()?.join("sample-default"))
    }

    fn protected_dirs(&self) -> Vec<PathBuf> {
        self.default_data_dir().into_iter().collect()
    }

    fn exe_names(&self) -> Vec<String> {
        program()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .into_iter()
            .collect()
    }
}
