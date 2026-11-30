//! Tandem's settings and accounts, stored in `%LOCALAPPDATA%\Tandem\tandem.toml`.
//!
//! Version 2 (this one) gives every account an `app` and keeps each app's default-window
//! settings under `[app.<key>]`. Version 1 files (from before Tandem knew more than Claude)
//! read as they are: their accounts are Claude's, and their `main_name` / `main_color` become
//! `[app.claude]`. The next save writes version 2.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Account colours: each account's dot on its icon, and its avatar.
pub const COLORS: [(&str, [u8; 3]); 7] = [
    ("amber", [245, 158, 11]),
    ("blue", [59, 130, 246]),
    ("green", [16, 185, 129]),
    ("pink", [236, 72, 153]),
    ("violet", [139, 92, 246]),
    ("teal", [20, 184, 166]),
    ("red", [239, 68, 68]),
];

/// A default window's colour when you haven't picked one: the app's own (its logo, no dot).
pub const OWN_COLOR: &str = "own";

pub fn color_rgb(name: &str) -> Option<[u8; 3]> {
    COLORS
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, c)| *c)
}

/// The file name Tandem writes into every folder it is allowed to move to the Recycle Bin.
pub const MARKER: &str = ".tandem-profile";

/// The version this Tandem writes.
pub const VERSION: u32 = 2;

fn default_app() -> String {
    crate::apps::DEFAULT.to_string()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Profile {
    /// Unique across every app; shortcuts and pins refer to the account by it.
    pub id: String,
    /// The app it is an account of ("claude"). Missing in version 1 files: Claude.
    #[serde(default = "default_app")]
    pub app: String,
    pub name: String,
    pub color: String,
    /// The app's `--user-data-dir`: sign-in, cache, settings.
    pub data_dir: PathBuf,
    /// A second folder the app may use (Claude: `CLAUDE_CONFIG_DIR`, Claude Code's settings).
    pub config_dir: PathBuf,
    /// True when the folders live in Tandem's `profiles` folder; false when adopted from elsewhere.
    #[serde(default)]
    pub managed: bool,
    /// Still waiting to be named after whoever signs in to it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_name: bool,
}

/// One app's settings: what Tandem calls its default window, and its colour.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct AppSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_color: Option<String>,
}

impl AppSettings {
    fn is_empty(&self) -> bool {
        self == &AppSettings::default()
    }
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Config {
    pub version: u32,
    /// Keep running in the tray when its window is closed. Unset: yes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stay_in_tray: Option<bool>,
    /// Version 1's default-window settings (Claude's). Read, then moved to `apps`.
    #[serde(default, skip_serializing)]
    main_name: Option<String>,
    #[serde(default, skip_serializing)]
    main_color: Option<String>,
    #[serde(default, rename = "app", skip_serializing_if = "BTreeMap::is_empty")]
    pub apps: BTreeMap<String, AppSettings>,
    #[serde(default, rename = "profile")]
    pub profiles: Vec<Profile>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            version: VERSION,
            stay_in_tray: None,
            main_name: None,
            main_color: None,
            apps: BTreeMap::new(),
            profiles: Vec::new(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Config> {
        match std::fs::read_to_string(path) {
            Ok(text) => Config::parse(&text).with_context(|| format!("{} is not valid", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    pub fn parse(text: &str) -> Result<Config> {
        let mut c: Config = toml::from_str(text)?;
        if c.version > VERSION {
            bail!("it was written by a newer Tandem (settings version {})", c.version);
        }
        // Version 1: the default window's settings were Claude's, at the top.
        let legacy = AppSettings {
            default_name: c.main_name.take(),
            default_color: c.main_color.take(),
        };
        if !legacy.is_empty() {
            c.apps.entry(crate::apps::DEFAULT.into()).or_insert(legacy);
        }
        c.apps.retain(|_, s| !s.is_empty());
        c.version = VERSION;
        Ok(c)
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

    /// An app's settings (empty if it has none yet).
    pub fn app(&self, key: &str) -> AppSettings {
        self.apps.get(key).cloned().unwrap_or_default()
    }

    pub fn set_app(&mut self, key: &str, s: AppSettings) {
        if s.is_empty() {
            self.apps.remove(key);
        } else {
            self.apps.insert(key.to_string(), s);
        }
    }

    /// Find by id or display name, ignoring case.
    pub fn find(&self, key: &str) -> Option<&Profile> {
        let k = key.trim();
        self.profiles
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(k) || p.name.eq_ignore_ascii_case(k))
    }

    /// The first colour no account uses yet.
    pub fn next_color(&self) -> &'static str {
        COLORS
            .iter()
            .map(|(n, _)| *n)
            .find(|n| !self.profiles.iter().any(|p| p.color.eq_ignore_ascii_case(n)))
            .unwrap_or(COLORS[0].0)
    }

    /// Is this name taken, by an account (other than `except`) or a default window?
    pub fn name_taken(&self, name: &str, except: Option<&str>) -> bool {
        let n = name.trim();
        self.profiles
            .iter()
            .any(|p| Some(p.id.as_str()) != except && p.name.eq_ignore_ascii_case(n))
            || self.apps.iter().any(|(k, s)| {
                Some(format!("{k}:main").as_str()) != except
                    && s.default_name.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(n))
            })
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

/// A new account's id, refusing names that would be confusing or clash with commands. Ids are
/// unique across every app, so shortcuts can name an account by its id alone.
pub fn check_new_name(cfg: &Config, name: &str) -> Result<String> {
    let id = slug(name);
    if id.is_empty() {
        bail!("pick a name with at least one letter or number");
    }
    if id == "main" || name.trim().eq_ignore_ascii_case("main") {
        bail!("'main' means an app's default window; pick another name");
    }
    if cfg.find(&id).is_some() || cfg.name_taken(name, None) {
        bail!("there is already an account called {}", name.trim());
    }
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Profile {
        Profile {
            id: "work".into(),
            app: "claude".into(),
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
        assert!(!std::fs::read_to_string(&file).unwrap().contains("[app"));
        c.set_app(
            "claude",
            AppSettings {
                default_name: None,
                default_color: Some("teal".into()),
            },
        );
        c.save(&file).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("[app.claude]") && text.contains("version = 2"), "{text}");
        assert_eq!(Config::load(&file).unwrap(), c);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_version_1_as_claude() {
        let v1 = r#"
            version = 1
            main_name = "Personal"
            main_color = "blue"

            [[profile]]
            id = "work"
            name = "Work"
            color = "amber"
            data_dir = 'C:\U\h\data'
            config_dir = 'C:\U\h\claude-config'
            managed = true
        "#;
        let c = Config::parse(v1).unwrap();
        assert_eq!(c.version, 2);
        assert_eq!(c.profiles[0].app, "claude");
        assert_eq!(c.app("claude").default_name.as_deref(), Some("Personal"));
        assert_eq!(c.app("claude").default_color.as_deref(), Some("blue"));
        let written = toml::to_string_pretty(&c).unwrap();
        assert!(
            !written.contains("main_name") && written.contains("[app.claude]"),
            "{written}"
        );
        assert!(
            Config::parse("version = 3").is_err(),
            "newer settings are refused, not guessed at"
        );
    }

    #[test]
    fn missing_file_is_empty_config() {
        let c = Config::load(Path::new(r"C:\definitely\not\here\tandem.toml")).unwrap();
        assert!(c.profiles.is_empty());
    }

    #[test]
    fn finds_by_id_or_name_and_picks_free_colours() {
        let mut c = Config {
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
        c.set_app(
            "sample",
            AppSettings {
                default_name: Some("Home".into()),
                default_color: None,
            },
        );
        assert!(
            check_new_name(&c, "home").is_err(),
            "a default window's name is taken too"
        );
        assert!(!c.name_taken("Home", Some("sample:main")), "except itself");
    }
}
