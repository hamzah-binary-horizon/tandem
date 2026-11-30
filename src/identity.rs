//! Who is signed in to an account: email, name and organisation, as the app records them.
//! Each app says where it keeps this (see `App::identity`); some apps don't, and then accounts
//! are simply named by you.

use crate::apps::App;
use crate::config::Profile;
use serde::Deserialize;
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

    /// The person's full name if the app has it (what Claude's own avatar is made from).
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

/// Wait (briefly) for a freshly signed-in account to record who it is.
pub fn wait_for(app: &dyn App, p: &Profile, timeout: Duration) -> Option<Identity> {
    let start = Instant::now();
    loop {
        if let Some(id) = app.identity(p) {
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

    #[test]
    fn initials_like_claude() {
        assert_eq!(initials("Sam Lee"), "SL");
        assert_eq!(initials("Example Industries Inc."), "EI");
        assert_eq!(initials("The Co"), "TC", "all filler words: use them anyway");
        assert_eq!(initials("sam@example.com"), "S");
        assert_eq!(initials("sam.lee@example.net"), "SL");
        assert_eq!(initials("Account 2"), "A2");
        assert_eq!(initials("  "), "?");
    }

    #[test]
    fn plans_and_names() {
        let id = Identity {
            email_address: "pat@x.io".into(),
            organization_type: Some("claude_max_plus".into()),
            ..Default::default()
        };
        assert_eq!(id.plan().as_deref(), Some("Max plus"));
        assert_eq!(id.suggested_name(), "pat");
        assert!(!id.is_organization());
    }
}
