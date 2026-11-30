//! Account life cycle against a throwaway Tandem home, with Claude and the test-only sample app:
//! old settings, adopt, move, auto-name, tidy, a second app, default windows, remove.
//! These run in one test so the environment they set can't leak into other tests.

use std::path::Path;
use tandem::accounts;
use tandem::apps;
use tandem::config::MARKER;

const TEAM_JSON: &str = r#"{"oauthAccount":{"accountUuid":"u1","emailAddress":"sam@example.com",
  "displayName":"Sam","organizationName":"Example Industries Inc.","organizationType":"claude_team"}}"#;

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

#[test]
fn account_life_cycle() {
    let pid = std::process::id();
    let tmp = std::env::temp_dir().join(format!("tandem-accounts-test-{pid}"));
    let home = tmp.join("home");
    let profiles = home.join("profiles");
    std::fs::create_dir_all(&tmp).unwrap();
    // A stand-in program for the sample app; this test never starts it.
    let sample_exe = tmp.join("SampleApp.exe");
    std::fs::write(&sample_exe, "").unwrap();
    // This file runs in its own process, so pointing Tandem at a temp home is safe here.
    unsafe {
        std::env::set_var("TANDEM_HOME", &home);
        std::env::set_var("TANDEM_SAMPLE_APP", &sample_exe);
    }
    let claude = apps::get("claude").unwrap();
    let sample = apps::get("sample").unwrap();

    // --- settings from before Tandem knew other apps: their accounts are Claude's
    let old_root = profiles.join("old-layout-co");
    for d in ["data", "claude-config"] {
        std::fs::create_dir_all(old_root.join(d)).unwrap();
    }
    std::fs::write(old_root.join("data").join("Cookies"), "old").unwrap();
    std::fs::write(old_root.join(MARKER), "Tandem account: old-layout-co\n").unwrap();
    let toml_path = |p: &Path| p.display().to_string().replace('\\', "\\\\");
    std::fs::write(
        home.join("tandem.toml"),
        format!(
            "version = 1\nmain_name = \"Personal\"\n\n[[profile]]\nid = \"old-layout-co\"\nname = \"Old Layout Co\"\ncolor = \"amber\"\ndata_dir = \"{}\"\nconfig_dir = \"{}\"\nmanaged = true\n",
            toml_path(&old_root.join("data")),
            toml_path(&old_root.join("claude-config"))
        ),
    )
    .unwrap();
    let (cfg, _) = accounts::load().unwrap();
    assert_eq!(cfg.profiles[0].app, "claude");
    assert_eq!(accounts::main_profile(claude).unwrap().name, "Personal");
    // Closed, it moves into Claude's own folder, keeping its id (so shortcuts and pins keep working).
    let moved_old = accounts::tidy_folder(&cfg.profiles[0]);
    assert_eq!(moved_old.id, "old-layout-co");
    assert_eq!(
        moved_old.data_dir,
        profiles.join("claude").join("old-layout-co").join("data")
    );
    assert_eq!(read(&moved_old.data_dir.join("Cookies")), "old");
    assert!(!old_root.exists());
    // Saved, the file stays one older Tandems read: still version 1, Claude's default at the top.
    let saved = read(&home.join("tandem.toml"));
    assert!(
        saved.contains("version = 1") && saved.contains("main_name = \"Personal\""),
        "{saved}"
    );
    assert!(saved.contains("app = \"claude\""), "{saved}");
    accounts::rename("main", "Default").unwrap();

    // --- adopt a signed-in folder from elsewhere, then move it in
    let old_data = tmp.join("elsewhere").join("data");
    let old_conf = tmp.join("elsewhere").join("claude-config");
    std::fs::create_dir_all(&old_data).unwrap();
    std::fs::create_dir_all(&old_conf).unwrap();
    std::fs::write(old_data.join("Local State"), "{}").unwrap();
    std::fs::write(old_data.join("Cookies"), "pretend").unwrap();
    std::fs::write(old_conf.join(".claude.json"), "{}").unwrap();

    let name = format!("Move Test {pid} Inc.");
    let adopted = accounts::adopt("claude", &name, &old_data, Some(&old_conf), Some("amber")).unwrap();
    assert!(!adopted.managed);
    let moved = accounts::move_into_tandem(&adopted.id).unwrap();
    let root = profiles.join("claude").join(format!("move-test-{pid}-inc"));
    assert_eq!(moved.id, adopted.id, "the id (used by shortcuts) never changes");
    assert!(moved.managed);
    assert_eq!(moved.data_dir, root.join("data"));
    assert_eq!(moved.config_dir, root.join("claude-config"));
    assert_eq!(read(&moved.data_dir.join("Cookies")), "pretend");
    assert!(!old_data.exists() && !old_conf.exists());
    assert!(root.join(MARKER).exists() && !moved.data_dir.join(MARKER).exists());
    assert_eq!(
        accounts::move_into_tandem(&moved.id).unwrap(),
        moved,
        "already in place: nothing to do"
    );

    // --- renaming leaves the folder; tidying renames it to match, keeping the id
    let renamed = accounts::rename(&moved.id, &format!("Renamed Co {pid}")).unwrap();
    assert_eq!(renamed.data_dir, moved.data_dir);
    let tidy = accounts::tidy_folder(&renamed);
    assert_eq!(tidy.id, moved.id);
    assert_eq!(
        tidy.data_dir,
        profiles.join("claude").join(format!("renamed-co-{pid}")).join("data")
    );
    assert_eq!(read(&tidy.data_dir.join("Cookies")), "pretend");
    assert!(!root.exists());

    // --- an unnamed account is named after whoever signs in
    let fresh = accounts::create("claude", None, None).unwrap();
    assert!(fresh.auto_name);
    assert!(fresh.id.starts_with("account-"));
    assert_eq!(
        accounts::name_from_identity(&fresh.id).unwrap(),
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
        accounts::name_from_identity(&fresh.id).unwrap(),
        None,
        "the file doesn't match who signed in to the window"
    );
    std::fs::write(fresh.data_dir.join("config.json"), r#"{"lastKnownAccountUuid":"u1"}"#).unwrap();
    let (named, who) = accounts::name_from_identity(&fresh.id).unwrap().unwrap();
    assert_eq!(named.name, "Example Industries Inc.");
    assert!(!named.auto_name);
    assert_eq!(who.email_address, "sam@example.com");
    assert_eq!(named.id, fresh.id);
    let tidied = accounts::tidy_folder(&named);
    assert_eq!(
        tidied.data_dir,
        profiles.join("claude").join("example-industries-inc").join("data")
    );

    // --- a second account from the same organisation gets a distinct name
    let again = accounts::create("claude", None, None).unwrap();
    std::fs::write(again.config_dir.join(".claude.json"), TEAM_JSON).unwrap();
    let (named2, _) = accounts::name_from_identity(&again.id).unwrap().unwrap();
    assert_eq!(named2.name, "Example Industries Inc. (2)");

    // --- a second app: its own folder, and names and ids shared with Claude's accounts
    let side = accounts::create("sample", Some("Side Project"), Some("pink")).unwrap();
    assert_eq!(side.app, "sample");
    assert_eq!(side.data_dir, profiles.join("sample").join("side-project").join("data"));
    assert_eq!(
        side.config_dir,
        profiles.join("sample").join("side-project").join("config")
    );
    assert!(
        accounts::create("claude", Some("side project"), None).is_err(),
        "names are unique across apps"
    );
    assert_eq!(accounts::find_any("sample:side-project").unwrap().id, "side-project");
    assert!(accounts::find_any("claude:side-project").is_err(), "it isn't Claude's");
    assert!(
        accounts::name_from_identity(&side.id).unwrap().is_none(),
        "the sample app can't say who signed in"
    );
    assert!(accounts::create("nope", Some("X"), None).is_err());

    // --- default windows: Claude's is "main", the sample app's "sample:main"
    let smain = accounts::main_profile(sample).unwrap();
    assert_eq!((smain.name.as_str(), smain.color.as_str()), ("Default", "own"));
    assert_eq!(accounts::key_of(&smain), "sample:main");
    assert_eq!(accounts::key_of(&accounts::main_profile(claude).unwrap()), "main");
    accounts::rename("sample:main", "Home").unwrap();
    accounts::set_color("sample:main", "violet").unwrap();
    let smain = accounts::find_any("sample:main").unwrap();
    assert_eq!(
        (smain.name.as_str(), smain.color.as_str(), smain.app.as_str()),
        ("Home", "violet", "sample")
    );
    assert!(
        accounts::rename("main", "home").is_err(),
        "the sample's default is called Home"
    );
    assert!(accounts::rename("sample:main", "Home").is_ok(), "its own name is fine");

    // --- Claude's default: a name and colour of its own in Tandem, and back to Claude's
    let main = accounts::main_profile(claude).unwrap();
    assert_eq!((main.name.as_str(), main.color.as_str()), ("Default", "own"));
    accounts::set_color("main", "Teal").unwrap();
    accounts::rename("main", "Personal").unwrap();
    let main = accounts::main_profile(claude).unwrap();
    assert_eq!((main.name.as_str(), main.color.as_str()), ("Personal", "teal"));
    assert!(accounts::set_color("main", "chartreuse").is_err());
    assert!(
        accounts::set_color(&named.id, "own").is_err(),
        "only a default window can be its app's own colour"
    );
    assert!(
        accounts::rename(&named.id, "personal").is_err(),
        "the default's name is taken"
    );
    assert!(accounts::create("claude", Some("Personal"), None).is_err());
    assert!(
        accounts::rename("main", &named.name).is_err(),
        "an account's name is taken"
    );
    accounts::rename("main", "Default").unwrap();
    accounts::set_color("main", "own").unwrap();
    let (cfg, _) = accounts::load().unwrap();
    assert_eq!(cfg.app("claude"), Default::default(), "back to Claude's own");
    assert!(
        accounts::remove("main", false).is_err(),
        "a default window can't be removed"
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

    // --- nothing here is pinned, and no window is open for these accounts
    assert_eq!(accounts::pinned_shortcut(&named), None);
    assert!(!accounts::tag_when_open(&named, std::time::Duration::from_millis(300)));

    // --- every app, in order, with its default window first
    let all: Vec<String> = accounts::everything()
        .unwrap()
        .iter()
        .map(|p| format!("{}/{}", p.app, p.id))
        .collect();
    assert_eq!(all[0], "claude/main");
    assert!(all.iter().position(|k| k == "sample/main") > all.iter().position(|k| k.starts_with("claude/account-")));

    // --- the saved settings agree; removing sends folders to the Recycle Bin
    let (cfg, _) = accounts::load().unwrap();
    assert_eq!(cfg.profiles.len(), 5);
    for p in cfg.profiles.clone() {
        accounts::remove(&p.id, false).unwrap();
        assert!(!p.data_dir.exists());
    }
    assert!(accounts::load().unwrap().0.profiles.is_empty());

    let _ = std::fs::remove_dir_all(&tmp);
}
