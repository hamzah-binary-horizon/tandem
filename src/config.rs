//! The list of extra accounts, stored in `%LOCALAPPDATA%\Tandem\tandem.toml`.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Account colours: used for the taskbar/shortcut dot now, and the tray app later.
pub const COLORS: [(&str, [u8; 3]); 7] = [
    ("amber", [245, 158, 11]),
    ("blue", [59, 130, 246]),
    ("green", [16, 185, 129]),
    ("pink", [236, 72, 153]),
    ("violet", [139, 92, 246]),
    ("teal", [20, 184, 166]),
    ("red", [239, 68, 68]),
];

pub fn color_rgb(name: &str) -> Option<[u8; 3]> {
    COLORS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, c)| *c)
}

/// The file name Tandem writes into every folder it is allowed to move to the Recycle Bin.
pub const MARKER: &str = ".tandem-profile";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub color: String,
    /// Claude's `--user-data-dir`: sign-in, chats cache, settings.
    pub data_dir: PathBuf,
    /// `CLAUDE_CONFIG_DIR` for the Code tab, so Claude Code settings stay per account.
    pub config_dir: PathBuf,
    /// True when the folders live in Tandem's `profiles` folder; false when adopted from elsewhere.
    #[serde(default)]
    pub managed: bool,
    /// Still waiting to be named after whoever signs in to it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_name: bool,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Config {
    pub version: u32,
    /// The default Claude's name in Tandem (its lists, shortcuts and pin). Unset: "Default".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_name: Option<String>,
    /// The default Claude's colour in Tandem. Unset: Claude's own coral.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_color: Option<String>,
    /// Keep running in the tray when its window is closed. Unset: yes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stay_in_tray: Option<bool>,
    #[serde(default, rename = "profile")]
    pub profiles: Vec<Profile>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: 1,
            main_name: None,
            main_color: None,
            stay_in_tray: None,
            profiles: Vec::new(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Config> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let c: Config = toml::from_str(&text).with_context(|| format!("{} is not valid", path.display()))?;
                if c.version != 1 {
                    bail!(
                        "{} was written by a newer Tandem (version {})",
                        path.display(),
                        c.version
                    );
                }
                Ok(c)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    /// Write to a temporary file first, then replace, so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, toml::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, path).with_context(|| format!("saving {}", path.display()))?;
        Ok(())
    }

    /// Find by id or display name, ignoring case.
    pub fn find(&self, key: &str) -> Option<&Profile> {
        let k = key.trim();
        self.profiles
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(k) || p.name.eq_ignore_ascii_case(k))
    }

    pub fn index_of(&self, key: &str) -> Option<usize> {
        let id = self.find(key)?.id.clone();
        self.profiles.iter().position(|p| p.id == id)
    }

    /// The first colour no account uses yet.
    pub fn next_color(&self) -> &'static str {
        COLORS
            .iter()
            .map(|(n, _)| *n)
            .find(|n| !self.profiles.iter().any(|p| p.color.eq_ignore_ascii_case(n)))
            .unwrap_or(COLORS[0].0)
    }
}

/// A short id from a display name: "My Work!" -> "my-work".
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(32).collect()
}

/// Names that would be confusing or clash with commands.
pub fn check_new_name(cfg: &Config, name: &str) -> Result<String> {
    let id = slug(name);
    if id.is_empty() {
        bail!("pick a name with at least one letter or number");
    }
    if id == "main" || name.trim().eq_ignore_ascii_case("main") {
        bail!("'main' means Claude's default window; pick another name");
    }
    if cfg.find(&id).is_some() || cfg.find(name).is_some() {
        bail!("there is already an account called {name}");
    }
    if cfg
        .main_name
        .as_deref()
        .is_some_and(|m| m.eq_ignore_ascii_case(name.trim()))
    {
        bail!("your default Claude is called {name}; pick another name");
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Profile {
        Profile {
            id: "work".into(),
            name: "Work".into(),
            color: "amber".into(),
            data_dir: PathBuf::from(r"C:\U\h\.tandem-spike0\data"),
            config_dir: PathBuf::from(r"C:\U\h\.tandem-spike0\claude-config"),
            managed: false,
            auto_name: false,
        }
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Work"), "work");
        assert_eq!(slug("  My Work Acct!! "), "my-work-acct");
        assert_eq!(slug("Ünïcode"), "n-code");
        assert_eq!(slug("!!!"), "");
    }

    #[test]
    fn round_trips_through_toml() {
        let dir = std::env::temp_dir().join(format!("tandem-test-{}", std::process::id()));
        let file = dir.join("tandem.toml");
        let mut c = Config {
            profiles: vec![sample()],
            ..Config::default()
        };
        c.save(&file).unwrap();
        assert_eq!(Config::load(&file).unwrap(), c);
        assert!(!std::fs::read_to_string(&file).unwrap().contains("main_color"));
        c.main_color = Some("teal".into());
        c.save(&file).unwrap();
        assert_eq!(Config::load(&file).unwrap(), c);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_file_is_empty_config() {
        let c = Config::load(Path::new(r"C:\definitely\not\here\tandem.toml")).unwrap();
        assert!(c.profiles.is_empty());
    }

    #[test]
    fn finds_by_id_or_name_and_picks_free_colours() {
        let c = Config {
            profiles: vec![sample()],
            ..Config::default()
        };
        assert!(c.find("WORK").is_some());
        assert!(c.find("work").is_some());
        assert!(c.find("home").is_none());
        assert_eq!(c.next_color(), "blue");
        assert!(check_new_name(&c, "work").is_err());
        assert!(check_new_name(&c, "Main").is_err());
        assert_eq!(check_new_name(&c, "Side Project").unwrap(), "side-project");
    }
}
