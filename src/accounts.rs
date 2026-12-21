//! Everything you can do to an account, for any app. Shared by the `tandem` command and the tray
//! app.
//!
//! Every app has a default window (its own folders, which Tandem never writes to), known as
//! "main" ("<app>:main" for apps other than Claude), plus any accounts you add. Account ids are
//! unique across apps, so shortcuts and pins name an account by its id alone.

use crate::apps::{self, App};
use crate::config::{self, AppSettings, Config, MARKER, OWN_COLOR, Profile};
use crate::identity::Identity;
use crate::signin::{self, SignIn};
use crate::{icon, launch, links, paths, procs, recycle, shim, shortcut, taskbar};
use anyhow::{Context, Result, anyhow, bail};
use std::path::{Path, PathBuf};

pub fn load() -> Result<(Config, PathBuf)> {
    let file = paths::config_file()?;
    Ok((Config::load(&file)?, file))
}

/// An added account (not a default window), by id or name.
pub fn get<'a>(cfg: &'a Config, key: &str) -> Result<&'a Profile> {
    cfg.find(key).ok_or_else(|| {
        let names: Vec<_> = cfg.profiles.iter().map(|p| p.name.as_str()).collect();
        if names.is_empty() {
            anyhow!("there's no account called {key}")
        } else {
            anyhow!("there's no account called {key}. You have: {}", names.join(", "))
        }
    })
}

/// A default window's id.
pub const MAIN: &str = "main";

/// The key for an app's default window, in commands, shortcuts and `tandem-open`: "main" for
/// Claude (as before Tandem knew other apps), "<app>:main" for the others.
pub fn main_key(app: &dyn App) -> String {
    if app.key() == apps::DEFAULT {
        MAIN.into()
    } else {
        format!("{}:{MAIN}", app.key())
    }
}

/// Which app's default window a key names, if it names one.
pub fn main_app(key: &str) -> Option<&'static dyn App> {
    let k = key.trim();
    if k.eq_ignore_ascii_case(MAIN) {
        return apps::get(apps::DEFAULT).ok();
    }
    let (app, rest) = k.split_once(':')?;
    rest.eq_ignore_ascii_case(MAIN).then(|| apps::get(app).ok()).flatten()
}

/// What an account is called in commands, shortcuts and pins: its id, or its app's main key.
pub fn key_of(p: &Profile) -> String {
    match (p.id == MAIN, apps::of(p)) {
        (true, Ok(app)) => main_key(app),
        _ => p.id.clone(),
    }
}

/// The same, safe in a file name.
fn file_key(p: &Profile) -> String {
    key_of(p).replace(':', "-")
}

/// An app's default window, described like an account so it can have a name, colour, shortcuts
/// and a pin. Its folders are the app's own: nothing given this may ever write to them (it is
/// never moved, removed or marked; only its shortcuts, icon and taskbar button use it).
pub fn main_profile(app: &dyn App) -> Result<Profile> {
    let (cfg, _) = load()?;
    let s = cfg.app(app.key());
    let data = app.default_data_dir()?;
    Ok(Profile {
        id: MAIN.into(),
        app: app.key().into(),
        name: s.default_name.unwrap_or_else(|| "Default".into()),
        color: s
            .default_color
            .filter(|c| config::color_rgb(c).is_some())
            .unwrap_or_else(|| OWN_COLOR.into()),
        config_dir: data.clone(),
        data_dir: data,
        managed: false,
        auto_name: false,
    })
}

/// An account or a default window, for things both can have (shortcuts, a pin, a name).
/// Takes an id or name, "main", "<app>:main", or "<app>:<id>".
pub fn find_any(key: &str) -> Result<Profile> {
    if let Some(app) = main_app(key) {
        return main_profile(app);
    }
    let (cfg, _) = load()?;
    if let Some((app, id)) = key.split_once(':')
        && let Ok(app) = apps::get(app)
    {
        let p = get(&cfg, id)?;
        if p.app != app.key() {
            bail!("{} is a {} account, not {}", p.name, apps::of(p)?.name(), app.name());
        }
        return Ok(p.clone());
    }
    get(&cfg, key).cloned()
}

/// Its running copy, if any.
fn running(p: &Profile) -> Option<procs::Instance> {
    let app = apps::of(p).ok()?;
    if p.id == MAIN {
        launch::find(app, None)
    } else {
        launch::find(app, Some(p))
    }
}

/// Offer Tandem to Windows for opening apps' links (see `links`), with this copy's
/// `tandem-open`. Test copies (`TANDEM_HOME`) never touch the registry.
pub fn offer_link_handling() -> Result<()> {
    if std::env::var_os("TANDEM_HOME").is_some() {
        return Ok(());
    }
    let opener = opener_exe()?;
    let me = std::env::current_exe()?;
    let tray = me.with_file_name("tandem-tray.exe");
    links::register(&opener, if tray.exists() { &tray } else { &me })
}

/// `tandem-open.exe`, which shortcuts run. It sits next to whichever Tandem program is running.
pub fn opener_exe() -> Result<PathBuf> {
    let o = std::env::current_exe()?.with_file_name("tandem-open.exe");
    if !o.exists() {
        bail!(
            "tandem-open.exe isn't installed next to {}",
            o.parent().unwrap_or(Path::new("?")).display()
        );
    }
    Ok(o)
}

// ------------------------------------------------------------------ status

#[derive(Debug, Clone)]
pub struct Status {
    /// Its window is on screen (or minimised).
    pub open: bool,
    /// The app is running for it, maybe only in the tray with no window. It must be quit before
    /// the account can be moved or removed.
    pub running: bool,
    pub signin: SignIn,
    /// When the app's log last said so, e.g. "2026-11-29 03:33:49".
    pub since: Option<String>,
}

/// (open, running) for a running copy, or for none.
fn open_running(inst: Option<procs::Instance>) -> (bool, bool) {
    match inst {
        Some(i) => (procs::main_window(i.pid).is_some(), true),
        None => (false, false),
    }
}

pub fn status(p: &Profile) -> Status {
    let Ok(app) = apps::of(p) else {
        return Status {
            open: false,
            running: false,
            signin: SignIn::Unknown,
            since: None,
        };
    };
    let (signin, since) = signin::sign_in_state(app, &p.data_dir);
    let (open, running) = open_running(launch::find(app, Some(p)));
    Status {
        open,
        running,
        signin,
        since,
    }
}

/// An app's default window: (open, running).
pub fn main_state(app: &dyn App) -> (bool, bool) {
    open_running(launch::find(app, None))
}

/// Who is signed in to an account or default window, if its app records that.
pub fn who(p: &Profile) -> Option<Identity> {
    let app = apps::of(p).ok()?;
    if p.id == MAIN {
        app.default_identity()
    } else {
        app.identity(p)
    }
}

// ------------------------------------------------------------------ markers

fn marker_text(id: &str) -> String {
    format!("Tandem account: {id}\nTandem may move this folder to the Recycle Bin when you remove the account.\n")
}

fn write_marker(dir: &Path, id: &str) -> Result<()> {
    std::fs::write(dir.join(MARKER), marker_text(id)).with_context(|| format!("writing a marker in {}", dir.display()))
}

fn has_marker(dir: &Path, id: &str) -> bool {
    std::fs::read_to_string(dir.join(MARKER)).is_ok_and(|t| t.lines().next() == Some(&format!("Tandem account: {id}")))
}

fn pick_color(cfg: &Config, color: Option<&str>) -> Result<String> {
    match color {
        Some(c) if config::color_rgb(c).is_some() => Ok(c.to_ascii_lowercase()),
        Some(c) => bail!(
            "{c} isn't a colour Tandem knows. Pick one of: {}",
            config::COLORS.map(|(n, _)| n).join(", ")
        ),
        None => Ok(cfg.next_color().to_string()),
    }
}

// ------------------------------------------------------------------ add / adopt

/// Make a new account's folders and save it. Doesn't open it.
/// With no name, it is called "Account N" until it is named after whoever signs in.
pub fn create(app_key: &str, name: Option<&str>, color: Option<&str>) -> Result<Profile> {
    let app = apps::get(app_key)?;
    let (mut cfg, file) = load()?;
    let dir = paths::app_profiles(app.key())?;
    let (id, name, auto_name) = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => (config::check_new_name(&cfg, n)?, n.to_string(), false),
        None => {
            let n = (cfg.profiles.len() + 1..)
                .find(|n| {
                    let id = format!("account-{n}");
                    cfg.find(&id).is_none() && !dir.join(&id).exists()
                })
                .unwrap_or(1);
            (format!("account-{n}"), format!("Account {n}"), true)
        }
    };
    let color = pick_color(&cfg, color)?;
    let root = dir.join(&id);
    let p = Profile {
        id: id.clone(),
        app: app.key().into(),
        name,
        color,
        data_dir: root.join("data"),
        config_dir: root.join(app.config_folder_name()),
        managed: true,
        auto_name,
    };
    paths::check_profile_dir(&p.data_dir)?;
    paths::check_profile_dir(&p.config_dir)?;
    if root.exists() {
        bail!("{} already exists. Remove it or pick another name.", root.display());
    }
    std::fs::create_dir_all(&p.data_dir)?;
    std::fs::create_dir_all(&p.config_dir)?;
    write_marker(&root, &id)?;
    cfg.profiles.push(p.clone());
    cfg.save(&file)?;
    Ok(p)
}

/// Register a folder an app is already signed in with, without moving it.
pub fn adopt(
    app_key: &str,
    name: &str,
    data: &Path,
    config_dir: Option<&Path>,
    color: Option<&str>,
) -> Result<Profile> {
    let app = apps::get(app_key)?;
    let (mut cfg, file) = load()?;
    let id = config::check_new_name(&cfg, name)?;
    let color = pick_color(&cfg, color)?;
    let data = std::path::absolute(data)?;
    if !data.join("Local State").exists() {
        bail!(
            "{} doesn't look like a {} folder (no 'Local State' file)",
            data.display(),
            app.name()
        );
    }
    let config_dir = match config_dir {
        Some(c) => std::path::absolute(c)?,
        None => data.with_file_name(format!(
            "{}-{}",
            data.file_name().unwrap_or_default().to_string_lossy(),
            app.config_folder_name()
        )),
    };
    paths::check_profile_dir(&data)?;
    paths::check_profile_dir(&config_dir)?;
    if let Some(other) = cfg.profiles.iter().find(|p| paths::same_path(&p.data_dir, &data)) {
        bail!("{} is already the folder of {}", data.display(), other.name);
    }
    std::fs::create_dir_all(&config_dir)?;
    write_marker(&data, &id)?;
    write_marker(&config_dir, &id)?;
    let p = Profile {
        id,
        app: app.key().into(),
        name: name.trim().to_string(),
        color,
        data_dir: data,
        config_dir,
        managed: false,
        auto_name: false,
    };
    cfg.profiles.push(p.clone());
    cfg.save(&file)?;
    Ok(p)
}

// ------------------------------------------------------------------ shortcuts and icons

fn app_name(p: &Profile) -> &'static str {
    apps::of(p).map(|a| a.name()).unwrap_or("App")
}

fn shortcut_paths(p: &Profile) -> Result<[PathBuf; 2]> {
    let f = shortcut::file_name(app_name(p), &p.name);
    Ok([shortcut::desktop_dir()?.join(&f), shortcut::start_menu_dir()?.join(&f)])
}

/// Is this shortcut one Tandem made for this account?
fn is_ours(lnk: &Path, key: &str) -> bool {
    lnk.exists() && shortcut::read(lnk).is_ok_and(|(t, a)| t.to_lowercase().ends_with("tandem-open.exe") && a == key)
}

/// The account's Tandem shortcuts that exist right now.
pub fn existing_shortcuts(p: &Profile) -> Vec<PathBuf> {
    let key = key_of(p);
    shortcut_paths(p)
        .map(|v| v.into_iter().filter(|l| is_ours(l, &key)).collect())
        .unwrap_or_default()
}

/// The icon file for an account. The colour is in the name so Windows can't show a stale icon.
pub fn icon_path(p: &Profile) -> Result<PathBuf> {
    Ok(paths::icons_dir()?.join(format!("{}-{}.ico", file_key(p), p.color)))
}

/// Is this icon file one of this account's (any colour)? `<key>-<colour>.ico`, or `<key>.ico`
/// from older versions. Matching the colour too keeps "main" from claiming "main-street"'s icons.
fn is_icon_of(file_name: &str, key: &str) -> bool {
    let Some(rest) = file_name.strip_suffix(".ico") else {
        return false;
    };
    rest == key
        || rest
            .strip_prefix(key)
            .and_then(|r| r.strip_prefix('-'))
            .is_some_and(|c| c == OWN_COLOR || c == "claude" || config::color_rgb(c).is_some())
}

/// Draw the account's icon (the app's logo with its colour dot), removing older ones.
pub fn make_icon(p: &Profile) -> Option<PathBuf> {
    let path = icon_path(p).ok()?;
    if !path.exists() {
        let logo = apps::of(p).ok()?.find().ok()?.logo?;
        // "own" (a default window's own colour) has no dot: it's the app's logo as it is.
        icon::make(&logo, config::color_rgb(&p.color), &path).ok()?;
    }
    if let Ok(dir) = paths::icons_dir()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        let key = file_key(p);
        for e in entries.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if is_icon_of(&n, &key) && e.path() != path {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Some(path)
}

pub fn make_shortcuts(p: &Profile, desktop: bool, start: bool) -> Result<Vec<PathBuf>> {
    let opener = opener_exe()?;
    let icon = make_icon(p);
    let workdir = opener.parent().unwrap_or(Path::new(".")).to_path_buf();
    let app = app_name(p);
    let description = if p.id == MAIN {
        format!("{app}, your default window")
    } else {
        format!("{app}, signed in as {}, in its own window", p.name)
    };
    let app_id = taskbar::app_id(app, &p.id);
    let key = key_of(p);
    let [d, s] = shortcut_paths(p)?;
    let mut made = Vec::new();
    for (want, lnk) in [(desktop, d), (start, s)] {
        if want {
            shortcut::save(
                &lnk,
                &shortcut::Link {
                    target: &opener,
                    args: &key,
                    icon: icon.as_deref(),
                    description: &description,
                    workdir: &workdir,
                    app_id: Some(&app_id),
                },
            )?;
            made.push(lnk);
        }
    }
    // A pinned account keeps its pin's file; only its icon follows the colour.
    if let (Some(pin), Some(icon)) = (pinned_shortcut(p), icon.as_deref()) {
        let _ = shortcut::set_icon(&pin, icon);
    }
    Ok(made)
}

/// Every default window and account, app by app.
pub fn everything() -> Result<Vec<Profile>> {
    let (cfg, _) = load()?;
    let mut v = Vec::new();
    for app in apps::all() {
        v.extend(main_profile(app));
        v.extend(cfg.profiles.iter().filter(|p| p.app == app.key()).cloned());
    }
    Ok(v)
}

/// Point accounts' shortcuts at this copy of Tandem (after an update, reinstall or move), and give
/// shortcuts from older versions the account's taskbar identity.
/// Returns how many accounts had their shortcuts remade.
pub fn repair_shortcuts() -> usize {
    let (Ok(opener), Ok(all)) = (opener_exe(), everything()) else {
        return 0;
    };
    let mut fixed = 0;
    for p in &all {
        let Ok([d, s]) = shortcut_paths(p) else { continue };
        let key = key_of(p);
        let app_id = taskbar::app_id(app_name(p), &p.id);
        let stale = |l: &Path| {
            shortcut::read(l).is_ok_and(|(t, a)| {
                a == key
                    && t.to_lowercase().ends_with("tandem-open.exe")
                    && (!paths::same_path(Path::new(&t), &opener)
                        || shortcut::app_id(l).as_deref() != Some(app_id.as_str()))
            })
        };
        if (stale(&d) || stale(&s)) && make_shortcuts(p, is_ours(&d, &key), is_ours(&s, &key)).is_ok() {
            fixed += 1;
        }
    }
    fixed
}

// ------------------------------------------------------------------ taskbar

/// The account's pinned taskbar shortcut, if it is pinned.
pub fn pinned_shortcut(p: &Profile) -> Option<PathBuf> {
    let app_id = taskbar::app_id(app_name(p), &p.id);
    let key = key_of(p);
    std::fs::read_dir(shortcut::pinned_dir().ok()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|l| l.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .find(|l| shortcut::app_id(l).as_deref() == Some(app_id.as_str()) || is_ours(l, &key))
}

/// Does this account get a taskbar button of its own? Every added account does. A default
/// window keeps its app's own button, unless you pinned it through Tandem: then its windows
/// join that pin instead.
fn own_button(p: &Profile) -> bool {
    p.id != MAIN || pinned_shortcut(p).is_some()
}

/// Give accounts' open windows their own taskbar buttons. Returns how many windows changed.
pub fn tag_open_windows() -> usize {
    let (Ok((cfg, _)), Ok(opener)) = (load(), opener_exe()) else {
        return 0;
    };
    let mut n = 0;
    for app in apps::all() {
        let instances = procs::instances(app);
        if instances.is_empty() {
            continue;
        }
        let main = main_profile(app).ok().filter(own_button);
        for p in main.iter().chain(cfg.profiles.iter().filter(|p| p.app == app.key())) {
            let Some(inst) = instances.iter().find(|i| match &i.user_data_dir {
                None => p.id == MAIN,
                Some(d) => p.id != MAIN && paths::same_path(d, &p.data_dir),
            }) else {
                continue;
            };
            n += tag_windows_of(p, inst.pid, &opener);
        }
    }
    n
}

fn tag_windows_of(p: &Profile, pid: u32, opener: &Path) -> usize {
    let icon = icon_path(p).ok().filter(|i| i.exists());
    let title = shortcut::title(app_name(p), &p.name);
    let relaunch = taskbar::Relaunch::new(opener, &key_of(p), &title, icon.as_deref());
    let app_id = taskbar::app_id(app_name(p), &p.id);
    procs::windows_of(pid)
        .into_iter()
        .filter(|h| taskbar::tag_window(*h, &app_id, &relaunch).unwrap_or(false))
        .count()
}

/// Give an account's open windows their own taskbar button now, even a default window's before
/// it is pinned (so it can be pinned from that button). Returns how many windows changed.
pub fn tag_now(p: &Profile) -> usize {
    match (running(p), opener_exe()) {
        (Some(inst), Ok(opener)) => tag_windows_of(p, inst.pid, &opener),
        _ => 0,
    }
}

/// Wait for an account's window to appear (after opening it), then give it its own taskbar button.
pub fn tag_when_open(p: &Profile, timeout: std::time::Duration) -> bool {
    let Ok(opener) = opener_exe() else { return false };
    if !own_button(p) {
        return false;
    }
    let end = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < end {
        if let Some(inst) = running(p)
            && !procs::windows_of(inst.pid).is_empty()
        {
            tag_windows_of(p, inst.pid, &opener);
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    false
}

// ------------------------------------------------------------------ edit

fn save_profile(updated: &Profile) -> Result<()> {
    let (mut cfg, file) = load()?;
    let slot = cfg
        .profiles
        .iter_mut()
        .find(|p| p.id == updated.id)
        .ok_or_else(|| anyhow!("{} was removed", updated.name))?;
    *slot = updated.clone();
    cfg.save(&file)
}

fn save_main(app_key: &str, change: impl FnOnce(&mut AppSettings)) -> Result<()> {
    let (mut cfg, file) = load()?;
    let mut s = cfg.app(app_key);
    change(&mut s);
    cfg.set_app(app_key, s);
    cfg.save(&file)
}

/// Change the display name. Its shortcuts are renamed too; folders and id stay the same.
/// A default window's name is only Tandem's ("Default" puts it back).
pub fn rename(key: &str, new_name: &str) -> Result<Profile> {
    let (cfg, _) = load()?;
    let old = find_any(key)?;
    let new_name = new_name.trim();
    if new_name.is_empty() {
        bail!("the name can't be empty");
    }
    if new_name.eq_ignore_ascii_case(MAIN) {
        bail!("'main' means an app's default window; pick another name");
    }
    let me = if old.id == MAIN {
        format!("{}:{MAIN}", old.app)
    } else {
        old.id.clone()
    };
    if cfg.name_taken(new_name, Some(&me)) {
        bail!("there is already an account called {new_name}");
    }
    let had = existing_shortcuts(&old);
    let p = if old.id == MAIN {
        let app = apps::of(&old)?;
        save_main(app.key(), |s| {
            s.default_name = (!new_name.eq_ignore_ascii_case("Default")).then(|| new_name.to_string());
        })?;
        main_profile(app)?
    } else {
        let mut p = old.clone();
        p.name = new_name.to_string();
        p.auto_name = false;
        save_profile(&p)?;
        p
    };
    if !had.is_empty() {
        let [d, s] = shortcut_paths(&old)?;
        let (desktop, start) = (had.contains(&d), had.contains(&s));
        for l in &had {
            recycle::to_recycle_bin(l)?;
        }
        make_shortcuts(&p, desktop, start)?;
    }
    Ok(p)
}

/// Change the colour; its icon and shortcuts follow. A default window may also go back to its
/// app's own ("own").
pub fn set_color(key: &str, color: &str) -> Result<Profile> {
    let old = find_any(key)?;
    let color = color.trim().to_ascii_lowercase();
    let own = old.id == MAIN && (color == OWN_COLOR || color == "claude");
    if config::color_rgb(&color).is_none() && !own {
        bail!("{color} isn't a colour Tandem knows");
    }
    let had = existing_shortcuts(&old);
    let p = if old.id == MAIN {
        let app = apps::of(&old)?;
        save_main(app.key(), |s| s.default_color = (!own).then(|| color.clone()))?;
        main_profile(app)?
    } else {
        let mut p = old.clone();
        p.color = color;
        save_profile(&p)?;
        p
    };
    if had.is_empty() {
        if let (Some(pin), Some(icon)) = (pinned_shortcut(&p), make_icon(&p)) {
            let _ = shortcut::set_icon(&pin, &icon);
        }
    } else {
        let [d, s] = shortcut_paths(&p)?;
        make_shortcuts(&p, had.contains(&d), had.contains(&s))?;
    }
    Ok(p)
}

/// Does Tandem keep running in the tray when its window closes? (Yes unless turned off.)
pub fn stays_in_tray() -> bool {
    load().ok().and_then(|(c, _)| c.stay_in_tray).unwrap_or(true)
}

pub fn set_stays_in_tray(on: bool) -> Result<()> {
    let (mut cfg, file) = load()?;
    cfg.stay_in_tray = (!on).then_some(false);
    cfg.save(&file)
}

/// Did you say "Not now" to setting up links?
pub fn links_prompt_dismissed() -> bool {
    load().ok().and_then(|(c, _)| c.links_prompt_dismissed).unwrap_or(false)
}

pub fn dismiss_links_prompt() -> Result<()> {
    let (mut cfg, file) = load()?;
    cfg.links_prompt_dismissed = Some(true);
    cfg.save(&file)
}

// ------------------------------------------------------------------ move

/// Give an account's folders a proper home: `profiles\<app>\<its name>`. Adopted folders move
/// in; Tandem's own folders are renamed to match the account's name (and, from before Tandem
/// knew other apps, move into their app's folder). The account's id, which its shortcuts use,
/// never changes. Its window must be closed. Returns the account, unchanged if it was already
/// in place.
pub fn move_into_tandem(id: &str) -> Result<Profile> {
    let (mut cfg, file) = load()?;
    let old = get(&cfg, id)?.clone();
    let app = apps::of(&old)?;
    let profiles = paths::profiles_root()?;
    let home = paths::app_profiles(app.key())?;
    let base = match config::slug(&old.name) {
        s if s.is_empty() || s == MAIN => old.id.clone(),
        s => s,
    };
    // One of Tandem's own folders: `profiles[\<app>]\<x>` holding `data` and the config folder.
    let own_root = old.data_dir.parent().map(Path::to_path_buf).filter(|r| {
        old.managed
            && r.parent()
                .is_some_and(|pp| paths::same_path(pp, &home) || paths::same_path(pp, &profiles))
            && paths::same_path(&old.config_dir, &r.join(app.config_folder_name()))
    });
    let in_place = own_root.as_ref().is_some_and(|r| {
        r.parent().is_some_and(|pp| paths::same_path(pp, &home))
            && r.file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&base))
    });
    if in_place {
        return Ok(old);
    }
    if launch::find(app, Some(&old)).is_some() {
        bail!("{} is running. Quit it first (also from its tray icon).", old.name);
    }
    std::fs::create_dir_all(&home)?;
    let mut folder = base.clone();
    let mut n = 2;
    while home.join(&folder).exists() {
        folder = format!("{base}-{n}");
        n += 1;
    }
    let root = home.join(&folder);
    let (data, conf) = (root.join("data"), root.join(app.config_folder_name()));
    for d in [&old.data_dir, &old.config_dir, &data, &conf] {
        paths::check_profile_dir(d)?;
    }
    if let Some(r) = &own_root {
        std::fs::rename(r, &root)
            .with_context(|| format!("renaming {} (is something still using it?)", r.display()))?;
    } else {
        std::fs::create_dir_all(&root)?;
        if let Err(e) = std::fs::rename(&old.data_dir, &data) {
            let _ = std::fs::remove_dir(&root);
            return Err(e).with_context(|| format!("moving {} (is something still using it?)", old.data_dir.display()));
        }
        if old.config_dir.exists() {
            if let Err(e) = std::fs::rename(&old.config_dir, &conf) {
                let _ = std::fs::rename(&data, &old.data_dir); // put everything back as it was
                let _ = std::fs::remove_dir(&root);
                return Err(e).with_context(|| format!("moving {}", old.config_dir.display()));
            }
        } else {
            std::fs::create_dir_all(&conf)?;
        }
        // Tandem's own accounts carry one marker, at the account's folder.
        let _ = std::fs::remove_file(data.join(MARKER));
        let _ = std::fs::remove_file(conf.join(MARKER));
        write_marker(&root, &old.id)?;
    }
    let p = Profile {
        data_dir: data,
        config_dir: conf,
        managed: true,
        ..old.clone()
    };
    if let Some(slot) = cfg.profiles.iter_mut().find(|x| x.id == old.id) {
        *slot = p.clone();
    }
    cfg.save(&file)?;
    Ok(p)
}

/// Quietly give one of Tandem's own accounts a folder named after it, if it's closed.
/// (New accounts get their name only after signing in, so their folder catches up later.)
pub fn tidy_folder(p: &Profile) -> Profile {
    if !p.managed || p.auto_name || p.id == MAIN {
        return p.clone();
    }
    move_into_tandem(&p.id).unwrap_or_else(|_| p.clone())
}

/// Name an account after whoever signed in to it, if it is still waiting for a name.
/// Returns the account and who is signed in, or None if the app hasn't recorded that (yet).
pub fn name_from_identity(id: &str) -> Result<Option<(Profile, Identity)>> {
    let (cfg, _) = load()?;
    let p = get(&cfg, id)?.clone();
    let Some(who) = apps::of(&p)?.identity(&p) else {
        return Ok(None);
    };
    if !p.auto_name {
        return Ok(Some((p, who)));
    }
    let base = who.suggested_name();
    let taken = |n: &str| n.is_empty() || n.eq_ignore_ascii_case(MAIN) || cfg.name_taken(n, Some(&p.id));
    let mut name = base.clone();
    let mut k = 2;
    while taken(&name) {
        name = format!("{base} ({k})");
        k += 1;
    }
    let renamed = rename(&p.id, &name)?;
    Ok(Some((renamed, who)))
}

fn remove_icons(key: &str) {
    if let Ok(dir) = paths::icons_dir()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for e in entries.flatten() {
            if is_icon_of(&e.file_name().to_string_lossy(), key) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

// ------------------------------------------------------------------ remove

/// Remove an account. Its shortcuts and marked folders go to the Recycle Bin.
/// Returns one line per thing done, for whoever shows it.
pub fn remove(id: &str, keep_files: bool) -> Result<Vec<String>> {
    let (mut cfg, file) = load()?;
    let p = get(&cfg, id)?.clone();
    if running(&p).is_some() {
        bail!("{} is running. Quit it first (also from its tray icon).", p.name);
    }
    let mut done = Vec::new();
    for lnk in existing_shortcuts(&p) {
        recycle::to_recycle_bin(&lnk)?;
        done.push(format!("Shortcut to the Recycle Bin: {}", lnk.display()));
    }
    if !keep_files {
        let folders: Vec<PathBuf> = if p.managed {
            p.data_dir.parent().map(Path::to_path_buf).into_iter().collect()
        } else {
            vec![p.data_dir.clone(), p.config_dir.clone()]
        };
        for f in folders.iter().filter(|f| f.exists()) {
            paths::check_profile_dir(f)?;
            if !has_marker(f, &p.id) {
                done.push(format!(
                    "Left {} in place: it isn't marked as {}'s folder.",
                    f.display(),
                    p.name
                ));
                continue;
            }
            recycle::to_recycle_bin(f)?;
            done.push(format!("To the Recycle Bin: {}", f.display()));
        }
    }
    remove_icons(&file_key(&p));
    cfg.profiles.retain(|x| x.id != p.id);
    cfg.save(&file)?;
    done.push(format!("Removed {}.", p.name));
    Ok(done)
}

// ------------------------------------------------------------------ checks

pub struct Check {
    pub ok: bool,
    pub text: String,
}

/// The health checks behind `tandem doctor` and the app's About page.
pub fn checks() -> Vec<Check> {
    let mut v = Vec::new();
    let mut add = |ok: bool, text: String| v.push(Check { ok, text });
    let cfg = load().map(|(c, _)| c);
    for app in apps::all() {
        let name = app.name();
        let has_accounts = cfg
            .as_ref()
            .is_ok_and(|c| c.profiles.iter().any(|p| p.app == app.key()));
        match app.find() {
            Ok(i) => {
                add(
                    true,
                    match &i.version {
                        Some(ver) => format!("{name} {ver} is installed"),
                        None => format!("{name} is installed"),
                    },
                );
                add(
                    i.logo.is_some(),
                    if i.logo.is_some() {
                        format!("Found {name}'s logo for account icons")
                    } else {
                        format!("Couldn't find {name}'s logo; icons use a plain one")
                    },
                );
            }
            // Not having an app is only a problem if you have accounts for it.
            Err(e) if has_accounts || app.key() == apps::DEFAULT => add(false, format!("{e:#}")),
            Err(_) => continue,
        }
        match app.default_data_dir() {
            Ok(m) if m.exists() => add(true, format!("{name}'s default folder (only read): {}", m.display())),
            Ok(m) => add(false, format!("{name}'s default folder isn't at {}", m.display())),
            Err(e) => add(false, format!("{e:#}")),
        }
    }
    add(
        opener_exe().is_ok(),
        if opener_exe().is_ok() {
            "Shortcut helper is installed".into()
        } else {
            "tandem-open.exe is missing".into()
        },
    );
    for app in apps::all() {
        if app.link_scheme().is_none() || app.find().is_err() {
            continue;
        }
        let name = app.name();
        add(
            links::is_handler(app),
            if links::is_handler(app) {
                format!("{name} links from your browser open in the window you're using")
            } else {
                format!("{name} links from your browser open in {name}'s default window (Settings → General → Links)")
            },
        );
    }
    if let Some((ok, text)) = shim::path_check() {
        add(ok, text);
    }
    let cfg = match cfg {
        Ok(c) => c,
        Err(e) => {
            add(false, format!("{e:#}"));
            return v;
        }
    };
    for app in apps::all() {
        let accounts: Vec<&Profile> = cfg.profiles.iter().filter(|p| p.app == app.key()).collect();
        if accounts.is_empty() {
            continue;
        }
        let instances = procs::instances(app);
        for p in accounts {
            let safe = paths::check_profile_dir(&p.data_dir).and(paths::check_profile_dir(&p.config_dir));
            match safe {
                Ok(()) => add(
                    true,
                    format!("{}: folders are separate from your default {}", p.name, app.name()),
                ),
                Err(e) => add(false, format!("{}: {e:#}", p.name)),
            }
            add(
                p.data_dir.exists(),
                if p.data_dir.exists() {
                    format!("{}: folder is there", p.name)
                } else {
                    format!("{}: its folder is missing ({})", p.name, p.data_dir.display())
                },
            );
            let n = instances
                .iter()
                .filter(|i| {
                    i.user_data_dir
                        .as_deref()
                        .is_some_and(|d| paths::same_path(d, &p.data_dir))
                })
                .count();
            add(
                n <= 1,
                if n <= 1 {
                    format!("{}: at most one window", p.name)
                } else {
                    format!("{}: {n} copies are running on one folder", p.name)
                },
            );
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_keys() {
        let claude = apps::get("claude").unwrap();
        assert_eq!(main_key(claude), "main", "unchanged from Claude-only Tandem");
        assert_eq!(main_app("main").unwrap().key(), "claude");
        assert_eq!(main_app("Claude:Main").unwrap().key(), "claude");
        assert!(main_app("nope:main").is_none());
        assert!(main_app("work").is_none());
    }

    #[test]
    fn icon_files_belong_to_one_account() {
        assert!(is_icon_of("work-amber.ico", "work"));
        assert!(is_icon_of("main-own.ico", "main"));
        assert!(is_icon_of("main-claude.ico", "main"), "from before 'own'");
        assert!(is_icon_of("work.ico", "work"));
        assert!(!is_icon_of("main-street-amber.ico", "main"));
        assert!(!is_icon_of("sample-main-amber.ico", "main"));
        assert!(is_icon_of("sample-main-amber.ico", "sample-main"));
    }
}
