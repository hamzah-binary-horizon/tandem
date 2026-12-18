//! Claude Desktop.
//!
//! - Installed as an app package (from claude.ai/download), started through its execution alias
//!   `claude-desktop.exe` so it keeps its package identity.
//! - Each account gets its own `--user-data-dir`, plus `CLAUDE_CONFIG_DIR` so the Code tab's
//!   settings are per account too.
//! - Signing in with Google comes back as a `claude://login/…` link.
//! - Who is signed in is in Claude Code's settings file (`.claude.json` → `oauthAccount`).

use super::{App, Install};
use crate::config::Profile;
use crate::identity::Identity;
use crate::signin::SignIn;
use anyhow::{Result, bail};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
use windows::core::{HSTRING, PWSTR};

/// Claude Desktop's app package family (claude.ai/download installs this package).
pub const FAMILY: &str = "Claude_pzs8sxrjxfjjc";

pub struct Claude;
pub static CLAUDE: Claude = Claude;

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Claude's app execution alias. Tests point `TANDEM_CLAUDE_ALIAS` at a stand-in program instead.
pub fn alias() -> Result<PathBuf> {
    if let Some(p) = env_dir("TANDEM_CLAUDE_ALIAS") {
        return Ok(p);
    }
    Ok(crate::paths::local_app_data()?.join(r"Microsoft\WindowsApps\claude-desktop.exe"))
}

impl App for Claude {
    fn key(&self) -> &'static str {
        "claude"
    }

    fn name(&self) -> &'static str {
        "Claude"
    }

    fn color(&self) -> &'static str {
        "#d97757"
    }

    fn find(&self) -> Result<Install> {
        let program = alias()?;
        // The alias is a special link; symlink_metadata sees it without trying to open it.
        if std::fs::symlink_metadata(&program).is_err() {
            bail!(
                "Claude Desktop isn't installed for this user (no {}). Install it from claude.ai/download.",
                program.display()
            );
        }
        let full_name = package_full_names(FAMILY)
            .into_iter()
            .max_by_key(|n| version_key(n.split('_').nth(1).unwrap_or("")));
        let dir = full_name.as_deref().and_then(package_path);
        let logo = dir
            .map(|d| d.join(r"assets\Square44x44Logo.targetsize-256_altform-unplated.png"))
            .filter(|p| p.exists());
        Ok(Install {
            program,
            version: full_name
                .as_deref()
                .and_then(|n| n.split('_').nth(1))
                .map(str::to_string),
            logo,
        })
    }

    fn default_data_dir(&self) -> Result<PathBuf> {
        Ok(crate::paths::local_app_data()?
            .join("Claude-Data")
            .join(FAMILY.to_lowercase()))
    }

    fn protected_dirs(&self) -> Vec<PathBuf> {
        let mut v = Vec::new();
        if let Some(lad) = env_dir("LOCALAPPDATA") {
            v.push(lad.join("Claude-Data"));
            v.push(lad.join("Packages").join(FAMILY));
            v.push(lad.join("AnthropicClaude"));
        }
        if let Some(ad) = env_dir("APPDATA") {
            v.push(ad.join("Claude"));
        }
        if let Some(up) = env_dir("USERPROFILE") {
            v.push(up.join(".claude"));
        }
        v
    }

    fn exe_names(&self) -> Vec<String> {
        vec!["claude.exe".into(), "claude-desktop.exe".into()]
    }

    /// Claude Desktop runs from a WindowsApps folder; Claude Code's own claude.exe does not.
    fn is_own_process(&self, args: &[String]) -> bool {
        args.first()
            .is_some_and(|a| a.to_ascii_lowercase().contains(r"\windowsapps\"))
    }

    fn config_folder_name(&self) -> &'static str {
        "claude-config"
    }

    fn account_env(&self, p: &Profile) -> Vec<(&'static str, PathBuf)> {
        vec![("CLAUDE_CONFIG_DIR", p.config_dir.clone())]
    }

    fn default_env_cleared(&self) -> &'static [&'static str] {
        &["CLAUDE_CONFIG_DIR"]
    }

    fn link_scheme(&self) -> Option<&'static str> {
        Some("claude")
    }

    /// Sign-in links: Google and email (`claude://login/…`) and single sign-on
    /// (`claude://claude.ai/sso-callback?…`).
    fn is_sign_in_link(&self, url: &str) -> bool {
        let l = url.to_ascii_lowercase();
        l == "claude://login"
            || l.starts_with("claude://login/")
            || l.starts_with("claude://login?")
            || l.starts_with("claude://claude.ai/sso-callback?")
    }

    fn sign_in_steps(&self) -> Vec<String> {
        vec![
            "In that window, click Continue with Google and choose the account".into(),
            "When your browser asks, click Open Claude. Tandem passes it to the right window".into(),
        ]
    }

    /// Who is signed in to an account. When a new account first starts, Claude Code copies the
    /// default account's `.claude.json` into its folder, and only rewrites it with the account
    /// that signed in a few seconds later. So the file counts only once it names the account
    /// Claude recorded as signed in to that window, or (without such a record) isn't the
    /// default's copy.
    fn identity(&self, p: &Profile) -> Option<Identity> {
        let id = read(&p.config_dir.join(".claude.json"))?;
        let last = last_known_account(&p.data_dir);
        trusted(&id, last.as_deref(), main_uuid().as_deref()).then_some(id)
    }

    /// Its Claude Code file is shared with the `claude` command, which may be signed in to
    /// someone else, so trust it only when it matches the account Claude Desktop last used.
    fn default_identity(&self) -> Option<Identity> {
        // Tests and screenshots supply their own (made-up) identity.
        if let Some(f) = std::env::var_os("TANDEM_MAIN_CLAUDE_JSON") {
            return read(Path::new(&f));
        }
        let id = read(&env_dir("USERPROFILE")?.join(".claude.json"))?;
        match last_known_account(&self.default_data_dir().ok()?) {
            Some(uuid) if uuid != id.account_uuid => None,
            _ => Some(id),
        }
    }

    fn log_file(&self, data_dir: &Path) -> Option<PathBuf> {
        Some(data_dir.join(r"logs\main.log"))
    }

    /// What Claude's own log says, last word wins, with the time of the deciding line.
    fn sign_in_from_log(&self, text: &str) -> (SignIn, Option<String>) {
        let mut state = (SignIn::Unknown, None);
        for line in text.lines() {
            let s = if line.contains("account active and logged in") || line.contains("left the sign in pages") {
                SignIn::SignedIn
            } else if line.contains("at the login page") {
                SignIn::SignedOut
            } else {
                continue;
            };
            let when = line
                .get(..19)
                .filter(|t| t.as_bytes().get(4) == Some(&b'-'))
                .map(str::to_string);
            state = (s, when);
        }
        state
    }

    /// Claude's updater says so itself. Windows asking it to close for a new package (which
    /// takes the other windows with it) is logged as "close-app"; a shutdown or restart adds
    /// ", critical", which doesn't count.
    fn closed_for_update(&self, text: &str) -> bool {
        text.contains("beforeQuitForUpdate handler fired") || text.contains("Windows session ending (close-app) ")
    }
}

// ------------------------------------------------------------------ who is signed in

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeJson {
    oauth_account: Option<Identity>,
}

/// Read `oauthAccount` from a `.claude.json`.
pub fn read(claude_json: &Path) -> Option<Identity> {
    parse(&std::fs::read_to_string(claude_json).ok()?)
}

pub fn parse(text: &str) -> Option<Identity> {
    let id = serde_json::from_str::<ClaudeJson>(text).ok()?.oauth_account?;
    (!id.email_address.is_empty()).then_some(id)
}

/// See `Claude::identity`.
pub fn trusted(id: &Identity, last_known: Option<&str>, main_uuid: Option<&str>) -> bool {
    match last_known {
        Some(u) => u == id.account_uuid,
        None => main_uuid != Some(id.account_uuid.as_str()),
    }
}

/// The account in the default Claude Code file (whatever it is), to spot copies of it.
fn main_uuid() -> Option<String> {
    let f = match std::env::var_os("TANDEM_MAIN_CLAUDE_JSON") {
        Some(f) => PathBuf::from(f),
        None => env_dir("USERPROFILE")?.join(".claude.json"),
    };
    read(&f).map(|i| i.account_uuid).filter(|u| !u.is_empty())
}

/// The account a Claude Desktop folder was last signed in to (from its `config.json`).
pub fn last_known_account(data_dir: &Path) -> Option<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct DesktopConfig {
        last_known_account_uuid: Option<String>,
    }
    let text = std::fs::read_to_string(data_dir.join("config.json")).ok()?;
    serde_json::from_str::<DesktopConfig>(&text)
        .ok()?
        .last_known_account_uuid
}

// ------------------------------------------------------------------ its app package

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::procs::split_command_line;

    const TEAM: &str = r#"{"userID":"x","oauthAccount":{"accountUuid":"u1","emailAddress":"sam@example.com",
        "organizationUuid":"o1","displayName":"Sam","fullName":"Sam Lee",
        "organizationName":"Example Industries Inc.","organizationType":"claude_team","seatTier":"team_standard"}}"#;
    const PRO: &str = r#"{"oauthAccount":{"accountUuid":"u2","emailAddress":"sam.lee@example.net",
        "displayName":"","fullName":"Sam Lee","organizationName":"sam.lee@example.net's Organization",
        "organizationType":"claude_pro"}}"#;

    #[test]
    fn reads_a_team_account() {
        let id = parse(TEAM).unwrap();
        assert_eq!(id.email_address, "sam@example.com");
        assert!(id.is_organization());
        assert_eq!(id.suggested_name(), "Example Industries Inc.");
        assert_eq!(id.plan().as_deref(), Some("Team"));
        assert_eq!(id.person(), "Sam");
        assert_eq!(id.full_person(), "Sam Lee");
    }

    #[test]
    fn reads_a_personal_account() {
        let id = parse(PRO).unwrap();
        assert!(!id.is_organization());
        assert_eq!(
            id.suggested_name(),
            "Sam Lee",
            "empty display name falls back to full name"
        );
        assert_eq!(id.plan().as_deref(), Some("Pro"));
    }

    #[test]
    fn copes_with_missing_or_odd_files() {
        assert_eq!(parse("{}"), None);
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(r#"{"oauthAccount":{"emailAddress":""}}"#), None);
        let bare = parse(r#"{"oauthAccount":{"emailAddress":"pat@x.io"}}"#).unwrap();
        assert_eq!(bare.suggested_name(), "pat");
        assert_eq!(bare.plan(), None);
        let max = parse(r#"{"oauthAccount":{"emailAddress":"a@b.c","organizationType":"claude_max_plus"}}"#).unwrap();
        assert_eq!(max.plan().as_deref(), Some("Max plus"));
    }

    #[test]
    fn a_copy_of_the_default_account_is_not_trusted() {
        let team = parse(TEAM).unwrap(); // u1
        assert!(trusted(&team, Some("u1"), Some("u2")));
        assert!(
            !trusted(&team, Some("u9"), Some("u2")),
            "a file that isn't the window's account yet"
        );
        assert!(trusted(&team, None, Some("u2")));
        assert!(!trusted(&team, None, Some("u1")), "the default account's copied file");
        assert!(trusted(&team, None, None));
    }

    #[test]
    fn only_sign_in_links_are_taken() {
        assert!(CLAUDE.is_sign_in_link("claude://login/google-auth?code=abc&state=def"));
        assert!(CLAUDE.is_sign_in_link("CLAUDE://LOGIN/magic-link#x"));
        assert!(!CLAUDE.is_sign_in_link("claude://claude.ai/new?q=hello"));
        assert!(!CLAUDE.is_sign_in_link("claude://loginx/evil"));
        assert!(CLAUDE.is_sign_in_link("claude://claude.ai/sso-callback?code=abc&state=def"));
        assert!(!CLAUDE.is_sign_in_link("claude://claude.ai/mcp-auth-callback/x?code=abc"));
    }

    #[test]
    fn reads_state_from_claude_log() {
        let signed_in = "2026-11-29 03:14:24 [info] [account] User is logged out, skipping account ID wait\n\
                         2026-11-29 03:14:24 [info] [signin] window 1 left the sign in pages\n\
                         2026-11-29 03:14:25 [info] claude.ai account active and logged in\n";
        assert_eq!(
            CLAUDE.sign_in_from_log(signed_in),
            (SignIn::SignedIn, Some("2026-11-29 03:14:25".into()))
        );
        let out = "2026-11-29 01:44:20 [info] [signin] window 1 at the login page (stepUp: no)\n";
        assert_eq!(CLAUDE.sign_in_from_log(out).0, SignIn::SignedOut);
        assert_eq!(CLAUDE.sign_in_from_log("nothing here").0, SignIn::Unknown);
        let back_out = format!("{signed_in}2026-11-30 09:00:00 [info] [signin] window 1 at the login page\n");
        assert_eq!(CLAUDE.sign_in_from_log(&back_out).0, SignIn::SignedOut);
    }

    #[test]
    fn knows_an_update_closed_it() {
        let stealth = "2026-12-17 17:08:04 [info] beforeQuitForUpdate handler fired, going down for update\n";
        let asked = "2026-12-17 12:48:25 [info] Windows session ending (close-app) - quitting the app\n";
        assert!(CLAUDE.closed_for_update(stealth));
        assert!(CLAUDE.closed_for_update(asked));
        let reboot = "2026-12-12 05:04:22 [info] Windows session ending (close-app, critical) - quitting the app\n";
        assert!(!CLAUDE.closed_for_update(reboot));
        assert!(!CLAUDE.closed_for_update("[info] beforeQuit: handler fired, going down\n"));
    }

    #[test]
    fn tells_claude_desktop_from_claude_code() {
        let desktop = split_command_line(
            r#""C:\Users\h\AppData\Local\Microsoft\WindowsApps\claude-desktop.exe" --user-data-dir=C:\x\data"#,
        );
        assert!(CLAUDE.is_own_process(&desktop));
        let code = split_command_line(
            r#"C:\Users\h\AppData\Local\Claude-Data\x\claude-code\2.1\claude.exe --output-format stream-json"#,
        );
        assert!(!CLAUDE.is_own_process(&code));
    }
}
