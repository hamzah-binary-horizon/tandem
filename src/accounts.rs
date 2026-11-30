//! Everything you can do to an account. Shared by the `tandem` command and the tray app.

use crate::claude::Install;
use crate::config::{self, Config, MARKER, Profile};
use crate::identity::{self, Identity};
use crate::signin::{self, SignIn};
use crate::{icon, launch, paths, procs, recycle, shortcut, taskbar};
use anyhow::{Context, Result, anyhow, bail};
use std::path::{Path, PathBuf};

pub fn load() -> Result<(Config, PathBuf)> {
    let file = paths::config_file()?;
    Ok((Config::load(&file)?, file))
}

pub fn get<'a>(cfg: &'a Config, key: &str) -> Result<&'a Profile> {
    cfg.find(key).ok_or_else(|| {
        let names: Vec<_> = cfg.profiles.iter().map(|p| p.name.as_str()).collect();
        if names.is_empty() {
            anyhow!("there's no account called {key}")
        } else {
            anyhow!("there's no account called {key}. You have: main, {}", names.join(", "))
        }
    })
}

/// The key for Claude's default window, in commands, shortcuts and `tandem-open`.
pub const MAIN: &str = "main";

pub fn is_main(key: &str) -> bool {
    key.trim().eq_ignore_ascii_case(MAIN)
}

/// The default Claude, described like an account so it can have a name, colour, shortcuts and a
/// pin. Its folders are Claude's own: nothing given this may ever write to them (it is never
/// moved, removed or marked; only its shortcuts, icon and taskbar button use it).
pub fn main_profile() -> Result<Profile> {
    let (cfg, _) = load()?;
    let data = paths::main_data_dir()?;
    Ok(Profile {
        id: MAIN.into(),
        name: cfg.main_name.clone().unwrap_or_else(|| "Default".into()),
        color: cfg
            .main_color
            .clone()
            .filter(|c| config::color_rgb(c).is_some())
            .unwrap_or_else(|| CLAUDE_COLOR.into()),
        config_dir: data.clone(),
        data_dir: data,
        managed: false,
        auto_name: false,
    })
}

/// An account, or the default Claude for "main": for things both can have (shortcuts, a pin).
pub fn find_any(key: &str) -> Result<Profile> {
    if is_main(key) {
        return main_profile();
    }
    let (cfg, _) = load()?;
    get(&cfg, key).cloned()
}

/// Its running Claude, if any.
fn running(p: &Profile) -> Option<procs::Instance> {
    if p.id == MAIN {
        launch::find(None)
    } else {
        launch::find(Some(p))
    }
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
    /// Its Claude is running, maybe only in the tray with no window. It must be quit before the
    /// account can be moved or removed.
    pub running: bool,
    pub signin: SignIn,
    /// When Claude's log last said so, e.g. "2026-11-29 03:33:49".
    pub since: Option<String>,
}

/// (open, running) for a running Claude, or for none.
fn open_running(inst: Option<procs::Instance>) -> (bool, bool) {
    match inst {
        Some(i) => (procs::main_window(i.pid).is_some(), true),
        None => (false, false),
    }
}

pub fn status(p: &Profile) -> Status {
    let (signin, since) = signin::sign_in_state(&p.data_dir);
    let (open, running) = open_running(launch::find(Some(p)));
    Status {
        open,
        running,
        signin,
        since,
    }
}

/// The default Claude's (open, running).
pub fn main_state() -> (bool, bool) {
    open_running(launch::find(None))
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
pub fn create(name: Option<&str>, color: Option<&str>) -> Result<Profile> {
    let (mut cfg, file) = load()?;
    let profiles = paths::profiles_root()?;
    let (id, name, auto_name) = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => (config::check_new_name(&cfg, n)?, n.to_string(), false),
        None => {
            let n = (cfg.profiles.len() + 1..)
                .find(|n| {
                    cfg.find(&format!("account-{n}")).is_none() && !profiles.join(format!("account-{n}")).exists()
                })
                .unwrap_or(1);
            (format!("account-{n}"), format!("Account {n}"), true)
        }
    };
    let color = pick_color(&cfg, color)?;
    let root = profiles.join(&id);
    let p = Profile {
        id: id.clone(),
        name,
        color,
        data_dir: root.join("data"),
        config_dir: root.join("claude-config"),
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

/// Register a Claude folder that is already signed in, without moving it.
pub fn adopt(name: &str, data: &Path, config_dir: Option<&Path>, color: Option<&str>) -> Result<Profile> {
    let (mut cfg, file) = load()?;
    let id = config::check_new_name(&cfg, name)?;
    let color = pick_color(&cfg, color)?;
    let data = std::path::absolute(data)?;
    if !data.join("Local State").exists() {
        bail!(
            "{} doesn't look like a Claude folder (no 'Local State' file)",
            data.display()
        );
    }
    let config_dir = match config_dir {
        Some(c) => std::path::absolute(c)?,
        None => data.with_file_name(format!(
            "{}-claude-config",
            data.file_name().unwrap_or_default().to_string_lossy()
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

fn shortcut_paths(name: &str) -> Result<[PathBuf; 2]> {
    let f = shortcut::file_name(name);
    Ok([shortcut::desktop_dir()?.join(&f), shortcut::start_menu_dir()?.join(&f)])
}

/// Is this shortcut one Tandem made for this account?
fn is_ours(lnk: &Path, id: &str) -> bool {
    lnk.exists() && shortcut::read(lnk).is_ok_and(|(t, a)| t.to_lowercase().ends_with("tandem-open.exe") && a == id)
}

/// The account's Tandem shortcuts that exist right now.
pub fn existing_shortcuts(p: &Profile) -> Vec<PathBuf> {
    shortcut_paths(&p.name)
        .map(|v| v.into_iter().filter(|l| is_ours(l, &p.id)).collect())
        .unwrap_or_default()
}

/// The icon file for an account. The colour is in the name so Windows can't show a stale icon.
pub fn icon_path(p: &Profile) -> Result<PathBuf> {
    Ok(paths::icons_dir()?.join(format!("{}-{}.ico", p.id, p.color)))
}

/// Is this icon file one of this account's (any colour)? `<id>-<colour>.ico`, or `<id>.ico` from
/// older versions. Matching the colour too keeps "main" from claiming "main-street"'s icons.
fn is_icon_of(file_name: &str, id: &str) -> bool {
    let Some(rest) = file_name.strip_suffix(".ico") else {
        return false;
    };
    rest == id
        || rest
            .strip_prefix(id)
            .and_then(|r| r.strip_prefix('-'))
            .is_some_and(|c| c == CLAUDE_COLOR || config::color_rgb(c).is_some())
}

/// Draw the account's icon (Claude's logo with its colour dot), removing older ones.
pub fn make_icon(install: &Install, p: &Profile) -> Option<PathBuf> {
    let path = icon_path(p).ok()?;
    if !path.exists() {
        let logo = install.logo()?;
        // "claude" (the default Claude's own colour) has no dot: it's Claude's logo as it is.
        icon::make(&logo, config::color_rgb(&p.color), &path).ok()?;
    }
    if let Ok(dir) = paths::icons_dir()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for e in entries.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if is_icon_of(&n, &p.id) && e.path() != path {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Some(path)
}

pub fn make_shortcuts(install: &Install, p: &Profile, desktop: bool, start: bool) -> Result<Vec<PathBuf>> {
    let opener = opener_exe()?;
    let icon = make_icon(install, p);
    let workdir = opener.parent().unwrap_or(Path::new(".")).to_path_buf();
    let description = if p.id == MAIN {
        "Claude, your default window".to_string()
    } else {
        format!("Claude, signed in as {}, in its own window", p.name)
    };
    let app_id = taskbar::app_id(&p.id);
    let [d, s] = shortcut_paths(&p.name)?;
    let mut made = Vec::new();
    for (want, lnk) in [(desktop, d), (start, s)] {
        if want {
            shortcut::save(
                &lnk,
                &shortcut::Link {
                    target: &opener,
                    args: &p.id,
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

/// Point accounts' shortcuts at this copy of Tandem (after an update, reinstall or move), and give
/// shortcuts from older versions the account's taskbar identity.
/// Returns how many accounts had their shortcuts remade.
pub fn repair_shortcuts(install: &Install) -> usize {
    let (Ok(opener), Ok((cfg, _))) = (opener_exe(), load()) else {
        return 0;
    };
    let mut fixed = 0;
    let all: Vec<Profile> = main_profile().into_iter().chain(cfg.profiles).collect();
    for p in &all {
        let Ok([d, s]) = shortcut_paths(&p.name) else { continue };
        let app_id = taskbar::app_id(&p.id);
        let stale = |l: &Path| {
            shortcut::read(l).is_ok_and(|(t, a)| {
                a == p.id
                    && t.to_lowercase().ends_with("tandem-open.exe")
                    && (!paths::same_path(Path::new(&t), &opener)
                        || shortcut::app_id(l).as_deref() != Some(app_id.as_str()))
            })
        };
        if (stale(&d) || stale(&s)) && make_shortcuts(install, p, is_ours(&d, &p.id), is_ours(&s, &p.id)).is_ok() {
            fixed += 1;
        }
    }
    fixed
}

// ------------------------------------------------------------------ taskbar

/// The account's pinned taskbar shortcut, if it is pinned.
pub fn pinned_shortcut(p: &Profile) -> Option<PathBuf> {
    let app_id = taskbar::app_id(&p.id);
    std::fs::read_dir(shortcut::pinned_dir().ok()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|l| l.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .find(|l| shortcut::app_id(l).as_deref() == Some(app_id.as_str()) || is_ours(l, &p.id))
}

/// Does this account get a taskbar button of its own? Every added account does. The default
/// Claude keeps Claude's own button, unless you pinned it through Tandem: then its windows join
/// that pin instead.
fn own_button(p: &Profile) -> bool {
    p.id != MAIN || pinned_shortcut(p).is_some()
}

/// Give accounts' open windows their own taskbar buttons. Returns how many windows changed.
pub fn tag_open_windows() -> usize {
    let (Ok((cfg, _)), Ok(opener)) = (load(), opener_exe()) else {
        return 0;
    };
    let instances = procs::claude_instances();
    let mut n = 0;
    let main = main_profile().ok().filter(own_button);
    for p in main.iter().chain(&cfg.profiles) {
        let Some(inst) = instances.iter().find(|i| match &i.user_data_dir {
            None => p.id == MAIN,
            Some(d) => p.id != MAIN && paths::same_path(d, &p.data_dir),
        }) else {
            continue;
        };
        n += tag_windows_of(p, inst.pid, &opener);
    }
    n
}

fn tag_windows_of(p: &Profile, pid: u32, opener: &Path) -> usize {
    let icon = icon_path(p).ok().filter(|i| i.exists());
    let relaunch = taskbar::Relaunch::new(opener, &p.id, &p.name, icon.as_deref());
    let app_id = taskbar::app_id(&p.id);
    procs::windows_of(pid)
        .into_iter()
        .filter(|h| taskbar::tag_window(*h, &app_id, &relaunch).unwrap_or(false))
        .count()
}

/// Give an account's open windows their own taskbar button now, even the default Claude's before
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

/// Change the display name. Its shortcuts are renamed too; folders and id stay the same.
/// "main" names the default Claude (only in Tandem; "Default" puts it back).
pub fn rename(install: &Install, id: &str, new_name: &str) -> Result<Profile> {
    let (cfg, file) = load()?;
    let old = find_any(id)?;
    let new_name = new_name.trim();
    if new_name.is_empty() {
        bail!("the name can't be empty");
    }
    if is_main(new_name) {
        bail!("'main' means Claude's default window; pick another name");
    }
    if let Some(other) = cfg.find(new_name)
        && other.id != old.id
    {
        bail!("there is already an account called {new_name}");
    }
    if old.id != MAIN && main_profile().is_ok_and(|m| m.name.eq_ignore_ascii_case(new_name)) {
        bail!("your default Claude is called {new_name}; pick another name");
    }
    let had = existing_shortcuts(&old);
    let mut p = old.clone();
    p.name = new_name.to_string();
    p.auto_name = false;
    if p.id == MAIN {
        let mut cfg = cfg;
        cfg.main_name = (!new_name.eq_ignore_ascii_case("Default")).then(|| new_name.to_string());
        cfg.save(&file)?;
        p = main_profile()?;
    } else {
        save_profile(&p)?;
    }
    if !had.is_empty() {
        let [d, s] = shortcut_paths(&old.name)?;
        let (desktop, start) = (had.contains(&d), had.contains(&s));
        for l in &had {
            recycle::to_recycle_bin(l)?;
        }
        make_shortcuts(install, &p, desktop, start)?;
    }
    Ok(p)
}

/// Change the colour; its icon and shortcuts follow. "main" colours the default Claude, which
/// may also go back to Claude's own ("claude").
pub fn set_color(install: &Install, id: &str, color: &str) -> Result<Profile> {
    let mut p = find_any(id)?;
    let color = color.trim().to_ascii_lowercase();
    if config::color_rgb(&color).is_none() && !(p.id == MAIN && color == CLAUDE_COLOR) {
        bail!("{color} isn't a colour Tandem knows");
    }
    let had = existing_shortcuts(&p);
    if p.id == MAIN {
        let (mut cfg, file) = load()?;
        cfg.main_color = (color != CLAUDE_COLOR).then(|| color.clone());
        cfg.save(&file)?;
        p = main_profile()?;
    } else {
        p.color = color;
        save_profile(&p)?;
    }
    if had.is_empty() {
        if let (Some(pin), Some(icon)) = (pinned_shortcut(&p), make_icon(install, &p)) {
            let _ = shortcut::set_icon(&pin, &icon);
        }
    } else {
        let [d, s] = shortcut_paths(&p.name)?;
        make_shortcuts(install, &p, had.contains(&d), had.contains(&s))?;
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

/// The default Claude's colour when you haven't picked one: Claude's own (its logo, no dot).
pub const CLAUDE_COLOR: &str = "claude";

// ------------------------------------------------------------------ move

/// Give an account's folders a proper home: Tandem's own `profiles\<its name>` folder.
/// Adopted folders move in; Tandem's own folders are renamed to match the account's name.
/// The account's id, which its shortcuts use, never changes. Its window must be closed.
/// Returns the account, unchanged if its folder was already in place.
pub fn move_into_tandem(id: &str) -> Result<Profile> {
    let (mut cfg, file) = load()?;
    let old = get(&cfg, id)?.clone();
    let profiles = paths::profiles_root()?;
    let base = match config::slug(&old.name) {
        s if s.is_empty() || s == "main" => old.id.clone(),
        s => s,
    };
    // One of Tandem's own folders: `profiles\<x>` holding `data` and `claude-config`.
    let own_root = old.data_dir.parent().map(Path::to_path_buf).filter(|r| {
        old.managed
            && r.parent().is_some_and(|pp| paths::same_path(pp, &profiles))
            && paths::same_path(&old.config_dir, &r.join("claude-config"))
    });
    if own_root
        .as_ref()
        .and_then(|r| r.file_name())
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&base))
    {
        return Ok(old); // already where it belongs
    }
    if launch::find(Some(&old)).is_some() {
        bail!(
            "{}'s window is open. Quit it first (also from its tray icon).",
            old.name
        );
    }
    let mut folder = base.clone();
    let mut n = 2;
    while profiles.join(&folder).exists() {
        folder = format!("{base}-{n}");
        n += 1;
    }
    let root = profiles.join(&folder);
    let (data, conf) = (root.join("data"), root.join("claude-config"));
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
    if !p.managed || p.auto_name {
        return p.clone();
    }
    move_into_tandem(&p.id).unwrap_or_else(|_| p.clone())
}

/// Name an account after whoever signed in to it, if it is still waiting for a name.
/// Returns the account and who is signed in, or None if Claude hasn't recorded that yet.
pub fn name_from_identity(install: &Install, id: &str) -> Result<Option<(Profile, Identity)>> {
    let (cfg, _) = load()?;
    let p = get(&cfg, id)?.clone();
    let Some(who) = identity::for_profile(&p) else {
        return Ok(None);
    };
    if !p.auto_name {
        return Ok(Some((p, who)));
    }
    let base = who.suggested_name();
    let taken = |n: &str| {
        n.is_empty()
            || n.eq_ignore_ascii_case("main")
            || cfg
                .profiles
                .iter()
                .any(|x| x.id != p.id && x.name.eq_ignore_ascii_case(n))
    };
    let mut name = base.clone();
    let mut k = 2;
    while taken(&name) {
        name = format!("{base} ({k})");
        k += 1;
    }
    let renamed = rename(install, &p.id, &name)?;
    Ok(Some((renamed, who)))
}

fn remove_icons(id: &str) {
    if let Ok(dir) = paths::icons_dir()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for e in entries.flatten() {
            if is_icon_of(&e.file_name().to_string_lossy(), id) {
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
    if launch::find(Some(&p)).is_some() {
        bail!("{}'s window is open. Quit it first (also from its tray icon).", p.name);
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
    remove_icons(&p.id);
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
    match crate::claude::find() {
        Ok(i) => {
            add(true, "Claude Desktop is installed".into());
            add(
                i.full_name.is_some(),
                match i.version() {
                    Some(ver) => format!("Claude {ver}"),
                    None => "Couldn't read Claude's Store package".into(),
                },
            );
            add(
                i.logo().is_some(),
                if i.logo().is_some() {
                    "Found Claude's logo for account icons".into()
                } else {
                    "Couldn't find Claude's logo".into()
                },
            );
        }
        Err(e) => add(false, format!("{e:#}")),
    }
    match paths::main_data_dir() {
        Ok(m) if m.exists() => add(true, format!("Default Claude folder (only read): {}", m.display())),
        Ok(m) => add(false, format!("Main account folder not found at {}", m.display())),
        Err(e) => add(false, format!("{e:#}")),
    }
    add(
        opener_exe().is_ok(),
        if opener_exe().is_ok() {
            "Shortcut helper is installed".into()
        } else {
            "tandem-open.exe is missing".into()
        },
    );
    let cfg = match load() {
        Ok((c, _)) => c,
        Err(e) => {
            add(false, format!("{e:#}"));
            return v;
        }
    };
    let instances = procs::claude_instances();
    for p in &cfg.profiles {
        let safe = paths::check_profile_dir(&p.data_dir).and(paths::check_profile_dir(&p.config_dir));
        match safe {
            Ok(()) => add(
                true,
                format!("{}: folders are separate from your default Claude", p.name),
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
    v
}
