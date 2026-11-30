//! Who is signed in to an account: email, name and organisation.
//!
//! Claude Desktop keeps the signed-in account's profile in Claude Code's settings file
//! (`.claude.json` → `oauthAccount`), which it writes a few seconds after signing in. Tandem gives
//! every account its own Claude Code folder, so each account's file describes that account.

use crate::config::Profile;
use crate::paths;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Identity {
    pub account_uuid: String,
    pub email_address: String,
    pub display_name: Option<String>,
    pub full_name: Option<String>,
    pub organization_name: Option<String>,
    /// e.g. "claude_pro", "claude_max", "claude_team", "claude_enterprise"
    pub organization_type: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeJson {
    oauth_account: Option<Identity>,
}

impl Identity {
    /// The plan in plain words: "Pro", "Max", "Team", "Enterprise".
    pub fn plan(&self) -> Option<String> {
        let t = self.organization_type.as_deref()?.trim();
        let t = t.strip_prefix("claude_").unwrap_or(t);
        let mut c = t.chars();
        let first = c.next()?;
        Some(
            first
                .to_uppercase()
                .chain(c.map(|ch| if ch == '_' { ' ' } else { ch }))
                .collect(),
        )
    }

    /// A shared organisation (Team, Enterprise), as opposed to someone's personal plan.
    pub fn is_organization(&self) -> bool {
        let personal_type = matches!(
            self.organization_type.as_deref(),
            Some("claude_pro" | "claude_max" | "claude_free" | "claude_personal") | None
        );
        let personal_name = self
            .organization_name
            .as_deref()
            .is_some_and(|n| n.ends_with("'s Organization"));
        !personal_type && !personal_name && self.organization_name.as_deref().is_some_and(|n| !n.trim().is_empty())
    }

    /// The person's name: display name, else full name, else the part of the email before @.
    pub fn person(&self) -> String {
        [&self.display_name, &self.full_name]
            .into_iter()
            .flatten()
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.email_address.split('@').next().unwrap_or("").to_string())
    }

    /// What to call the account: its organisation if it has one, otherwise the person.
    pub fn suggested_name(&self) -> String {
        match &self.organization_name {
            Some(org) if self.is_organization() => org.trim().to_string(),
            _ => self.person(),
        }
    }

    /// The person's full name if Claude has it (what Claude's own avatar is made from).
    pub fn full_person(&self) -> String {
        [&self.full_name, &self.display_name]
            .into_iter()
            .flatten()
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.person())
    }
}

/// Up to two initials for an avatar, the way Claude shows yours: "Sam Lee" → "SL",
/// "Example Industries Inc." → "EI", "sam@example.com" → "S".
pub fn initials(text: &str) -> String {
    const SKIP: [&str; 8] = ["inc", "llc", "ltd", "co", "corp", "gmbh", "the", "of"];
    let text = text.split('@').next().unwrap_or("");
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == '.' || c == ',' || c == '-' || c == '_')
        .filter(|w| w.chars().next().is_some_and(char::is_alphanumeric))
        .collect();
    let keep: Vec<&str> = words
        .iter()
        .copied()
        .filter(|w| !SKIP.contains(&w.to_lowercase().as_str()))
        .collect();
    let pick = if keep.is_empty() { &words } else { &keep };
    let s: String = pick
        .iter()
        .take(2)
        .filter_map(|w| w.chars().next())
        .flat_map(char::to_uppercase)
        .collect();
    if s.is_empty() { "?".into() } else { s }
}

/// Read `oauthAccount` from a `.claude.json`.
pub fn read(claude_json: &Path) -> Option<Identity> {
    let text = std::fs::read_to_string(claude_json).ok()?;
    parse(&text)
}

pub fn parse(text: &str) -> Option<Identity> {
    let id = serde_json::from_str::<ClaudeJson>(text).ok()?.oauth_account?;
    (!id.email_address.is_empty()).then_some(id)
}

/// Who is signed in to an account. When a new account first starts, Claude Code copies the
/// default account's `.claude.json` into its folder, and only rewrites it with the account that
/// signed in a few seconds later. So the file counts only once it names the account Claude
/// recorded as signed in to that window, or (without such a record) isn't the default's copy.
pub fn for_profile(p: &Profile) -> Option<Identity> {
    let id = read(&p.config_dir.join(".claude.json"))?;
    let last = last_known_account(&p.data_dir);
    trusted(&id, last.as_deref(), main_uuid().as_deref()).then_some(id)
}

/// See `for_profile`.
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
        None => PathBuf::from(std::env::var_os("USERPROFILE")?).join(".claude.json"),
    };
    read(&f).map(|i| i.account_uuid).filter(|u| !u.is_empty())
}

/// The main account. Its Claude Code file is shared with the `claude` command, which may be signed
/// in to someone else, so trust it only when it matches the account Claude Desktop last used.
pub fn for_main() -> Option<Identity> {
    // Tests and screenshots supply their own (made-up) identity.
    if let Some(f) = std::env::var_os("TANDEM_MAIN_CLAUDE_JSON") {
        return read(Path::new(&f));
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
    let id = read(&home.join(".claude.json"))?;
    let last = last_known_account(&paths::main_data_dir().ok()?);
    match last {
        Some(uuid) if uuid != id.account_uuid => None,
        _ => Some(id),
    }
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

/// Wait (briefly) for a freshly signed-in account to record who it is.
pub fn wait_for(p: &Profile, timeout: Duration) -> Option<Identity> {
    let start = Instant::now();
    loop {
        if let Some(id) = for_profile(p) {
            return Some(id);
        }
        if start.elapsed() > timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_copy_of_the_default_account_is_not_trusted() {
        let team = parse(TEAM).unwrap(); // u1
        // Claude says u1 signed in to this window: trust it; someone else: don't.
        assert!(trusted(&team, Some("u1"), Some("u2")));
        assert!(
            !trusted(&team, Some("u9"), Some("u2")),
            "a file that isn't the window's account yet"
        );
        // No record yet: anything but a copy of the default account's file.
        assert!(trusted(&team, None, Some("u2")));
        assert!(!trusted(&team, None, Some("u1")), "the default account's copied file");
        assert!(trusted(&team, None, None));
    }

    #[test]
    fn initials_like_claude() {
        assert_eq!(initials("Sam Lee"), "SL");
        assert_eq!(initials("Example Industries Inc."), "EI");
        assert_eq!(initials("The Co"), "TC", "all filler words: use them anyway");
        assert_eq!(initials("sam@example.com"), "S");
        assert_eq!(initials("sam.lee@example.net"), "SL");
        assert_eq!(initials("Account 2"), "A2");
        assert_eq!(initials("  "), "?");
        assert_eq!(parse(TEAM).unwrap().full_person(), "Sam Lee");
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
}
