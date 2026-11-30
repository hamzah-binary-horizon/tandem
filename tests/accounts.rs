//! Account life cycle against a throwaway Tandem home: adopt, move, auto-name, tidy, remove.
//! These run in one test so the TANDEM_HOME they set can't leak into other tests.

use tandem::config::MARKER;
use tandem::{accounts, claude};

const TEAM_JSON: &str = r#"{"oauthAccount":{"accountUuid":"u1","emailAddress":"sam@example.com",
  "displayName":"Sam","organizationName":"Example Industries Inc.","organizationType":"claude_team"}}"#;

#[test]
fn account_life_cycle() {
    let pid = std::process::id();
    let tmp = std::env::temp_dir().join(format!("tandem-accounts-test-{pid}"));
    let home = tmp.join("home");
    // This file runs in its own process, so pointing Tandem at a temp home is safe here.
    unsafe { std::env::set_var("TANDEM_HOME", &home) };
    // Without Claude Desktop (e.g. on CI) there is no logo, so no icons; nothing else changes.
    let install = claude::find().unwrap_or_else(|_| claude::Install {
        alias: std::path::PathBuf::from(r"C:\nowhere\claude-desktop.exe"),
        full_name: None,
        install_dir: None,
    });
    let profiles = home.join("profiles");

    // --- adopt a signed-in folder from elsewhere, then move it in
    let old_data = tmp.join("elsewhere").join("data");
    let old_conf = tmp.join("elsewhere").join("claude-config");
    std::fs::create_dir_all(&old_data).unwrap();
    std::fs::create_dir_all(&old_conf).unwrap();
    std::fs::write(old_data.join("Local State"), "{}").unwrap();
    std::fs::write(old_data.join("Cookies"), "pretend").unwrap();
    std::fs::write(old_conf.join(".claude.json"), "{}").unwrap();

    let name = format!("Move Test {pid} Inc.");
    let adopted = accounts::adopt(&name, &old_data, Some(&old_conf), Some("amber")).unwrap();
    assert!(!adopted.managed);
    let moved = accounts::move_into_tandem(&adopted.id).unwrap();
    let root = profiles.join(format!("move-test-{pid}-inc"));
    assert_eq!(moved.id, adopted.id, "the id (used by shortcuts) never changes");
    assert!(moved.managed);
    assert_eq!(moved.data_dir, root.join("data"));
    assert_eq!(moved.config_dir, root.join("claude-config"));
    assert_eq!(
        std::fs::read_to_string(moved.data_dir.join("Cookies")).unwrap(),
        "pretend"
    );
    assert!(!old_data.exists() && !old_conf.exists());
    assert!(root.join(MARKER).exists() && !moved.data_dir.join(MARKER).exists());
    assert_eq!(
        accounts::move_into_tandem(&moved.id).unwrap(),
        moved,
        "already in place: nothing to do"
    );

    // --- renaming leaves the folder; tidying renames it to match, keeping the id
    let renamed = accounts::rename(&install, &moved.id, &format!("Renamed Co {pid}")).unwrap();
    assert_eq!(renamed.data_dir, moved.data_dir);
    let tidy = accounts::tidy_folder(&renamed);
    assert_eq!(tidy.id, moved.id);
    assert_eq!(tidy.data_dir, profiles.join(format!("renamed-co-{pid}")).join("data"));
    assert_eq!(
        std::fs::read_to_string(tidy.data_dir.join("Cookies")).unwrap(),
        "pretend"
    );
    assert!(!root.exists());

    // --- an unnamed account is named after whoever signs in
    let fresh = accounts::create(None, None).unwrap();
    assert!(fresh.auto_name);
    assert!(fresh.id.starts_with("account-"));
    assert_eq!(
        accounts::name_from_identity(&install, &fresh.id).unwrap(),
        None,
        "nobody signed in yet"
    );
    assert_eq!(
        accounts::tidy_folder(&fresh),
        fresh,
        "no folder renames before it has a real name"
    );
    // Claude Code first copies another account's file in, before the real one lands: not yet.
    std::fs::write(fresh.config_dir.join(".claude.json"), TEAM_JSON).unwrap();
    std::fs::write(
        fresh.data_dir.join("config.json"),
        r#"{"lastKnownAccountUuid":"someone-else"}"#,
    )
    .unwrap();
    assert_eq!(
        accounts::name_from_identity(&install, &fresh.id).unwrap(),
        None,
        "the file doesn't match who signed in to the window"
    );
    std::fs::write(fresh.data_dir.join("config.json"), r#"{"lastKnownAccountUuid":"u1"}"#).unwrap();
    let (named, who) = accounts::name_from_identity(&install, &fresh.id).unwrap().unwrap();
    assert_eq!(named.name, "Example Industries Inc.");
    assert!(!named.auto_name);
    assert_eq!(who.email_address, "sam@example.com");
    assert_eq!(named.id, fresh.id);
    let tidied = accounts::tidy_folder(&named);
    assert_eq!(tidied.data_dir, profiles.join("example-industries-inc").join("data"));

    // --- a second account from the same organisation gets a distinct name
    let again = accounts::create(None, None).unwrap();
    std::fs::write(again.config_dir.join(".claude.json"), TEAM_JSON).unwrap();
    let (named2, _) = accounts::name_from_identity(&install, &again.id).unwrap().unwrap();
    assert_eq!(named2.name, "Example Industries Inc. (2)");

    // --- the default Claude: a name and colour of its own in Tandem, and back to Claude's
    let main = accounts::main_profile().unwrap();
    assert_eq!((main.name.as_str(), main.color.as_str()), ("Default", "claude"));
    accounts::set_color(&install, "main", "Teal").unwrap();
    accounts::rename(&install, "main", "Personal").unwrap();
    let main = accounts::main_profile().unwrap();
    assert_eq!((main.name.as_str(), main.color.as_str()), ("Personal", "teal"));
    assert!(accounts::set_color(&install, "main", "chartreuse").is_err());
    assert!(
        accounts::set_color(&install, &named.id, "claude").is_err(),
        "only the default can be Claude's colour"
    );
    assert!(
        accounts::rename(&install, &named.id, "personal").is_err(),
        "the default's name is taken"
    );
    assert!(accounts::create(Some("Personal"), None).is_err());
    assert!(
        accounts::rename(&install, "main", &named.name).is_err(),
        "an account's name is taken"
    );
    accounts::rename(&install, "main", "Default").unwrap();
    accounts::set_color(&install, "main", "claude").unwrap();
    let (cfg, _) = accounts::load().unwrap();
    assert_eq!((cfg.main_name, cfg.main_color), (None, None), "back to Claude's own");
    assert!(
        accounts::remove("main", false).is_err(),
        "the default Claude can't be removed"
    );
    assert!(accounts::move_into_tandem("main").is_err(), "nor moved");

    // --- staying in the tray: on unless turned off, and back
    assert!(accounts::stays_in_tray());
    accounts::set_stays_in_tray(false).unwrap();
    assert!(!accounts::stays_in_tray());
    accounts::set_stays_in_tray(true).unwrap();
    assert_eq!(
        accounts::load().unwrap().0.stay_in_tray,
        None,
        "the default isn't written down"
    );

    // --- nothing here is pinned, and no Claude window is open for these accounts
    assert_eq!(accounts::pinned_shortcut(&named), None);
    assert!(!accounts::tag_when_open(&named, std::time::Duration::from_millis(300)));

    // --- the saved settings agree; removing sends folders to the Recycle Bin
    let (cfg, _) = accounts::load().unwrap();
    assert_eq!(cfg.profiles.len(), 3);
    for p in cfg.profiles.clone() {
        accounts::remove(&p.id, false).unwrap();
        assert!(!p.data_dir.exists());
    }
    assert!(accounts::load().unwrap().0.profiles.is_empty());

    let _ = std::fs::remove_dir_all(&tmp);
}
